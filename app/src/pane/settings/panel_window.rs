//! Transient per-panel settings window. Closes as soon as it loses focus.
use super::*;
use crate::pane::window::common;
use std::ffi::c_void;
use windows_sys::Win32::{
    Foundation::POINT,
    UI::{
        Controls::WM_MOUSELEAVE,
        WindowsAndMessaging::{
            DestroyWindow, GetCursorPos, GetSystemMetrics, HWND_TOPMOST, SWP_SHOWWINDOW,
            SystemParametersInfoW, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND,
            WM_KEYDOWN, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCPAINT, WM_PAINT,
            WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            SetForegroundWindow, SetWindowPos,
        },
    },
};

const WIDTH: i32 = 720;
const HEIGHT: i32 = 600;
const RADIUS: f32 = 12.0;

thread_local! {
    static PANEL_WINDOW: RefCell<Option<crate::window_visibility::HiddenWindow>> = const { RefCell::new(None) };
}

pub(in crate::pane) fn show(
    state: &Rc<RefCell<PaneApp>>,
    target: PanelId,
) -> Result<(), String> {
    let (owner, title) = {
        let app = state.borrow();
        let panel = app
            .workspace
            .panel(target)
            .ok_or_else(|| "panel not found".to_string())?;
        let owner = app
            .views
            .iter()
            .find(|view| view.id == target || view.model.borrow().active_tab == target)
            .or_else(|| app.views.first())
            .map(|view| view.window.hwnd().cast())
            .unwrap_or(std::ptr::null_mut());
        let title = format!("{} - {}", crate::i18n::text("ui-panel-settings"), panel.title());
        (owner, title)
    };
    let previous = PANEL_WINDOW.with(|slot| slot.borrow_mut().take());
    drop(previous);

    let weak = Rc::downgrade(state);
    let painter = Painter::new().map_err(|e| e.to_string())?;
    let mut surface: Option<composition::Surface> = None;
    let mut recovery = composition::PaintRecovery::default();
    let mut hover = None;

    let window = crate::window_visibility::HiddenWindow::create(
        &title,
        (WIDTH, HEIGHT),
        WS_POPUP,
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
        owner,
        move |hwnd, msg, wp, lp| {
            if msg == WM_NCCALCSIZE || msg == WM_NCPAINT {
                return Some(0);
            }
            if matches!(msg, WM_NCACTIVATE | WM_ERASEBKGND) {
                return Some(1);
            }
            match msg {
                WM_ACTIVATE => {
                    if wp & 0xffff == WA_INACTIVE as usize {
                        unsafe { DestroyWindow(hwnd) };
                    }
                    return Some(0);
                }
                WM_CLOSE => {
                    unsafe { DestroyWindow(hwnd) };
                    return Some(0);
                }
                WM_DESTROY => return Some(0),
                WM_KEYDOWN if wp == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE as usize => {
                    unsafe { DestroyWindow(hwnd) };
                    return Some(0);
                }
                _ => {}
            }
            let Some(state) = weak.upgrade() else {
                return Some(0);
            };
            let scale = common::scale(hwnd);
            match msg {
                WM_PAINT => {
                    let (scene, dark) = {
                        let app = state.borrow();
                        (build_scene(&app, target, WIDTH as f32, HEIGHT as f32), scene_dark(&app, target))
                    };
                    if let Some(scene) = scene {
                        let bounds = common::client(hwnd);
                        unsafe {
                            let mut ps = windows_sys::Win32::Graphics::Gdi::PAINTSTRUCT::default();
                            windows_sys::Win32::Graphics::Gdi::BeginPaint(hwnd, &raw mut ps);
                            windows_sys::Win32::Graphics::Gdi::EndPaint(hwnd, &raw const ps);
                        }
                        if bounds.right > 0 && bounds.bottom > 0 {
                            let _ = recovery.paint(hwnd, &mut surface, "pane.panel-settings", |surface| -> windows::core::Result<bool> {
                                if surface.is_none() {
                                    *surface = Some(composition::Surface::new_settings(windows::Win32::Foundation::HWND(hwnd))?);
                                }
                                let surface = surface.as_mut().unwrap();
                                surface.theme(windows::Win32::Foundation::HWND(hwnd), dark);
                                surface.material(windows::Win32::Foundation::HWND(hwnd), scene.material)?;
                                let Some(target) = surface.try_begin_settings_frame(
                                    bounds.right as u32,
                                    bounds.bottom as u32,
                                    scene.window_border_radius,
                                    scale,
                                )? else { return Ok(false); };
                                let toggles = std::collections::HashMap::new();
                                painter.paint_animated(
                                    &target,
                                    &scene,
                                    WIDTH as f32,
                                    HEIGHT as f32,
                                    scale,
                                    dark,
                                    surface.native,
                                    hover,
                                    None,
                                    &toggles,
                                    &motions::MotionFrame::default(),
                                    surface.has_composition_clip(),
                                )?;
                                surface.end_frame()?;
                                Ok(true)
                            });
                        }
                    }
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_MOUSELEAVE => {
                    let hit = if msg == WM_MOUSELEAVE {
                        None
                    } else {
                        let point = common::point(lp);
                        let x = point.x as f32 / scale;
                        let y = point.y as f32 / scale;
                        let scene = {
                            let app = state.borrow();
                            build_scene(&app, target, WIDTH as f32, HEIGHT as f32)
                        };
                        scene.and_then(|scene| {
                            scene.controls.iter().position(|c| c.enabled && contains(&c.bounds, x, y))
                        })
                    };
                    if hit != hover {
                        hover = hit;
                        common::invalidate(hwnd);
                    }
                    if msg == WM_LBUTTONDOWN {
                        unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd); }
                    }
                }
                _ => {}
            }
            Some(0)
        },
    )
    .map_err(|e| e.to_string())?;
    let hwnd = window.hwnd();
    PANEL_WINDOW.with(|slot| *slot.borrow_mut() = Some(window));

    let scale = common::scale(hwnd);
    let (x, y) = placement(scale);
    unsafe {
        SetWindowPos(hwnd, HWND_TOPMOST, x, y,
            (WIDTH as f32 * scale).round() as i32,
            (HEIGHT as f32 * scale).round() as i32,
            SWP_SHOWWINDOW);
        SetForegroundWindow(hwnd);
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
        common::invalidate(hwnd);
    }
    Ok(())
}

fn scene_dark(app: &PaneApp, target: PanelId) -> bool {
    let panel = app.workspace.panel(target);
    let theme = panel
        .map(|p| p.theme())
        .or_else(|| app.workspace.appearance().map(|a| a.0))
        .unwrap_or(PanelTheme::System);
    theme::is_dark(theme)
}

fn build_scene(app: &PaneApp, target: PanelId, width: f32, height: f32) -> Option<Scene> {
    let panel = app.workspace.panel(target)?;
    let material = app
        .workspace
        .appearance()
        .map(|a| appearance::settings_backdrop(a.1, scene_dark(app, target)))
        .unwrap_or(Backdrop::Mica);
    let mut s = Scene::empty(material, 24.0, 0.0);
    s.window_border_radius = Some(RADIUS);
    s.text(
        Rect::from_xywh(24.0, 20.0, width - 48.0, 36.0),
        crate::i18n::text("ui-panel-settings"),
        3,
    );
    let mut form = SettingsForm::new(&mut s, width, "");
    form.section(panel.title());
    s.viewport = Some(Rect::from_xywh(24.0, 68.0, width - 48.0, height - 92.0));
    s.scroll_max = 0.0;
    Some(s)
}

fn placement(scale: f32) -> (i32, i32) {
    let mut cursor = POINT::default();
    let mut work = windows_sys::Win32::Foundation::RECT::default();
    unsafe {
        GetCursorPos(&raw mut cursor);
        if SystemParametersInfoW(0x0030, 0, &raw mut work as *mut c_void, 0) == 0 {
            work = windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(0),
                bottom: GetSystemMetrics(1),
            };
        }
    }
    let w = (WIDTH as f32 * scale).round() as i32;
    let h = (HEIGHT as f32 * scale).round() as i32;
    let mut x = cursor.x + 12;
    let mut y = cursor.y + 12;
    if x + w > work.right { x = cursor.x - w - 12; }
    if y + h > work.bottom { y = cursor.y - h - 12; }
    x = x.clamp(work.left, (work.right - w).max(work.left));
    y = y.clamp(work.top, (work.bottom - h).max(work.top));
    (x, y)
}