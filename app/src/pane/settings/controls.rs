//! Shared settings controls. Appearance is independent of the action a page binds.
use super::components::{text_height_with_weight, text_width, text_width_with_weight};
use super::{Action, Rect, Scene, Tokens};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer}};

#[derive(Clone, Copy)]
enum DropdownPhase {
    Pending,
    Open(Rect),
    Cancelled,
}

thread_local! {
    static DROPDOWNS: RefCell<HashMap<HWND, Rc<Cell<DropdownPhase>>>> = RefCell::new(HashMap::new());
}

#[cfg(test)]
pub(super) fn has_dropdown(owner: HWND) -> bool {
    DROPDOWNS.with_borrow(|requests| requests.contains_key(&owner))
}

pub(super) fn dropdown_is_open(owner: HWND, bounds: Rect) -> bool {
    DROPDOWNS.with_borrow(|requests| {
        requests.get(&owner).is_some_and(|phase| {
            matches!(phase.get(), DropdownPhase::Open(r) if same_bounds(r, bounds))
        })
    })
}

fn same_bounds(a: Rect, b: Rect) -> bool {
    [a.left, a.top, a.right, a.bottom].map(f32::to_bits)
        == [b.left, b.top, b.right, b.bottom].map(f32::to_bits)
}

// Reserve the owner before scheduling the timer. A cancelled callback can still
// run, but cannot open a popup or remove the next request for the same HWND.
struct DropdownRequest {
    owner: HWND,
    phase: Rc<Cell<DropdownPhase>>,
}

impl DropdownRequest {
    fn reserve(owner: HWND) -> Option<Self> {
        DROPDOWNS.with_borrow_mut(|requests| {
            let std::collections::hash_map::Entry::Vacant(slot) = requests.entry(owner) else {
                return None;
            };
            let phase = Rc::new(Cell::new(DropdownPhase::Pending));
            slot.insert(Rc::clone(&phase));
            Some(Self { owner, phase })
        })
    }
}

impl Drop for DropdownRequest {
    fn drop(&mut self) {
        if !matches!(self.phase.get(), DropdownPhase::Cancelled) {
            DROPDOWNS.with_borrow_mut(|requests| requests.remove(&self.owner));
            if matches!(self.phase.get(), DropdownPhase::Open(_)) {
                super::super::window::common::invalidate(self.owner);
            }
        }
    }
}

pub(super) fn cancel_dropdown(hwnd: HWND) {
    let Some(phase) = DROPDOWNS.with_borrow_mut(|requests| requests.remove(&hwnd)) else { return };
    if matches!(phase.replace(DropdownPhase::Cancelled), DropdownPhase::Open(_)) {
        // Sending can re-enter the owner. Do not hold the registry borrow here.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                hwnd, super::super::dropdown::CANCEL_DROPDOWN, 0, 0,
            );
        }
        super::super::window::common::invalidate(hwnd);
    }
}

pub(super) fn combo_shortcut(current: Option<&Control>, msg: u32, key: u16) -> bool {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::WM_SYSKEYDOWN};
    // Alt+F4 must still reach the system window procedure.
    let shortcut = if msg == WM_SYSKEYDOWN { key == VK_DOWN } else { key == VK_F4 };
    shortcut && current.is_some_and(|c| c.enabled && matches!(c.kind, ControlKind::Combo))
}

// All settings hosts cancel stale popups before handling window messages and
// drain deferred selections through the same retry path.
pub(super) fn dropdown_owner_message(hwnd: HWND, msg: u32, wp: usize) -> (u32, bool) {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    if matches!(msg, WM_CLOSE | WM_DESTROY | WM_CANCELMODE | WM_MOVE | WM_SIZE | WM_DPICHANGED
        | WM_ENTERSIZEMOVE | WM_NCLBUTTONDOWN | WM_LBUTTONDOWN | WM_MOUSEWHEEL)
        || (msg == WM_SHOWWINDOW && wp == 0)
        || (msg == WM_KEYDOWN && matches!(wp as u16, VK_TAB | VK_UP | VK_DOWN | VK_ESCAPE | VK_NEXT | VK_PRIOR))
        || msg == crate::i18n::CHANGED
    {
        cancel_dropdown(hwnd);
    } else if msg == WM_KILLFOCUS || (msg == WM_ACTIVATE && wp & 0xffff == WA_INACTIVE as usize) {
        // The popup takes focus from its owner as part of opening.
        if DROPDOWNS.with_borrow(|requests| requests.get(&hwnd)
            .is_some_and(|phase| matches!(phase.get(), DropdownPhase::Pending)))
        {
            cancel_dropdown(hwnd);
        }
    }
    let retry = msg == WM_TIMER && wp == super::SELECT_SETTING_TIMER;
    (if retry { super::SELECT_SETTING } else { msg }, retry)
}

pub(super) fn screen_anchor(
    hwnd: windows_sys::Win32::Foundation::HWND,
    bounds: Rect,
    scale: f32,
) -> windows_sys::Win32::Foundation::RECT {
    let mut point = windows_sys::Win32::Foundation::POINT {
        x: (bounds.left * scale).round() as i32,
        y: (bounds.top * scale).round() as i32,
    };
    unsafe {
        windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &raw mut point);
    }
    windows_sys::Win32::Foundation::RECT {
        left: point.x,
        top: point.y,
        right: point.x + ((bounds.right - bounds.left) * scale).round() as i32,
        bottom: point.y + ((bounds.bottom - bounds.top) * scale).round() as i32,
    }
}

pub(super) struct Style;
impl Style {
    pub const ICON: f32 = super::super::control_style::ICON_SIZE;
    pub const NAV_ICON: f32 = 16.0;
    pub const NAV_HEADING: f32 = 11.0;
    pub const ICON_SLOT: f32 = super::super::control_style::ICON_SLOT;
    pub const ICON_GAP: f32 = super::super::control_style::ICON_GAP;
    pub const ROW_HEIGHT: f32 = 38.0;
    pub const CONTROL_HEIGHT: f32 = super::super::control_style::HEIGHT;
    pub const TEXT_SIZE: f32 = super::super::control_style::TEXT;
    pub const RADIUS: f32 = super::super::control_style::RADIUS;
    pub const SLIDER_INSET: f32 = 8.0;
}

#[derive(Clone, Copy)]
pub(super) struct Slider {
    pub value: f32,
    pub max: f32,
    pub centered: bool,
    pub channel: Option<u8>,
    pub readout_width: f32,
}
impl Slider {
    pub const TRACK_WIDTH: f32 = 196.0;
    pub const VALUE_SIZE: f32 = 14.0;
    pub const VALUE_WEIGHT: windows::canvas::FontWeight = windows::canvas::FontWeight(500);

    pub fn linear(value: f32, max: f32) -> Self {
        Self {
            value,
            max,
            centered: false,
            channel: None,
            readout_width: 52.0,
        }
    }
    pub fn readout_bounds(&self, track: Rect) -> Rect {
        const HEIGHT: f32 = 24.0;
        Rect::from_xywh(
            track.right + Tokens::GAP,
            (track.top + track.bottom - HEIGHT) * 0.5,
            self.readout_width,
            HEIGHT,
        )
    }
    pub fn centered(value: f32, max: f32) -> Self {
        Self {
            centered: true,
            ..Self::linear(value, max)
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum ControlKind {
    Button,
    PrimaryButton,
    Segment,
    Tab(&'static str),
    QuietButton(&'static str),
    IconButton(&'static str),
    RuleDisclosure {
        missing_target: bool,
        enabled: bool,
        summary_width: f32,
    },
    SectionDisclosure { summary_width: f32 },
    BackButton,
    Row,
    FooterLink,
    ResetPill,
    ResourceTile(&'static str),
    Navigation(&'static str),
    Caption,
    Toggle,
    Checkbox,
    Slider(Slider),
    Combo,
}
impl ControlKind {
    pub fn is_row(self) -> bool {
        matches!(self, Self::Row)
    }
}

#[derive(Clone)]
pub(super) struct Control {
    pub bounds: Rect,
    pub label: String,
    pub action: Action,
    pub selected: bool,
    pub kind: ControlKind,
    pub enabled: bool,
}
// Logical identity within a scene. Keep mutable values (checked, slider
// position, translated captions) out of the key. Repeated roles also need
// their slot and bounds checked before transferring pointer or toggle state.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ControlId {
    Page(usize),
    Window(u32),
    Link(&'static str),
    Command(super::classification::Command),
    Change(std::mem::Discriminant<super::Event>),
    PanelOption(std::mem::Discriminant<super::PanelOption>),
    FolderColumn(u8),
    ColorPreset(u32),
    Dropdown(Option<std::mem::Discriminant<Action>>),
    ChangeDropdown(std::mem::Discriminant<super::Event>),
    PanelDropdown(std::mem::Discriminant<super::PanelOption>),
    Channel(u8),
    AccentChannel(u8),
    Other(std::mem::Discriminant<Action>),
}

impl Control {
    pub fn id(&self) -> ControlId {
        use std::mem::discriminant;
        match &self.action {
            Action::Page(page) => ControlId::Page(*page),
            Action::Window(command) => ControlId::Window(*command),
            Action::ProjectLink(link) => ControlId::Link(link),
            Action::Classification(command) => ControlId::Command(*command),
            Action::Change(super::Event::PanelOptions(_, option)) => {
                ControlId::PanelOption(discriminant(option))
            }
            Action::Change(super::Event::ToggleFolderColumn(column)) => ControlId::FolderColumn(*column),
            Action::ColorPreset(color) => ControlId::ColorPreset(*color),
            Action::Change(event) => ControlId::Change(discriminant(event)),
            Action::Dropdown(options) => match options.first().map(|o| &o.1) {
                Some(Action::Change(super::Event::PanelOptions(_, option))) =>
                    ControlId::PanelDropdown(discriminant(option)),
                Some(Action::Change(event)) => ControlId::ChangeDropdown(discriminant(event)),
                first => ControlId::Dropdown(first.map(discriminant)),
            },
            Action::Channel(channel, _) => ControlId::Channel(*channel),
            Action::AccentChannel(channel, _) => ControlId::AccentChannel(*channel),
            action => ControlId::Other(discriminant(action)),
        }
    }

    fn same_control(&self, other: &Self) -> bool {
        if std::mem::discriminant(&self.kind) != std::mem::discriminant(&other.kind)
            || self.id() != other.id()
        {
            return false;
        }
        if matches!(self.kind, ControlKind::Segment) && self.label != other.label {
            return false;
        }
        match (&self.action, &other.action) {
            // A history refresh may put another file behind the same button.
            (Action::Change(super::Event::RestoreBackupPath(a)), Action::Change(super::Event::RestoreBackupPath(b)))
            | (Action::BackupRecord(a), Action::BackupRecord(b)) => a == b,
            (Action::BackupPage(a), Action::BackupPage(b)) => a == b,
            (Action::Dropdown(a), Action::Dropdown(b))
                if matches!(a.first(), Some((_, Action::BackupPolicy(_), _))) =>
                    a.iter().map(|item| &item.0).eq(b.iter().map(|item| &item.0)),
            (Action::PluginPage(a), Action::PluginPage(b))
            | (Action::PluginEnabled(a, _), Action::PluginEnabled(b, _)) => a == b,
            _ => true,
        }
    }

    pub fn is_toggle(&self) -> bool {
        matches!(self.kind, ControlKind::Toggle)
    }

    pub fn same_toggle(&self, other: &Self) -> bool {
        self.is_toggle() && other.is_toggle() && same_bounds(self.bounds, other.bounds)
            && (self.same_control(other) || matches!(
                (&self.action, &other.action),
                (Action::Startup(_) | Action::StartupTransfer, Action::Startup(_) | Action::StartupTransfer)
            ))
    }
}

impl Scene {
    pub(super) fn general_focus(&self, old: &Self, index: usize) -> Option<usize> {
        let prior = old.controls.get(index)?;
        let find = |control: &Control| self.controls.iter().position(|c| c.enabled && c.same_control(control));
        let current = find(prior);
        // A successful reset replaces the button with passive text. Keep the
        // focus on the setting that followed the button in the original row.
        if current.is_none() && matches!(prior.kind, ControlKind::ResetPill) {
            return find(old.controls.get(index + 1)?);
        }
        current
    }

    pub(super) fn general_pointer_still_valid(&self, old: &Self, index: usize) -> bool {
        old.controls.get(index).zip(self.controls.get(index)).is_some_and(|(a,b)| {
            b.enabled && a.same_control(b) && a.selected == b.selected && same_bounds(a.bounds, b.bounds)
        })
    }
}

pub(super) struct SectionHeader {
    pub bounds: Rect,
    pub icon: &'static str,
    pub title: String,
    pub summary: String,
    summary_width: f32,
}

impl SectionHeader {
    pub const TITLE_INSET: f32 = Style::ICON_SLOT + Style::ICON_GAP;
    pub const TITLE_SIZE: f32 = Style::TEXT_SIZE;
    pub const TITLE_WEIGHT: windows::canvas::FontWeight = windows::canvas::FontWeight(600);

    pub fn measure_summary(summary: &str, width: f32) -> f32 {
        (text_width(summary, 12.0).ceil() + 1.0).min(width / 3.0)
    }

    pub fn new(mut bounds: Rect, icon: &'static str, title: &str, summary: String) -> Self {
        let width = bounds.right - bounds.left;
        let summary_width = Self::measure_summary(&summary, width);
        let title_width = width - Self::TITLE_INSET - Tokens::GAP - summary_width;
        let title_height = text_height_with_weight(title, Self::TITLE_SIZE, title_width, Self::TITLE_WEIGHT);
        bounds.bottom = bounds.top + (title_height + Tokens::GAP).max(28.0);
        Self {
            bounds,
            icon,
            title: title.into(),
            summary,
            summary_width,
        }
    }

    pub fn cells(&self) -> [Rect; 3] {
        let height = self.bounds.bottom - self.bounds.top;
        let icon = Rect::from_xywh(self.bounds.left, self.bounds.top, Style::ICON_SLOT, height);
        let summary = Rect::from_xywh(
            self.bounds.right - self.summary_width, self.bounds.top, self.summary_width, height,
        );
        let title_left = self.bounds.left + Self::TITLE_INSET;
        let title = Rect::from_xywh(title_left, self.bounds.top, summary.left - Tokens::GAP - title_left, height);
        [icon, title, summary]
    }
}

pub(super) struct Destination {
    pub group: String,
    pub rule: String,
    group_width: f32,
    rule_width: f32,
    pub truncated: bool,
}

impl Destination {
    fn new((group, rule): (&str, String), weight: windows::canvas::FontWeight) -> Self {
        Self {
            group: group.into(),
            group_width: text_width_with_weight(group, Style::TEXT_SIZE, weight).ceil() + 1.0,
            rule_width: text_width(&rule, 12.0).ceil() + 1.0,
            rule,
            truncated: false,
        }
    }

    fn fit_group(&mut self, available: f32) {
        self.truncated = self.group_width > available;
        self.group_width = self.group_width.min(available);
    }

    pub fn cells(&self, side: Rect) -> [Rect; 2] {
        let height = side.bottom - side.top;
        let group = Rect::from_xywh(side.left, side.top, self.group_width, height);
        let rule = Rect::from_xywh(group.right + Tokens::GAP, side.top, self.rule_width, height);
        [group, rule]
    }
}

pub(super) struct DestinationChange {
    pub bounds: Rect,
    pub before: Destination,
    pub after: Destination,
}

impl DestinationChange {
    pub const HEIGHT: f32 = 28.0;
    const ARROW_WIDTH: f32 = 20.0;
    pub const NEW_GROUP_WEIGHT: windows::canvas::FontWeight = windows::canvas::FontWeight::BOLD;

    pub fn new(mut bounds: Rect, before: (&str, String), after: (&str, String)) -> Self {
        let mut before = Destination::new(before, windows::canvas::FontWeight::NORMAL);
        let mut after = Destination::new(after, Self::NEW_GROUP_WEIGHT);
        let spacing = Self::ARROW_WIDTH + 2.0 * Tokens::GAP;
        let reserved = before.rule_width + after.rule_width + spacing;
        let available = (bounds.right - bounds.left - reserved).max(0.0);
        before.fit_group((available / 2.0).max(available - after.group_width));
        after.fit_group(available - before.group_width);
        bounds.right = bounds.left + before.group_width + after.group_width + reserved;
        bounds.bottom = bounds.top + Self::HEIGHT;
        Self { bounds, before, after }
    }

    pub fn cells(&self) -> [Rect; 3] {
        let top = self.bounds.top;
        let before_width = self.before.group_width + Tokens::GAP + self.before.rule_width;
        let before = Rect::from_xywh(self.bounds.left, top, before_width, Self::HEIGHT);
        let arrow = Rect::from_xywh(before.right, top, Self::ARROW_WIDTH, Self::HEIGHT);
        let after = Rect::from_xywh(arrow.right, top, self.bounds.right - arrow.right, Self::HEIGHT);
        [before, arrow, after]
    }

    pub fn destinations(&self) -> [(Rect, &Destination); 2] {
        let [before, _, after] = self.cells();
        [(before, &self.before), (after, &self.after)]
    }
}

impl Scene {
    pub fn text(&mut self, r: Rect, text: impl Into<String>, size: usize) {
        self.text.push((r, text.into(), size));
    }
    pub fn control(
        &mut self,
        kind: ControlKind,
        bounds: Rect,
        label: &str,
        action: Action,
        selected: bool,
    ) {
        self.controls.push(Control {
            bounds,
            label: label.into(),
            action,
            selected,
            kind,
            enabled: true,
        });
    }
    pub fn button(&mut self, bounds: Rect, label: &str, action: Action, selected: bool) {
        self.control(ControlKind::Button, bounds, label, action, selected);
    }
    pub fn segment(&mut self, bounds: Rect, label: &str, action: Action, selected: bool) {
        self.control(ControlKind::Segment, bounds, label, action, selected);
    }
    pub fn icon_button(
        &mut self,
        bounds: Rect,
        glyph: &'static str,
        label: &str,
        action: Action,
        selected: bool,
        enabled: bool,
    ) {
        self.control(ControlKind::IconButton(glyph), bounds, label, action, selected);
        self.controls.last_mut().unwrap().enabled = enabled;
    }
    pub fn toggle(&mut self, bounds: Rect, action: Action, selected: bool, enabled: bool) {
        self.controls.push(Control {
            bounds,
            label: String::new(),
            action,
            selected,
            enabled,
            kind: ControlKind::Toggle,
        });
    }
    /// The full labeled row is interactive, not just the check mark.
    pub fn checkbox(&mut self, bounds: Rect, label: &str, action: Action, checked: bool, enabled: bool) {
        self.controls.push(Control {
            bounds, label: label.into(), action, selected: checked,
            enabled, kind: ControlKind::Checkbox,
        });
    }
    pub fn slider(&mut self, bounds: Rect, value: Slider, label: &str, action: Action) {
        self.control(ControlKind::Slider(value), bounds, label, action, false);
    }
    pub fn row(&mut self, x: f32, y: f32, width: f32, label: &str, action: Action) {
        self.control(
            ControlKind::Row,
            Rect::from_xywh(x, y, width, Style::ROW_HEIGHT),
            label,
            action,
            false,
        );
    }
}

pub(super) fn slider_fraction(bounds: Rect, x: f32) -> f32 {
    ((x - bounds.left - Style::SLIDER_INSET)
        / (bounds.right - bounds.left - 2.0 * Style::SLIDER_INSET).max(1.0))
    .clamp(0.0, 1.0)
}

pub(super) fn centered_icon_left(bounds: Rect, label_width: f32) -> f32 {
    let width = Style::ICON_SLOT + Style::ICON_GAP + label_width;
    ((bounds.left + bounds.right - width) / 2.0).max(bounds.left + Style::ICON_GAP)
}

/// Open after the settings callback returns: the popup runs its own message loop.
pub(super) fn open_dropdown(
    hwnd: HWND,
    appearance: (luciddesk_core::PanelTheme, luciddesk_core::Backdrop),
    scale: f32,
    bounds: Rect,
    options: &std::sync::Arc<[(String, Action, bool)]>,
    sender: Sender<Action>,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
    if options.is_empty() { return; }
    let Some(request) = DropdownRequest::reserve(hwnd) else { return };
    let options = std::sync::Arc::clone(options);
    let anchor = screen_anchor(hwnd, bounds, scale);
    let client = super::super::window::common::client(hwnd);
    super::window::defer_action(move || {
        if !matches!(request.phase.get(), DropdownPhase::Pending)
            || unsafe { IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 }
        {
            return;
        }
        // A title-bar drag can start before the deferred open is dispatched.
        let now = screen_anchor(hwnd, bounds, scale);
        let size = super::super::window::common::client(hwnd);
        if (now.left, now.top, size.right, size.bottom)
            != (anchor.left, anchor.top, client.right, client.bottom)
        {
            return;
        }
        // The picker assigns command IDs by position.
        let rows = options.iter()
            .map(|(label, _, selected)| super::super::menu::check_entry(0, label.clone(), *selected))
            .collect();
        request.phase.set(DropdownPhase::Open(bounds));
        super::super::window::common::invalidate(hwnd);
        let current = options.iter().position(|(_, _, selected)| *selected);
        let selection = super::super::dropdown::show(
            hwnd,
            anchor,
            appearance.0,
            appearance.1,
            rows,
            current,
        );
        if matches!(request.phase.get(), DropdownPhase::Open(_))
            && let Some(index) = selection
            && let Some(action) = dropdown_action(&options, index) {
            post_setting_action(hwnd, &sender, action);
        }
    });
}

pub(super) fn post_setting_action(hwnd: HWND, sender: &Sender<Action>, action: Action) {
    if sender.send(action).is_ok() && unsafe { PostMessageW(hwnd, super::SELECT_SETTING, 0, 0) } == 0 {
        unsafe { SetTimer(hwnd, super::SELECT_SETTING_TIMER, 50, None); }
    }
}

pub(super) fn receive_setting_action(
    hwnd: HWND,
    receiver: &Receiver<Action>,
    available: bool,
    retry: bool,
) -> Option<Action> {
    // A reentrant dispatch may arrive while the workspace is still borrowed.
    // Leave the action queued and use the timer to drain any missed messages.
    if !available {
        if !retry {
            unsafe { SetTimer(hwnd, super::SELECT_SETTING_TIMER, 50, None); }
        }
        return None;
    }
    let action = receiver.try_recv().ok();
    if retry && action.is_none() {
        unsafe { KillTimer(hwnd, super::SELECT_SETTING_TIMER); }
    }
    action
}

fn dropdown_action(options: &[(String, Action, bool)], index: usize) -> Option<Action> {
    options.get(index)
        // Repeating a sort field reverses its direction, just like the panel menu.
        .filter(|(_, action, selected)| !selected || matches!(action,
            Action::Change(super::Event::SortFolder(_))))
        .map(|(_, action, _)| action.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropdown_reservation_is_exclusive_and_stale_callbacks_cannot_cancel_a_new_request() {
        let owner = windows_window::Window::new("Dropdown reservation").create().unwrap();
        let hwnd = owner.hwnd().cast();
        let old = DropdownRequest::reserve(hwnd).unwrap();
        assert!(DropdownRequest::reserve(hwnd).is_none());
        cancel_dropdown(hwnd);
        let next = DropdownRequest::reserve(hwnd).unwrap();
        assert!(matches!(old.phase.get(), DropdownPhase::Cancelled));
        drop(old);
        assert!(DropdownRequest::reserve(hwnd).is_none());
        let bounds = Rect::from_xywh(1.0, 2.0, 232.0, 32.0);
        next.phase.set(DropdownPhase::Open(bounds));
        assert!(dropdown_is_open(hwnd, bounds));
        let other = windows_window::Window::new("Another owner").create().unwrap();
        assert!(!dropdown_is_open(other.hwnd().cast(), bounds));
        assert!(DropdownRequest::reserve(hwnd).is_none());
        drop(next);
        assert!(!dropdown_is_open(hwnd, bounds));
        assert!(DropdownRequest::reserve(hwnd).is_some());
    }

    #[test]
    fn dropdown_focus_transfer_cancels_only_pending_requests() {
        use windows_sys::Win32::UI::{Input::KeyboardAndMouse::VK_TAB, WindowsAndMessaging::*};
        let owner = windows_window::Window::new("Dropdown focus").create().unwrap();
        let hwnd = owner.hwnd().cast();
        for (msg, wp) in [(WM_KEYDOWN, VK_TAB as usize), (WM_KILLFOCUS, 0),
            (WM_SHOWWINDOW, 0), (WM_CANCELMODE, 0), (WM_MOUSEWHEEL, 0)]
        {
            let request = DropdownRequest::reserve(hwnd).unwrap();
            dropdown_owner_message(hwnd, msg, wp);
            assert!(matches!(request.phase.get(), DropdownPhase::Cancelled));
        }
        let request = DropdownRequest::reserve(hwnd).unwrap();
        request.phase.set(DropdownPhase::Open(Rect::from_xywh(0.0, 0.0, 232.0, 32.0)));
        dropdown_owner_message(hwnd, WM_KILLFOCUS, 0);
        assert!(matches!(request.phase.get(), DropdownPhase::Open(_)));
    }

    #[test]
    fn queued_settings_actions_survive_a_workspace_borrow_in_order() {
        let window = windows_window::Window::new("Settings action queue test").create().unwrap();
        let hwnd = window.hwnd().cast();
        let (sender, receiver) = std::sync::mpsc::channel();
        assert!(sender.send(Action::RefreshStartup(false)).is_ok());
        assert!(sender.send(Action::Page(13)).is_ok());

        assert!(receive_setting_action(hwnd, &receiver, false, false).is_none());
        assert!(receive_setting_action(hwnd, &receiver, false, true).is_none());
        assert!(matches!(
            receive_setting_action(hwnd, &receiver, true, true),
            Some(Action::RefreshStartup(false))
        ));
        assert!(matches!(
            receive_setting_action(hwnd, &receiver, true, true),
            Some(Action::Page(13))
        ));
        assert!(receive_setting_action(hwnd, &receiver, true, true).is_none());
    }

    #[test]
    fn dropdown_only_dispatches_a_changed_valid_option() {
        let options = vec![
            ("Current".into(), Action::Page(1), true),
            ("Next".into(), Action::Page(2), false),
        ];
        for index in [0, 2, usize::MAX] {
            assert!(dropdown_action(&options, index).is_none());
        }
        assert!(matches!(
            dropdown_action(&options, 1),
            Some(Action::Page(2))
        ));
        assert!(dropdown_action(&[], 0).is_none());
        let sort = [("Name".into(), Action::Change(crate::pane::Event::SortFolder(0)), true)];
        assert!(matches!(dropdown_action(&sort, 0), Some(Action::Change(crate::pane::Event::SortFolder(0)))));
    }

    #[test]
    fn cloning_dropdown_controls_shares_options_and_plugin_payloads() {
        let action = Action::Dropdown(vec![("Device".into(), Action::Page(1), true)].into());
        let cloned = action.clone();
        let (Action::Dropdown(first), Action::Dropdown(second)) = (&action, &cloned) else {
            unreachable!()
        };
        assert!(std::sync::Arc::ptr_eq(first, second));
    }

    #[test]
    fn icon_text_group_centers_different_label_widths_and_clamps_overflow() {
        let bounds = Rect::from_xywh(10.0, 0.0, 180.0, 32.0);
        for label_width in [28.0, 84.0, 112.0] {
            let left = centered_icon_left(bounds, label_width);
            let right = left + Style::ICON_SLOT + Style::ICON_GAP + label_width;
            assert!(((left + right) / 2.0 - 100.0).abs() < 0.01);
        }
        assert_eq!(centered_icon_left(bounds, 400.0), 18.0);
        assert_eq!(slider_fraction(bounds, -100.0), 0.0);
        assert_eq!(slider_fraction(bounds, 100.0), 0.5);
        assert_eq!(slider_fraction(bounds, 400.0), 1.0);
    }
}
