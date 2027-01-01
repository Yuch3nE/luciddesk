//! One immutable command tree per root flyout. A submenu borrows its branch
//! through the parent level for as long as its native window is alive.
use super::{
    ActionBar, Anchor, Entry, FlyoutMaterial, Placement, RowMetrics, file_menu_origin,
    flyout_pixel_size, standard_menu_origin, submenu_origin, tray_menu_origin,
};
use luciddesk_window::visibility::HiddenWindow;
use crate::{
    pane::{
        dropdown,
        render::{FlyoutLayout, FlyoutRenderer},
    },
};
use luciddesk_core::PanelTheme;
use luciddesk_ui::controls::motion::ScalarMotion;
use luciddesk_window::{PlacementScreen, composition::FirstFrame};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    UI::{
        Input::KeyboardAndMouse::EnableWindow,
        WindowsAndMessaging::{
            KillTimer, PostMessageW, SendMessageW, SetTimer, USER_TIMER_MINIMUM, WM_APP,
            WM_CANCELMODE,
        },
    },
};

mod tracking;
mod window;

pub(super) const POPUP_OPACITY: u32 = WM_APP + 104;
const POPUP_SHOW_FILE_MENU: u32 = WM_APP + 105;
pub(in crate::pane) const POPUP_FINISH_REVEAL: u32 = WM_APP + 106;
const POPUP_CHECK_ACTIVATION: u32 = WM_APP + 108;
const REVEAL_TIMER: usize = 1;
const HOVER_TIMER: usize = 2;
const SUBMENU_SLIDE_TIMER: usize = 3;
// The first composited sample holds for about 8 ms, then travels for 250 ms.
const SUBMENU_SLIDE_MS: u32 = 258;
pub(super) const FIRST_FRAME_TIMER: usize = 4;
const SUBMENU_AIM_TIMER: usize = 5;
const SUBMENU_AIM_MS: u32 = 250;
const POPUP_DISMISS_DURATION: Duration = Duration::from_millis(85);

thread_local! {
    // Submenus run nested loops but all keyboard/focus handling belongs to the root.
    static FILE_MENU_ROOT: Cell<Option<(HWND, u32)>> = const { Cell::new(None) };
    static DISMISSING_POPUPS: RefCell<HashMap<usize, (HiddenWindow, ScalarMotion)>> =
        RefCell::new(HashMap::new());
}

/// Explorer can receive a desktop press before activating the desktop. Let it
/// keep that input and cancel only the flyout already open at the time.
pub(in crate::pane) fn on_desktop_input(time: u32) {
    if let Some((root, opened)) = FILE_MENU_ROOT.get()
        && crate::pane::hybrid::desktop_input_is_newer(time, Some(opened))
    {
        unsafe {
            PostMessageW(root, WM_CANCELMODE, 0, 0);
        }
    }
}

// Exit can stop the pump before the first fade tick. Each handler keeps its
// composition surface even if Windows has already destroyed its HWND.
pub(in crate::pane) fn clear_dismissing_popups() {
    // Take the map before destroying windows, which can re-enter the UI.
    let closing = DISMISSING_POPUPS.take();
    for &timer in closing.keys() {
        unsafe { KillTimer(std::ptr::null_mut(), timer); }
    }
}

pub(super) fn dismiss_popup(window: HiddenWindow) {
    unsafe extern "system" fn tick(_: HWND, _: u32, timer: usize, _: u32) {
        let Some((window, mut motion)) =
            DISMISSING_POPUPS.with(|popups| popups.borrow_mut().remove(&timer))
        else {
            return;
        };
        let hwnd = window.hwnd().cast();
        let (opacity, playing) = motion.retarget(0.0, Instant::now(), true, POPUP_DISMISS_DURATION);
        unsafe {
            if opacity > 0.0
                && playing
                && SendMessageW(hwnd, POPUP_OPACITY, opacity.to_bits() as usize, 0) != 0
            {
                DISMISSING_POPUPS
                    .with(|popups| popups.borrow_mut().insert(timer, (window, motion)));
            } else {
                let _ = SendMessageW(hwnd, POPUP_OPACITY, 0.0f32.to_bits() as usize, 0);
                KillTimer(std::ptr::null_mut(), timer);
            }
        }
    }

    let hwnd = window.hwnd().cast();
    let opacity = f32::from_bits(unsafe { SendMessageW(hwnd, POPUP_OPACITY, 0, 0) } as u32);
    if opacity <= 0.0 {
        return;
    }
    let now = Instant::now();
    let mut motion = ScalarMotion::settled(opacity);
    let (_, playing) = motion.retarget(0.0, now, true, POPUP_DISMISS_DURATION);
    if !playing {
        return;
    }
    let timer = unsafe { SetTimer(std::ptr::null_mut(), 0, USER_TIMER_MINIMUM, Some(tick)) };
    if timer == 0 {
        return;
    }
    // The popup is visual only while closing. Return the command immediately
    // and release the window from the thread timer, outside its message handler.
    unsafe {
        EnableWindow(hwnd, 0);
    }
    DISMISSING_POPUPS.with(|popups| popups.borrow_mut().insert(timer, (window, motion)));
}

#[derive(Clone, Copy)]
pub(super) enum Style {
    Standard,
    File { more: Option<i32> },
}

impl Style {
    fn win11(self) -> bool {
        matches!(self, Self::File { .. })
    }

    fn more(self) -> Option<i32> {
        match self {
            Self::Standard => None,
            Self::File { more } => more,
        }
    }
}

#[derive(Clone, Copy)]
struct Appearance {
    theme: PanelTheme,
    backdrop: FlyoutMaterial,
    style: Style,
}

enum Entries {
    Root(Vec<Entry>),
    Children { parent: Rc<Level>, index: usize },
}

impl Entries {
    fn rows(&self) -> &[Entry] {
        match self {
            Self::Root(rows) => rows,
            Self::Children { parent, index } => &parent.entries.rows()[*index].children,
        }
    }
}

struct PendingChild {
    renderer: Box<FlyoutRenderer>,
    index: usize,
    initial_focus: bool,
    row_y: f32,
}

enum PopupFrame {
    AwaitingPaint,
    Committing(FirstFrame),
    Ready,
}

impl PopupFrame {
    fn ready(&self) -> bool {
        match self {
            Self::AwaitingPaint => false,
            Self::Committing(commit) => commit.ready(),
            Self::Ready => true,
        }
    }
}

#[test]
fn popup_waits_for_both_presentation_and_composition() {
    let ready = Rc::new(Cell::new(false));
    let flag = Rc::clone(&ready);
    let mut frame = PopupFrame::AwaitingPaint;
    assert!(!frame.ready());
    frame = PopupFrame::Committing(FirstFrame::new(Box::new(move || flag.get())));
    assert!(!frame.ready());
    ready.set(true);
    assert!(frame.ready());
}

// The message loop and the window procedure share a single allocation.
// No mutable borrow spans DispatchMessage or a recursive child popup.
struct Level {
    owner: HWND,
    appearance: Appearance,
    screen: PlacementScreen,
    bounds: RECT,
    parent_row: Option<RECT>,
    root_button: Option<(HWND, RECT)>,
    picker_anchor: Option<RECT>,
    row_height: f32,
    animate: bool,
    file_menu: bool,
    entries: Entries,
    action_bar: Option<ActionBar>,
    done: Cell<bool>,
    command: Cell<i32>,
    external_cancel: Cell<bool>,
    child_active: Cell<bool>,
    pending: Cell<Option<PendingChild>>,
    first_frame: RefCell<PopupFrame>,
    reveal_start: Cell<Instant>,
}

impl Level {
    fn select(&self, command: i32) {
        self.command.set(command);
        self.done.set(true);
    }
}

pub(super) fn show(
    owner: HWND,
    placement: Placement<'_>,
    theme: PanelTheme,
    backdrop: FlyoutMaterial,
    rows: Vec<Entry>,
    actions: Option<ActionBar>,
    style: Style,
) -> i32 {
    let appearance = Appearance {
        theme: backdrop.popup_theme(theme),
        backdrop,
        style,
    };
    show_level(
        owner,
        placement,
        appearance,
        Entries::Root(rows),
        actions,
        None,
    )
}

fn show_level(
    owner: HWND,
    placement: Placement<'_>,
    appearance: Appearance,
    entries: Entries,
    action_bar: Option<ActionBar>,
    shared_renderer: Option<Box<FlyoutRenderer>>,
) -> i32 {
    let win11_style = appearance.style.win11();
    let _menu = crate::pane::menu_idle::MenuScope::enter(win11_style);
    if win11_style {
        luciddesk_shell::clear_file_menu_busy_cursor();
    }
    let Some(screen) = placement
        .screen()
        .or_else(|| PlacementScreen::for_window(owner as isize))
    else {
        return 0;
    };
    let work = screen.work;
    let scale = screen.scale();
    let picker_options = match placement {
        Placement::Picker(options) => Some(options),
        _ => None,
    };
    let submenu = match placement {
        Placement::Submenu(child) => Some(child),
        _ => None,
    };
    let mut action_bar = action_bar
        .filter(|bar| picker_options.is_none() && submenu.is_none() && !bar.buttons.is_empty());
    let root_button = match placement {
        Placement::Menu(Anchor::Button(bounds)) => Some((owner, bounds)),
        Placement::Submenu(child) => child.root_button,
        _ => None,
    };
    let parent_row = submenu.as_ref().map(|child| child.parent_row);
    let downlevel = crate::pane::composition::downlevel_transient_windows();
    let animate = luciddesk_ui::controls::motion::animations_enabled();

    let picker_anchor = picker_options.map(|options| options.anchor);
    let rows = entries.rows();
    let mut metrics = RowMetrics::new(rows, action_bar.as_ref(), win11_style, scale);
    let (content, bounds) = if let Some(options) = picker_options {
        let Ok(picker) = dropdown::Popup::new(rows, options, work, scale) else {
            return 0;
        };
        let bounds = picker.bounds;
        (Content::Picker(Box::new(picker)), bounds)
    } else {
        let renderer = if let Some(renderer) = shared_renderer {
            renderer
        } else {
            let Ok(renderer) = FlyoutRenderer::new() else {
                return 0;
            };
            Box::new(renderer)
        };
        let layout = renderer.measure(rows, action_bar.as_ref(), metrics.win11);
        let bounds = command_bounds(
            placement,
            screen,
            layout.width,
            rows,
            &mut action_bar,
            &mut metrics,
        );
        (Content::Menu { renderer, layout }, bounds)
    };
    let level = Rc::new(Level {
        owner,
        appearance,
        screen,
        bounds,
        parent_row,
        root_button,
        picker_anchor,
        row_height: metrics.height,
        animate,
        file_menu: win11_style && !downlevel,
        entries,
        action_bar,
        done: Cell::new(false),
        command: Cell::new(0),
        external_cancel: Cell::new(false),
        child_active: Cell::new(false),
        pending: Cell::new(None),
        first_frame: RefCell::new(PopupFrame::AwaitingPaint),
        reveal_start: Cell::new(Instant::now()),
    });
    let Ok(window) = window::create(
        Rc::clone(&level),
        content,
        metrics,
        downlevel,
        submenu.is_some_and(|child| child.initial_focus),
    ) else {
        return 0;
    };
    tracking::track(&level, window, submenu)
}

enum Content {
    Menu {
        renderer: Box<FlyoutRenderer>,
        layout: FlyoutLayout,
    },
    Picker(Box<dropdown::Popup>),
}

fn command_bounds(
    placement: Placement<'_>,
    screen: PlacementScreen,
    width_dip: f32,
    rows: &[Entry],
    action_bar: &mut Option<ActionBar>,
    metrics: &mut RowMetrics,
) -> RECT {
    let work = screen.work;
    let scale = screen.scale();
    let (width, full_height) =
        flyout_pixel_size(width_dip, metrics.menu_height, scale, action_bar.is_some());
    let margin = (8.0 * scale).round() as i32;
    let width = width.min((work.right - work.left - 2 * margin).max(1));
    let height = full_height.min((work.bottom - work.top - 2 * margin).max(1));
    let (left, top) = match placement {
        Placement::Picker(_) => unreachable!("picker provides its own bounds"),
        Placement::Tray(point) => tray_menu_origin(point, (width, height), work, scale),
        Placement::Menu(Anchor::Point(point)) if metrics.win11 => {
            let (x, y, bottom) =
                file_menu_origin(point, (width, height), work, scale, action_bar.is_some());
            if let Some(bar) = action_bar.as_mut() {
                bar.bottom = bottom;
            }
            (x, y)
        }
        Placement::Menu(anchor) => {
            let (l, t) = standard_menu_origin(anchor, (width, height), work, scale);
            // When the flyout opens upward above the cursor near the bottom of the screen,
            // move the Win11 quick-action bar to the bottom edge closest to the cursor.
            if let Some(bar) = action_bar.as_mut() {
                let anchor_y = match anchor {
                    Anchor::Point(p) => p.y,
                    Anchor::Button(r) => r.top,
                };
                bar.bottom = t + height <= anchor_y;
            }
            (l, t)
        }
        Placement::Submenu(child) => submenu_origin(
            child.parent_row,
            (width, height),
            work,
            scale,
            metrics.win11,
        ),
    };
    if height < full_height {
        metrics.constrain(rows, action_bar.as_ref(), height as f32 / scale);
    }

    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}
