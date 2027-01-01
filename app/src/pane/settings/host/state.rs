//! Per-window state, partitioned by owner. None of it is serialized.
use super::*;

pub(super) struct Navigation {
    pub(super) page: usize,
    pub(super) selected_plugin: Option<String>,
    pub(super) plugin_document: Option<(String, Result<serde_json::Value, String>)>,
    pub(super) plugin_dirty: bool,
    pub(super) editing_theme: bool,
    pub(super) selected: PanelId,
    pub(super) offset: f32,
    pub(super) reveal_selected: bool,
    pub(super) scroll_page: usize,
    pub(super) backup_offset: usize,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum ShortcutTarget {
    Peek,
    ShowPanels,
}

impl ShortcutTarget {
    pub(super) fn from_action(action: &Action) -> Option<Self> {
        match action {
            Action::PeekShortcut => Some(Self::Peek),
            Action::ShowPanelsShortcut => Some(Self::ShowPanels),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(super) struct InputState {
    pub(super) hover: Option<usize>,
    pub(super) focus: Option<usize>,
    pub(super) keyboard_focus: bool,
    pub(super) pressed: Option<usize>,
    pub(super) hover_tip: interaction::HoverTip,
    pub(super) pending_styles: PendingStyles,
    pub(super) style_input: Option<(bool, String)>,
    pub(super) recording: Option<ShortcutTarget>,
    pub(super) scroll_drag: ScrollDrag,
    pub(super) scroll_hover: Option<usize>,
}

#[derive(Default)]
pub(super) struct FontPicker {
    pub(super) font_choices: Vec<String>,
    pub(super) all_fonts: Vec<String>,
    pub(super) font_load: Option<fonts::CandidateLoad>,
    pub(super) fonts_loaded: bool,
    pub(super) font_load_failed: bool,
    pub(super) font_editor: font_search::Editor,
}

#[derive(Default)]
pub(super) struct Animation {
    pub(super) toggle_motion: motions::ToggleMotions,
    pub(super) interface_motion: motions::InterfaceMotion,
    pub(super) reveal_motions: motions::RevealMotions,
    pub(super) glass_warmup: Option<Rc<crate::pane::wallpaper::GlassWarmup>>,
    pub(super) timer: motions::FrameTimer,
}

impl Navigation {
    pub(super) fn new(selected: PanelId, page: usize) -> Self {
        Self {
            selected,
            page,
            scroll_page: page,
            selected_plugin: None,
            plugin_document: None,
            plugin_dirty: true,
            editing_theme: false,
            offset: 0.0,
            reveal_selected: true,
            backup_offset: 0,
        }
    }
}
