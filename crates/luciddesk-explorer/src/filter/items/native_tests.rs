//! Exercise the native view against temporary files, without attaching to Explorer.
use super::*;
use std::{
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, PROPERTYKEY},
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{GUID, HSTRING},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Host(IExplorerBrowser, windows_sys::Win32::Foundation::HWND);

impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Destroy();
            DestroyWindow(self.1);
        }
    }
}

fn wait_for(label: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    loop {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&raw mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if ready() {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "{label} timed out"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn name_sort(direction: SORTDIRECTION) -> SORTCOLUMN {
    SORTCOLUMN {
        propkey: PROPERTYKEY {
            fmtid: GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9eebac),
            pid: 10,
        },
        direction,
    }
}

// SetSortColumns can finish asynchronously. Verify the actual icon positions
// as well as the sort metadata, which by itself can report a stale order.
fn check_layout(view: &IFolderView2, expected: &[String], direction: SORTDIRECTION) {
    wait_for("sorted icon layout", || {
        let Ok(mut rows) = snapshot(view) else {
            return false;
        };
        if rows.len() != expected.len() {
            return false;
        }
        rows.sort_by_key(|row| (row.position.x, row.position.y));
        rows.windows(2)
            .all(|pair| pair[0].position != pair[1].position)
            && rows.iter().map(|row| &row.name).eq(expected)
    });
    unsafe {
        assert_eq!(view.GetSortColumnCount().unwrap(), 1);
        let mut columns = [SORTCOLUMN::default()];
        view.GetSortColumns(&mut columns).unwrap();
        assert_eq!(columns[0], name_sort(direction));
        assert_eq!((view.vtable().base__.GetAutoArrange)(view.as_raw()), S_OK);
    }
}

#[test]
#[ignore = "requires an interactive Windows Shell session"]
fn native_sorted_batch_release_and_detach() {
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
    let root = tempfile::tempdir().unwrap();
    let all: Vec<_> = (0..1000)
        .map(|i| {
            let path = root.path().join(format!("Lab-{i:04}.txt"));
            std::fs::write(&path, []).unwrap();
            path.to_string_lossy().to_lowercase()
        })
        .collect();
    let targets: Vec<_> = all.iter().step_by(2).cloned().collect();
    let visible: Vec<_> = all.iter().skip(1).step_by(2).cloned().collect();
    let descending: Vec<_> = all.iter().rev().cloned().collect();
    let filtered: Vec<_> = visible.iter().rev().cloned().collect();
    unsafe {
        let browser: IExplorerBrowser =
            CoCreateInstance(&ExplorerBrowser, None, CLSCTX_INPROC_SERVER).unwrap();
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            windows_sys::w!("STATIC"),
            null(),
            WS_POPUP,
            0,
            0,
            1920,
            1080,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!window.is_null());
        let host = Host(browser, window);
        let settings = FOLDERSETTINGS {
            ViewMode: FVM_ICON.0 as u32,
            fFlags: FWF_AUTOARRANGE.0 as u32 | 0x20, // FWF_DESKTOP
        };
        let bounds = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        host.0
            .Initialize(HWND(window), &bounds, Some(&settings))
            .unwrap();
        let no_persist = EXPLORER_BROWSER_OPTIONS(0x80);
        host.0
            .SetOptions(EBO_NAVIGATEONCE | EBO_NOTRAVELLOG | no_persist)
            .unwrap();
        let path = HSTRING::from(root.path().as_os_str());
        let folder: IShellItem = SHCreateItemFromParsingName(&path, None).unwrap();
        host.0.BrowseToObject(&folder, SBSP_SAMEBROWSER).unwrap();
        wait_for("folder population", || {
            host.0
                .GetCurrentView::<IFolderView2>()
                .and_then(|view| view.ItemCount(SVGIO_ALLVIEW))
                .ok()
                == Some(all.len() as i32)
        });
        let view: IFolderView2 = host.0.GetCurrentView().unwrap();
        let objects: IShellFolderView = view.cast().unwrap();
        let parent = view.cast::<IShellView>().unwrap().GetWindow().unwrap().0;
        let hwnd = FindWindowExW(parent, null_mut(), windows_sys::w!("SysListView32"), null());
        assert!(!hwnd.is_null());
        view.SetViewModeAndIconSize(FVM_ICON, 32).unwrap();
        let run = |membership: &mut Membership, goal| {
            let mut batch = None;
            let mut turns = 0;
            wait_for("sliced membership", || {
                turns += 1;
                batch = membership.run_slice(hwnd, &view, &objects, goal, batch.take(), || {}).unwrap();
                batch.is_none()
            });
            turns
        };
        for detach in [false, true] {
            view.SetSortColumns(&[name_sort(SORT_ASCENDING)]).unwrap();
            check_layout(&view, &all, SORT_ASCENDING);
            let mut membership = Membership::default();
            membership.set_desired(&targets, vec![]);
            run(&mut membership, Goal::Filter);
            check_layout(&view, &visible, SORT_ASCENDING);
            view.SetSortColumns(&[name_sort(SORT_DESCENDING)]).unwrap();
            check_layout(&view, &filtered, SORT_DESCENDING);
            // Swap the entire hidden set in a single transaction. Check both
            // the newly released rows and the next release without a paint.
            membership.set_desired(&visible, vec![]);
            let turns = run(&mut membership, Goal::Filter);
            assert!(turns > 1, "large swaps must return to the Shell message loop");
            let immediate: IShellItemArray =
                view.Items(SVGIO_ALLVIEW | SVGIO_FLAG_VIEWORDER).unwrap();
            assert_eq!(immediate.GetCount().unwrap() as usize, targets.len());
            let swapped: Vec<_> = targets.iter().rev().cloned().collect();
            check_layout(&view, &swapped, SORT_DESCENDING);
            assert_eq!(membership.clean_view.as_ref().unwrap().len(), targets.len());
            if detach {
                run(&mut membership, Goal::Restore);
            } else {
                membership.set_desired(&[], vec![]);
                run(&mut membership, Goal::Filter);
            }
            check_layout(&view, &descending, SORT_DESCENDING);
        }
    }
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), all.len());
}
