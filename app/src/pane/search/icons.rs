//! Visible-only GPU cache and a lazy bounded Shell worker.
use super::*;
use std::collections::{HashMap, HashSet};
use crate::pane::{assets::Pixels, wake::Wake};
const CAPACITY: usize = VISIBLE;
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key { extension: String, folder: bool, size: i32, path: Option<std::path::PathBuf> }
impl Key {
    fn new(entry: &Entry, size: i32) -> Self {
        let extension = entry.path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let specific = entry.folder || extension == "exe" || crate::pane::shortcut::has_extension(&entry.path);
        Self { path: specific.then(||entry.path.clone()),
            extension: if entry.folder {String::new()} else {extension},
            folder: entry.folder, size: if size<=16 {16} else {32} }
    }
}
enum Cached { Pixels(Pixels), Bitmap(windows_canvas::Bitmap), Failed }
struct Worker {
    wake: Wake,
    stopped: std::sync::Arc<std::sync::atomic::AtomicBool>,
    sender: mpsc::SyncSender<Key>,
    receiver: mpsc::Receiver<(Key, Option<Pixels>)>,
}
impl Worker {
    fn new(hwnd: HWND) -> Self {
        let wake=Wake::default();
        let ready=wake.clone();
        let stopped=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancelled=stopped.clone();
        let (sender, requests)=mpsc::sync_channel::<Key>(CAPACITY);
        let (responses, receiver)=mpsc::sync_channel(CAPACITY);
        std::thread::spawn(move || {
            let _exit = ready.on_drop();
            let responses = responses;
            use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
            let initialized=unsafe {CoInitializeEx(None, COINIT_MULTITHREADED)}.is_ok();
            while let Ok(key)=requests.recv() {
                if cancelled.load(std::sync::atomic::Ordering::Acquire) {break;}
                let pixels=if initialized {load(&key).ok()} else {None};
                if cancelled.load(std::sync::atomic::Ordering::Acquire) {break;}
                if responses.send((key,pixels)).is_err() {break;}
                ready.notify();
            }
            if initialized {unsafe {CoUninitialize();}}
        });
        wake.bind(hwnd as isize);
        Self {wake,stopped,sender,receiver}
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stopped.store(true,std::sync::atomic::Ordering::Release);
        self.wake.unbind();
    }
}
pub(super) struct Icons {
    hwnd: HWND,
    worker: Option<Worker>,
    cache: HashMap<Key, Cached>,
    pending: HashSet<Key>,
    #[cfg(test)]
    pub uploads: usize,
}
impl Icons {
    #[cfg(test)]
    pub fn resources(&self) -> (usize,usize,bool) {
        (self.cache.values().filter_map(|v|if let Cached::Pixels(p)=v {Some(p.data.len())} else {None}).sum(),
         self.cache.values().filter(|v|matches!(v,Cached::Bitmap(_))).count(), self.worker.is_some())
    }
    pub fn new(hwnd: HWND) -> Self {
        Self {hwnd,worker:None,cache:HashMap::new(),pending:HashSet::new(), #[cfg(test)] uploads:0}
    }
    pub fn clear(&mut self) {
        // Dropping both channel endpoints also wakes a worker blocked on send.
        // Never join a Shell call on the UI thread; its current call may finish later.
        self.worker=None;
        self.cache=HashMap::new();
        self.pending=HashSet::new();
    }
    pub fn refresh(&mut self, entries: &[Entry], size: i32) {
        if entries.is_empty() {self.clear();return;}
        let worker=self.worker.get_or_insert_with(||Worker::new(self.hwnd));
        worker.wake.received();
        let visible: HashSet<_> = entries
            .iter()
            .take(CAPACITY)
            .map(|e| Key::new(e, size))
            .collect();
        self.cache.retain(|key, _| visible.contains(key));
        loop {
            match worker.receiver.try_recv() {
                Ok((key, pixels)) => {
                    self.pending.remove(&key);
                    if visible.contains(&key) {
                        self.cache
                            .insert(key, pixels.map_or(Cached::Failed, Cached::Pixels));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending.clear();
                    for key in visible {
                        self.cache.entry(key).or_insert(Cached::Failed);
                    }
                    return;
                }
            }
        }
        for key in visible {
            if !self.cache.contains_key(&key) && !self.pending.contains(&key)
                && self.pending.len()<CAPACITY
                && worker.sender.try_send(key.clone()).is_ok() {self.pending.insert(key);}
        }
    }
    pub fn bitmap(&mut self, entry: &Entry, size: i32,
        upload: impl FnOnce(&Pixels)->windows::core::Result<windows_canvas::Bitmap>,
    ) -> windows::core::Result<Option<&windows_canvas::Bitmap>> {
        let Some(cached)=self.cache.get_mut(&Key::new(entry,size)) else {return Ok(None)};
        if let Cached::Pixels(pixels)=cached {
            let bitmap=upload(pixels)?;
            *cached=Cached::Bitmap(bitmap); // Releases the CPU pixels immediately.
            #[cfg(test)] {self.uploads+=1;}
        }
        Ok(match cached {Cached::Bitmap(bitmap)=>Some(bitmap),_=>None})
    }
}
fn load(key: &Key) -> windows::core::Result<Pixels> {
    if key.path.is_some() {
        if let Ok(pixels)=query_icon(key,true) {return Ok(pixels);}
    }
    query_icon(key,false)
}
fn query_icon(key: &Key, specific: bool) -> windows::core::Result<Pixels> {
    use windows::Win32::{
        Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
        UI::{Controls::IImageList, Shell::{
            SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SMALLICON, SHGFI_SYSICONINDEX,
            SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW, SHGetImageList, SHIL_LARGE, SHIL_SMALL,
        }},
    };
    let generic=format!("luciddesk.{}",key.extension);
    let path=if specific {key.path.as_deref().unwrap().as_os_str()} else {std::ffi::OsStr::new(&generic)};
    let name = windows_sys::wide(path);
    let mut info=SHFILEINFOW::default();
    // SHGFI_ICON can bake the link overlay into the returned HICON. Cache the
    // undecorated image so toggling arrows never requires another Shell query.
    let link = !key.folder && key.path.as_deref().is_some_and(crate::pane::shortcut::has_extension);
    let mut flags = if link { SHGFI_SYSICONINDEX } else { SHGFI_ICON };
    if !specific { flags |= SHGFI_USEFILEATTRIBUTES; }
    let (size, kind) = if key.size <= 16 { (SHGFI_SMALLICON, SHIL_SMALL) } else { (SHGFI_LARGEICON, SHIL_LARGE) };
    unsafe {
        let found=SHGetFileInfoW(windows::core::PCWSTR(name.as_ptr()),
            if key.folder {FILE_ATTRIBUTE_DIRECTORY} else {FILE_ATTRIBUTE_NORMAL},
            Some(&raw mut info),size_of::<SHFILEINFOW>() as u32,
            flags | size);
        if found == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let icon = windows::core::Owned::new(if link {
            SHGetImageList::<IImageList>(kind.cast_signed())?.GetIcon(info.iIcon, 0)?
        } else { info.hIcon });
        crate::pane::assets::icon_pixels(*icon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worker_disconnect_clears_pending_icons_without_resubmitting() {
        let (sender, requests) = mpsc::sync_channel(8);
        let (responses, receiver) = mpsc::channel();
        let mut icons = Icons::new(std::ptr::null_mut());
        icons.worker = Some(Worker {
            wake: Wake::default(),
            stopped: Default::default(),
            sender,
            receiver,
        });
        let entries = [entry("C:/example.txt", false)];
        icons.refresh(&entries, 32);
        let key = requests.recv().unwrap();
        assert!(icons.pending.contains(&key));
        drop(responses);
        icons.refresh(&entries, 32);
        assert!(icons.pending.is_empty());
        assert!(matches!(icons.cache.get(&key), Some(Cached::Failed)));
        icons.refresh(&entries, 32);
        assert!(matches!(
            requests.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }
    fn entry(path:&str,folder:bool)->Entry {Entry {path:path.into(),folder}}
    #[test]
    fn cache_shares_types_prunes_offscreen_and_does_not_retry_failed_icons() {
        let (sender,requests)=mpsc::sync_channel(8);
        let (responses,receiver)=mpsc::channel();
        let mut icons=Icons::new(std::ptr::null_mut());
        icons.worker=Some(Worker {wake:Wake::default(),stopped:Default::default(),sender,receiver});
        let entries=[entry("C:/one.TXT",false),entry("D:/two.txt",false)];
        icons.refresh(&entries,32);
        let key=requests.try_recv().unwrap();
        assert!(requests.try_recv().is_err());
        responses.send((key.clone(),None)).unwrap();
        icons.refresh(&entries,32);
        assert_eq!(icons.cache.len(),1);
        assert!(requests.try_recv().is_err());
        icons.refresh(&[],32);
        assert!(icons.cache.is_empty());
        assert!(icons.pending.is_empty());
        assert_ne!(Key::new(&entry("C:/folder.one",true),32),Key::new(&entry("D:/folder.two",true),32));
        assert_eq!(key,Key::new(&entries[0],48));
        assert_ne!(key,Key::new(&entries[0],16));
        assert!(icons.worker.is_none());
        assert_eq!(icons.cache.capacity(),0);
        assert_eq!(icons.pending.capacity(),0);
        assert!(responses.send((key,None)).is_err());
        assert!(matches!(requests.try_recv(),Err(mpsc::TryRecvError::Disconnected)));
    }
    fn assert_native_shortcut_overlay(key: &Key) {
        use windows::Win32::{
            Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
            UI::{Controls::IImageList, Shell::{
                SHFILEINFOW, SHGetFileInfoW, SHGetImageList, SHGFI_ICON, SHGFI_LINKOVERLAY,
                SHGFI_OVERLAYINDEX, SHGFI_SYSICONINDEX, SHIL_LARGE, SHIL_SMALL,
            }},
        };
        use windows::core::{Owned, PCWSTR};

        // SHGetFileInfo's HICON can use a different DPI than the image list.
        // Ask Shell for the shortcut's indices and composite at each list's actual size.
        let path = windows_sys::wide(key.path.as_ref().unwrap());
        let mut info = SHFILEINFOW::default();
        let indices = unsafe {
            assert_ne!(SHGetFileInfoW(PCWSTR(path.as_ptr()), FILE_ATTRIBUTE_NORMAL, Some(&raw mut info),
                size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LINKOVERLAY | SHGFI_OVERLAYINDEX | SHGFI_SYSICONINDEX), 0);
            let _icon = Owned::new(info.hIcon);
            info.iIcon
        };
        let overlay = indices.cast_unsigned() >> 24;
        assert!((1..=15).contains(&overlay));
        crate::pane::shortcut::load_for_test();
        for (size, kind) in [(16, SHIL_SMALL), (32, SHIL_LARGE)] {
            let mut base = query_icon(&Key { size, ..key.clone() }, true).unwrap();
            let reference = unsafe {
                let list = SHGetImageList::<IImageList>(kind.cast_signed()).unwrap();
                let icon = Owned::new(list.GetIcon(indices & 0x00ff_ffff, overlay << 8).unwrap());
                crate::pane::assets::icon_pixels(*icon).unwrap()
            };
            assert_eq!((base.width, base.height), (reference.width, reference.height));
            assert!(base.data != reference.data, "a cached link already contains its arrow");
            let badge = crate::pane::shortcut::pixels(base.width).unwrap();
            let y = base.height - badge.height;
            crate::pane::drag_drop::image::overlay(&mut base, &badge, 0, y);
            assert!(base.data.iter().zip(&reference.data).all(|(a,b)| a.abs_diff(*b) <= 2));
        }
    }

    #[test]
    fn specific_icons_use_real_paths_and_fall_back_for_missing_files() {
        let _sta=crate::pane::test_support::apartment();
        let root=tempfile::tempdir().unwrap();
        let system=std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap());
        let exe=system.join("regedit.exe");
        let key=Key::new(&Entry{path:exe.clone(),folder:false},32);
        assert_eq!(key.path.as_ref(),Some(&exe));
        let pixels=query_icon(&key,true).unwrap();
        assert!(pixels.data.chunks_exact(4).any(|p|p[3]!=0));
        assert_ne!(key,Key::new(&entry("C:/different.exe",false),32));
        let missing=Key::new(&Entry{path:root.path().join("missing.exe"),folder:false},32);
        assert!(load(&missing).is_ok());

        use windows::Win32::{System::Com::{CoCreateInstance,IPersistFile,CLSCTX_INPROC_SERVER}, UI::Shell::{ShellLink,IShellLinkW}};
        use windows::core::{Interface,PCWSTR};
        use windows_sys::wide;
        let library=system.join("System32/shell32.dll");
        let shortcut=root.path().join("custom.lnk");
        unsafe {
            let link:IShellLinkW=CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(PCWSTR(wide(&exe).as_ptr())).unwrap();
            link.SetIconLocation(PCWSTR(wide(&library).as_ptr()),13).unwrap();
            let persist:IPersistFile=link.cast().unwrap();
            persist.Save(PCWSTR(wide(&shortcut).as_ptr()),true).unwrap();
        }
        let shortcut_key=Key::new(&Entry{path:shortcut,folder:false},32);
        let shortcut_pixels=query_icon(&shortcut_key,true).unwrap();
        assert_ne!(shortcut_pixels.data,query_icon(&shortcut_key,false).unwrap().data);
        assert_native_shortcut_overlay(&shortcut_key);

        let folder=root.path().join("custom folder");
        std::fs::create_dir(&folder).unwrap();
        let ini=folder.join("desktop.ini");
        let text=format!("[.ShellClassInfo]\r\nIconResource={},13\r\n",library.display());
        let bytes:Vec<u8>=std::iter::once(0xfeffu16).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        std::fs::write(&ini,bytes).unwrap();
        unsafe {
            use windows_sys::Win32::Storage::FileSystem::*;
            assert_ne!(SetFileAttributesW(wide(&ini).as_ptr(),FILE_ATTRIBUTE_HIDDEN|FILE_ATTRIBUTE_SYSTEM),0);
            assert_ne!(SetFileAttributesW(wide(&folder).as_ptr(),FILE_ATTRIBUTE_READONLY),0);
        }
        let folder_key=Key::new(&Entry{path:folder.clone(),folder:true},32);
        let custom=query_icon(&folder_key,true).unwrap();
        let generic=query_icon(&folder_key,false).unwrap();
        unsafe {
            windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(wide(&folder).as_ptr(),windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL);
        }
        assert_ne!(custom.data,generic.data,"custom desktop.ini icon must be preserved");
    }

    #[test]
    fn shell_folder_icon_contains_color_and_valid_alpha_pixels() {
        let _sta=crate::pane::test_support::apartment();
        let pixels=load(&Key {extension:String::new(),folder:true,size:32,path:None}).unwrap();
        assert_eq!(pixels.data.len(),(pixels.width*pixels.height*4) as usize);
        assert!(pixels.data.chunks_exact(4).any(|p|p[3]>0 && p[0]!=p[2]));
    }
}
