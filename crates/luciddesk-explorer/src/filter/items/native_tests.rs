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

fn create_files(root: &std::path::Path, count: usize) -> Vec<String> {
    (0..count)
        .map(|i| {
            let path = root.join(format!("Lab-{i:04}.txt"));
            std::fs::write(&path, []).unwrap();
            path.to_string_lossy().to_lowercase()
        })
        .collect()
}

fn open_view(
    root: &std::path::Path,
    count: usize,
    flags: u32,
) -> (
    Host,
    IFolderView2,
    IShellFolderView,
    windows_sys::Win32::Foundation::HWND,
) {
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
            fFlags: flags | 0x20, // FWF_DESKTOP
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
        let path = HSTRING::from(root.as_os_str());
        let folder: IShellItem = SHCreateItemFromParsingName(&path, None).unwrap();
        host.0.BrowseToObject(&folder, SBSP_SAMEBROWSER).unwrap();
        wait_for("folder population", || {
            host.0
                .GetCurrentView::<IFolderView2>()
                .and_then(|view| view.ItemCount(SVGIO_ALLVIEW))
                .ok()
                == i32::try_from(count).ok()
        });
        let view: IFolderView2 = host.0.GetCurrentView().unwrap();
        let objects: IShellFolderView = view.cast().unwrap();
        let parent = view.cast::<IShellView>().unwrap().GetWindow().unwrap().0;
        let hwnd = FindWindowExW(parent, null_mut(), windows_sys::w!("SysListView32"), null());
        assert!(!hwnd.is_null());
        view.SetViewModeAndIconSize(FVM_ICON, 32).unwrap();
        (host, view, objects, hwnd)
    }
}

// FOLDERFLAGS, not a ListView extended style. Verify the actual view below.
const FWF_SNAPTOGRID: u32 = 0x4;

// DefView can report the requested coordinates until its next grid pass.
// Start from real cells so even a later snap preserves the intended slots.
fn cell(view: &IFolderView2) -> impl Fn(usize) -> POINT {
    let mut step = POINT::default();
    unsafe { view.GetSpacing(&raw mut step).unwrap(); }
    let origin = snapshot(view).unwrap().into_iter()
        .filter_map(|item| item.saved_position())
        .min_by_key(|point| (point.x, point.y)).unwrap();
    assert!(step.x > 0 && step.y > 0);
    move |index| POINT {
        x: origin.x + (1 + i32::try_from(index % 7).unwrap()) * step.x,
        y: origin.y + (1 + i32::try_from(index / 7).unwrap()) * step.y,
    }
}

fn run_membership(shell: &ShellView<'_>, membership: &mut Membership, goal: Goal) -> usize {
    let mut batch = None;
    let mut turns = 0;
    wait_for("sliced membership", || {
        turns += 1;
        batch = membership
            .run_slice(shell.hwnd, shell.folder, shell.objects, goal, batch.take(), || {})
            .unwrap();
        batch.is_none()
    });
    turns
}

#[test]
#[ignore = "requires an interactive Windows Shell session"]
fn native_released_files_follow_bulk_deletions() {
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
    let arranged = FWF_AUTOARRANGE.0.cast_unsigned() | FWF_SNAPTOGRID;
    for (goal, count, flags) in [
        (Goal::Filter, 12, 0), (Goal::Restore, 12, 0),
        (Goal::Filter, 32, 0), (Goal::Restore, 32, 0),
        (Goal::Filter, 12, arranged), (Goal::Restore, 12, arranged),
    ] {
        let root = tempfile::tempdir().unwrap();
        let all = create_files(root.path(), count + 1 + usize::from(goal == Goal::Filter));
        let (_host, view, objects, hwnd) = open_view(root.path(), all.len(), flags);
        assert_eq!(unsafe { view.GetCurrentFolderFlags().unwrap() } & arranged, flags);
        if flags != 0 {
            unsafe { view.SetSortColumns(&[name_sort(SORT_ASCENDING)]).unwrap(); }
            check_layout(&view, &all, SORT_ASCENDING);
        }
        let shell = ShellView { hwnd, folder: &view, objects: &objects, clean: &[] };
        let mut membership = Membership::default();
        membership.set_desired(&all[1..], vec![]);
        run_membership(&shell, &mut membership, Goal::Filter);
        assert_eq!(snapshot(&view).unwrap().len(), 1);
        // Keep a second file managed when testing a partial release. A
        // directory update can reveal it along with the requested rows.
        let targets = if goal == Goal::Filter {
            membership.set_desired(&all[1..2], vec![]);
            &all[2..]
        } else {
            &all[1..]
        };
        run_membership(&shell, &mut membership, goal);
        if flags != 0 {
            // SetSortColumns can temporarily leave DefView empty. Require every
            // expected identity in its actual sorted cell before deleting.
            let expected: Vec<_> = all[..1].iter().chain(targets).cloned().collect();
            check_layout(&view, &expected, SORT_ASCENDING);
            assert!(membership.position_deadline().is_none());
        }
        let rows = snapshot(&view).unwrap();
        assert_eq!(rows.len(), targets.len() + 1);
        assert!(rows.iter().any(|row| row.name == all[0]));
        assert!(targets.iter().all(|name| rows.iter().any(|row| &row.name == name)));
        for name in targets {
            std::fs::remove_file(name).unwrap();
        }
        let label = format!("batch removal without refresh (count={count}, flags={flags}, partial={})",
            goal == Goal::Filter);
        wait_for(&label, || {
            snapshot(&view).is_ok_and(|rows| rows.iter().any(|row| row.name == all[0])
                && !rows.iter().any(|row| targets.contains(&row.name)))
        });
        if goal == Goal::Filter {
            run_membership(&shell, &mut membership, Goal::Filter);
            assert_eq!(snapshot(&view).unwrap().len(), 1);
            run_membership(&shell, &mut membership, Goal::Restore);
            if flags != 0 {
                check_layout(&view, &all[..2], SORT_ASCENDING);
            }
            assert_eq!(snapshot(&view).unwrap().len(), 2);
        }
    }
}

#[test]
#[ignore = "requires an interactive Windows Shell session"]
fn native_restore_skips_a_deleted_file_and_releases_a_cancelled_check() {
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
    let root = tempfile::tempdir().unwrap();
    let all = create_files(root.path(), SMALL_RETURN_LIMIT + 1);
    let (_host, view, objects, hwnd) = open_view(root.path(), all.len(), 0);
    let mut shell = ShellView { hwnd, folder: &view, objects: &objects, clean: &[] };
    let slot = cell(&view);
    let first = snapshot(&view).unwrap().into_iter().find(|row| row.name == all[0]).unwrap();
    shell.position(&[(first.pidl(), slot(30))]).unwrap();
    let mut membership = Membership::default();
    membership.set_desired(&all, vec![]);
    run_membership(&shell, &mut membership, Goal::Filter);
    membership.recovery.hidden.get_mut(&all[0]).unwrap().position = slot(31);
    std::fs::remove_file(all.last().unwrap()).unwrap();

    let restore = |m: &mut Membership, pending| {
        m.run_slice(hwnd, &view, &objects, Goal::Restore, pending, || {}).unwrap()
    };
    let discovery = restore(&mut membership, None).unwrap();
    assert!(matches!(discovery, Batch::Discover { attempt: 0, .. }));
    wait_for("surviving files enumerated", || {
        Instant::now() >= discovery.deadline(&membership).unwrap()
            && snapshot(&view).is_ok_and(|rows| rows.len() == all.len() - 1)
    });
    // Once all live files are back, a deleted PIDL cannot justify a retry.
    let check = restore(&mut membership, Some(discovery)).unwrap();
    assert!(matches!(check, Batch::Check));
    assert!(check.deadline(&membership).is_some());
    assert!(membership.cancel_position());
    assert!(check.deadline(&membership).is_none());
    assert!(restore(&mut membership, Some(check)).is_none());
    assert!(membership.recovery.hidden.is_empty());
    assert_eq!(snapshot(&view).unwrap().len(), all.len() - 1);
}

#[test]
#[ignore = "requires an interactive Windows Shell session"]
fn native_manual_exit_restores_placements_without_moving_bystanders() {
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
    for flags in [0, FWF_SNAPTOGRID] {
        check_manual_exit(flags);
    }
}

// Reproduce a later Shell layout pass in a private DefView. Neither the
// placement nor the rollback is sent to the user's desktop.
#[test]
#[ignore = "requires an interactive Windows Shell session"]
fn native_manual_return_checks_the_final_slot() {
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
    for (goal, external_move) in [
        (Goal::Filter, false), (Goal::Restore, false),
        (Goal::Filter, true), (Goal::Restore, true),
    ] {
        let root = tempfile::tempdir().unwrap();
        let all = create_files(root.path(), 2);
        let (_host, view, objects, hwnd) = open_view(root.path(), 2, FWF_SNAPTOGRID);
        let cell = cell(&view);
        let saved = cell(31);
        let mut shell = ShellView { hwnd, folder: &view, objects: &objects, clean: &[] };
        let move_to = |shell: &mut ShellView<'_>, point| {
            let rows = snapshot(&view).unwrap();
            let row = rows.iter().find(|row| row.name == all[0]).unwrap();
            shell.position(&[(row.pidl(), point)]).unwrap();
        };
        let positions = || snapshot(&view).unwrap().into_iter()
            .map(|item| (item.name, item.position)).collect::<BTreeMap<_, _>>();
        let original = positions();
        assert!(!original.values().any(|&point| point == saved));
        if external_move {
            // A saved slot can also be the position at session start.
            move_to(&mut shell, saved);
        }
        let mut membership = Membership::default();
        membership.set_desired(&all[..1], vec![]);
        run_membership(&shell, &mut membership, Goal::Filter);
        if external_move {
            assert_eq!(membership.recovery.hidden[&all[0]].saved_position(), Some(saved));
        } else {
            membership.recovery.hidden.get_mut(&all[0]).unwrap().position = saved;
        }
        if goal == Goal::Filter {
            membership.set_desired(&[], vec![]);
        }

        let mut pending = None;
        let mut changed = false;
        wait_for("delayed return check", || {
            if changed && goal == Goal::Filter {
                membership.verify_position(hwnd, &view, &objects).unwrap();
            } else {
                pending = membership.run_slice(hwnd, &view, &objects, goal, pending.take(), || {}).unwrap();
            }
            if !changed && membership.position_deadline().is_some() {
                // A normal release acknowledges visibility immediately. An
                // exiting controller must wait for the final position check.
                assert_eq!(matches!(pending, Some(Batch::Check)), goal == Goal::Restore);
                assert_eq!(positions()[&all[0]], saved);
                if external_move {
                    // An external move has no associated mouse or key message.
                    // A third slot is not evidence that Shell rolled back.
                    move_to(&mut shell, cell(20));
                    assert_eq!(positions()[&all[0]], cell(20));
                } else {
                    // This non-persistent browser resets to its grid on refresh.
                    unsafe { view.cast::<IShellView>().unwrap().Refresh().unwrap(); }
                    wait_for("Shell rollback before verification", || {
                        snapshot(&view).is_ok_and(|rows| rows.len() == 2 &&
                            rows.iter().all(|row| original.get(&row.name) == Some(&row.position)))
                    });
                }
                changed = true;
            }
            pending.is_none() && membership.position_deadline().is_none()
        });
        assert!(changed);
        let mut expected = original;
        expected.insert(all[0].clone(), if external_move { cell(20) } else { saved });
        assert_eq!(positions(), expected);
    }
}

#[test]
#[ignore = "requires an interactive Windows Shell session"]
fn native_deleted_return_cancels_its_position_check() {
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
    for after_correction in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let all = create_files(root.path(), 2);
        let (_host, view, objects, hwnd) = open_view(root.path(), 2, FWF_SNAPTOGRID);
        let mut shell = ShellView { hwnd, folder: &view, objects: &objects, clean: &[] };
        let saved = cell(&view)(31);
        let mut membership = Membership::default();
        membership.set_desired(&all[..1], vec![]);
        run_membership(&shell, &mut membership, Goal::Filter);
        let row = membership.recovery.hidden.get_mut(&all[0]).unwrap();
        let original = row.position;
        row.position = saved;
        membership.set_desired(&[], vec![]);
        run_membership(&shell, &mut membership, Goal::Filter);
        assert!(membership.position_deadline().is_some());
        if after_correction {
            let rows = snapshot(&view).unwrap();
            let id = rows.iter().find(|row| row.name == all[0]).unwrap().pidl();
            shell.position(&[(id, original)]).unwrap();
            wait_for("one correction before deletion", || {
                membership.verify_position(hwnd, &view, &objects).unwrap();
                unsafe { view.GetItemPosition(id).unwrap() == saved }
            });
            assert!(membership.position_deadline().is_none());
        }
        std::fs::remove_file(&all[0]).unwrap();
        wait_for("external deletion", || {
            snapshot(&view).is_ok_and(|rows| rows.len() == 1 && rows[0].name == all[1])
        });
        wait_for("cancel verification of a deleted PIDL", || {
            membership.verify_position(hwnd, &view, &objects).unwrap();
            membership.position_deadline().is_none()
        });
        assert_eq!(snapshot(&view).unwrap().len(), 1);
    }
}

#[test]
#[ignore = "requires an interactive Windows Shell session"]
fn native_manual_correction_respects_later_moves_and_stops_after_one_write() {
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
    let root = tempfile::tempdir().unwrap();
    let all = create_files(root.path(), 5);
    let (_host, view, objects, hwnd) = open_view(root.path(), all.len(), FWF_SNAPTOGRID);
    let slot = cell(&view);
    let mut shell = ShellView { hwnd, folder: &view, objects: &objects, clean: &[] };
    // A hidden DefView can leave never-painted rows at LONG_MAX indefinitely.
    let initial = snapshot(&view).unwrap();
    shell.position(&initial.iter().enumerate()
        .map(|(i, row)| (row.pidl(), slot(14 + i))).collect::<Vec<_>>()).unwrap();
    let positions = || snapshot(&view).unwrap().into_iter()
        .map(|item| (item.name, item.position)).collect::<BTreeMap<_, _>>();
    let original = positions();
    let mut membership = Membership::default();
    membership.set_desired(&all[..4], vec![]);
    run_membership(&shell, &mut membership, Goal::Filter);
    for (index, name) in all[..4].iter().enumerate() {
        membership.recovery.hidden.get_mut(name).unwrap().position = slot(index);
    }
    let mut pending = None;
    wait_for("first position write", || {
        pending = membership.run_slice(hwnd, &view, &objects, Goal::Restore, pending.take(), || {}).unwrap();
        matches!(pending, Some(Batch::Check))
    });

    // Correct A and D together. E now occupies B's destination and C has
    // moved to an unrelated third position.
    let edited = BTreeMap::from([
        (all[0].clone(), original[&all[0]]),
        (all[1].clone(), original[&all[1]]),
        (all[2].clone(), slot(12)),
        (all[3].clone(), original[&all[3]]),
        (all[4].clone(), slot(1)),
    ]);
    let rows = snapshot(&view).unwrap();
    let edits: Vec<_> = rows.iter().map(|row| (row.pidl(), edited[&row.name])).collect();
    shell.position(&edits).unwrap();
    assert_eq!(positions(), edited);
    // Keep A selected, with focus on the bystander E.
    let index = |i: usize| {
        let row = rows.iter().position(|row| row.name == all[i]).unwrap();
        i32::try_from(row).unwrap()
    };
    let selection = || unsafe {
        (view.GetFocusedItem().unwrap(), view.ItemCount(SVGIO_SELECTION).unwrap())
    };
    unsafe {
        view.SelectItem(index(0), (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0).cast_unsigned()).unwrap();
        view.SelectItem(index(4), (SVSI_SELECT.0 | SVSI_FOCUSED.0).cast_unsigned()).unwrap();
    }
    assert_eq!(selection(), (index(4), 2));

    wait_for("single position check", || {
        pending = membership.run_slice(hwnd, &view, &objects, Goal::Restore, pending.take(), || {}).unwrap();
        pending.is_none()
    });
    let mut expected = edited.clone();
    expected.insert(all[0].clone(), slot(0));
    expected.insert(all[3].clone(), slot(3));
    assert_eq!(positions(), expected);
    assert_eq!(selection(), (index(4), 2));
    assert!(membership.position_deadline().is_none());
    assert!(membership.recovery.hidden.is_empty());
    // A later move must survive even if another timer message arrives.
    shell.position(&edits).unwrap();
    membership.verify_position(hwnd, &view, &objects).unwrap();
    assert_eq!(positions(), edited);
}

// Simulate an interrupted release after AddObject but before placement.
fn force_cycle(
    shell: &mut ShellView<'_>,
    membership: &Membership,
    targets: &[String],
    original: &BTreeMap<String, POINT>,
    count: usize,
) {
    for row in membership.recovery.hidden.values() {
        shell.add(row).unwrap();
    }
    let cycle: Vec<_> = targets.iter().enumerate().map(|(i, name)| {
        let next = if i < count { (i + 1) % count } else { i };
        (membership.recovery.hidden[name].pidl(), original[&targets[next]])
    }).collect();
    shell.position(&cycle).unwrap();
    let temporary: BTreeMap<_, _> = snapshot(shell.folder).unwrap().into_iter()
        .map(|row| (row.name, row.position)).collect();
    assert!(targets.iter().zip(&cycle).all(|(name, (_, point))| temporary[name] == *point));
}

fn check_manual_exit(flags: u32) {
    let root = tempfile::tempdir().unwrap();
    let all = create_files(root.path(), 48);
    let (_host, view, objects, hwnd) = open_view(root.path(), all.len(), flags);
    assert_eq!(unsafe { view.GetCurrentFolderFlags().unwrap() } & FWF_SNAPTOGRID, flags);
    let mut shell = ShellView {
        hwnd,
        folder: &view,
        objects: &objects,
        clean: &[],
    };
    assert!(matches!(shell.layout_mode(), LayoutMode::Manual(_)));
    let rows = snapshot(&view).unwrap();
    let places: Vec<_> = (0..)
        .zip(&rows)
        .map(|(i, row)| {
            (
                row.pidl(),
                POINT {
                    x: 180 + (i % 8) * 150,
                    y: 120 + (i / 8) * 140,
                },
            )
        })
        .collect();
    shell.position(&places).unwrap();
    let positions = || {
        snapshot(&view)
            .unwrap()
            .into_iter()
            .map(|row| (row.name, row.position))
            .collect::<BTreeMap<_, _>>()
    };
    let original = positions();
    assert!(
        rows.iter()
            .zip(&places)
            .all(|(row, (_, point))| original[&row.name] == *point)
    );
    let targets = &all[1..];
    for (preview, cycle) in [(false, 0), (true, 0), (false, 2), (false, targets.len())] {
        let mut membership = Membership::default();
        membership.set_desired(targets, vec![]);
        membership.apply_view(&mut shell, false, || {}).unwrap();
        assert_eq!(positions(), [(all[0].clone(), original[&all[0]])].into());
        membership.user_changed_layout();
        if preview {
            membership.apply_view(&mut shell, true, || {}).unwrap();
            wait_for("manual positions during preview", || {
                positions() == original
            });
            membership.apply_view(&mut shell, false, || {}).unwrap();
            membership.user_changed_layout();
        }
        if cycle > 0 {
            force_cycle(&mut shell, &membership, targets, &original, cycle);
        }
        membership.restore_view(&mut shell).unwrap();
        wait_for("manual positions after exit", || positions() == original);
        assert!(membership.recovery.hidden.is_empty());
    }

    // Position a bystander one icon width away, inside the usual grid spacing.
    // A Shell that snaps programmatic positions would displace one of the two.
    let mut spacing = POINT::default();
    unsafe { view.GetSpacing(&raw mut spacing).unwrap(); }
    eprintln!("manual flags={flags:#x}, spacing={}x{}", spacing.x, spacing.y);
    if spacing.x > 32 {
        let mut membership = Membership::default();
        membership.set_desired(targets, vec![]);
        membership.apply_view(&mut shell, false, || {}).unwrap();
        let bystander = snapshot(&view).unwrap();
        let mut adjacent = original[&all[1]];
        adjacent.x += 32;
        shell.position(&[(bystander[0].pidl(), adjacent)]).unwrap();
        membership.restore_view(&mut shell).unwrap();
        let mut expected = original.clone();
        expected.insert(all[0].clone(), adjacent);
        wait_for("adjacent bystander and restored slots", || positions() == expected);
    }

    // Move a visible bystander into one of the vacated slots during filtering.
    let mut membership = Membership::default();
    membership.set_desired(targets, vec![]);
    membership.apply_view(&mut shell, false, || {}).unwrap();
    let bystander = snapshot(&view).unwrap();
    shell
        .position(&[(bystander[0].pidl(), original[&all[1]])])
        .unwrap();
    membership.user_changed_layout();
    membership.restore_view(&mut shell).unwrap();
    wait_for("manual positions with one occupied slot", || {
        let current = positions();
        current.len() == all.len()
            && current[&all[0]] == original[&all[1]]
            && current[&all[1]].x != i32::MAX
            && current
                .values()
                .map(|p| (p.x, p.y))
                .collect::<BTreeSet<_>>()
                .len()
                == all.len()
            && all[2..].iter().all(|name| current[name] == original[name])
    });
}

#[test]
#[ignore = "requires an interactive Windows Shell session"]
fn native_manual_folders_survive_fresh_shell_processes() {
    use crate::filter::client::test_windows::Window;
    const COUNT: usize = 47;
    const OWNER: &str = "LUCIDDESK_TEST_ORIGIN_OWNER";
    let folder = |index| format!("文件夹-{index:02}");
    let Ok(owner) = std::env::var(OWNER) else {
        let root = tempfile::tempdir().unwrap();
        for index in 0..=COUNT {
            std::fs::create_dir(root.path().join(folder(index))).unwrap();
        }
        let controller = Window::new();
        for flags in [0, FWF_SNAPTOGRID] {
            let mut saved = vec![None; COUNT];
            // Keep only coordinates across fresh processes and native views.
            // The third launch has a bystander on the first folder's original slot.
            for sequence in 1..=3 {
                let exchange = OriginExchange::publish(controller.hwnd, sequence, 32, &saved).unwrap();
                let output = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--ignored", "native_manual_folders_survive_fresh_shell_processes", "--nocapture"])
                    .env(OWNER, (controller.hwnd as usize).to_string())
                    .env("LUCIDDESK_TEST_ORIGIN_FLAGS", flags.to_string())
                    .env("LUCIDDESK_TEST_ORIGIN_ROOT", root.path())
                    .env("LUCIDDESK_TEST_ORIGIN_SEQ", sequence.to_string())
                    .output().unwrap();
                assert!(output.status.success(), "launch {sequence}: {}", String::from_utf8_lossy(&output.stderr));
                let reply = exchange.confirmed().unwrap();
                assert_eq!(reply.iter().flatten().collect::<BTreeSet<_>>().len(), COUNT);
                if sequence > 1 { assert_eq!(reply, saved); }
                saved = reply;
            }
        }
        return;
    };

    let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
    let owner = owner.parse::<usize>().unwrap() as _;
    let sequence = std::env::var("LUCIDDESK_TEST_ORIGIN_SEQ").unwrap().parse().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("LUCIDDESK_TEST_ORIGIN_ROOT").unwrap());
    let names: Vec<_> = (0..=COUNT).map(|index| root.join(folder(index)).to_string_lossy().to_lowercase()).collect();
    let targets: Vec<_> = names[..COUNT].iter().rev().cloned().collect();
    let flags = std::env::var("LUCIDDESK_TEST_ORIGIN_FLAGS").unwrap().parse().unwrap();
    let (_host, view, objects, hwnd) = open_view(&root, names.len(), flags);
    let slot = cell(&view);
    assert_eq!(unsafe { view.GetCurrentFolderFlags().unwrap() } & FWF_SNAPTOGRID, flags);
    let mut shell = ShellView { hwnd, folder: &view, objects: &objects, clean: &[] };
    assert!(matches!(shell.layout_mode(), LayoutMode::Manual(32)));
    let rows = snapshot(&view).unwrap();
    let shifted = |index| {
        let i = match (sequence, index) {
            (1, _) | (_, COUNT) => index,
            _ => (index + 13) % COUNT,
        };
        slot(match (sequence, i) {
            (3, COUNT) => 0,
            (3, 0) => COUNT,
            _ => i,
        })
    };
    let places: Vec<_> = rows.iter().map(|row| {
        (row.pidl(), shifted(names.iter().position(|name| name == &row.name).unwrap()))
    }).collect();
    shell.position(&places).unwrap();
    let positions = || snapshot(&view).unwrap().into_iter()
        .map(|row| (row.name, row.position)).collect::<BTreeMap<_, _>>();
    let before = positions();
    assert!(names.iter().enumerate().all(|(i, name)| before[name] == shifted(i)));
    let mut membership = Membership::default();
    membership.set_desired(&targets, vec![]);
    membership.exchange_origins(&targets, OriginExchange::open(hwnd, owner, sequence, COUNT).unwrap());
    run_membership(&shell, &mut membership, Goal::Filter);
    assert_eq!(positions(), [(names[COUNT].clone(), shifted(COUNT))].into());
    run_membership(&shell, &mut membership, Goal::Restore);
    wait_for("original folders without moving the bystander", || {
        let current = positions();
        current.len() == names.len()
            && current[&names[COUNT]] == shifted(COUNT)
            && (0..COUNT).all(|i| {
                let here = current[&names[i]];
                if i == 0 && sequence == 3 { here.x != i32::MAX && here != slot(0) } else { here == slot(i) }
            })
            && current.values().map(|p| (p.x, p.y)).collect::<BTreeSet<_>>().len() == names.len()
    });
}

#[test]
#[ignore = "requires an interactive Windows Shell session"]
fn native_sorted_batch_release_and_detach() {
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
    for grid in [0, FWF_SNAPTOGRID] {
        check_sorted_batch(FWF_AUTOARRANGE.0.cast_unsigned() | grid);
    }
}

fn check_sorted_batch(flags: u32) {
    let root = tempfile::tempdir().unwrap();
    let all = create_files(root.path(), 1000);
    let targets: Vec<_> = all.iter().step_by(2).cloned().collect();
    let visible: Vec<_> = all.iter().skip(1).step_by(2).cloned().collect();
    let descending: Vec<_> = all.iter().rev().cloned().collect();
    let filtered: Vec<_> = visible.iter().rev().cloned().collect();
    let (_host, view, objects, hwnd) = open_view(root.path(), all.len(), flags);
    unsafe {
        let mask = FWF_AUTOARRANGE.0.cast_unsigned() | FWF_SNAPTOGRID;
        assert_eq!(view.GetCurrentFolderFlags().unwrap() & mask, flags);
        let shell = ShellView { hwnd, folder: &view, objects: &objects, clean: &[] };
        let run = |membership: &mut Membership, goal| run_membership(&shell, membership, goal);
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
            assert!(
                turns > 1,
                "large swaps must return to the Shell message loop"
            );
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
            assert!(membership.position_deadline().is_none());
            assert_eq!(view.GetCurrentFolderFlags().unwrap() & mask, flags);
        }
    }
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), all.len());
}
