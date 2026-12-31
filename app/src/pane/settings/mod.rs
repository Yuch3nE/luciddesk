//! Modeless settings, drawn with the same native composition pipeline as panes.
#![allow(
    clippy::wildcard_imports,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use windows_canvas::{ColorF, Ellipse, Rect, RoundedRect, Vector2};

use super::search::everything_settings;
use super::*;
use luciddesk_core::{Backdrop, PanelTheme};
use luciddesk_window::{
    composition::windows_before_11,
    control_style::accent_color,
    controls::{NavigationItem, motion::animations_enabled},
};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::{ Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
const FONT_LOAD_TIMER: usize = 0x4c5046;
const PROGRAM_PROBE_TIMER: usize = 0x4c5050;
const UPDATE_TIMER: usize = 0x4c5056;
const STARTUP_TIMER: usize = 0x4c5354;
const SELECT_SETTING_TIMER: usize = 0x4c5341;
const ORGANIZE_TIMER: usize = 0x4c4f52;
const GENERAL_PAGE: usize = 13;
const BACKUP_PAGE_SIZE: usize = 6;
const ACCENT_COLOR_PAGE: usize = 17;
const PANEL_LAYOUT_PAGE: usize = 1;
const FOLDER_PANELS_PAGE: usize = 8;
const EVERYTHING_SEARCH_PAGE: usize = 4;
const SELECT_PANEL: u32 = WM_APP + 95;
const SELECT_PLUGIN: u32 = WM_APP + 97;
const SELECT_SETTING: u32 = WM_APP + 98;
const CLASSIFICATION_KEY: u32 = WM_APP + 99;
const REFRESH_SNAPSHOT: u32 = WM_APP + 100;
const REFRESH_STARTUP: u32 = WM_APP + 105;

// Keep test probes separate from production broadcasts such as i18n::CHANGED.
#[cfg(test)]
const INSPECT_STARTUP: u32 = WM_APP + 0x1000;
#[cfg(test)]
const SELECT_TEST_PAGE: u32 = WM_APP + 0x1001;
#[cfg(test)]
const INSPECT_SNAPSHOT_READS: u32 = WM_APP + 0x1002;
#[cfg(test)]
const INSPECT_PAGE: u32 = WM_APP + 0x1003;
#[cfg(test)]
const INSPECT_REVEAL: u32 = WM_APP + 0x1004;

pub(super) fn refresh_snapshot(hwnd: windows_sys::Win32::Foundation::HWND) {
    unsafe { PostMessageW(hwnd, REFRESH_SNAPSHOT, 0, 0); }
}
thread_local! { static PLUGIN_SELECTION: RefCell<Option<String>> = const { RefCell::new(None) }; }
const PREPARE_REVEAL: u32 = WM_APP + 96;
const REVEAL_TIMER: usize = 0x4c5055;
pub(super) const DEFAULT_HEIGHT: i32 = 600;
const MIN_HEIGHT: f32 = 560.0;

use crate::window_visibility::defer_show;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;

#[derive(Clone)]
enum Action {
    Classification(classification::Command),
    ClassificationAuto(bool),
    OrganizeTab(classification::Tab),
    OpenOrganizer,
    Dropdown(std::sync::Arc<[(String, Action, bool)]>),
    PluginEnabled(String, bool),
    PluginPage(String),
    PluginAction(String, serde_json::Value),
    Startup(bool),
    StartupTransfer,
    RefreshStartup(bool),
    CliEnabled(bool),
    CopySkillPrompt,
    LogLevel(luciddesk_diagnostics::Level),
    Font(String),
    FontSearch,
    ClearFontSearch,
    FolderDefaults(folder::Defaults),
    LayoutDefaults(layout_defaults::Mode),
    FolderEntryMode(folder::EntryMode),
    BackupPolicy(recovery::Policy),
    BackupRecord(std::path::PathBuf),
    BackupPage(isize),
    BackupAdvanced,
    BackupStatus,
    ProjectLink(&'static str),
    CopyDiagnostics,
    Update,
    ViewUpdate,
    CurrentReleaseNotes,
    CancelUpdate,
    AutoCheckUpdates(bool),
    UpdateRoute(&'static str),
    Window(u32),
    Page(usize),
    Language(&'static str),
    GraphicsMode(luciddesk_core::RenderMode),
    GraphicsAdapter(String),
    Change(Event),
    ThemePreset(ThemePreset),
    Radius(f32),
    SnapGap(u32),
    GridSize(f32),
    Opacity(u8),
    Strength(u8),
    StrengthReset,
    Channel(u8, u8),
    ColorPreset(u32),
    SolidColor,
    SolidReset,
    AccentChannel(u8, u8),
    AccentPreset(u32),
    AccentColorEdit,
    AccentReset,
    StyleInput(bool),
    PeekEnable,
    PreviewProvider(peek::Provider),
    RefreshProgramStatus,
    PeekShortcut,
    ShowPanelsEnable,
    DesktopDoubleClick(bool),
    ShowPanelsShortcut,
    ShowPanelsReset,
    PeekReset,
}

impl Action {
    fn slider_step(&self, key: u16) -> Option<Self> {
        let step = |value: f32, (min, max): (f32, f32), increment: f32| match key {
            VK_LEFT => Some((value - increment).max(min)),
            VK_RIGHT => Some((value + increment).min(max)),
            VK_HOME => Some(min),
            VK_END => Some(max),
            _ => None,
        };
        Some(match *self {
            Self::Channel(channel, v) => Self::Channel(channel, step(f32::from(v), (0.0, 255.0), 1.0)? as u8),
            Self::AccentChannel(channel, v) => Self::AccentChannel(channel, step(f32::from(v), (0.0, 255.0), 1.0)? as u8),
            Self::Opacity(v) => Self::Opacity(step(f32::from(v), (0.0, 100.0), 1.0)? as u8),
            Self::Strength(v) => Self::Strength(step(f32::from(v), (0.0, 100.0), 1.0)? as u8),
            Self::GridSize(v) => Self::GridSize(step(v, grid_range(), 1.0)?),
            Self::SnapGap(v) => Self::SnapGap(step(v as f32, (0.0, snap::MAX_GAP as f32), 1.0)? as u32),
            Self::Radius(v) => Self::Radius(step(v, (0.0, luciddesk_core::PaneOptions::MAX_CORNER_RADIUS), 0.1)?),
            _ => return None,
        })
    }
}

mod interaction;
use interaction::{ScrollState, ScrollDrag, GestureEnd};
mod window_host;
use window_host::{WindowHost, SettingsFrame};
mod lifecycle;
use lifecycle::*;
mod font_search;
mod graphics;
use font_search::*;
mod appearance;
use appearance::*;
mod frame;
use frame::*;

mod components;
mod controls;
mod motions;
mod preview;
use components::{SettingsForm, Tokens};
use controls::{Control, ControlKind, DestinationChange, SectionHeader, Slider, Style};

#[derive(Clone, Copy)]
struct ScrollLabel {
    control: usize,
    // None for the control's own label, Some for a separate description.
    text: Option<usize>,
    width: f32,
    travel: f32,
    offset: f32,
}

struct Scene {
    content_left: f32,
    content_top: f32,
    navigation_viewport: Option<Rect>,
    navigation_divider: Option<Rect>,
    navigation_text: std::ops::Range<usize>,
    navigation_max: f32,
    navigation_offset: f32,
    material: Backdrop,
    viewport: Option<Rect>,
    footer_height: f32,
    footer_status: Option<(Rect, String)>,
    scroll_max: f32,
    scroll_offset: f32,
    text: Vec<(Rect, String, usize)>,
    // Text indices follow the final caption and scroll transforms.
    description_tips: Vec<(usize, String)>,
    scroll_labels: Vec<ScrollLabel>,
    cards: Vec<Rect>,
    segment_tracks: Vec<SegmentTrack>,
    status_pills: Vec<(Rect, luciddesk_window::controls::BadgeTone)>,
    hero_banner: Option<Rect>,
    brand_art_width: f32,
    update_available: bool,
    icon_badges: Vec<(Rect, &'static str, luciddesk_window::controls::BadgeTone)>,
    meta_pills: Vec<(Rect, bool)>,
    specimen_boxes: Vec<Rect>,
    section_headers: Vec<SectionHeader>,
    destination_changes: Vec<DestinationChange>,
    rule_rows: Vec<RuleRow>,
    rule_transitions: Vec<RuleRowTransition>,
    disclosure_clips: Vec<DisclosureClip>,
    reveal_regions: Vec<RevealRegion>,
    activity: Option<Rect>,
    rule_grip_hover: Option<usize>,
    rule_grip_pressed: Option<usize>,
    floating_rule: Option<usize>,
    separators: Vec<Rect>,
    controls: Vec<Control>,
    previews: Vec<(Rect, Backdrop)>,
    preview_dark: Option<bool>,
    app_icon: Option<Rect>,
    caption_icon: Option<Rect>,
    window_border_radius: Option<f32>,
}

struct SegmentTrack {
    bounds: Rect,
    members: std::ops::Range<usize>,
}

impl Scene {
    fn empty(material: Backdrop, content_left: f32, content_top: f32) -> Self {
        Self {
            content_left,
            content_top,
            navigation_viewport: None,
            navigation_divider: None,
            navigation_text: 0..0,
            navigation_max: 0.0,
            navigation_offset: 0.0,
            // Window chrome stays at default strength. Preview tiles carry their own material.
            material: material.base(),
            viewport: None,
            footer_height: 0.0,
            footer_status: None,
            scroll_max: 0.0,
            scroll_offset: 0.0,
            text: Vec::new(),
            description_tips: Vec::new(),
            scroll_labels: Vec::new(),
            cards: Vec::new(),
            segment_tracks: Vec::new(),
            status_pills: Vec::new(),
            hero_banner: None,
            brand_art_width: 0.0,
            update_available: false,
            icon_badges: Vec::new(),
            meta_pills: Vec::new(),
            specimen_boxes: Vec::new(),
            section_headers: Vec::new(),
            destination_changes: Vec::new(),
            rule_rows: Vec::new(),
            rule_transitions: Vec::new(),
            disclosure_clips: Vec::new(),
            reveal_regions: Vec::new(),
            activity: None,
            rule_grip_hover: None,
            rule_grip_pressed: None,
            floating_rule: None,
            separators: Vec::new(),
            controls: Vec::new(),
            previews: Vec::new(),
            preview_dark: None,
            app_icon: None,
            caption_icon: None,
            window_border_radius: None,
        }
    }

    fn rule_transition(
        &self, index: usize, range: fn(&RuleRow) -> &std::ops::Range<usize>,
    ) -> Option<&RuleRowTransition> {
        let next = self.rule_transitions.partition_point(|row| range(&row.row).end <= index);
        self.rule_transitions.get(next).filter(|row| range(&row.row).contains(&index))
    }

    fn reveal_region(
        &self, index: usize, range: fn(&RevealRegion) -> &std::ops::Range<usize>,
    ) -> Option<&RevealRegion> {
        self.reveal_regions
            .iter()
            .find(|region| range(region).contains(&index))
    }
}

struct RevealRegion {
    bounds: Rect,
    opacity: f32,
    leaving: bool,
    cards: std::ops::Range<usize>,
    controls: std::ops::Range<usize>,
    text: std::ops::Range<usize>,
    separators: std::ops::Range<usize>,
    segment_tracks: std::ops::Range<usize>,
}

struct DisclosureClip {
    text: std::ops::Range<usize>,
    separators: std::ops::Range<usize>,
    bounds: Rect,
}

struct RuleRowTransition {
    row: RuleRow,
    opacity: f32,
    leaving: bool,
    grip: bool,
}

#[derive(Clone, Default)]
struct RuleRow {
    bounds: Rect,
    offset: f32,
    controls: std::ops::Range<usize>,
    text: std::ops::Range<usize>,
    separators: std::ops::Range<usize>,
    detail_clips: std::ops::Range<usize>,
}

impl RuleRow {
    const GRIP_WIDTH: f32 = Tokens::CONTROL_HEIGHT;

    fn visual_bounds(&self) -> Rect {
        Rect { top: self.bounds.top + self.offset, bottom: self.bounds.bottom + self.offset, ..self.bounds }
    }

    fn grip(&self) -> Rect {
        let top = if self.detail_clips.is_empty() {
            self.bounds.top + self.offset + ((self.bounds.bottom - self.bounds.top - Tokens::CONTROL_HEIGHT) * 0.5).max(0.0)
        } else {
            self.bounds.top + self.offset + Tokens::GAP
        };
        Rect::from_xywh(self.bounds.left, top, Self::GRIP_WIDTH, Tokens::CONTROL_HEIGHT)
    }
}

fn contains(r: &Rect, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
mod layout;
mod plugin_content;
pub(in crate::pane) mod plugin_page;
#[cfg(test)]
use layout::scene;

const CONTROL_MOTION_TIMER: usize = 0x4c5054;
use super::animation::Motion as ToggleMotion;
mod painter;
use painter::Painter;

mod actions;
mod classification;
mod agent;
mod host;
pub(super) use host::{show, show_home, show_plugin, show_updates};
mod panel_window;
pub(super) use panel_window::show as show_panel;
pub(super) use classification::show_organize_preview;

#[cfg(test)]
pub(super) mod tests;
