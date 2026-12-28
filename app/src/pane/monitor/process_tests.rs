use super::*;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{ProcessStatus::*, Threading::*},
};

thread_local! {
    pub(super) static PEER_CAPTURES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn test_config(s: &PaneApp) -> Config {
    let mut panel = s.workspace.panels()[0].clone();
    panel.set_monitor(true);
    Config {
        desktop_hidden: false,
        app_theme: s.workspace.appearance_or_default().0,
        immersive_menu: false,
        panel,
        options: s.workspace.pane_options(),
        preferences: Preferences::default(),
        language: "en-US".into(),
        graphics: luciddesk_core::GraphicsPreferences::default(),
        font: String::new(),
        flags: [false; 4],
        system_corners: interface_flags::SystemCorners::Round,
        snap_gap: snap::gap(),
        snap_peers: SnapPeers::capture(&s.views),
    }
}

#[test]
fn monitor_ipc_writes_and_flushes_one_complete_line() {
    #[derive(Default)]
    struct Pipe {
        writes: Vec<Vec<u8>>,
        flushes: usize,
    }
    impl Write for Pipe {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.writes.push(bytes.to_vec());
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }

    let update = Update::SnapPeers(SnapPeers {
        host_pid: 1234,
        panes: (1..=256).collect(),
    });
    let mut pipe = Pipe::default();
    write_json(&mut pipe, &update).unwrap();
    assert_eq!(pipe.writes.len(), 1);
    assert_eq!(pipe.flushes, 1);
    let expected = format!("{}\n", serde_json::to_string(&update).unwrap());
    assert_eq!(pipe.writes[0], expected.as_bytes());
}

#[test]
fn startup_monitor_intent_matches_existing_plugin_config_defaults() {
    let directory = tempfile::tempdir().unwrap();
    let host_config = directory.path().join("config.toml");
    assert!(!startup_requested(&host_config).unwrap());

    let plugin = directory.path().join("plugins").join(super::super::PLUGIN_ID);
    std::fs::create_dir_all(&plugin).unwrap();
    let path = plugin.join("config.toml");
    for (source, enabled) in [
        ("", false),
        ("[window]\nx = 20\n", false),
        ("[options]\ncompact = true\n", true),
        ("[options]\nenabled = false\n", false),
        ("[options]\nenabled = true\n", true),
        ("options = { enabled = false }\n", false),
        ("options.enabled = true\n", true),
    ] {
        std::fs::write(&path, source).unwrap();
        assert_eq!(startup_requested(&host_config).unwrap(), enabled, "{source}");
    }
    for source in ["[options]\nenabled = 'yes'\n", "options = true\n", "[[options]]\nenabled = true\n"] {
        std::fs::write(&path, source).unwrap();
        assert!(startup_requested(&host_config).is_err(), "{source}");
    }
}

#[test]
fn disabling_monitor_clears_pending_startup_and_discards_its_launch_result() {
    let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
    let (sender, result) = mpsc::channel();
    {
        let mut s = state.borrow_mut();
        s.monitors.startup_deadline = Some(Instant::now());
        s.monitors.requested = Some(test_config(&s));
        s.monitors.launch = Some(Launch {
            result,
            control: Default::default(),
            worker: None,
        });
    }
    desktop_visibility(&state, true).unwrap();
    assert!(state.borrow().monitors.requested.as_ref().unwrap().desktop_hidden);
    stop(&state);
    assert!(state.borrow().monitors.startup_deadline().is_none());
    assert!(state.borrow().monitors.requested.is_none());
    assert!(state.borrow().monitors.launch.as_ref().unwrap().control.cancelled());
    sender.send(Err("obsolete launch".into())).unwrap();
    poll(&state).unwrap();
    assert!(state.borrow().monitors.launch.is_none());
    assert!(state.borrow().monitors.process.is_none());
}

#[test]
fn cancelled_launch_failure_keeps_an_enable_requested_during_cleanup() {
    let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
    let (sender, result) = mpsc::channel();
    let control = Arc::new(LaunchControl::default());
    state.borrow_mut().monitors.launch = Some(Launch {
        result,
        control: Arc::clone(&control),
        worker: None,
    });
    stop(&state);
    let mut latest = test_config(&state.borrow());
    latest.desktop_hidden = true;
    configure_enabled(&state, latest.clone(), true).unwrap();
    assert!(Arc::ptr_eq(
        &state.borrow().monitors.launch.as_ref().unwrap().control,
        &control,
    ));
    sender.send(Err("old launch failed after cancellation".into())).unwrap();
    let mut s = state.borrow_mut();
    let wake = s.wake.clone();
    s.monitors.collect_launch(&wake).unwrap();
    assert!(s.monitors.launch.is_none());
    assert!(s.monitors.requested.as_ref() == Some(&latest));
}

#[test]
fn completed_old_launch_is_drained_before_a_fresh_enable() {
    let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
    let (sender, result) = mpsc::channel();
    let old = Arc::new(LaunchControl::default());
    state.borrow_mut().monitors.launch = Some(Launch {
        result,
        control: Arc::clone(&old),
        worker: None,
    });
    stop(&state);
    sender.send(Err("finished obsolete launch".into())).unwrap();
    let latest = test_config(&state.borrow());
    configure_enabled(&state, latest.clone(), true).unwrap();
    let manager = std::mem::take(&mut state.borrow_mut().monitors);
    assert!(!Arc::ptr_eq(&manager.launch.as_ref().unwrap().control, &old));
    assert!(manager.requested.as_ref() == Some(&latest));
    manager.shutdown();
}

#[test]
fn cancelled_launch_skips_process_creation() {
    let state = crate::pane::tests::test_state();
    let control = LaunchControl::default();
    control.cancel();
    assert!(open(test_config(&state), wake::Wake::default(), Some(&control)).unwrap().is_none());
}

fn renderer_for_test(config: Config, mode: &str) -> Process {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["pane::monitor::process::tests::shutdown_fixture_child", "--exact", "--ignored"])
        .env("LUCIDDESK_SHUTDOWN_FIXTURE", mode)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let job = own_renderer(&child).unwrap();
    let input = child.stdin.take();
    let (_, replies) = mpsc::channel();
    Process {
        child: Some(child),
        job: Some(job),
        input,
        reader: None,
        replies,
        config,
        hwnd: 0,
        devices: Default::default(),
    }
}

#[test]
fn shutdown_reaps_a_renderer_returned_after_the_worker_is_cancelled() {
    let config = test_config(&crate::pane::tests::test_state());
    let (started, pid) = mpsc::channel();
    let launch = Launch::spawn("test-monitor-launch", wake::Wake::default(), move |control, _| {
        let process = renderer_for_test(config, "eof");
        started.send(process.child.as_ref().unwrap().id()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !control.cancelled() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(control.cancelled());
        Ok(Some(process))
    }).unwrap();
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid.recv_timeout(Duration::from_secs(5)).unwrap()) };
    assert!(!handle.is_null());
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    assert_eq!(unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) }, WAIT_TIMEOUT);
    let mut manager = Manager { launch: Some(launch), ..Default::default() };
    manager.begin_shutdown();
    assert!(manager.launch.is_some());
    manager.shutdown();
    assert_eq!(unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) }, WAIT_OBJECT_0);
}

#[test]
fn shutdown_releases_a_blocked_initial_write_by_closing_the_job() {
    let config = test_config(&crate::pane::tests::test_state());
    let (writing, pid) = mpsc::channel();
    let launch = Launch::spawn("test-monitor-writer", wake::Wake::default(), move |control, _| {
        // This child stays alive without reading the pipe.
        let mut process = renderer_for_test(config, "hung");
        assert!(control.set_writer(&mut process.job));
        writing.send(process.child.as_ref().unwrap().id()).unwrap();
        let payload = vec![0; 1024 * 1024];
        let written = process.input.as_mut().unwrap().write_all(&payload);
        process.job = control.writing_to.lock().unwrap().take();
        assert!(written.is_err());
        Ok(Some(process))
    }).unwrap();
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid.recv_timeout(Duration::from_secs(5)).unwrap()) };
    assert!(!handle.is_null());
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    let manager = Manager { launch: Some(launch), ..Default::default() };
    manager.shutdown();
    assert_eq!(unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) }, WAIT_OBJECT_0);
}

#[test]
fn renderer_shutdown_waits_for_termination() {
    let mut child = Command::new("cmd.exe")
        .arg("/D").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().unwrap();
    // An open input pipe keeps the command interpreter alive until it is terminated.
    let _input = child.stdin.take().unwrap();
    finish_renderer(&mut child, None, Duration::ZERO);
    assert!(child.try_wait().unwrap().is_some());
}

#[test]
fn controller_retries_commands_after_another_window_releases_app_state() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
    let (sender, commands) = mpsc::channel();
    let controller = create_controller(&state, commands).unwrap();
    let hwnd = controller.hwnd().cast();
    let previous = desktop_toggle::hidden();
    sender
        .send(Ok(Update::DesktopVisibility(!previous)))
        .unwrap();
    let borrowed = state.borrow_mut();
    unsafe {
        SendMessageW(hwnd, wake::READY, 0, 0);
    }
    assert_eq!(
        desktop_toggle::hidden(),
        previous,
        "borrowed state must defer the queued command"
    );
    drop(borrowed);
    unsafe {
        SendMessageW(hwnd, WM_TIMER, 1, 0);
    }
    assert_eq!(desktop_toggle::hidden(), !previous);
    assert_eq!(
        unsafe { KillTimer(hwnd, 1) },
        0,
        "successful drain must remove the retry timer"
    );
    apply_update(&state, Update::DesktopVisibility(previous)).unwrap();
}

#[test]
fn visibility_only_update_does_not_apply_settings_or_start_a_monitor() {
    let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
    let id = PanelId::new(999);
    let mut panel = Panel::new(id, "Monitor", RectDip::from_bounds(0.0, 0.0, 100.0, 100.0));
    panel.set_monitor(true);
    state.borrow_mut().workspace.add_panel(panel).unwrap();
    for (index, hidden) in [true, false, true, false].into_iter().enumerate() {
        // Emulate a local move/resize after the last parent configuration.
        let rect = RectDip::from_bounds(50.0 + index as f32, 60.0, 120.0, 130.0);
        state.borrow_mut().workspace.panel_mut(id).unwrap().set_rect(rect);
        let mut wire = Vec::new();
        write_json(&mut wire, &Update::DesktopVisibility(hidden)).unwrap();
        let update = serde_json::from_slice(&wire).unwrap();
        apply_update(&state, update).unwrap();
        assert_eq!(super::super::super::desktop_toggle::hidden(), hidden);
        assert_eq!(state.borrow().workspace.panel(id).unwrap().rect(), rect,
            "visibility must preserve live geometry independently of parent config");
        assert!(state.borrow().views.is_empty(), "visibility must not create UI");
        assert!(state.borrow().store.preference("language").unwrap().is_none(),
            "visibility must not rewrite settings");
    }
    desktop_visibility(&state, true).unwrap();
    assert!(state.borrow().monitors.process.is_none(), "visibility must not spawn a process");
}

#[test]
fn monitor_controller_stays_hidden_without_activation_or_a_taskbar_window() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
    let (_sender, commands) = mpsc::channel();
    let controller = create_controller(&state, commands).unwrap();
    let hwnd = controller.hwnd().cast();
    let style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    assert_ne!(style & WS_EX_TOOLWINDOW, 0);
    assert_ne!(style & WS_EX_NOACTIVATE, 0);
    assert_eq!(style & WS_EX_APPWINDOW, 0);
    assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
    let foreground = unsafe { GetForegroundWindow() };
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetWindowPos(hwnd, HWND_TOP, 0, 0, 1, 1, SWP_SHOWWINDOW);
    }
    assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
    assert_eq!(unsafe { GetForegroundWindow() }, foreground);
    // Coalesced IPC wake-ups still reach an invisible controller.
    let wake = state.borrow().wake.clone();
    wake.bind(hwnd as isize);
    let mut message = MSG::default();
    assert_ne!(
        unsafe { PeekMessageW(&raw mut message, hwnd, wake::READY, wake::READY, PM_REMOVE) },
        0
    );
    unsafe {
        DispatchMessageW(&message);
    }
    wake.notify();
    assert_ne!(
        unsafe { PeekMessageW(&raw mut message, hwnd, wake::READY, wake::READY, PM_REMOVE) },
        0
    );
    wake.unbind();
}

fn assert_child_windows_stay_off_taskbar(pid: u32, panel: windows_sys::Win32::Foundation::HWND) {
    unsafe extern "system" fn visit(
        hwnd: windows_sys::Win32::Foundation::HWND,
        data: isize,
    ) -> i32 {
        unsafe {
            let (pid, windows) = &mut *(data as *mut (u32, Vec<(String, bool, u32)>));
            let mut owner_pid = 0;
            GetWindowThreadProcessId(hwnd, &raw mut owner_pid);
            if owner_pid == *pid {
                let mut title = [0u16; 128];
                let len =
                    GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
                windows.push((
                    String::from_utf16_lossy(&title[..len]),
                    IsWindowVisible(hwnd) != 0,
                    GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
                ));
            }
        }
        1
    }
    let mut inventory = (pid, Vec::<(String, bool, u32)>::new());
    unsafe {
        EnumWindows(Some(visit), (&raw mut inventory) as isize);
    }
    let (_, visible, style) = inventory
        .1
        .iter()
        .find(|(title, _, _)| title == "LucidDesk monitor controller")
        .expect("monitor IPC controller missing");
    assert!(!visible, "background controller became visible");
    assert_ne!(style & WS_EX_TOOLWINDOW, 0);
    assert_eq!(style & WS_EX_APPWINDOW, 0);
    let panel_style = unsafe { GetWindowLongW(panel, GWL_EXSTYLE) } as u32;
    assert_ne!(panel_style & WS_EX_TOOLWINDOW, 0);
    assert_eq!(panel_style & WS_EX_APPWINDOW, 0);
}

fn pump(state: &Rc<RefCell<PaneApp>>, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        poll(state).unwrap();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "Requires built luciddesk.exe, monitor plugin and an interactive desktop"]
fn monitor_and_host_snap_to_each_others_live_windows() {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };

    fn bounds(hwnd: HWND) -> RECT {
        let mut r = RECT::default();
        assert_ne!(unsafe { GetWindowRect(hwnd, &raw mut r) }, 0);
        r
    }
    fn propose(hwnd: HWND, message: u32, edge: usize, rect: &mut RECT) {
        let mut handled = 0;
        assert_ne!(unsafe {
            SendMessageTimeoutW(hwnd, message, edge, (&raw mut *rect) as isize,
                SMTO_ABORTIFHUNG, 3000, &raw mut handled)
        }, 0);
        assert_eq!(handled, 1);
    }
    fn move_near(source: HWND, target: HWND, gap: i32) -> i32 {
        let peer = bounds(target);
        let x = peer.right + gap + 3;
        let y = peer.top + 40;
        let mut r = RECT { left: x, right: x + 100, top: y, bottom: y + 80 };
        propose(source, WM_MOVING, 0, &mut r);
        assert_eq!(r.right - r.left, 100);
        r.left - peer.right
    }
    fn wait_for(state: &Rc<RefCell<PaneApp>>, mut ready: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready() {
            assert!(Instant::now() < deadline, "monitor update timed out");
            pump(state, 20);
        }
    }

    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
    let mut config = test_config(&state.borrow());
    config.panel.set_rect(RectDip::from_bounds(140.0, 140.0, 320.0, 280.0));
    configure_enabled(&state, config, false).unwrap();
    wait_for(&state, || !state.borrow().monitors.windows().is_empty());
    let monitor = state.borrow().monitors.windows()[0];
    // The host panel appears after child startup and has the same logical ID.
    let id = PanelId::new(1);
    state.borrow_mut().workspace.panel_mut(id).unwrap()
        .set_rect(RectDip::from_bounds(120.0, 120.0, 240.0, 200.0));
    create_view(&state, id).unwrap();
    let host = state.borrow().views[0].window.hwnd().cast();
    let gap = snap::gap_px();
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    assert_ne!(unsafe {
        GetMonitorInfoW(MonitorFromWindow(monitor, MONITOR_DEFAULTTONEAREST), &raw mut info)
    }, 0);
    let x = info.rcWork.left + gap;
    let y = info.rcWork.top + gap;
    let mut corner = RECT { left: x + 3, right: x + 103, top: y + 3, bottom: y + 83 };
    propose(monitor, WM_MOVING, 0, &mut corner);
    assert_eq!((corner.left, corner.top), (x, y));
    wait_for(&state, || move_near(monitor, host, gap) == gap);
    assert_eq!(move_near(host, monitor, gap), gap);
    let captures = PEER_CAPTURES.get();
    for _ in 0..1000 {
        poll(&state).unwrap();
    }
    assert_eq!(PEER_CAPTURES.get(), captures, "idle polls rebuilt the peer list");
    for (source, target) in [(monitor, host), (host, monitor)] {
        let peer = bounds(target);
        let mut r = RECT {
            left: peer.right + gap, right: peer.right + gap + 160,
            top: peer.top + 3, bottom: peer.bottom,
        };
        propose(source, WM_SIZING, WMSZ_TOP as usize, &mut r);
        assert_eq!((r.top, r.bottom), (peer.top, peer.bottom));
    }

    // A move or hide must take effect without resending peer geometry.
    unsafe { SetWindowPos(host, std::ptr::null_mut(), 160, 160, 0, 0,
        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
    assert_eq!(move_near(monitor, host, gap), gap);
    unsafe { ShowWindow(host, SW_HIDE); }
    assert_eq!(move_near(monitor, host, gap), gap + 3);
    unsafe { ShowWindow(host, SW_SHOWNOACTIVATE); }

    let original = snap::gap();
    let changed = if original == 23 { 8 } else { 23 };
    snap::save_gap(&state.borrow().store, changed).unwrap();
    wait_for(&state, || move_near(monitor, host, changed as i32) == changed as i32);
    handle(&state, id, Event::ToggleSnap).unwrap();
    wait_for(&state, || move_near(monitor, host, changed as i32) == changed as i32 + 3);
    assert_eq!(move_near(host, monitor, changed as i32), changed as i32 + 3);
    assert_eq!(PEER_CAPTURES.get(), captures, "settings rebuilt the peer list");
    snap::save_gap(&state.borrow().store, original).unwrap();
    handle(&state, id, Event::ToggleSnap).unwrap();

    // Replace the host between polls. The count stays the same but the HWND changes.
    let old = state.borrow_mut().views.remove(0);
    window::prepare_close(host);
    let replacement = PanelId::new(2);
    state.borrow_mut().workspace.panel_mut(replacement).unwrap()
        .set_rect(RectDip::from_bounds(220.0, 180.0, 280.0, 220.0));
    create_view(&state, replacement).unwrap();
    let new_host = state.borrow().views[0].window.hwnd().cast();
    drop(old);
    wait_for(&state, || move_near(monitor, new_host, gap) == gap);
    assert_eq!(PEER_CAPTURES.get(), captures + 1);

    let removed = state.borrow_mut().views.remove(0);
    window::prepare_close(new_host);
    drop(removed);
    poll(&state).unwrap();
    assert!(state.borrow().monitors.process.as_ref().unwrap().config.snap_peers.panes.is_empty());
    assert_eq!(PEER_CAPTURES.get(), captures + 2);
}

fn measure(cycle: usize, phase: &str, process: windows_sys::Win32::Foundation::HANDLE) {
    unsafe {
        let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
        memory.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        assert_ne!(
            GetProcessMemoryInfo(process, (&raw mut memory).cast(), memory.cb),
            0
        );
        let mut handles = 0;
        assert_ne!(GetProcessHandleCount(process, &mut handles), 0);
        println!(
            "cycle={cycle} phase={phase} private_kib={} working_kib={} handles={} gdi={} user={}",
            memory.PrivateUsage / 1024,
            memory.WorkingSetSize / 1024,
            handles,
            GetGuiResources(process, GR_GDIOBJECTS),
            GetGuiResources(process, GR_USEROBJECTS)
        );
    }
}
#[test]
#[ignore = "Real monitor child, interactive desktop, built luciddesk.exe and diagnostic plugin required"]
fn isolated_monitor_closes_process_and_keeps_host_sampling_empty() {
    let _sta = crate::pane::test_support::apartment();
    assert!(super::super::available());
    let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
    state.borrow_mut().monitor_child = false;
    let directory = tempfile::tempdir().unwrap();
    {
        let mut s = state.borrow_mut();
        s.store = WorkspaceStore::open(&directory.path().join("workspace.db")).unwrap();
        let workspace = s.workspace.clone();
        s.store.save_workspace(&workspace).unwrap();
        crate::plugins::initialize(&s.store).unwrap();
    }
    let database_before = std::fs::read(directory.path().join("workspace.db")).unwrap();
    let workspace_before = state.borrow().workspace.clone();
    let stored_before = state.borrow().store.load_workspace().unwrap();
    // Warm ordinary host rendering and plugin settings before the first monitor ever opens.
    create_view(&state, PanelId::new(1)).unwrap();
    crate::plugins::request(
        super::super::PLUGIN_ID,
        serde_json::json!({"op":"settings"}),
    )
    .unwrap();
    pump(&state, 500);
    let host = unsafe { GetCurrentProcess() };
    measure(0, "before", host);
    let cycles: usize = std::env::var("LUCIDDESK_MEMORY_CYCLES")
        .ok()
        .map(|s| s.parse().unwrap())
        .unwrap_or(10);
    let first: u64 = std::env::var("LUCIDDESK_MEMORY_FIRST_MS")
        .ok()
        .map(|s| s.parse().unwrap())
        .unwrap_or(63000);
    let id = PanelId::new(0);
    let options = Preferences { enabled: true, ..Preferences::load().unwrap() };
    handle(&state, id, Event::MonitorOptions(options)).unwrap();
    for cycle in 1..=cycles {
        if cycle != 1 {
            handle(&state, id, Event::MonitorOptions(Preferences::default())).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while state.borrow().monitors.process.as_ref().unwrap().hwnd == 0 {
            assert!(Instant::now() < deadline, "Child startup timed out");
            pump(&state, 20);
        }
        let (pid, hwnd) = {
            let s = state.borrow();
            let p = &s.monitors.process.as_ref().unwrap();
            (p.child.as_ref().unwrap().id(), p.hwnd)
        };
        let child = unsafe {
            OpenProcess(
                PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        assert!(!child.is_null());
        assert_child_windows_stay_off_taskbar(pid, hwnd as _);
        pump(&state, if cycle == 1 { first } else { 2200 });
        assert!(state.borrow().views.iter().all(|v| v.id != id));
        let diagnostics = crate::plugins::request(
            super::super::PLUGIN_ID,
            serde_json::json!({"op":"diagnostics"}),
        )
        .unwrap();
        assert_eq!(diagnostics["clients"], 0);
        assert_eq!(diagnostics["drawings"], 0);
        assert_eq!(diagnostics["service"], false);
        measure(cycle, "open-host", host);
        measure(cycle, "open-child", child);
        if cycle == 1 {
            handle(
                &state,
                id,
                Event::MonitorOptions(Preferences {
                    compact: true,
                    ..Default::default()
                }),
            )
            .unwrap();
            pump(&state, 500);
            assert!(
                (state
                    .borrow()
                    .monitors
                    .process
                    .as_ref()
                    .unwrap()
                    .config
                    .panel
                    .rect()
                    .width
                    - 320.0)
                    .abs()
                    < 1.0,
                "Compact layout was not returned to host"
            );
        }
        if cycle % 2 == 1 {
            unsafe {
                PostMessageW(hwnd as _, WM_CLOSE, 0, 0);
            }
        } else {
            handle(
                &state,
                id,
                Event::MonitorOptions(Preferences {
                    enabled: false,
                    ..Default::default()
                }),
            )
            .unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        while state.borrow().monitors.process.is_some() {
            assert!(Instant::now() < deadline, "Child close timed out");
            pump(&state, 20);
        }
        assert_eq!(unsafe { WaitForSingleObject(child, 5000) }, 0);
        let mut code = 0;
        unsafe {
            GetExitCodeProcess(child, &mut code);
            CloseHandle(child);
        }
        assert_eq!(code, 0, "Child must exit normally");
        assert_eq!(unsafe { IsWindow(hwnd as _) }, 0);
        assert!(!Preferences::load().unwrap().enabled);
        pump(&state, 300);
        measure(cycle, "closed", host);
    }
    // The settings plugin switch stops the real child without changing panel preferences.
    handle(&state, id, Event::MonitorOptions(Preferences::default())).unwrap();
    pump(&state, 1500);
    let pid = state.borrow().monitors.process.as_ref().unwrap().child.as_ref().unwrap().id();
    let child = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };

    crate::pane::settings::plugin_page::set_enabled(&state, super::super::PLUGIN_ID, false)
        .unwrap();
    assert_eq!(unsafe { WaitForSingleObject(child, 5000) }, 0);
    let mut code = 1;
    unsafe {
        GetExitCodeProcess(child, &mut code);
        CloseHandle(child);
    }
    assert_eq!(code, 0);
    assert!(!super::super::available());
    assert!(state.borrow().monitors.process.is_none());
    assert_eq!(state.borrow().workspace, workspace_before);
    let saved_config =
        std::fs::read(directory.path().join("plugins/system-monitor/config.toml")).unwrap();
    configure(&state).unwrap();
    assert!(state.borrow().monitors.process.is_none());
    crate::pane::settings::plugin_page::set_enabled(&state, super::super::PLUGIN_ID, true).unwrap();
    pump(&state, 1500);
    assert_ne!(state.borrow().monitors.process.as_ref().unwrap().hwnd, 0);
    assert!(Preferences::load().unwrap().enabled);
    assert_eq!(
        std::fs::read(directory.path().join("plugins/system-monitor/config.toml")).unwrap(),
        saved_config
    );
    assert_ne!(
        state.borrow().monitors.process.as_ref().unwrap().child.as_ref().unwrap().id(),
        pid
    );
    state.borrow_mut().monitors = Manager::default();
    // Host shutdown (dropping its pipe) must also exit a still-visible child normally.
    handle(&state, id, Event::MonitorOptions(Preferences::default())).unwrap();
    pump(&state, 1500);
    let pid = state.borrow().monitors.process.as_ref().unwrap().child.as_ref().unwrap().id();
    let child = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };
    state.borrow_mut().monitors = Manager::default();
    assert_eq!(unsafe { WaitForSingleObject(child, 5000) }, 0);
    let mut code = 0;
    unsafe {
        GetExitCodeProcess(child, &mut code);
        CloseHandle(child);
    }
    assert_eq!(code, 0);
    // A broken child protocol disables only this panel, retaining the saved configuration.
    handle(&state, id, Event::MonitorOptions(Preferences::default())).unwrap();
    pump(&state, 1500);
    {
        let mut s = state.borrow_mut();
        let process = s.monitors.process.as_mut().unwrap();
        writeln!(process.input.as_mut().unwrap(), "invalid configuration").unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while state.borrow().monitors.process.is_some() {
        assert!(Instant::now() < deadline);
        pump(&state, 20);
    }
    assert_eq!(state.borrow().workspace, workspace_before);
    assert!(!Preferences::load().unwrap().enabled);
    // Re-enabling after the failure starts a fresh, usable process.
    handle(&state, id, Event::MonitorOptions(Preferences::default())).unwrap();
    pump(&state, 1500);
    assert_ne!(state.borrow().monitors.process.as_ref().unwrap().hwnd, 0);
    state.borrow_mut().monitors = Manager::default();
    assert_eq!(state.borrow().workspace, workspace_before);
    assert_eq!(
        state.borrow().store.load_workspace().unwrap(),
        stored_before
    );
    assert_eq!(
        std::fs::read(directory.path().join("workspace.db")).unwrap(),
        database_before
    );
    assert!(
        directory
            .path()
            .join("plugins/system-monitor/config.toml")
            .exists()
    );
}

#[test]
#[ignore = "Owned subprocess entry point for shutdown regression"]
fn shutdown_fixture_child() {
    match std::env::var("LUCIDDESK_SHUTDOWN_FIXTURE").as_deref() {
        Ok("hung") => std::thread::sleep(Duration::from_secs(60)),
        Ok("eof") => { let mut s = String::new(); let _ = std::io::stdin().read_line(&mut s); }
        _ => {}
    }
}

#[test]
fn renderer_cleanup_is_async_and_bounds_hung_children() {
    let config = test_config(&crate::pane::tests::test_state());
    let wake = wake::Wake::default();
    for mode in ["eof", "hung"] {
        let process = renderer_for_test(config.clone(), mode);
        let pid = process.child.as_ref().unwrap().id();
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        assert!(!handle.is_null());
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        let mut manager = Manager { process: Some(process), ..Default::default() };
        let started = Instant::now();
        manager.stop(&wake).unwrap();
        assert!(started.elapsed() < Duration::from_millis(250), "UI thread must not wait for child exit");
        manager.shutdown();
        assert_eq!(unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) }, WAIT_OBJECT_0);
        let mut code = 0;
        unsafe { assert_ne!(GetExitCodeProcess(handle.as_raw_handle(), &raw mut code), 0); }
        if mode == "eof" { assert_eq!(code, 0, "normal EOF must remain graceful"); }
        else { assert_ne!(code, 0, "hung renderer must be stopped"); }
    }
}
