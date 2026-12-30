//! Live folder sources are separate from Explorer desktop membership.
use super::*;
use luciddesk_api::FolderColumn;
use std::cell::Cell;
use std::collections::{HashSet, VecDeque};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::sync::Mutex;
mod display_name;
pub(super) mod entry_mode;
mod images;
pub(super) use images::{cache_report, release_unused, trim_images};
mod preferences;
mod visibility;
pub(super) use entry_mode::EntryMode;
pub(super) use preferences::{Defaults, column_selection, save_columns, saved_columns, toggle_column};
#[cfg(test)]
pub(super) use preferences::visible_columns;
#[cfg(test)]
use std::time::{Duration, Instant};

// Distinguish complete snapshots even when paths/counts return to their old values.
fn next_content_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

struct Scan {
    items: Vec<Item>,
    sort: (u8, bool),
}

fn scan_folder(
    root: &Path,
    visibility: visibility::Visibility,
    stopped: impl Fn() -> bool,
) -> Result<Vec<Item>, luciddesk_shell::ShellError> {
    use std::ops::ControlFlow;
    let mut extensions = display_name::Extensions::default();
    let mut last_minute: Option<(u64, Arc<str>)> = None;
    let mut items = Vec::new();
    luciddesk_shell::visit_folder(root, |mut entry| {
        if stopped() { return ControlFlow::Break(()); }
        if !visibility.includes(entry.attributes) { return ControlFlow::Continue(()); }
        if !entry.attributes.folder && let Some(path) = entry.identity.file_system_path() {
            extensions.apply(path, &mut entry.display_name);
        }
        // Files copied together often show the same minute. Reuse just the
        // previous label, keeping exact timestamps for sorting and validation.
        let minute = entry.modified
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|elapsed| elapsed.as_secs() / 60);
        let modified = match (minute, &last_minute) {
            (Some(value), Some((last, label))) if value == *last => Arc::clone(label),
            _ => {
                let text: Arc<str> = modified_text(entry.modified).into();
                last_minute = minute.map(|value| (value, Arc::clone(&text)));
                text
            }
        };
        items.push(Item {
            details: ItemDetails {
                modified,
                folder: entry.attributes.folder,
                shortcut: shortcut::is_shortcut(&entry),
                hidden: entry.attributes.hidden,
                modified_time: entry.modified,
                size: entry.size,
                ..Default::default()
            },
            identity: entry.identity,
            label: entry.display_name,
            image: None,
        });
        ControlFlow::Continue(())
    })?;
    // Snapshots are replaced, never appended to. Avoid retaining the slack
    // of the last capacity doubling for a large, long-lived directory.
    if items.capacity() > 1024 && items.len() < items.capacity() * 3 / 4 {
        items.shrink_to_fit();
    }
    Ok(items)
}

pub(super) struct Source {
    pub path: PathBuf,
    root: PathBuf,
    history: Vec<PathBuf>,
    pub sort: (u8, bool),
    request: Arc<Commands>,
    cache: images::SharedCache,
    updates: mpsc::Receiver<Result<Scan, String>>,
    images: mpsc::Receiver<Patch>,
    viewport: Option<ImageViewport>,
    loaded_resolutions: HashMap<ShellIdentity, i32>,
    pub items: Vec<Item>,
    pub content_revision: u64,
    scan_generation: u64,
    types_requested: Cell<bool>,
    types_queried: Cell<bool>,
    pub status: Option<String>,
    pub loading: bool,
    worker_stopped: bool,
    pending_rename: Option<PathBuf>,
}

pub(super) type ImageCache = images::SharedCache;

// Positions are hints only. A sort may move a row while a thumbnail is in flight.
type ImageViewport = (i32, HashMap<ShellIdentity, usize>);

fn row_index(items: &[Item], identity: &ShellIdentity, hint: usize) -> Option<usize> {
    if items.get(hint).is_some_and(|item| item.identity == *identity) {
        Some(hint)
    } else {
        items.iter().position(|item| item.identity == *identity)
    }
}

struct ImageRequest {
    generation: u64,
    size: i32,
    items: Vec<Item>,
}

enum Patch {
    Images(u64, Vec<Item>),
    Types(u64, Vec<(TypeKey, Arc<str>)>),
}

impl Source {
    fn set_sort(&mut self, order: (u8, bool)) {
        self.sort = order;
        self.request.set_sort(order);
        if sort_items(&mut self.items, order) {
            self.content_revision = next_content_revision();
        }
    }

    fn request_types(&self) {
        use std::sync::atomic::Ordering;
        if self.loading || self.worker_stopped || !self.request.active.load(Ordering::Acquire) {
            return;
        }
        let mut jobs = self.request.type_jobs.lock().unwrap();
        // A scan may already have replaced the worker's snapshot while the UI
        // still holds the preceding one. Leave any explicit query pending.
        if jobs.scan_generation != self.scan_generation {
            return;
        }
        self.types_queried.set(false);
        if self.types_requested.replace(true) {
            return;
        }
        jobs.enqueue(&self.items);
        if !jobs.items.is_empty() {
            self.request.signal();
        }
    }

    pub(super) fn query_types(&self) {
        self.types_queried.set(true);
        self.request_types();
    }

    fn cancel_images(&mut self) {
        self.viewport = None;
        self.loaded_resolutions.clear();
        self.request.replace_images(0, Vec::new());
    }

    fn set_viewport(&mut self, viewport: Option<ImageViewport>) -> Vec<usize> {
        if self.viewport == viewport { return Vec::new(); }
        // Only the previous viewport can hold pixels, and only the new one
        // can request them. Preserve scan order without indexing the directory.
        let mut rows = Vec::new();
        for (identity, &index) in self.viewport.iter().chain(&viewport).flat_map(|(_, rows)| rows) {
            if self.items.get(index).is_none_or(|item| item.identity != *identity) {
                // One linear pass is cheaper than searching for every moved row.
                rows.clear();
                rows.extend(self.items.iter().enumerate().filter_map(|(i, item)| {
                    (item.image.is_some() || viewport.as_ref()
                        .is_some_and(|(_, wanted)| wanted.contains_key(&item.identity))).then_some(i)
                }));
                break;
            }
            rows.push(index);
        }
        rows.sort_unstable();
        rows.dedup();
        let mut jobs = Vec::new();
        let mut changed = Vec::new();
        let mut used = Vec::new();
        for index in rows {
            let item = &mut self.items[index];
            if let Some((size, _)) = viewport.as_ref().filter(|(_, wanted)| wanted.contains_key(&item.identity)) {
                if item.image.is_some() && self.loaded_resolutions.get(&item.identity) == Some(size) {
                    used.push(item.identity.persistent_key());
                } else if self.cache.lock().unwrap().restore(item, *size) {
                    self.loaded_resolutions.insert(item.identity.clone(), *size);
                    changed.push(index);
                } else {
                    jobs.push(Item {
                        identity: item.identity.clone(),
                        label: String::new(),
                        image: None,
                        details: ItemDetails {
                            folder: item.details.folder,
                            modified_time: item.details.modified_time,
                            size: item.details.size,
                            ..Default::default()
                        },
                    });
                }
            } else {
                if item.image.take().is_some() { changed.push(index); }
                self.loaded_resolutions.remove(&item.identity);
            }
        }
        if let Some((size, _)) = &viewport && !used.is_empty() {
            let mut cache = self.cache.lock().unwrap();
            for key in used {
                cache.touch(key, *size);
            }
        }
        self.request.replace_images(viewport.as_ref().map_or(0, |(size, _)| *size), jobs);
        self.viewport = viewport;
        changed
    }

    fn poll_scan(&mut self) -> bool {
        if self.worker_stopped {
            return false;
        }
        let mut latest = None;
        loop {
            match self.updates.try_recv() {
                Ok(result) => {
                    if result.is_ok() {
                        self.scan_generation = self.scan_generation.wrapping_add(1);
                        self.types_requested.set(false);
                    }
                    latest = Some(result);
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker_stopped = true;
                    self.request
                        .images_pending
                        .store(false, std::sync::atomic::Ordering::Release);
                    break;
                }
            }
        }
        let changed = latest.is_some() || self.worker_stopped;
        if let Some(result) = latest {
            match result {
                Ok(scan) => self.apply_scan_with(Ok(scan.items), Some(scan.sort)),
                Err(error) => self.apply_scan_with(Err(error), None),
            }
        }
        if self.worker_stopped {
            self.loading = false;
            if self.status.is_none() {
                self.apply_scan(Err(crate::i18n::format(
                    "ui-cannot-read-folder-check-the-path-and-permissions-n",
                    &[(
                        "error",
                        "Folder worker disconnected; reopen the panel".into(),
                    )],
                )));
            }
        }
        changed
    }

    fn apply_scan(&mut self, result: Result<Vec<Item>, String>) {
        self.apply_scan_with(result, None);
    }

    fn apply_scan_with(&mut self, result: Result<Vec<Item>, String>, applied_sort: Option<(u8, bool)>) {
        self.content_revision = next_content_revision();
        self.loading = false;
        match result {
            Ok(items) => {
                self.cancel_images();
                self.items = items;
                if applied_sort != Some(self.sort) {
                    sort_items(&mut self.items, self.sort);
                }
                self.status = None;
            }
            Err(error) => {
                crate::error_report::log("folder.scan", &error);
                self.status = Some(error);
            }
        }
    }
}

fn encode_sort(sort: (u8, bool)) -> u8 {
    (sort.0.min(3)) | (u8::from(sort.1) << 2)
}

fn decode_sort(bits: u8) -> (u8, bool) {
    ((bits & 3).min(3), bits & 4 != 0)
}

// SHGFI_USEFILEATTRIBUTES returns a type name for the extension. Send one
// representative path per key, even when thousands of rows share that key.
#[derive(Eq, Hash, PartialEq)]
enum TypeKey {
    File(Option<std::ffi::OsString>),
    Namespace,
}

impl TypeKey {
    fn of(identity: &ShellIdentity) -> Self {
        match identity.file_system_path() {
            Some(path) => Self::File(super::sorting::type_extension(path)),
            None => Self::Namespace,
        }
    }
}

#[derive(Default)]
struct TypeJobs {
    scan_generation: u64,
    items: VecDeque<ShellIdentity>,
}

impl TypeJobs {
    fn enqueue(&mut self, items: &[Item]) {
        let mut seen = HashSet::new();
        for item in items {
            if !item.details.folder && item.details.kind.is_empty()
                && seen.insert(TypeKey::of(&item.identity))
            {
                self.items.push_back(item.identity.clone());
            }
        }
    }
}

const TYPE_CHUNK_SIZE: usize = 256;

enum TypeProgress {
    Idle,
    Continue,
    Ready(Patch),
}

struct Commands {
    event: OwnedHandle,
    stop: std::sync::atomic::AtomicBool,
    active: std::sync::atomic::AtomicBool,
    rescan: std::sync::atomic::AtomicBool,
    sort: std::sync::atomic::AtomicU8,
    images_pending: std::sync::atomic::AtomicBool,
    image_generation: std::sync::atomic::AtomicU64,
    image_request: Mutex<Option<ImageRequest>>,
    type_jobs: Mutex<TypeJobs>,
}
impl Commands {
    #[cfg(test)]
    fn new() -> Result<Self, String> {
        Self::with_sort((0, false))
    }
    fn with_sort(sort: (u8, bool)) -> Result<Self, String> {
        let event = unsafe {
            windows_sys::Win32::System::Threading::CreateEventW(
                std::ptr::null(),
                0,
                0,
                std::ptr::null(),
            )
        };
        if event.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(Self {
            event: unsafe { OwnedHandle::from_raw_handle(event) },
            stop: false.into(),
            active: true.into(),
            rescan: true.into(),
            sort: encode_sort(sort).into(),
            images_pending: false.into(),
            image_generation: 0.into(),
            image_request: Mutex::new(None),
            type_jobs: Mutex::default(),
        })
    }
    fn current_sort(&self) -> (u8, bool) {
        decode_sort(self.sort.load(std::sync::atomic::Ordering::Acquire))
    }
    fn set_sort(&self, sort: (u8, bool)) {
        self.sort.store(encode_sort(sort), std::sync::atomic::Ordering::Release);
    }
    fn read_type_chunk(
        &self,
        completed: &mut Vec<(TypeKey, Arc<str>)>,
        mut read_kind: impl FnMut(&ShellIdentity) -> String,
    ) -> TypeProgress {
        use std::sync::atomic::Ordering::Acquire;
        let active = || !self.stop.load(Acquire) && self.active.load(Acquire);
        if !active() {
            *completed = Vec::new();
            return TypeProgress::Idle;
        }
        let (scan, batch, more) = {
            let mut jobs = self.type_jobs.lock().unwrap();
            let count = jobs.items.len().min(TYPE_CHUNK_SIZE);
            let batch: Vec<_> = jobs.items.drain(..count).collect();
            if jobs.items.is_empty() && jobs.items.capacity() > TYPE_CHUNK_SIZE {
                jobs.items = VecDeque::new();
            }
            (jobs.scan_generation, batch, !jobs.items.is_empty())
        };
        if batch.is_empty() {
            return TypeProgress::Idle;
        }
        for identity in batch {
            if !active() {
                *completed = Vec::new();
                return TypeProgress::Continue;
            }
            completed.push((TypeKey::of(&identity), read_kind(&identity).into()));
        }
        if !active() {
            *completed = Vec::new();
            return TypeProgress::Continue;
        }
        // Let the worker service image demand between chunks. A type-sorted
        // view gets one complete patch so it only reorders once.
        if more && self.current_sort().0 == columns::index(FolderColumn::Type) {
            TypeProgress::Continue
        } else {
            TypeProgress::Ready(Patch::Types(scan, std::mem::take(completed)))
        }
    }
    fn signal(&self) {
        unsafe {
            windows_sys::Win32::System::Threading::SetEvent(self.event.as_raw_handle());
        }
    }

    fn replace_images(&self, size: i32, items: Vec<Item>) {
        use std::sync::atomic::Ordering;
        let mut pending = self.image_request.lock().unwrap();
        let generation = self.image_generation.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        *pending = (!items.is_empty()).then_some(ImageRequest { generation, size, items });
        self.images_pending.store(pending.is_some(), Ordering::Release);
        self.signal();
    }

    fn finish_images(&self, generation: u64) {
        use std::sync::atomic::Ordering;
        let _pending = self.image_request.lock().unwrap();
        if self.image_generation.load(Ordering::Acquire) == generation {
            self.images_pending.store(false, Ordering::Release);
        }
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        self.request
            .stop
            .store(true, std::sync::atomic::Ordering::Release);
        self.request.signal();
    }
}

struct Watch(windows_sys::Win32::Foundation::HANDLE);

fn wait_for_change(handles: &[windows_sys::Win32::Foundation::HANDLE], timeout: u32) -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let started = std::time::Instant::now();
    loop {
        let remaining = if timeout == u32::MAX {
            timeout
        } else {
            timeout.saturating_sub(started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
        };
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(
                handles.len() as u32,
                handles.as_ptr(),
                remaining,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if result != handles.len() as u32 {
            return result;
        }
        // Shell can create hidden windows on this STA. Keep servicing their
        // messages while waiting indefinitely for directory or shutdown events.
        unsafe {
            let mut msg = windows_sys::Win32::UI::WindowsAndMessaging::MSG::default();
            for _ in 0..64 {
                if PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
impl Watch {
    fn new(path: &Path) -> Option<Self> {
        use windows_sys::Win32::Storage::FileSystem::*;
        let path = windows_sys::wide(path);
        let handle = unsafe {
            FindFirstChangeNotificationW(
                path.as_ptr(),
                0,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_ATTRIBUTES
                    | FILE_NOTIFY_CHANGE_SIZE
                    | FILE_NOTIFY_CHANGE_LAST_WRITE,
            )
        };
        (handle != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE).then_some(Self(handle))
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Storage::FileSystem::FindCloseChangeNotification(self.0);
        }
    }
}

impl Source {
    pub(super) fn set_active(&self, active: bool) {
        use std::sync::atomic::Ordering;
        if active && !self.request.active.load(Ordering::Acquire) {
            self.request.rescan.store(true, Ordering::Release);
        }
        self.request.active.store(active, Ordering::Release);
        if !active {
            self.request.type_jobs.lock().unwrap().items = VecDeque::new();
            self.types_requested.set(false);
        }
        self.request.signal();
    }
    pub(super) fn navigation_context(&self) -> String {format!("{:?}:{:?}:{:?}",self.root,self.path,self.history)}
    pub(super) fn navigation(&self) -> [bool; 2] {
        [!self.history.is_empty(), self.path != self.root]
    }

    #[cfg(test)]
    fn start(path: PathBuf, wake: wake::Wake) -> Result<Self, String> {
        Self::start_with(path, wake, Arc::default(), (0, false))
    }

    fn start_with(path: PathBuf, wake: wake::Wake, cache: images::SharedCache, sort: (u8, bool)) -> Result<Self, String> {
        let request = Arc::new(Commands::with_sort(sort)?);
        let commands = Arc::clone(&request);
        let (sender, updates) = mpsc::sync_channel(1);
        let (image_sender, image_updates) = mpsc::sync_channel(2);
        let worker_cache = Arc::clone(&cache);
        let root = path.clone();
        std::thread::Builder::new()
            .name("folder-pane".into())
            .spawn(move || {
                let _exit = wake.on_drop();
                let sender = sender;
                let image_sender = image_sender;
                let _apartment = match ShellApartment::initialize_sta() {
                    Ok(value) => value,
                    Err(error) => {
                        let _ = sender.send(Err(error.to_string()));
                        wake.notify();
                        return;
                    }
                };
                use std::sync::atomic::Ordering;
                let mut watch = Watch::new(&root);
                let mut settings_watch = visibility::Watch::new();
                let mut visibility = visibility::Visibility::default();
                let cache = worker_cache;
                let mut completed_types = Vec::new();
                let mut scan_failed = false;
                loop {
                    if commands.stop.load(Ordering::Acquire) { break; }
                    if commands.active.load(Ordering::Acquire) {
                        if commands.rescan.swap(false, Ordering::AcqRel) {
                            let applied_sort = commands.current_sort();
                            visibility = settings_watch.as_ref()
                                .map_or_else(visibility::Visibility::current, visibility::Watch::read);
                            let result = scan_folder(&root, visibility, || commands.stop.load(Ordering::Acquire));
                            if commands.stop.load(Ordering::Acquire) { break; }
                            let result = result
                                .map(|mut items| {
                                    images::reconcile_folder(&cache, &root, &items, &commands);
                                    sort_items(&mut items, applied_sort);
                                    Scan { items, sort: applied_sort }
                                })
                                .map_err(|error| {
                                    crate::i18n::format("ui-cannot-read-folder-check-the-path-and-permissions-n", &[("error", error.to_string())])
                                });
                            scan_failed = result.is_err();
                            if !scan_failed {
                                completed_types = Vec::new();
                                let mut jobs = commands.type_jobs.lock().unwrap();
                                jobs.scan_generation = jobs.scan_generation.wrapping_add(1);
                                jobs.items = VecDeque::new();
                            }
                            if sender.send(result).is_err() { break; }
                            wake.notify();
                        }
                        let pending_images = commands.image_request.lock().unwrap().take();
                        if let Some(request) = pending_images {
                            let generation = request.generation;
                            images::enrich(request, &commands, &cache, &image_sender, &wake);
                            commands.finish_images(generation);
                            wake.notify();
                            continue;
                        }
                        match commands.read_type_chunk(&mut completed_types, file_type) {
                            TypeProgress::Idle => {}
                            TypeProgress::Continue => continue,
                            TypeProgress::Ready(patch) => {
                                if image_sender.send(patch).is_err() { break; }
                                wake.notify();
                                continue;
                            }
                        }
                    } else {
                        completed_types = Vec::new();
                    }
                    use windows_sys::Win32::System::Threading::*;
                    let mut handles = [commands.event.as_raw_handle(), std::ptr::null_mut(), std::ptr::null_mut()];
                    let settings_index = if let Some(watch) = &watch {
                        handles[1] = watch.0;
                        2
                    } else {
                        1
                    };
                    let mut count = settings_index;
                    if let Some(settings_watch) = &settings_watch {
                        handles[count] = settings_watch.event();
                        count += 1;
                    }
                    let result = wait_for_change(
                        &handles[..count],
                        if (watch.is_some() && !scan_failed) || !commands.active.load(std::sync::atomic::Ordering::Acquire) { INFINITE } else { 2000 },
                    );
                    if commands.stop.load(std::sync::atomic::Ordering::Acquire) {
                        break;
                    }
                    if result as usize == settings_index && let Some(settings) = &settings_watch {
                        // Arm the next notification before reading the values.
                        if !settings.arm() {
                            settings_watch = visibility::Watch::new();
                        }
                        let updated = settings_watch.as_ref()
                            .map_or_else(visibility::Visibility::current, visibility::Watch::read);
                        if updated != visibility {
                            commands.rescan.store(true, Ordering::Release);
                        }
                        continue;
                    }
                    if result == 1 || result == windows_sys::Win32::Foundation::WAIT_TIMEOUT {
                        commands.rescan.store(true, Ordering::Release);
                    }
                    if result == 1 {
                        if unsafe {
                            windows_sys::Win32::Storage::FileSystem::FindNextChangeNotification(
                                handles[1],
                            )
                        } == 0
                        {
                            watch = None;
                        }
                        // Merge a burst without indefinitely postponing a visible update.
                        unsafe {
                            WaitForSingleObject(commands.event.as_raw_handle(), 100);
                        }
                    } else if result == u32::MAX {
                        let _ = sender.send(Err(std::io::Error::last_os_error().to_string()));
                        wake.notify();
                        break;
                    }
                    if watch.is_none() {
                        watch = Watch::new(&root);
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self::with_receivers(path, request, cache, updates, image_updates))
    }

    fn with_receivers(
        path: PathBuf,
        request: Arc<Commands>,
        cache: images::SharedCache,
        updates: mpsc::Receiver<Result<Scan, String>>,
        images: mpsc::Receiver<Patch>,
    ) -> Self {
        Self {
            root: path.clone(),
            history: Vec::new(),
            sort: request.current_sort(),
            path,
            request,
            cache,
            updates,
            images,
            viewport: None,
            loaded_resolutions: HashMap::new(),
            items: Vec::new(),
            content_revision: next_content_revision(),
            scan_generation: 0,
            types_requested: Cell::new(false),
            types_queried: Cell::new(false),
            status: None,
            loading: true,
            worker_stopped: false,
            pending_rename: None,
        }
    }
    pub fn refresh(&self) {
        self.request.rescan.store(true, std::sync::atomic::Ordering::Release);
        self.request.signal();
    }
}

pub(super) fn ensure(state: &mut PaneApp, id: PanelId) -> Result<(), String> {
    let path = state
        .workspace
        .panel(id)
        .and_then(Panel::folder)
        .map(Path::to_path_buf);
    if let Some(path) = path {
        if state
            .folders
            .get(&id)
            .is_none_or(|source| source.root != path)
        {
            let sort = state
                .store
                .preference(&format!("panel_folder_sort:{}", id.get()))
                .map_err(|e| e.to_string())?
                .and_then(|v| {
                    let (column, direction) = v.split_once(':')?;
                    Some((column.parse::<u8>().ok()?.min(3), direction == "desc"))
                })
                .unwrap_or((0, false));
            let source = Source::start_with(path, state.wake.clone(), Arc::clone(&state.folder_images), sort)?;
            state.folders.insert(id, source);
        }
    } else if state.folders.remove(&id).is_some() {
        release_unused(state);
    }
    Ok(())
}

#[derive(Default)]
struct ViewPatch {
    types: HashMap<TypeKey, Arc<str>>,
    images: Vec<(usize, ShellIdentity, Arc<assets::Pixels>)>,
}

fn apply_type(item: &mut Item, types: &HashMap<TypeKey, Arc<str>>) -> bool {
    if types.is_empty() || item.details.folder { return false; }
    let Some(kind) = types.get(&TypeKey::of(&item.identity)) else { return false; };
    if item.details.kind == *kind { return false; }
    item.details.kind.clone_from(kind);
    true
}

impl Source {
    fn poll_patches(&mut self) -> (ViewPatch, bool) {
        let generation = self.request.image_generation.load(std::sync::atomic::Ordering::Acquire);
        let mut patch = ViewPatch::default();
        while let Ok(batch) = self.images.try_recv() {
            match batch {
                Patch::Images(request, batch) if request == generation => {
                    let Some((size, wanted)) = &self.viewport else { continue; };
                    for update in batch {
                        let Some(&hint) = wanted.get(&update.identity) else { continue; };
                        let Some(index) = row_index(&self.items, &update.identity, hint) else { continue; };
                        let item = &mut self.items[index];
                        if !same_revision(item, &update) { continue; }
                        let Some(image) = update.image else { continue; };
                        self.loaded_resolutions.insert(update.identity.clone(), *size);
                        if replace_image(item, image) && let Some(image) = &item.image {
                            patch.images.push((index, update.identity, Arc::clone(image)));
                        }
                    }
                }
                Patch::Types(scan, batch) if scan == self.scan_generation => patch.types.extend(batch),
                Patch::Images(..) | Patch::Types(..) => {}
            }
        }
        let mut reordered = false;
        if !patch.types.is_empty() {
            let mut changed = false;
            for item in &mut self.items {
                changed |= apply_type(item, &patch.types);
            }
            if changed {
                self.content_revision = next_content_revision();
                if self.sort.0 == columns::index(FolderColumn::Type) {
                    reordered = sort_items(&mut self.items, self.sort);
                }
            } else {
                patch.types.clear();
            }
        }
        (patch, reordered)
    }
}

pub(super) fn poll(state: &mut PaneApp) -> Vec<(PanelId, ShellIdentity)> {
    let mut refresh = HashMap::new();
    let mut repaint = HashMap::<PanelId, ViewPatch>::new();
    for (&id, source) in &mut state.folders {
        // Each update is a complete snapshot. Sort and publish only the newest
        // one when the UI was busy while several scans completed.
        let scanned = source.poll_scan();
        if !source.types_requested.get()
            && (source.sort.0 == columns::index(FolderColumn::Type) || source.types_queried.get()
                || state.workspace.panel(id).is_some_and(Panel::list_view))
        {
            source.request_types();
        }
        let (patch, reordered) = source.poll_patches();
        if scanned || reordered {
            refresh.insert(id, reordered && !scanned);
        } else if !patch.types.is_empty() || !patch.images.is_empty() {
            repaint.insert(id, patch);
        }
    }
    for view in &state.views {
        let hwnd = view.window.hwnd().cast();
        if let Some(&reordered) = refresh.get(&view.id) {
            refresh_view(state, view, false);
            if reordered {
                unsafe { PostMessageW(hwnd, window::SYNC_POINTER, 0, 0); }
            }
            continue;
        }
        let Some(patch) = repaint.remove(&view.id) else { continue; };
        let mut model = view.model.borrow_mut();
        if !patch.types.is_empty() {
            for item in &mut model.items {
                apply_type(item, &patch.types);
            }
        }
        let mut images_changed = false;
        for (hint, identity, image) in patch.images {
            if let Some(index) = row_index(&model.items, &identity, hint) {
                model.items[index].image = Some(image);
                images_changed = true;
            }
        }
        if images_changed { model.image_revision = model.image_revision.wrapping_add(1); }
        drop(model);
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
    }
    let mut renames = Vec::new();
    for view in &state.views {
        let Some(source) = state.folders.get_mut(&view.id) else { continue; };
        let Some(path) = &source.pending_rename else { continue; };
        let mut model = view.model.borrow_mut();
        if let Some(index) = model.items.iter().position(|item| item.identity.file_system_path() == Some(path.as_path())) {
            let identity = model.items[index].identity.clone();
            model.select_item(index, false, false);
            let mut bounds = RECT::default();
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(view.window.hwnd().cast(), &raw mut bounds); }
            let scale = crate::pane::window::common::scale(view.window.hwnd().cast());
            let grid = model.grid(bounds.right as f32 / scale, bounds.bottom as f32 / scale);
            model.scroll = (index / grid.columns.max(1)).min(grid.max_scroll(model.items.len()));
            source.pending_rename = None;
            renames.push((view.id, identity));
        }
    }
    for view in &state.views {
        if (refresh.contains_key(&view.id) || renames.iter().any(|(id, _)| *id == view.id))
            && let Some(source) = state.folders.get_mut(&view.id)
        {
            sync_viewport(source, view);
        }
    }
    renames
}

pub(super) fn update_viewport(state: &mut PaneApp, id: PanelId) {
    if let Some(source) = state.folders.get_mut(&id)
        && let Some(view) = state.views.iter().find(|view| view.id == id)
    {
        sync_viewport(source, view);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ViewportKey {
    tab: PanelId,
    visible: Option<VisibleViewport>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct VisibleViewport {
    width: i32,
    height: i32,
    dpi: u32,
    items_revision: u64,
    scroll: usize,
    scroll_x: u32,
    list: bool,
    fixed_grid: bool,
    free_layout: bool,
    icon_display: luciddesk_core::IconDisplay,
    icon_size: u32,
    grid_scale: u32,
    font_revision: u64,
    asset_font_revision: u64,
}

impl ViewportKey {
    pub(super) fn read(hwnd: windows_sys::Win32::Foundation::HWND, model: &GroupModel) -> Self {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let mut bounds = RECT::default();
        let visible = !model.collapsed && !model.merge_occluded
            && super::visibility::drawable(hwnd)
            && unsafe { GetClientRect(hwnd, &raw mut bounds) != 0 };
        Self {
            tab: model.active_tab,
            visible: visible.then(|| VisibleViewport {
                width: bounds.right,
                height: bounds.bottom,
                dpi: crate::pane::window::common::dpi(hwnd),
                items_revision: model.items_revision,
                scroll: model.scroll,
                scroll_x: model.scroll_x.to_bits(),
                list: model.is_list(),
                fixed_grid: model.fixed_grid,
                free_layout: model.free_layout,
                icon_display: model.icon_display,
                icon_size: model.icon_size.to_bits(),
                grid_scale: model.options.grid_scale.to_bits(),
                font_revision: fonts::revision(),
                asset_font_revision: assets::font_revision(),
            }),
        }
    }
}

fn folder_icon_edge(model: &GroupModel, grid: layout::Grid, scale: f32) -> i32 {
    let physical = grid.icon_size * scale;
    if model.is_list() || grid.icon_only {
        return physical.round().clamp(1.0, 256.0) as i32;
    }
    // Add a bucket at the normal grid size. Keep arbitrary slider previews
    // quantized so dragging the slider cannot trigger one Shell job per pixel.
    let bucket = assets::icon_resolution(physical);
    if grid.icon_size <= model.icon_size {
        bucket.min((model.icon_size * scale).round().max(1.0) as i32)
    } else {
        bucket
    }
}

fn sync_viewport(source: &mut Source, view: &super::View) {
    let hwnd = view.window.hwnd().cast();
    let mut model = view.model.borrow_mut();
    let demand = ViewportKey::read(hwnd, &model).visible.and_then(|viewport| {
        let scale = viewport.dpi as f32 / 96.0;
        let width = viewport.width as f32 / scale;
        let height = viewport.height as f32 / scale;
        let grid = model.grid(width, height);
        if height - model.horizontal_inset(width) <= grid.content_top + 1.0 {
            return None;
        }
        let wanted = model.visible_indices(grid, grid.content_top - grid.cell_height, height + grid.cell_height)
            .filter(|&index| {
                let (x, y) = model.cell(grid, index);
                x + grid.cell_width > 6.0 && x < width - 6.0
                    && y + grid.cell_height * 2.0 > grid.content_top
            })
            .map(|index| (model.items[index].identity.clone(), index))
            .collect::<HashMap<_, _>>();
        (!wanted.is_empty()).then(|| (folder_icon_edge(&model, grid, scale), wanted))
    });
    let changed = source.set_viewport(demand);
    if !changed.is_empty() {
        let mut images_changed = false;
        for index in changed {
            let updated = &source.items[index];
            let Some(row) = row_index(&model.items, &updated.identity, index) else { continue; };
            let item = &mut model.items[row];
            if item.image.as_ref().map(Arc::as_ptr) != updated.image.as_ref().map(Arc::as_ptr) {
                item.image.clone_from(&updated.image);
                images_changed = true;
            }
        }
        if images_changed {
            model.image_revision = model.image_revision.wrapping_add(1);
        }
        drop(model);
        unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0); }
    }
}

pub(super) fn item_created(state: &mut PaneApp, id: PanelId, path: PathBuf) {
    if let Some(source) = state.folders.get_mut(&id) {
        // A delayed Shell callback must not rename an item in a newly navigated directory.
        if path.parent() == Some(source.path.as_path()) {
            source.pending_rename = Some(path);
            source.refresh();
        }
    }
}

fn same_revision(item: &Item, update: &Item) -> bool {
    item.identity == update.identity
        && item.details.modified_time == update.details.modified_time
        && item.details.folder == update.details.folder
        && item.details.size == update.details.size
}

fn replace_image(item: &mut Item, image: Arc<assets::Pixels>) -> bool {
    if item.image.as_ref().is_some_and(|old| Arc::ptr_eq(old, &image)
        || (old.width == image.width && old.height == image.height && old.data == image.data)) {
        return false;
    }
    item.image = Some(image);
    true
}

pub(super) fn sort_items(items: &mut [Item], sort: (u8, bool)) -> bool {
    struct Key {
        source: usize,
        name: std::ops::Range<usize>,
    }
    if items.len() < 2 { return false; }

    // Keep the item allocation and its pixel references in place. All names
    // and optional type strings share one UTF-16 buffer for StrCmpLogicalW.
    let column = columns::ORDER.get(usize::from(sort.0)).copied();
    let by_type = column == Some(FolderColumn::Type);
    let mut text = Vec::new();
    let mut sorted = Vec::with_capacity(items.len());
    for (source, item) in items.iter().enumerate() {
        let start = text.len();
        text.extend(item.label.encode_utf16().chain([0]));
        let name = start..text.len();
        if by_type {
            text.extend(item.details.kind.encode_utf16().chain([0]));
        }
        sorted.push(Key { source, name });
    }
    let text_order = |a: &[u16], b: &[u16]| unsafe {
        windows_sys::Win32::UI::Shell::StrCmpLogicalW(a.as_ptr(), b.as_ptr()).cmp(&0)
    };
    let direction = |order: std::cmp::Ordering| if sort.1 { order.reverse() } else { order };
    // The identity tie-breaker gives deterministic order without stable-sort scratch storage.
    sorted.sort_unstable_by(|left, right| {
        let (a, b) = (&items[left.source], &items[right.source]);
        let (af, bf) = (&a.details.folder, &b.details.folder);
        let (an, bn) = (&text[left.name.clone()], &text[right.name.clone()]);
        let name = || text_order(an, bn).then_with(|| an.cmp(bn)).then_with(|| a.identity.persistent_key().cmp(&b.identity.persistent_key()));
        match column {
            // Explorer reverses the complete name order, including folder grouping.
            Some(FolderColumn::Name) => direction(bf.cmp(af).then_with(name)),
            // Type keeps folders first and names ascending in either direction.
            Some(FolderColumn::Type) => bf.cmp(af).then_with(|| {
                // Identical extension groups share the same display string.
                if *af || Arc::ptr_eq(&a.details.kind, &b.details.kind) {
                    name()
                } else {
                    // Each type starts immediately after the terminated name.
                    let (ak, bk) = (&text[left.name.end..], &text[right.name.end..]);
                    let unknown = |kind: &str| kind.trim().is_empty() || kind == "—";
                    let missing = unknown(&a.details.kind);
                    missing.cmp(&unknown(&b.details.kind))
                        .then_with(|| if missing { std::cmp::Ordering::Equal } else { direction(text_order(ak, bk)) })
                        .then_with(name)
                }
            }),
            // Preserve the existing mixed timeline for modified-date sorting.
            Some(FolderColumn::Modified) => {
                let (at, bt) = (&a.details.modified_time, &b.details.modified_time);
                if at.is_none() || bt.is_none() {
                    at.is_none().cmp(&bt.is_none()).then_with(name)
                } else {
                    direction(at.cmp(bt)).then_with(name)
                }
            }
            // Empty sizes precede files ascending and follow them descending;
            // equal sizes (including folders) always use ascending names.
            Some(FolderColumn::Size) => direction(bf.cmp(af)).then_with(|| {
                if *af { name() } else {
                    a.details.size.is_none().cmp(&b.details.size.is_none())
                        .then_with(|| direction(a.details.size.cmp(&b.details.size))).then_with(name)
                }
            }),
            None => name(),
        }
    });
    // Follow each permutation cycle once. A fixed point marks a slot as done.
    let mut reordered = false;
    for start in 0..sorted.len() {
        let mut slot = start;
        loop {
            let source = std::mem::replace(&mut sorted[slot].source, slot);
            if source == start { break; }
            items.swap(slot, source);
            slot = source;
            reordered = true;
        }
    }
    reordered
}

/// Refresh persisted view preferences without saving or restarting an unchanged folder source.
pub(super) fn apply_saved_preferences(state: &mut PaneApp, id: PanelId) -> Result<(), String> {
    ensure(state,id)?;
    let preferences=state.store.folder_preferences(id).map_err(|e|e.to_string())?;
    let order=(preferences.sort_column,preferences.descending);
    let source=state.folders.get_mut(&id).ok_or("folder source unavailable")?;
    let changed=source.sort!=order;
    if changed {source.set_sort(order);}
    if let Some(view)=state.views.iter().find(|v|v.id==id) {
        let mut model=view.model.borrow_mut();
        let path_changed=model.folder.as_ref()!=Some(&source.path);
        model.folder=Some(source.path.clone());
        model.list_view=state.workspace.panel(id).unwrap().list_view();
        model.folder_sort=order;
        model.folder_columns=preferences.column_widths;
        model.folder_visible_columns=preferences.visible_columns;
        model.folder_columns_inherited=preferences.inherit_columns;
        if changed || path_changed {model.scroll=0;model.clear_selection();}
    }
    Ok(())
}

pub(super) fn sort(state: &mut PaneApp, id: PanelId, column: u8) -> Result<(), String> {
    let Some(source) = state.folders.get_mut(&id) else {
        return Ok(());
    };
    let column = column.min(3);
    let order = super::sorting::next_order(Some(source.sort), column);
    set_sort(state, id, order)
}

pub(super) fn set_sort(state: &mut PaneApp, id: PanelId, order: (u8, bool)) -> Result<(), String> {
    let Some(source) = state.folders.get_mut(&id) else { return Ok(()); };
    state
        .store
        .save_preference(
            &format!("panel_folder_sort:{}", id.get()),
            &format!("{}:{}", order.0, if order.1 { "desc" } else { "asc" }),
        )
        .map_err(|e| e.to_string())?;
    source.set_sort(order);
    if order.0 == columns::index(FolderColumn::Type) { source.request_types(); }
    if let Some(view) = state.views.iter().find(|view| view.id == id) {
        view.model.borrow_mut().scroll = 0;
        refresh_view(state, view, true);
    }
    state.invalidate_panel_settings(id);
    state.invalidate_organizer();
    Ok(())
}

pub(super) enum Navigation {
    Open(PathBuf),
    Back,
    Home,
}

pub(super) fn navigate(state: &mut PaneApp, id: PanelId, target: Navigation) -> Result<(), String> {
    let Some(old) = state.folders.get(&id) else { return Ok(()); };
    let going_back = matches!(target, Navigation::Back);
    let (path, history) = match target {
        Navigation::Back => {
            let Some((last, rest)) = old.history.split_last() else { return Ok(()); };
            (last.clone(), rest.to_vec())
        }
        Navigation::Home if old.path == old.root => return Ok(()),
        Navigation::Home => (old.root.clone(), Vec::new()),
        Navigation::Open(path) => {
            let mut history = old.history.clone();
            history.push(old.path.clone());
            (path, history)
        }
    };
    if !going_back && !path.is_dir() {
        return Err(crate::i18n::text("ui-folder-inaccessible").into());
    }
    let mut source = Source::start_with(path.clone(), state.wake.clone(), Arc::clone(&old.cache), old.sort)?;
    source.root = old.root.clone();
    source.history = history;
    state.folders.insert(id, source);
    if let Some(view) = state.views.iter().find(|v| v.id == id) {
        let mut model = view.model.borrow_mut();
        model.folder = Some(path);
        model.clear_selection();
        model.scroll = 0;
        drop(model);
        refresh_view(state, view, true);
    }
    state.invalidate_panel_settings(id);
    state.invalidate_organizer();
    Ok(())
}

fn choose(owner: isize) -> Result<Option<PathBuf>, String> {
    windows_pickers::FolderPicker::new()
        .title(crate::i18n::text("ui-select-a-folder-to-display"))
        .show_for_hwnd(owner as _)
        .map_err(|error| error.to_string())
}

fn file_type(identity: &ShellIdentity) -> String {
    let Some(path) = identity.file_system_path() else {
        return "—".into();
    };
    let kind = super::sorting::query_file_type(path);
    if kind.is_empty() { "—".into() } else { kind }
}

pub(super) fn size_text(bytes: Option<u64>, folder: bool) -> String {
    if folder { return String::new(); }
    let Some(bytes) = bytes else { return "—".into(); };
    if bytes < 1024 { return format!("{bytes} B"); }
    let mut value = bytes as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        value /= 1024.0;
        unit = next;
        if value < 1024.0 { break; }
    }
    format!("{value:.1} {unit}")
}

pub(super) fn modified_text(value: Option<std::time::SystemTime>) -> String {
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx},
    };
    let Some(time) = value else {
        return "—".into();
    };
    let epoch = 116_444_736_000_000_000u128;
    let ticks = match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(duration) => epoch.checked_add(duration.as_nanos() / 100),
        Err(error) => epoch.checked_sub(error.duration().as_nanos() / 100),
    }
    .and_then(|ticks| u64::try_from(ticks).ok());
    let Some(ticks) = ticks else {
        return "—".into();
    };
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    if unsafe { FileTimeToSystemTime(&file, &raw mut utc) } == 0
        || unsafe { SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &raw mut local) } == 0
    {
        return "—".into();
    }
    format!(
        "{:04}/{:02}/{:02} {:02}:{:02}",
        local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute
    )
}

pub(super) fn accepts_copy(items: &[ShellIdentity], destination: &Path) -> bool {
    let destination = destination.to_string_lossy().to_lowercase();
    !items.is_empty()
        && items.iter().all(|item| {
            item.file_system_path().is_some_and(|path| {
                let source = path.to_string_lossy().to_lowercase();
                path.parent()
                    .is_some_and(|parent| parent.to_string_lossy().to_lowercase() != destination)
                    && source != destination
                    && !destination.starts_with(&format!("{source}\\"))
            })
        })
}

pub(super) fn request_picker(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    change: bool,
) -> Result<(), String> {
    let owner = state
        .borrow()
        .views
        .iter()
        .find(|v| v.id == id)
        .map_or(0, |v| v.window.hwnd() as isize);
    let weak = Rc::downgrade(state);
    if !window::defer_action(move || {
        let result = (|| -> Result<(), String> {
            let Some(path) = choose(owner)? else {
                return Ok(());
            };
            let Some(state) = weak.upgrade() else {
                return Ok(());
            };
            handle(
                &state,
                id,
                if change {
                    Event::SetFolder(path)
                } else {
                    Event::MapFolder(path)
                },
            )?;
            Ok(())
        })();
        if let Err(error) = result {
            window::error_for(owner as _, &error);
        }
    }) {
        return Err(crate::i18n::text("ui-could-not-open-folder-picker").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
