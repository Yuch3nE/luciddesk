//! Shared initial placement, caption and resize hit testing for settings windows.
use super::*;
use crate::pane::window::common;
use luciddesk_ui::control_style;
use luciddesk_window::PlacementScreen;
use windows_sys::Win32::Foundation::{HWND, RECT};

const SETTINGS_FRAME: usize = 0x4c505346;
pub(super) const DEFAULT_WIDTH: i32 = 900;

pub(super) fn opening_screen(source: Option<HWND>) -> Option<PlacementScreen> {
    source.and_then(|hwnd| PlacementScreen::for_window(hwnd as isize))
        .or_else(PlacementScreen::at_cursor)
}

pub(super) fn centered_bounds(screen: PlacementScreen, size: (i32, i32)) -> RECT {
    let pixels = |dip: i32| (dip as f32 * screen.scale()).round() as i32;
    screen.centered(pixels(size.0), pixels(size.1))
}

pub(super) fn center_settings(hwnd: HWND, screen: Option<PlacementScreen>, size: (i32, i32)) {
    let Some(screen) = screen.or_else(|| PlacementScreen::for_window(hwnd as isize)) else {
        return;
    };
    let bounds = centered_bounds(screen, size);
    if common::dpi(hwnd) != screen.dpi {
        // Moving the hidden window across DPIs can synchronously apply the
        // WM_DPICHANGED suggested rectangle. Finish centering on the new DPI.
        common::position(hwnd, &bounds, 0);
    }
    common::position(hwnd, &bounds, SWP_FRAMECHANGED);
}

pub(super) fn activate_existing(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
    }
}

pub(super) fn install_settings_frame(hwnd: HWND) -> Result<(), String> {
    wake::protect_dispatch(hwnd as isize)?;
    crate::app_icon::apply(hwnd)?;
    unsafe {
        if windows_sys::Win32::UI::Shell::SetWindowSubclass(
            hwnd, Some(frame_proc), SETTINGS_FRAME, 0,
        ) == 0 {
            return Err(crate::i18n::text("ui-could-not-initialize-settings-window-frame").into());
        }
        luciddesk_window::visibility::prepare_canvas(hwnd);
    }
    Ok(())
}

pub(super) fn window_command(hwnd: HWND, command: u32) {
    unsafe {
        let command = if command == SC_MAXIMIZE && IsZoomed(hwnd) != 0 {
            SC_RESTORE
        } else {
            command
        };
        PostMessageW(hwnd, WM_SYSCOMMAND, command as usize, 0);
    }
}

pub(super) const TITLE_HEIGHT: f32 = control_style::CAPTION_HEIGHT;
const CAPTION_BUTTONS_WIDTH: f32 = 3.0 * control_style::CAPTION_BUTTON_WIDTH;
pub(super) fn frame_hit(x: f32, y: f32, width: f32, height: f32, maximized: bool) -> u32 {
    if !maximized {
        let (left, right, top, bottom) = (x < 6.0, x >= width - 6.0, y < 6.0, y >= height - 6.0);
        match (left, right, top, bottom) {
            (true, _, true, _) => return HTTOPLEFT,
            (_, true, true, _) => return HTTOPRIGHT,
            (true, _, _, true) => return HTBOTTOMLEFT,
            (_, true, _, true) => return HTBOTTOMRIGHT,
            (true, _, _, _) => return HTLEFT,
            (_, true, _, _) => return HTRIGHT,
            (_, _, true, _) => return HTTOP,
            (_, _, _, true) => return HTBOTTOM,
            _ => {}
        }
    }
    if y < TITLE_HEIGHT && x < width - CAPTION_BUTTONS_WIDTH {
        HTCAPTION
    } else {
        HTCLIENT
    }
}
pub(super) fn with_titlebar(scene: Scene, width: f32, maximized: bool) -> Scene {
    with_named_titlebar(scene, width, maximized, crate::i18n::text("ui-luciddesk-settings"), Tokens::NAV_LEADING)
}

pub(super) fn frame_radius(maximized: bool) -> Option<f32> {
    (!maximized).then_some(control_style::WINDOW_RADIUS)
}

pub(super) fn with_named_titlebar(
    mut scene: Scene, width: f32, maximized: bool, title: &str, icon_left: f32,
) -> Scene {
    scene.window_border_radius = frame_radius(maximized);
    if let Some(viewport) = &mut scene.navigation_viewport {
        viewport.top += TITLE_HEIGHT;
        viewport.bottom += TITLE_HEIGHT;
    }
    if let Some(r) = &mut scene.app_icon {
        r.top += TITLE_HEIGHT;
        r.bottom += TITLE_HEIGHT;
    }
    for (r, _, _) in &mut scene.text {
        r.top += TITLE_HEIGHT;
        r.bottom += TITLE_HEIGHT;
    }
    if let Some((bounds, _)) = &mut scene.footer_status {
        bounds.top += TITLE_HEIGHT;
        bounds.bottom += TITLE_HEIGHT;
    }
    for r in scene.cards.iter_mut().chain(&mut scene.separators)
        .chain(&mut scene.navigation_divider)
        .chain(scene.segment_tracks.iter_mut().map(|track| &mut track.bounds))
        .chain(scene.status_pills.iter_mut().map(|(bounds, _)| bounds))
        .chain(scene.hero_banner.iter_mut())
        .chain(scene.icon_badges.iter_mut().map(|(bounds, _, _)| bounds))
        .chain(scene.meta_pills.iter_mut().map(|(bounds, _)| bounds))
        .chain(&mut scene.specimen_boxes)
        .chain(scene.section_headers.iter_mut().map(|header| &mut header.bounds))
        .chain(scene.destination_changes.iter_mut().map(|change| &mut change.bounds))
        .chain(scene.rule_rows.iter_mut().map(|row| &mut row.bounds))
        .chain(scene.rule_transitions.iter_mut().map(|transition| &mut transition.row.bounds))
        .chain(scene.disclosure_clips.iter_mut().map(|clip| &mut clip.bounds))
        .chain(scene.activity.iter_mut())
    {
        r.top += TITLE_HEIGHT;
        r.bottom += TITLE_HEIGHT;
    }
    for (r, _) in &mut scene.previews {
        r.top += TITLE_HEIGHT;
        r.bottom += TITLE_HEIGHT;
    }
    for c in &mut scene.controls {
        c.bounds.top += TITLE_HEIGHT;
        c.bounds.bottom += TITLE_HEIGHT;
    }
    scene.caption_icon = Some(Rect::from_xywh(icon_left, (TITLE_HEIGHT - 18.0) * 0.5, 18.0, 18.0));
    let title_left = icon_left + 28.0;
    scene.text(
        // Keep localized titles clear of the caption buttons.
        Rect::from_xywh(title_left, 0.0, (width - title_left - CAPTION_BUTTONS_WIDTH - 16.0).max(1.0), TITLE_HEIGHT),
        title,
        Tokens::CAPTION_TEXT,
    );
    for (i, (glyph, command)) in [
        (crate::i18n::text("ui-minimize"), SC_MINIMIZE),
        (
            if maximized {
                crate::i18n::text("ui-restore")
            } else {
                crate::i18n::text("ui-maximize")
            },
            if maximized { SC_RESTORE } else { SC_MAXIMIZE },
        ),
        (crate::i18n::text("ui-close"), SC_CLOSE),
    ]
    .iter()
    .enumerate()
    {
        scene.control(
            ControlKind::Caption,
            Rect::from_xywh(
                width - CAPTION_BUTTONS_WIDTH + i as f32 * control_style::CAPTION_BUTTON_WIDTH,
                0.0, control_style::CAPTION_BUTTON_WIDTH, TITLE_HEIGHT,
            ),
            glyph,
            Action::Window(*command),
            false,
        );
    }
    scene
}

// Windows may calculate the frame synchronously while the main handler is
// detached. Keep the client-area decision independent of application state.
pub(super) unsafe extern "system" fn frame_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    _: usize,
) -> isize {
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    // The organizer has its own size constraints and DPI handling.
    if id == SETTINGS_FRAME && matches!(msg, WM_NCHITTEST | WM_GETMINMAXINFO | WM_DPICHANGED) {
        let scale = common::scale(hwnd);
        if msg == WM_NCHITTEST {
            let mut point = common::point(lp);
            let bounds = common::client(hwnd);
            unsafe { ScreenToClient(hwnd, &raw mut point); }
            return frame_hit(
                point.x as f32 / scale,
                point.y as f32 / scale,
                bounds.right as f32 / scale,
                bounds.bottom as f32 / scale,
                unsafe { IsZoomed(hwnd) } != 0,
            ) as isize;
        }
        if msg == WM_GETMINMAXINFO {
            unsafe {
                let info = &mut *(lp as *mut MINMAXINFO);
                info.ptMinTrackSize.x = (800.0 * scale) as i32;
                info.ptMinTrackSize.y = (MIN_HEIGHT * scale) as i32;
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut metrics = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(monitor, &raw mut metrics) != 0 {
                    info.ptMinTrackSize.x = info
                        .ptMinTrackSize
                        .x
                        .min(metrics.rcWork.right - metrics.rcWork.left);
                    info.ptMinTrackSize.y = info
                        .ptMinTrackSize
                        .y
                        .min(metrics.rcWork.bottom - metrics.rcWork.top);
                    info.ptMaxPosition.x = metrics.rcWork.left - metrics.rcMonitor.left;
                    info.ptMaxPosition.y = metrics.rcWork.top - metrics.rcMonitor.top;
                    info.ptMaxSize.x = metrics.rcWork.right - metrics.rcWork.left;
                    info.ptMaxSize.y = metrics.rcWork.bottom - metrics.rcWork.top;
                }
            }
            return 0;
        }
        if msg == WM_DPICHANGED {
            let _ = crate::app_icon::apply(hwnd);
            if lp != 0 { common::position(hwnd, unsafe { &*(lp as *const RECT) }, 0); }
            return 0;
        }
    }
    if msg == WM_CTLCOLOREDIT
        && let Some(brush) = classification::input_colors(wp as HDC, lp as _)
    {
        return brush;
    }
    // Destruction may be nested inside WM_CLOSE while windows-window has
    // detached its callback. Closing settings must never post WM_QUIT.
    if msg == WM_DESTROY {
        return 0;
    }
    if msg == WM_NCCALCSIZE || msg == WM_NCPAINT {
        return 0;
    }
    if msg == WM_NCACTIVATE {
        return 1;
    }
    if msg == WM_NCDESTROY {
        unsafe {
            RemoveWindowSubclass(hwnd, Some(frame_proc), id);
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}
