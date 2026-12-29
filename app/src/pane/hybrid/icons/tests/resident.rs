//! Compare private residency and redraw times in a fresh process for each run.
use super::super::icon_source_size;
use crate::pane::{
    tests::{test_model, test_state},
    *,
};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn pump(ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn snapshot(stage: &str) {
    pump(150);
    let memory = test_support::ProcessResources::current();
    let resident = memory.private_working_set.map_or_else(
        || "unavailable".to_string(),
        |bytes| (bytes / 1024).to_string(),
    );
    eprintln!(
        "RES {stage} private_ws_kib={resident} total_ws_kib={} private_commit_kib={}",
        memory.working_set / 1024,
        memory.private / 1024
    );
}

fn paint(window: &windows_window::Window) {
    let hwnd = window.hwnd().cast();
    unsafe {
        InvalidateRect(hwnd, std::ptr::null(), 0);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
    }
}

fn fixture(id: usize, edge: u32) -> Item {
    Item {
        identity: ShellIdentity::Namespace {
            parsing_name: format!("test:{id}"),
        },
        label: format!("Icon {id}"),
        image: Some(Arc::new(assets::Pixels {
            width: edge,
            height: edge,
            data: vec![u8::try_from(id + 1).unwrap(); (edge * edge * 4) as usize],
        })),
        details: ItemDetails::default(),
    }
}

#[test]
#[ignore = "Run alone on an isolated native desktop to measure resident memory"]
fn resident_memory_stages() {
    snapshot("start");
    let apartment = test_support::apartment();
    let state = test_state();
    snapshot("state");
    let device = native_graphics::gpu_device().unwrap();
    snapshot("device");
    let _ = label::layout_scaled("Resident", 88, 96, 2, 1.0);
    snapshot("text");
    let mut views = Vec::new();
    for i in 0..10 {
        let model = Rc::new(RefCell::new(test_model(&format!("Panel {i}"))));
        let window = window::create(
            RectDip::from_bounds(40.0, 40.0, 464.0, 280.0),
            model.clone(),
            |_| false,
        )
        .unwrap();
        unsafe {
            ShowWindow(window.hwnd().cast(), SW_SHOWNOACTIVATE);
        }
        paint(&window);
        views.push((window, model));
        if i == 0 {
            snapshot("one");
        }
    }
    snapshot("ten");
    let dpi = unsafe { GetDpiForWindow(views[0].0.hwnd().cast()) };
    assert!(dpi > 0);
    let edge = if std::env::var_os("LUCIDDESK_PROBE_LEGACY").is_some() {
        assets::icon_resolution(64.0 * dpi as f32 / 96.0).max(128) as u32
    } else {
        icon_source_size(&state, dpi)
    };
    eprintln!(
        "dpi={dpi} edge={edge} sources_kib={}",
        120 * edge * edge * 4 / 1024
    );
    for (index, (_, model)) in views.iter().enumerate() {
        model
            .borrow_mut()
            .replace_items((0..12).map(|i| fixture(index * 12 + i, edge)).collect());
    }
    snapshot("sources");
    for stage in ["painted", "repainted"] {
        let started = Instant::now();
        for (window, _) in &views {
            paint(window);
        }
        eprintln!("{stage}_us={}", started.elapsed().as_micros());
        snapshot(stage);
    }
    menu_idle::request_trim();
    pump(8250);
    snapshot("idle");
    for (window, model) in &views {
        model.borrow_mut().replace_items(Vec::new());
        paint(window);
    }
    snapshot("empty");
    drop(views);
    drop(state);
    snapshot("closed");
    drop(device);
    drop(apartment);
    snapshot("released");
}
