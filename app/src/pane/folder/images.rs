//! Application-wide CPU thumbnail budget and bounded viewport loading.
use super::*;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, VecDeque},
    sync::Mutex,
    time::{Duration, Instant},
};

pub(in crate::pane) type SharedCache = Arc<Mutex<Cache>>;
const IMAGE_BYTES: usize = 32 * 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
// Keep recent offscreen rows warm across a pause. Visible sizes are separate
// from this allowance and still share the overall budget during insertion.
const IDLE_BYTES: usize = IMAGE_BYTES / 4;
const IDLE_ENTRIES: usize = MAX_ENTRIES / 4;
const WORKERS: usize = 3;
const COLD_AFTER: Duration = Duration::from_secs(120);

struct Entry {
    identity: ShellIdentity,
    modified_time: Option<std::time::SystemTime>,
    folder: bool,
    size: Option<u64>,
    // Oldest first, so the last size is the only candidate for offscreen reuse.
    variants: Vec<Variant>,
}

struct Variant {
    image: Arc<assets::Pixels>,
    resolution: i32,
    used: u64,
    cold_since: Option<Instant>,
}

#[derive(Default)]
struct Stats {
    peak_bytes: usize,
    hits: u64,
    loads: u64,
    invalidated: u64,
    evicted: u64,
    expired: u64,
    pressure: u64,
    released: u64,
}

impl Entry {
    fn index(&self, resolution: i32) -> Option<usize> {
        self.variants.iter().position(|v| v.resolution == resolution)
    }

    fn directory(&self) -> Option<&Path> {
        self.identity.file_system_path().and_then(Path::parent)
    }

    fn invalidate(self, order: &mut BTreeMap<Reverse<u64>, String>, bytes: &mut usize) -> u64 {
        let count = self.variants.len() as u64;
        for variant in self.variants {
            order.remove(&Reverse(variant.used));
            *bytes -= variant.image.data.capacity();
        }
        count
    }

    fn matches(&self, item: &Item) -> bool {
        // Unknown timestamps cannot prove that a file still has the same content.
        item.details.modified_time.is_some()
            && item.details.modified_time == self.modified_time
            && item.details.folder == self.folder
            && item.details.size == self.size
            && item.identity == self.identity
    }
}

pub(in crate::pane) struct Cache {
    entries: HashMap<String, Entry>,
    order: BTreeMap<Reverse<u64>, String>,
    clock: u64,
    bytes: usize,
    limit: usize,
    stats: Stats,
}

impl Default for Cache {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            order: BTreeMap::new(),
            clock: 0,
            bytes: 0,
            limit: IMAGE_BYTES,
            stats: Stats::default(),
        }
    }
}

// Return the LRU timestamp for replacements. Eviction and trimming already
// remove it as they traverse the order.
fn remove_variant(entries: &mut HashMap<String, Entry>, bytes: &mut usize, key: &str, index: usize) -> u64 {
    let entry = entries.get_mut(key).unwrap();
    let variant = entry.variants.remove(index);
    *bytes -= variant.image.data.capacity();
    if entry.variants.is_empty() { entries.remove(key); }
    variant.used
}

impl Cache {
    fn trim(
        &mut self,
        now: Instant,
        pressure: bool,
        directories: &HashSet<&Path>,
        visible: &HashSet<(&ShellIdentity, i32)>,
    ) {
        let mut warm = image_pool::Budget { bytes: IDLE_BYTES, slots: IDLE_ENTRIES };
        let removed = if pressure { &mut self.stats.pressure } else { &mut self.stats.expired };
        self.order.retain(|&Reverse(used), key| {
            let entry = self.entries.get_mut(key).unwrap();
            let i = entry.variants.binary_search_by_key(&used, |v| v.used).unwrap();
            let visible_size = |v: &Variant| visible.contains(&(&entry.identity, v.resolution));
            // Visible sizes don't use the offscreen allowance. For an offscreen
            // file only the newest size is eligible.
            let on_screen = visible_size(&entry.variants[i]);
            let offscreen = !on_screen && !pressure && warm.slots > 0
                && i + 1 == entry.variants.len()
                && entry.directory().is_some_and(|dir| directories.contains(dir))
                && !entry.variants[..i].iter().any(visible_size);
            let variant = &mut entry.variants[i];
            if on_screen || (offscreen && warm.keep(&variant.image)) {
                variant.cold_since = None;
                return true;
            }
            if !pressure && now.duration_since(*variant.cold_since.get_or_insert(now)) < COLD_AFTER {
                return true;
            }
            *removed += 1;
            remove_variant(&mut self.entries, &mut self.bytes, key, i);
            false
        });
        if self.entries.capacity() > 512 && self.entries.len() * 4 < self.entries.capacity() {
            self.entries.shrink_to_fit();
        }
    }

    fn clear(&mut self) -> usize {
        self.stats.released += self.order.len() as u64;
        self.entries = HashMap::new();
        self.order.clear();
        self.clock = 0;
        std::mem::take(&mut self.bytes)
    }

    fn report(&self) -> String {
        // Interned pixels may back several paths. The budget charges each variant,
        // whereas unique_bytes counts each allocation once within this cache.
        let mut unique = HashSet::new();
        let mut unique_bytes = 0;
        let mut cold_bytes = 0;
        for variant in self.entries.values().flat_map(|entry| &entry.variants) {
            let bytes = variant.image.data.capacity();
            if unique.insert(Arc::as_ptr(&variant.image)) {
                unique_bytes += bytes;
            }
            if variant.cold_since.is_some() {
                cold_bytes += bytes;
            }
        }
        let stats = &self.stats;
        format!(
            "Folder thumbnail cache: files={} variants={} bytes={} unique_bytes={} cold_bytes={} peak_bytes={} limit_bytes={}\n\
             Folder thumbnail totals: hits={} loads={} invalidated={} evicted={} expired={} pressure={} released={}",
            self.entries.len(), self.order.len(), self.bytes, unique_bytes, cold_bytes, stats.peak_bytes, self.limit,
            stats.hits, stats.loads, stats.invalidated, stats.evicted, stats.expired, stats.pressure, stats.released,
        )
    }

    pub(super) fn touch(&mut self, key: String, resolution: i32) -> Option<&Arc<assets::Pixels>> {
        let entry = self.entries.get_mut(&key)?;
        let mut variant = entry.variants.remove(entry.index(resolution)?);
        self.order.remove(&Reverse(variant.used));
        self.clock += 1;
        variant.used = self.clock;
        variant.cold_since = None;
        self.order.insert(Reverse(self.clock), key);
        Some(&entry.variants.push_mut(variant).image)
    }

    fn validate(&mut self, key: &str, item: &Item) -> bool {
        let Some(entry) = self.entries.get(key) else { return false; };
        if entry.matches(item) { return true; }
        let stale = self.entries.remove(key).unwrap();
        self.stats.invalidated += stale.invalidate(&mut self.order, &mut self.bytes);
        false
    }

    pub(super) fn restore(&mut self, item: &mut Item, resolution: i32) -> bool {
        let key = item.identity.persistent_key();
        if !self.validate(&key, item) { return false; }
        let Some(image) = self.touch(key, resolution) else { return false; };
        item.image = Some(Arc::clone(image));
        self.stats.hits += 1;
        true
    }

    pub(super) fn insert(&mut self, item: &Item, resolution: i32) {
        if item.details.modified_time.is_none() {
            return;
        }
        let Some(image) = &item.image else { return; };
        let key = item.identity.persistent_key();
        if self.validate(&key, item) && let Some(i) = self.entries[&key].index(resolution) {
            let used = remove_variant(&mut self.entries, &mut self.bytes, &key, i);
            self.order.remove(&Reverse(used));
        }
        let bytes = image.data.capacity();
        if bytes > self.limit {
            return;
        }
        while self.bytes + bytes > self.limit || self.order.len() >= MAX_ENTRIES {
            let Some((_, key)) = self.order.pop_last() else { break; };
            remove_variant(&mut self.entries, &mut self.bytes, &key, 0);
            self.stats.evicted += 1;
        }
        self.clock += 1;
        self.bytes += bytes;
        self.stats.peak_bytes = self.stats.peak_bytes.max(self.bytes);
        self.order.insert(Reverse(self.clock), key.clone());
        let entry = self.entries.entry(key).or_insert_with(|| Entry {
            identity: item.identity.clone(),
            modified_time: item.details.modified_time,
            folder: item.details.folder,
            size: item.details.size,
            variants: Vec::with_capacity(1),
        });
        entry.variants.push(Variant {
            image: Arc::clone(image),
            resolution,
            used: self.clock,
            cold_since: None,
        });
    }

    fn retain_folder(&mut self, live: &HashMap<ShellIdentity, Option<&Item>>, snapshot: u64) {
        // Another pane may have refreshed the same file during this scan.
        let stale = self.entries.extract_if(|_, entry| {
            entry.variants.last().is_some_and(|v| v.used <= snapshot)
                && live.get(&entry.identity).is_some_and(|item| item.is_none_or(|item| !entry.matches(item)))
        });
        for (_, entry) in stale {
            self.stats.invalidated += entry.invalidate(&mut self.order, &mut self.bytes);
        }
    }
}

/// Only index cached identities, never the entire directory. The potentially
/// long scan of the new rows runs without blocking viewport cache lookups.
pub(super) fn reconcile_folder(cache: &SharedCache, root: &Path, items: &[Item], commands: &Commands) {
    use std::sync::atomic::Ordering;
    let (snapshot, mut live) = {
        let cache = cache.lock().unwrap();
        if cache.entries.is_empty() || commands.stop.load(Ordering::Acquire) { return; }
        let live = cache.entries.values()
            .filter(|entry| entry.directory() == Some(root))
            .map(|entry| (entry.identity.clone(), None))
            .collect::<HashMap<_, _>>();
        (cache.clock, live)
    };
    let mut missing = live.len();
    if missing == 0 { return; }
    for item in items {
        if let Some(found) = live.get_mut(&item.identity) && found.replace(item).is_none() {
            missing -= 1;
            if missing == 0 { break; }
        }
    }
    let mut cache = cache.lock().unwrap();
    if !commands.stop.load(Ordering::Acquire) {
        cache.retain_folder(&live, snapshot);
    }
}

pub(in crate::pane) fn cache_report(state: &PaneApp) -> String {
    match state.folder_images.try_lock() {
        Ok(cache) => cache.report(),
        Err(_) => "Folder thumbnail cache: unavailable".into(),
    }
}

pub(in crate::pane) fn release_unused(state: &PaneApp) {
    if !state.folders.is_empty() { return; }
    let bytes = state.folder_images.lock().unwrap().clear();
    if bytes >= menu_idle::TRIM_BYTES {
        menu_idle::request_trim();
    }
}

pub(in crate::pane) fn trim_images(state: &PaneApp, now: Instant, pressure: bool) -> usize {
    let Ok(mut cache) = state.folder_images.try_lock() else { return 0; };
    if cache.entries.is_empty() { return 0; }
    let before = cache.bytes;
    let directories = state.folders.values().map(|s| s.path.as_path()).collect();
    let visible = state.folders.values().filter_map(|s| s.viewport.as_ref())
        .flat_map(|(size, items)| items.keys().map(move |id| (id, *size))).collect();
    cache.trim(now, pressure, &directories, &visible);
    before - cache.bytes
}

/// Shell objects stay inside their worker's STA. Only pixel Arcs cross threads.
pub(super) fn enrich(
    request: ImageRequest,
    commands: &Commands,
    cache: &SharedCache,
    images: &mpsc::SyncSender<Patch>,
    wake: &wake::Wake,
) {
    use std::sync::atomic::Ordering;
    let ImageRequest { generation, size, items } = request;
    let current = || !commands.stop.load(Ordering::Acquire)
        && commands.active.load(Ordering::Acquire)
        && commands.image_generation.load(Ordering::Acquire) == generation;
    load_jobs(
        items, size, cache, current,
        |item| item.image = assets::load_folder(&item.identity, size).ok().map(Arc::new),
        |batch| {
            if current() && images.send(Patch::Images(generation, batch)).is_ok() {
                wake.notify();
            }
        },
    );
}

fn load_jobs(
    mut jobs: Vec<Item>,
    resolution: i32,
    cache: &SharedCache,
    current: impl Fn() -> bool + Sync,
    load: impl Fn(&mut Item) + Sync,
    mut publish: impl FnMut(Vec<Item>),
) {
    if jobs.is_empty() || !current() { return; }
    let prepare = |item: &mut Item| {
        {
            let mut cache = cache.lock().unwrap();
            if !current() { return false; }
            // Recheck UI misses and count only actual extractions.
            if cache.restore(item, resolution) { return current(); }
            cache.stats.loads += 1;
        }
        load(item);
        item.image = item.image.take().map(image_pool::intern);
        let mut cache = cache.lock().unwrap();
        // Serialize the cancellation check with last-panel cleanup.
        if !current() { return false; }
        cache.insert(item, resolution);
        drop(cache);
        current()
    };
    // The folder worker already runs off the UI thread in an STA. A single
    // newly visible item needs neither another thread nor a result channel.
    if let [item] = jobs.as_mut_slice() {
        let Ok(_apartment) = ShellApartment::initialize_sta() else { return; };
        if prepare(item) { publish(jobs); }
        return;
    }
    let workers = jobs.len().min(WORKERS);
    let queue = Mutex::new(VecDeque::from(jobs));
    std::thread::scope(|scope| {
        let (sender, receiver) = mpsc::sync_channel(workers * 2);
        for _ in 0..workers {
            let sender = sender.clone();
            let queue = &queue;
            let prepare = &prepare;
            let current = &current;
            scope.spawn(move || {
                let Ok(_apartment) = ShellApartment::initialize_sta() else { return; };
                while current() {
                    let Some(mut item) = queue.lock().unwrap().pop_front() else { break; };
                    if !prepare(&mut item) || sender.send(item).is_err() { break; }
                }
            });
        }
        drop(sender);
        let mut batch = Vec::new();
        let mut published = Instant::now();
        loop {
            match receiver.recv_timeout(Duration::from_millis(50)) {
                Ok(item) => batch.push(item),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if !batch.is_empty() && (batch.len() >= 32 || published.elapsed() >= Duration::from_millis(100)) {
                publish(std::mem::take(&mut batch));
                published = Instant::now();
            }
        }
        if !batch.is_empty() {
            publish(batch);
        }
    });
}

#[cfg(test)]
mod memory_probe;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn run(jobs: Vec<Item>, commands: &Commands, cache: &SharedCache,
        load: impl Fn(&mut Item) + Sync, mut publish: impl FnMut(Vec<Item>), items: &mut [Item],
    ) {
        load_jobs(jobs, 128, cache,
            || !commands.stop.load(Ordering::Acquire) && commands.active.load(Ordering::Acquire),
            load,
            |batch| {
                for update in &batch {
                    if let Some(item) = items.iter_mut().find(|item| item.identity == update.identity) {
                        *item = update.clone();
                    }
                }
                publish(batch);
            },
        );
    }

    pub(super) fn item(name: &str) -> Item {
        Item {
            identity: ShellIdentity::from_path(format!(r"C:\test\{name}")),
            label: name.into(),
            image: None,
            details: ItemDetails {
                modified_time: Some(std::time::UNIX_EPOCH),
                ..Default::default()
            },
        }
    }
    fn load(item: &mut Item) {
        item.details.kind = "test".into();
        item.image = Some(Arc::new(assets::Pixels {
            width: 2,
            height: 1,
            data: vec![0; 8],
        }));
    }

    #[test]
    fn one_visible_item_reuses_the_folder_thread_and_checks_cancellation_before_publishing() {
        let _sta = ShellApartment::initialize_sta().unwrap();
        let worker = std::thread::current().id();
        let cache = SharedCache::default();
        let mut published = Vec::new();
        let active = std::sync::atomic::AtomicBool::new(true);
        load_jobs(
            vec![item("one.png")], 128, &cache, || active.load(Ordering::Acquire),
            |item| {
                assert_eq!(std::thread::current().id(), worker);
                load(item);
                active.store(false, Ordering::Release);
            },
            |batch| published.extend(batch),
        );
        assert!(published.is_empty());
        load_jobs(
            vec![item("one.png")], 128, &cache, || true,
            |item| {
                assert_eq!(std::thread::current().id(), worker);
                load(item);
            },
            |batch| published.extend(batch),
        );
        assert_eq!(published.len(), 1);
        assert!(published[0].image.is_some());
        assert_eq!(cache.lock().unwrap().stats.loads, 2);
    }

    #[test]
    fn cold_directories_and_obsolete_sizes_expire_without_disturbing_other_panels() {
        let mut cache = Cache::default();
        let mut photo = item("visible.jpg");
        let mut old = item(r"previous\old.jpg");
        let mut collapsed = item("collapsed.jpg");
        for entry in [&mut photo, &mut old, &mut collapsed] {
            load(entry);
            cache.insert(entry, 64);
        }
        cache.insert(&photo, 128);
        cache.insert(&photo, 192);
        let dirs = HashSet::from([Path::new(r"C:\test")]);
        let visible = HashSet::from([(&photo.identity, 64), (&photo.identity, 128)]);
        let now = Instant::now();
        // Return to the directory while its single-size photo is still collapsed.
        cache.trim(now, false, &HashSet::new(), &visible);
        assert!(cache.report().contains("cold_bytes=24"));
        cache.trim(now + COLD_AFTER - Duration::from_millis(1), false, &dirs, &visible);
        assert_eq!(cache.order.len(), 5);
        assert!(cache.report().contains("cold_bytes=16"));
        cache.trim(now + COLD_AFTER, false, &dirs, &visible);
        assert_eq!((cache.bytes, cache.order.len(), cache.stats.expired), (24, 3, 2));
        assert!(cache.report().contains("cold_bytes=0"));
        assert!(cache.restore(&mut item("collapsed.jpg"), 64));
        assert!(cache.restore(&mut item("visible.jpg"), 64));
        assert!(cache.restore(&mut item("visible.jpg"), 128));
        assert!(!cache.restore(&mut item("visible.jpg"), 192));
        assert!(!cache.restore(&mut item(r"previous\old.jpg"), 64));
        cache.trim(now + COLD_AFTER, true, &dirs, &visible);
        assert_eq!((cache.bytes, cache.order.len(), cache.stats.pressure), (16, 2, 1));
        assert_eq!(cache.stats.hits, 3);
        assert_eq!(cache.stats.peak_bytes, 40);
    }

    #[test]
    fn large_open_directory_keeps_recent_and_visible_sizes_after_idle() {
        let mut cache = Cache::default();
        let pixels = Arc::new(assets::Pixels {
            width: 128,
            height: 128,
            data: vec![0; 128 * 128 * 4],
        });
        let allowance = IDLE_BYTES / pixels.data.capacity();
        let rows: Vec<_> = (0..allowance + 4).map(|i| {
            let mut row = item(&format!("file{i}.png"));
            row.image = Some(Arc::clone(&pixels));
            cache.insert(&row, 128);
            row
        }).collect();
        let visible = HashSet::from([(&rows[0].identity, 128)]);
        let dirs = HashSet::from([Path::new(r"C:\test")]);
        let now = Instant::now();
        cache.trim(now, false, &dirs, &visible);
        assert_eq!(cache.order.len(), rows.len());
        // Revisiting a cold row displaces one other row, with a fresh grace period.
        cache.touch(rows[1].identity.persistent_key(), 128);
        cache.trim(now + COLD_AFTER, false, &dirs, &visible);
        assert_eq!(cache.stats.expired, 2);
        cache.trim(now + COLD_AFTER * 2, false, &dirs, &visible);
        assert_eq!(cache.bytes, IDLE_BYTES + pixels.data.capacity());
        assert_eq!(cache.order.len(), allowance + 1);
        assert!(cache.entries.contains_key(&rows[1].identity.persistent_key()));
        assert!(!cache.entries.contains_key(&rows[4].identity.persistent_key()));
        cache.trim(now + COLD_AFTER * 2, true, &dirs, &visible);
        assert_eq!(cache.order.len(), 1);
        assert!(cache.entries.contains_key(&rows[0].identity.persistent_key()));
        assert_eq!(cache.stats.pressure, allowance as u64);
    }

    #[test]
    fn tiny_thumbnails_still_obey_active_and_idle_entry_limits() {
        let mut cache = Cache::default();
        for i in 0..=MAX_ENTRIES {
            let mut row = item(&format!("row{i}.txt"));
            load(&mut row);
            cache.insert(&row, 64);
        }
        assert_eq!(cache.order.len(), MAX_ENTRIES);
        assert_eq!(cache.stats.evicted, 1);
        assert!(cache.bytes < IDLE_BYTES);
        let before = cache.entries.capacity();
        let now = Instant::now();
        let directories = HashSet::from([Path::new(r"C:\test")]);
        cache.trim(now, false, &directories, &HashSet::new());
        assert_eq!(cache.order.len(), MAX_ENTRIES);
        cache.trim(now + COLD_AFTER, false, &directories, &HashSet::new());
        assert_eq!(cache.entries.len(), IDLE_ENTRIES);
        assert_eq!(cache.order.len(), IDLE_ENTRIES);
        assert_eq!(cache.bytes, IDLE_ENTRIES * 8);
        assert!(cache.entries.capacity() < before);
        assert!(cache.restore(&mut item(&format!("row{MAX_ENTRIES}.txt")), 64));
        assert!(!cache.restore(&mut item("row1.txt"), 64));
    }

    #[test]
    fn a_rescan_only_invalidates_unchanged_cache_entries_in_its_own_directory() {
        let mut cache = Cache::default();
        let mut latest = item("same.png");
        let mut removed = item("removed.png");
        let mut sibling = item(r"other\image.png");
        for row in [&mut latest, &mut removed, &mut sibling] {
            load(row);
            cache.insert(row, 128);
        }
        let snapshot = cache.clock;
        let outdated = HashMap::from([
            (latest.identity.clone(), None),
            (removed.identity.clone(), None),
        ]);
        latest.details.size = Some(24);
        cache.insert(&latest, 128);
        cache.retain_folder(&outdated, snapshot);
        assert!(cache.restore(&mut latest, 128));
        assert!(cache.restore(&mut sibling, 128));
        assert!(!cache.restore(&mut removed, 128));
        let cache = Arc::new(Mutex::new(cache));
        let commands = Commands::new().unwrap();
        reconcile_folder(&cache, Path::new(r"C:\test"), &[latest], &commands);
        assert_eq!(cache.lock().unwrap().order.len(), 2);
        commands.stop.store(true, Ordering::Release);
        reconcile_folder(&cache, Path::new(r"C:\test"), &[], &commands);
        assert_eq!(cache.lock().unwrap().order.len(), 2);
        commands.stop.store(false, Ordering::Release);
        reconcile_folder(&cache, Path::new(r"C:\test"), &[], &commands);
        assert_eq!(cache.lock().unwrap().order.len(), 1);
    }

    #[test]
    fn revisiting_a_directory_restarts_its_grace_period() {
        let mut cache = Cache::default();
        let mut photo = item("photo.jpg");
        load(&mut photo);
        cache.insert(&photo, 64);
        let now = Instant::now();
        let empty = HashSet::new();
        cache.trim(now, false, &empty, &HashSet::new());
        assert!(cache.restore(&mut item("photo.jpg"), 64));
        cache.trim(now + COLD_AFTER, false, &empty, &HashSet::new());
        assert_eq!(cache.bytes, 8);
        cache.trim(now + COLD_AFTER * 2, false, &empty, &HashSet::new());
        assert!(cache.entries.is_empty() && cache.order.is_empty());
        assert_eq!(cache.bytes, 0);
    }

    #[test]
    fn diagnostics_deduplicate_pixels_and_keep_counts_without_paths() {
        let mut cache = Cache::default();
        let mut first = item("private-document.txt");
        load(&mut first);
        let mut second = item("another.txt");
        second.image = first.image.clone();
        cache.insert(&first, 64);
        cache.insert(&second, 64);
        let report = cache.report();
        assert!(report.contains("files=2 variants=2 bytes=16 unique_bytes=8"));
        assert!(!report.contains("private-document") && !report.contains(r"C:\test"));
        cache.clear();
        let report = cache.report();
        assert!(report.contains("variants=0 bytes=0 unique_bytes=0"));
        assert!(report.contains("peak_bytes=16") && report.contains("released=2"));
    }

    #[test]
    fn cache_budget_counts_reserved_pixel_storage() {
        let mut cache = Cache { limit: 16, ..Default::default() };
        let mut value = item("reserved");
        let mut data = Vec::with_capacity(32);
        data.resize(8, 0);
        value.image = Some(Arc::new(assets::Pixels { width: 2, height: 1, data }));
        cache.insert(&value, 128);
        assert!(cache.entries.is_empty());
        assert_eq!(cache.bytes, 0);
    }

    #[test]
    fn independent_folder_caches_share_loaded_pixels() {
        let commands = Commands::new().unwrap();
        let first_cache: SharedCache = Arc::default();
        let second_cache: SharedCache = Arc::default();
        let mut first = vec![item("first")];
        let mut second = vec![item("second")];
        run(first.clone(), &commands, &first_cache, load, |_| {}, &mut first);
        run(second.clone(), &commands, &second_cache, load, |_| {}, &mut second);
        assert!(Arc::ptr_eq(
            first[0].image.as_ref().unwrap(),
            second[0].image.as_ref().unwrap(),
        ));
        let weak = Arc::downgrade(first[0].image.as_ref().unwrap());
        drop((first, second, first_cache, second_cache));
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn parallel_loading_reuses_pixels_after_navigation_and_reloads_changed_files() {
        let commands = Commands::new().unwrap();
        let cache: SharedCache = Arc::default();
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let calls = AtomicUsize::new(0);
        let mut items: Vec<_> = (0..12).map(|i| item(&format!("file-{i}"))).collect();
        let mut delivered = 0;
        let start = Instant::now();
        run(
            items.clone(),
            &commands,
            &cache,
            |item| {
                let concurrent = active.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(concurrent, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(20));
                load(item);
                calls.fetch_add(1, Ordering::SeqCst);
                active.fetch_sub(1, Ordering::SeqCst);
            },
            |batch| delivered += batch.len(),
            &mut items,
        );
        eprintln!(
            "12 image jobs: {:?}, peak workers={}, patches={delivered}",
            start.elapsed(),
            peak.load(Ordering::SeqCst)
        );
        assert!((2..=WORKERS).contains(&peak.load(Ordering::SeqCst)));
        assert_eq!(delivered, 12);
        assert_eq!(calls.load(Ordering::SeqCst), 12);
        let old_images: Vec<_> = items.iter().map(|i| i.image.clone().unwrap()).collect();
        assert!(old_images.iter().all(|image| Arc::ptr_eq(image, &old_images[0])));

        // Another directory uses the same bounded cache between the two visits.
        let mut child = item(r"child\nested");
        load(&mut child);
        cache.lock().unwrap().insert(&child, 128);
        for item in &mut items {
            item.image = None;
            item.details.kind = Arc::default();
        }
        run(
            items.clone(),
            &commands,
            &cache,
            |_| {
                calls.fetch_add(1, Ordering::SeqCst);
            },
            |_| {},
            &mut items,
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            12,
            "back navigation must not invoke the image loader"
        );
        assert!(
            items
                .iter()
                .zip(&old_images)
                .all(|(item, image)| Arc::ptr_eq(item.image.as_ref().unwrap(), image))
        );

        items[0].details.modified_time = Some(std::time::UNIX_EPOCH + Duration::from_secs(1));
        items[0].image = None;
        run(
            items.clone(),
            &commands,
            &cache,
            |item| {
                calls.fetch_add(1, Ordering::SeqCst);
                load(item);
                Arc::make_mut(item.image.as_mut().unwrap()).data[0] = 1;
            },
            |_| {},
            &mut items,
        );
        assert_eq!(calls.load(Ordering::SeqCst), 13);
        assert!(!Arc::ptr_eq(
            items[0].image.as_ref().unwrap(),
            &old_images[0]
        ));
    }

    #[test]
    fn slow_image_consumer_bounds_work_and_cancellation_releases_workers() {
        let commands = Commands::new().unwrap();
        let cache: SharedCache = Arc::default();
        let calls = AtomicUsize::new(0);
        let mut items: Vec<_> = (0..1000).map(|index| item(&index.to_string())).collect();
        let mut first_batch = true;
        run(items.clone(), &commands, &cache, |item| {
            load(item);
            calls.fetch_add(1, Ordering::SeqCst);
        }, |batch| {
            assert!(batch.len() <= 32);
            if first_batch {
                first_batch = false;
                std::thread::sleep(Duration::from_millis(50));
                // One delivered batch, a bounded worker queue, and one result per worker.
                assert!(calls.load(Ordering::SeqCst) <= 32 + WORKERS * 3);
                commands.stop.store(true, Ordering::Release);
            }
        }, &mut items);
        assert!(!first_batch);
        assert!(calls.load(Ordering::SeqCst) < 1000);
    }

    #[test]
    fn cache_evicts_by_bytes_but_keeps_recent_visible_items_and_retries_failures() {
        let mut cache = Cache {
            limit: 16,
            ..Default::default()
        };
        for name in ["a", "b"] {
            let mut value = item(name);
            load(&mut value);
            cache.insert(&value, 128);
        }
        cache.touch(item("a").identity.persistent_key(), 128);
        let mut value = item("c");
        load(&mut value);
        cache.insert(&value, 128);
        assert_eq!(cache.bytes, 16);
        assert_eq!(cache.stats.evicted, 1);
        assert!(cache.restore(&mut item("a"), 128));
        assert!(!cache.restore(&mut item("b"), 128));
        assert!(cache.restore(&mut item("c"), 128));
        let failed = item("failure");
        cache.insert(&failed, 128);
        // A refresh must retry extraction immediately after a transient failure.
        assert!(!cache.entries.contains_key(&item("failure").identity.persistent_key()));
        assert!(!cache.restore(&mut item("failure"), 128));
        let cache = Arc::new(Mutex::new(cache));
        reconcile_folder(&cache, Path::new(r"C:\test"), &[], &Commands::new().unwrap());
        let cache = cache.lock().unwrap();
        assert_eq!(cache.bytes, 0);
        assert_eq!(cache.stats.invalidated, 2);
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn thumbnails_without_timestamps_are_published_without_using_the_cache_budget() {
        let commands = Commands::new().unwrap();
        let cache = Arc::new(Mutex::new(Cache { limit: 8, ..Default::default() }));
        let mut cached = item("cached");
        load(&mut cached);
        cache.lock().unwrap().insert(&cached, 128);

        let mut unknown = item("unknown");
        unknown.details.modified_time = None;
        let mut output = [unknown.clone()];
        run(vec![unknown], &commands, &cache, load, |_| {}, &mut output);
        assert!(output[0].image.is_some());

        let mut cache = cache.lock().unwrap();
        assert!(!cache.entries.contains_key(&output[0].identity.persistent_key()));
        assert!(cache.restore(&mut item("cached"), 128));
        assert_eq!(cache.bytes, 8);
    }

    #[test]
    fn resolutions_share_the_budget_and_invalidate_together() {
        let mut cache = Cache { limit: 16, ..Default::default() };
        let mut small = item("same");
        let mut large = small.clone();
        load(&mut small);
        load(&mut large);
        Arc::make_mut(large.image.as_mut().unwrap()).data[0] = 1;
        let mut restored = item("same");
        cache.insert(&small, 64);
        cache.insert(&large, 128);
        for (resolution, value) in [(64, 0), (128, 1), (64, 0)] {
            assert!(cache.restore(&mut restored, resolution));
            assert_eq!(restored.image.as_ref().unwrap().data[0], value);
        }
        let mut other = item("other");
        load(&mut other);
        cache.insert(&other, 64);
        assert_eq!(cache.bytes, 16);
        assert!(!cache.restore(&mut restored, 128));
        assert!(cache.restore(&mut restored, 64));
        cache.insert(&large, 128);

        restored.details.size = Some(1);
        // A new resolution can detect a revision change even before its first insert.
        assert!(!cache.restore(&mut restored, 192));
        assert!(cache.entries.is_empty());
        assert!(cache.order.is_empty());
        assert_eq!(cache.bytes, 0);

        cache.insert(&small, 64);
        cache.insert(&large, 128);
        let cache = Arc::new(Mutex::new(cache));
        reconcile_folder(&cache, Path::new(r"C:\test"), &[restored], &Commands::new().unwrap());
        assert_eq!(cache.lock().unwrap().bytes, 0);
    }

    #[test]
    fn navigation_cancellation_stops_queued_work() {
        let commands = Commands::new().unwrap();
        let cache: SharedCache = Arc::default();
        let calls = AtomicUsize::new(0);
        let mut items: Vec<_> = (0..1000).map(|i| item(&i.to_string())).collect();
        run(
            items.clone(),
            &commands,
            &cache,
            |item| {
                calls.fetch_add(1, Ordering::SeqCst);
                commands.stop.store(true, Ordering::Release);
                load(item);
            },
            |_| {},
            &mut items,
        );
        assert!((1..=WORKERS).contains(&calls.load(Ordering::SeqCst)));
        let cache = cache.lock().unwrap();
        assert_eq!(cache.stats.loads, calls.load(Ordering::SeqCst) as u64);
        assert!(cache.entries.is_empty(), "cancelled loads must not repopulate a retired cache");
    }
}
