//! Shared, themed dialog used by the desktop client and the standalone updater.
//! Native controls retain keyboard navigation, selection and accessibility names.
use super::{
    MessageKind, ProgressDialogEvent, ProgressDialogNote, ProgressDialogState, ProgressStatusTone,
    normalized,
};
use crate::control_style::{self as style, Palette, colorref, mix_rgb};
use crate::controls::{
    ButtonKind, ProgressBar, Scrollbar, State, Tone,
    motion::{PointerMotion, ScalarMotion, animations_enabled},
};
use crate::native_edit::{self, EditFont};
use luciddesk_core::{Backdrop, BackdropKind};
use luciddesk_window::PlacementScreen;
mod backdrop;
mod corners;
mod render;
use render::Text;
mod material;
mod motion;
mod notes;
mod scrollbar;
use scrollbar::BodyScrollbar;
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    ptr::{null, null_mut},
    sync::atomic::{AtomicI8, Ordering},
    time::{Duration, Instant},
};
use windows::{
    Win32::{Graphics::Gdi::HBRUSH as Brush, UI::WindowsAndMessaging::HICON as Icon},
    core::Owned,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
use windows_sys::wide;

const COPY: i32 = 100;
const HEADING: i32 = 101;
const BODY: i32 = 102;
const BODY_SCROLLBAR: i32 = 103;
const SUBTITLE: i32 = 104;
const PROGRESS_STATUS: i32 = 105;
const CLOSE: i32 = 106;
const BODY_LABEL: i32 = 107;

const POINTER_TIMER: usize = 0x4c47;
const COPIED_TIMER: usize = 0x4c48;
const PROGRESS_TIMER: usize = 0x4c49;
const PROGRESS_FRAME_TIMER: usize = 0x4c4c;
const FIRST_FRAME_TIMER: usize = 0x4c4b;
const COPIED_FEEDBACK_MS: u32 = 1800;
const EM_LINESCROLL: u32 = 0x00b6;
const MK_LBUTTON: usize = 0x0001;
const APP_ICON_RESOURCE: u16 = 1;
const CARD_PAD_X: i32 = 16;
const CARD_PAD_Y: i32 = 12;
const PADDING: i32 = 24;
const HEADING_ICON_SIZE: i32 = 24;
const HEADING_GLYPH_SIZE: f32 = 13.0;
const HEADING_ICON_GAP: f32 = 12.0;
const PROGRESS_STATUS_HEIGHT: i32 = 18;
const PROGRESS_TRACK_GAP: i32 = 8;
const PROGRESS_TRACK_HEIGHT: i32 = 4;
const STATUS_GAP: i32 = 20;
const FOOTER_PADDING: i32 = 18;
const PROGRESS_BAR_DURATION: Duration = Duration::from_millis(220);
const COPIED_MOTION_DURATION: Duration = Duration::from_millis(160);
static THEME: AtomicI8 = AtomicI8::new(-1);
thread_local! {
    static LABELS: RefCell<[String; 4]> = RefCell::new(["OK".into(), "Cancel".into(), "Copy".into(), "Retry copy".into()]);
    static FONT_FAMILY: RefCell<Vec<u16>> = RefCell::new(wide("Segoe UI"));
    static BACKDROP: Cell<BackdropKind> = const { Cell::new(BackdropKind::Mica) };
}
pub fn set_message_labels(ok: &str, cancel: &str, copy: &str, retry_copy: &str) {
    LABELS.with(|labels| {
        *labels.borrow_mut() = [ok.into(), cancel.into(), copy.into(), retry_copy.into()]
    });
}
pub fn set_message_theme(dark: Option<bool>) {
    THEME.store(dark.map_or(-1, i8::from), Ordering::Relaxed);
}
pub fn set_message_backdrop(backdrop: BackdropKind) {
    BACKDROP.set(backdrop);
}
pub fn message_backdrop() -> BackdropKind {
    BACKDROP.get()
}
pub fn set_message_font(family: &str) {
    FONT_FAMILY.with(|font| *font.borrow_mut() = wide(family));
}
pub fn message_is_dark() -> bool {
    match THEME.load(Ordering::Relaxed) {
        0 => false,
        1 => true,
        _ => windows_registry::CURRENT_USER
            .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|key| key.get_value("AppsUseLightTheme"))
            .is_ok_and(|value| {
                value.ty() == windows_registry::Type::U32 && u32::try_from(value).ok() == Some(0)
            }),
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CopyStatus {
    Idle,
    Copied,
    Failed,
}

impl CopyStatus {
    fn from_result(result: windows::core::Result<()>) -> Self {
        match result {
            Ok(()) => Self::Copied,
            Err(error) => {
                luciddesk_diagnostics::log(
                    luciddesk_diagnostics::Level::Error,
                    "ui.dialog.copy",
                    &error.to_string(),
                );
                Self::Failed
            }
        }
    }
}

pub(super) enum Buttons<'a> {
    Dismiss(Option<&'a str>),
    Confirm,
    Action(&'a str),
}

struct Progress<'a> {
    subtitle: Vec<u16>,
    state: RefCell<ProgressDialogState>,
    update: Option<RefCell<&'a mut super::ProgressUpdate<'a>>>,
    track_motion: RefCell<ScalarMotion>,
    fill_motion: RefCell<ScalarMotion>,
    track_reveal: Cell<f32>,
    fill_fraction: Cell<f32>,
    rich_edit: Cell<bool>,
}

struct DetailRow {
    label: Vec<u16>,
    value: Vec<u16>,
}

#[derive(Default)]
struct DetailRowLayout {
    label: RECT,
    value: RECT,
    divider_y: Option<i32>,
}

#[derive(Default)]
struct DetailsLayout {
    intro: RECT,
    rows: Vec<DetailRowLayout>,
    note: RECT,
}

struct Details {
    intro: Vec<u16>,
    rows: Vec<DetailRow>,
    note: Vec<u16>,
    layout: RefCell<DetailsLayout>,
}

#[derive(Default)]
struct DialogBrushes {
    background: Owned<Brush>,
    card: Owned<Brush>,
    footer: Owned<Brush>,
}

struct Dialog<'a> {
    title: Vec<u16>,
    body: Vec<u16>,
    copy_text: Vec<u16>,
    labels: [String; 4],
    renderer: render::Renderer,
    confirmation: bool,
    compact: bool,
    dark: bool,
    kind: MessageKind,
    backdrop: Backdrop,
    progress: Option<Progress<'a>>,
    details: Option<Details>,
    scrollbar: BodyScrollbar,
    window_motion: motion::DialogMotion,
    backdrop_surface: RefCell<Option<backdrop::Backdrop>>,
    live_backdrop: Cell<bool>,
    corners: RefCell<corners::Corners>,
    close_fill: Cell<[f32; 4]>,
    brushes: DialogBrushes,
    edit_font: RefCell<Option<EditFont>>,
    caption_icon: RefCell<render::CaptionIcon>,
    heading_row_height: Cell<i32>,
    card_rect: Cell<RECT>,
    footer_top: Cell<i32>,
    body_rect: Cell<RECT>,
    body_scrolls: Cell<bool>,
    copy_status: Cell<CopyStatus>,
    copied_motion: RefCell<ScalarMotion>,
    scale: Cell<f32>,
    button_hovered: [Cell<bool>; 4],
    button_motion: RefCell<[PointerMotion; 4]>,
    button_press: RefCell<[PointerMotion; 4]>,
}
fn button_index(id: i32) -> Option<usize> {
    match id {
        IDOK => Some(0),
        IDCANCEL => Some(1),
        COPY => Some(2),
        CLOSE => Some(3),
        _ => None,
    }
}
impl Dialog<'_> {
    fn pack_rgba(color: [f32; 4]) -> u32 {
        let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        (ch(color[0]) << 16) | (ch(color[1]) << 8) | ch(color[2])
    }

    fn liquid_glass_worst_content(&self) -> Option<[f32; 4]> {
        if self.backdrop.base() != Backdrop::LiquidGlass {
            return None;
        }
        let veil = luciddesk_window::composition::materials::window_glass_veil(self.dark);
        let glass = [
            f32::from(veil.R) / 255.0,
            f32::from(veil.G) / 255.0,
            f32::from(veil.B) / 255.0,
            f32::from(veil.A) / 255.0,
        ];
        let worst_behind = if self.dark {
            [1.0, 1.0, 1.0, 1.0]
        } else {
            [0.0, 0.0, 0.0, 1.0]
        };
        Some(material::source_over(glass, worst_behind))
    }

    fn palette_for(&self, surface_rgb: u32) -> Palette {
        let palette = Palette::for_theme(self.dark);
        match self.backdrop {
            Backdrop::Solid { .. } => palette.with_background(surface_rgb),
            _ => palette,
        }
    }

    fn content_palette(&self) -> Palette {
        if let Some(content) = self.liquid_glass_worst_content() {
            return Palette::for_theme(self.dark).with_background(Self::pack_rgba(content));
        }
        self.palette_for(self.content_rgb())
    }

    fn card_palette(&self) -> Palette {
        if let Some(content) = self.liquid_glass_worst_content() {
            let card = material::source_over(self.details_card_fill(), content);
            return Palette::for_theme(self.dark).with_background(Self::pack_rgba(card));
        }
        self.palette_for(self.card_rgb())
    }

    fn footer_palette(&self) -> Palette {
        if let Some(content) = self.liquid_glass_worst_content() {
            let footer = material::source_over(self.footer_veil(), content);
            return Palette::for_theme(self.dark).with_background(Self::pack_rgba(footer));
        }
        self.palette_for(self.footer_rgb())
    }

    fn button_palette(&self, kind: ButtonKind, enabled: bool, hover: f32, press: f32) -> Palette {
        if matches!(kind, ButtonKind::Primary) && enabled {
            return self.footer_palette();
        }
        let fill = ButtonKind::material_fill(self.dark, enabled, hover, press);
        if let Some(content) = self.liquid_glass_worst_content() {
            let footer = material::source_over(self.footer_veil(), content);
            let button = material::source_over(fill, footer);
            return Palette::for_theme(self.dark).with_background(Self::pack_rgba(button));
        }
        match self.backdrop {
            Backdrop::Solid { .. } => {
                // Composite the button's exact material fill (enabled or disabled)
                // over the solid footer before adapting text/disabled contrast.
                let button_surface = mix_rgb(self.footer_rgb(), Self::pack_rgba(fill), fill[3]);
                self.palette_for(button_surface)
            }
            _ => Palette::for_theme(self.dark),
        }
    }

    fn has_material(&self) -> bool {
        self.material_color().is_some()
    }

    fn material_color(&self) -> Option<u32> {
        let palette = Palette::for_theme(self.dark);
        match self.backdrop.kind() {
            BackdropKind::Acrylic | BackdropKind::LiquidGlass | BackdropKind::Mica => {
                Some(palette.background)
            }
            BackdropKind::MicaAlt => Some(palette.page_background),
            BackdropKind::Solid | BackdropKind::Translucent => None,
        }
    }

    fn content_rgb(&self) -> u32 {
        match self.backdrop {
            Backdrop::Solid { color, .. } => color & 0x00ff_ffff,
            _ => self
                .material_color()
                .unwrap_or(Palette::for_theme(self.dark).page_background),
        }
    }

    fn card_rgb(&self) -> u32 {
        if self.progress.is_some() && self.backdrop.base() == Backdrop::LiquidGlass {
            // Use the glass tint for both the native controls' matte and the opaque fallback.
            let veil = luciddesk_window::composition::materials::window_glass_veil(self.dark);
            let tint = u32::from_be_bytes([0, veil.R, veil.G, veil.B]);
            return mix_rgb(tint, 0x00ff_ffff, if self.dark { 0.055 } else { 0.35 });
        }
        match self.backdrop {
            Backdrop::Solid { color, .. } => {
                let color = color & 0x00ff_ffff;
                if style::relative_luminance(color) > 0.92 {
                    mix_rgb(color, 0x000000, 0.025)
                } else if self.dark {
                    mix_rgb(color, 0xffffff, 0.06)
                } else {
                    mix_rgb(color, 0xffffff, 0.55)
                }
            }
            _ => Palette::for_theme(self.dark).card,
        }
    }

    fn footer_rgb(&self) -> u32 {
        match self.backdrop {
            Backdrop::Solid { color, .. } => {
                let color = color & 0x00ff_ffff;
                if style::relative_luminance(color) < 0.008 {
                    mix_rgb(color, 0xffffff, 0.05)
                } else if self.dark {
                    mix_rgb(color, 0x000000, 0.16)
                } else {
                    mix_rgb(color, 0x000000, 0.045)
                }
            }
            _ => Palette::for_theme(self.dark).background,
        }
    }

    fn material_surface(&self) -> [f32; 4] {
        if self.live_backdrop.get() {
            return [0.0; 4];
        }
        material::opaque_surface(
            self.material_color()
                .unwrap_or(Palette::for_theme(self.dark).page_background),
        )
    }

    fn footer_veil(&self) -> [f32; 4] {
        if self.dark {
            [0.0, 0.0, 0.0, 0.16]
        } else {
            [0.0, 0.0, 0.0, 0.035]
        }
    }

    fn footer_material_surface(&self) -> [f32; 4] {
        material::source_over(self.footer_veil(), self.material_surface())
    }

    fn content_surface(&self) -> [f32; 4] {
        if self.has_material() {
            self.material_surface()
        } else {
            material::opaque_surface(self.content_rgb())
        }
    }

    fn footer_surface(&self) -> [f32; 4] {
        if self.has_material() {
            self.footer_material_surface()
        } else {
            material::opaque_surface(self.footer_rgb())
        }
    }

    fn details_card_fill(&self) -> [f32; 4] {
        if self.progress.is_some() && self.live_backdrop.get() {
            // Keep the light veil stronger for the darker semantic colors in release notes.
            Palette::rgba(self.card_rgb(), if self.dark { 0.50 } else { 0.84 })
        } else if self.details.is_some() && self.has_material() {
            if self.dark {
                [1.0, 1.0, 1.0, 0.055]
            } else {
                [1.0, 1.0, 1.0, 0.72]
            }
        } else {
            Palette::rgba(self.card_rgb(), 1.0)
        }
    }

    fn details_card_surface(&self) -> [f32; 4] {
        material::source_over(self.details_card_fill(), self.content_surface())
    }

    fn paint_body_control(&self, dc: HDC, rect: RECT, draw: impl Fn(HDC)) {
        let brush = if self.uses_card() {
            self.brushes.card.0
        } else {
            self.brushes.background.0
        };
        let paint = |memory, local| {
            unsafe {
                FillRect(memory, &raw const local, brush);
            }
            draw(memory);
        };
        if self.progress.is_some()
            && self.live_backdrop.get()
            && material::paint_notes_control(
                dc,
                rect,
                self.card_rgb(),
                self.details_card_surface(),
                paint,
            )
        {
            return;
        }
        material::paint_opaque_buffered(dc, rect, paint);
    }

    fn uses_card(&self) -> bool {
        self.progress.is_some() || self.details.is_some() || self.body_scrolls.get()
    }

    fn is_rich_edit(&self) -> bool {
        self.progress
            .as_ref()
            .is_some_and(|progress| progress.rich_edit.get())
    }

    fn close_bounds(&self, width: i32) -> RECT {
        RECT {
            left: width - self.dip(style::CAPTION_BUTTON_WIDTH),
            top: 0,
            right: width,
            bottom: self.dip(style::CAPTION_HEIGHT),
        }
    }

    fn label(&self, index: usize) -> &str {
        if let Some(progress) = &self.progress {
            let state = progress.state.borrow();
            match index {
                0 => return state.primary,
                1 => return state.cancel,
                _ => {}
            }
        }
        if index == 2 && self.copy_status.get() == CopyStatus::Failed {
            return &self.labels[3];
        }
        &self.labels[index]
    }

    fn has_copy(&self) -> bool {
        !self.compact && self.progress.is_none() && self.details.is_none()
    }

    fn background_color(&self) -> u32 {
        colorref(self.content_rgb())
    }
    fn card_background_color(&self) -> u32 {
        colorref(self.card_rgb())
    }
    fn footer_background_color(&self) -> u32 {
        colorref(self.footer_rgb())
    }

    fn content_contrast_rgb(&self) -> Option<u32> {
        if let Some(content) = self.liquid_glass_worst_content() {
            Some(Self::pack_rgba(content))
        } else if matches!(self.backdrop, Backdrop::Solid { .. }) {
            Some(self.content_rgb())
        } else {
            None
        }
    }
    fn body_ink_rgb_for(&self, surface_rgb: u32) -> u32 {
        let base = if self.dark { 0xe6e6e6 } else { 0x2b2b2b };
        if matches!(self.backdrop, Backdrop::Solid { .. })
            || self.backdrop.base() == Backdrop::LiquidGlass
        {
            let toward = if style::contrast_ratio(surface_rgb, 0xffffff)
                >= style::contrast_ratio(surface_rgb, 0x000000)
            {
                0xffffff
            } else {
                0x000000
            };
            style::ensure_contrast(base, surface_rgb, toward, 4.5)
        } else {
            base
        }
    }
    fn content_body_ink_rgb(&self) -> u32 {
        let surface = self
            .content_contrast_rgb()
            .unwrap_or_else(|| self.content_rgb());
        self.body_ink_rgb_for(surface)
    }
    fn body_ink_rgb(&self) -> u32 {
        if self.uses_card() {
            self.body_ink_rgb_for(self.card_rgb())
        } else {
            self.content_body_ink_rgb()
        }
    }
    fn body_ink_color(&self) -> u32 {
        colorref(self.body_ink_rgb())
    }
    fn progress_tone(&self) -> ProgressStatusTone {
        self.progress
            .as_ref()
            .map_or(ProgressStatusTone::Neutral, |progress| {
                progress.state.borrow().status_tone
            })
    }
    fn progress_status_rgb(&self) -> u32 {
        let palette = self.footer_palette();
        match self.progress_tone() {
            ProgressStatusTone::Danger => palette.danger,
            ProgressStatusTone::Success => palette.success,
            ProgressStatusTone::Accent => palette.ink,
            ProgressStatusTone::Neutral => palette.muted,
        }
    }

    fn heading_icon(&self) -> (&'static str, u32) {
        let palette = self.content_palette();
        if self.progress.is_some() {
            if !self.confirmation {
                return (style::HISTORY_ICON, palette.accent_ink);
            }
            return match self.progress_tone() {
                ProgressStatusTone::Success => (style::CHECK_MARK, palette.success),
                ProgressStatusTone::Danger => (style::WARNING, palette.danger),
                _ => (style::DOWNLOAD_ICON, palette.accent_ink),
            };
        }
        match self.kind {
            MessageKind::Error => (style::ERROR_BADGE, palette.danger),
            MessageKind::Warning => {
                let base = if self.dark { 0xf4c468 } else { 0x9d5d00 };
                let color = if let Some(bg) = self.content_contrast_rgb() {
                    let toward = if style::contrast_ratio(bg, 0xffffff)
                        >= style::contrast_ratio(bg, 0x000000)
                    {
                        0xffffff
                    } else {
                        0x000000
                    };
                    style::ensure_contrast(base, bg, toward, 4.5)
                } else {
                    base
                };
                (style::WARNING, color)
            }
            MessageKind::Information => (style::INFO, palette.accent_ink),
        }
    }
    fn horizontal_padding(&self) -> i32 {
        self.px(PADDING)
    }
    fn heading_top(&self) -> i32 {
        // The 40 DIP caption band already gives visual breathing room above the heading.
        self.dip(style::CAPTION_HEIGHT) + self.px(if self.compact { 8 } else { 12 })
    }

    fn heading_icon_bounds(&self) -> RECT {
        let left = self.horizontal_padding();
        let size = self.px(HEADING_ICON_SIZE);
        let row = self.heading_row_height.get().max(size);
        let top = self.heading_top() + (row - size) / 2;
        RECT {
            left,
            top,
            right: left + size,
            bottom: top + size,
        }
    }

    fn update_caption_icon(&self, hwnd: HWND, dpi: u32) {
        unsafe {
            // Each executable embeds its own icon at resource ID 1.
            let icon = LoadImageW(
                GetModuleHandleW(null()),
                usize::from(APP_ICON_RESOURCE) as _,
                IMAGE_ICON,
                GetSystemMetricsForDpi(SM_CXSMICON, dpi),
                GetSystemMetricsForDpi(SM_CYSMICON, dpi),
                0,
            );
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon as isize);
                self.caption_icon
                    .replace(render::CaptionIcon::new(Owned::new(Icon(icon))));
            }
        }
    }

    fn px(&self, value: i32) -> i32 {
        self.dip(value as f32)
    }
    fn dip(&self, value: f32) -> i32 {
        (value * self.scale.get()).round() as i32
    }
}
#[repr(C, align(4))]
struct Template {
    header: DLGTEMPLATE,
    menu: u16,
    class: u16,
    title: u16,
}

pub(super) fn show(
    owner: isize,
    title: &str,
    body: &str,
    kind: MessageKind,
    buttons: Buttons<'_>,
) -> bool {
    show_dialog(
        owner,
        title,
        body,
        kind,
        buttons,
        BACKDROP.get(),
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_details(
    owner: isize,
    title: &str,
    intro: &str,
    rows: &[(String, String)],
    note: &str,
    summary: &str,
    kind: MessageKind,
    action: &str,
) -> bool {
    let details = Details {
        intro: wide(intro),
        rows: rows
            .iter()
            .map(|(label, value)| DetailRow {
                label: wide(label),
                value: wide(value),
            })
            .collect(),
        note: wide(note),
        layout: RefCell::new(DetailsLayout::default()),
    };
    show_dialog(
        owner,
        title,
        summary,
        kind,
        Buttons::Action(action),
        BACKDROP.get(),
        None,
        Some(details),
    )
}

pub(super) fn show_progress<'a>(
    owner: isize,
    title: &str,
    subtitle: &str,
    backdrop: BackdropKind,
    initial: ProgressDialogState,
    update: Option<&'a mut super::ProgressUpdate<'a>>,
) -> bool {
    let library = notes::load_library();
    let body = notes::plain_text(&initial.details);
    let buttons = if update.is_some() {
        Buttons::Confirm
    } else {
        Buttons::Dismiss(None)
    };
    show_dialog(
        owner,
        title,
        &body,
        MessageKind::Information,
        buttons,
        backdrop,
        Some(Progress {
            subtitle: wide(subtitle),
            state: RefCell::new(initial),
            update: update.map(RefCell::new),
            track_motion: RefCell::default(),
            fill_motion: RefCell::default(),
            track_reveal: Cell::default(),
            fill_fraction: Cell::default(),
            rich_edit: Cell::new(library.is_some()),
        }),
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn show_dialog(
    owner: isize,
    title: &str,
    body: &str,
    kind: MessageKind,
    buttons: Buttons<'_>,
    backdrop: BackdropKind,
    progress: Option<Progress<'_>>,
    structured_details: Option<Details>,
) -> bool {
    let dark = message_is_dark();
    let _apartment = luciddesk_window::composition::ComApartment::enter();
    let backdrop = backdrop.window_backdrop(dark);

    let confirmation = !matches!(buttons, Buttons::Dismiss(_));
    let details = match &buttons {
        Buttons::Dismiss(details) => *details,
        _ => None,
    };
    let mut labels = LABELS.with(|labels| labels.borrow().clone());
    let compact = if let Buttons::Action(action) = buttons {
        labels[0] = action.to_owned();
        structured_details.is_none()
    } else {
        false
    };
    let copy_text = wide(copy_text(title, body, details));
    let title = wide(title);
    let body = wide(body);
    let emergency = |title: &[u16], body: &[u16], progress: bool| {
        // Progress callers own their error handling. Never report success on a renderer failure.
        if progress {
            return false;
        }
        let flags = if confirmation {
            MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING
        } else {
            MB_OK | MB_ICONERROR
        };
        unsafe { MessageBoxW(owner as HWND, body.as_ptr(), title.as_ptr(), flags) == IDOK }
    };
    let Ok(renderer) = render::Renderer::new(FONT_FAMILY.with(|family| family.borrow().clone()))
    else {
        return emergency(&title, &body, progress.is_some());
    };
    let mut dialog = Dialog {
        title,
        body,
        copy_text,
        labels,
        renderer,
        confirmation,
        compact,
        dark,
        kind,
        backdrop,
        progress,
        details: structured_details,
        scrollbar: BodyScrollbar::default(),
        window_motion: motion::DialogMotion::default(),
        backdrop_surface: RefCell::default(),
        live_backdrop: Cell::new(false),
        corners: RefCell::default(),
        close_fill: Cell::default(),
        brushes: DialogBrushes::default(),
        edit_font: RefCell::default(),
        caption_icon: RefCell::default(),
        heading_row_height: Cell::new(0),
        card_rect: Cell::new(RECT::default()),
        footer_top: Cell::new(0),
        body_rect: Cell::new(RECT::default()),
        body_scrolls: Cell::new(false),
        copy_status: Cell::new(CopyStatus::Idle),
        copied_motion: RefCell::new(ScalarMotion::settled(0.0)),
        scale: Cell::new(1.0),
        button_hovered: [const { Cell::new(false) }; 4],
        button_motion: RefCell::default(),
        button_press: RefCell::default(),
    };
    let brush = |color| unsafe { Owned::new(Brush(CreateSolidBrush(color))) };
    dialog.brushes = DialogBrushes {
        background: brush(dialog.background_color()),
        card: brush(dialog.card_background_color()),
        footer: brush(dialog.footer_background_color()),
    };
    let template = Template {
        header: DLGTEMPLATE {
            style: WS_POPUP | WS_CLIPCHILDREN,
            dwExtendedStyle: 0,
            cdit: 0,
            x: 0,
            y: 0,
            cx: 320,
            cy: 170,
        },
        menu: 0,
        class: 0,
        title: 0,
    };
    let result = unsafe {
        DialogBoxIndirectParamW(
            null_mut(),
            &raw const template.header,
            owner as HWND,
            Some(procedure),
            (&raw mut dialog) as isize,
        )
    };
    if result == -1 {
        return emergency(&dialog.title, &dialog.body, dialog.progress.is_some());
    }
    dialog.progress.is_some() || result == IDOK as isize
}

fn copy_text(title: &str, body: &str, details: Option<&str>) -> String {
    match details {
        Some(details) => normalized(details),
        None => format!("{title}\r\n\r\n{body}"),
    }
}

unsafe fn create(hwnd: HWND, id: i32, class: *const u16, text: *const u16, style: u32) -> bool {
    let child = unsafe {
        CreateWindowExW(
            0,
            class,
            text,
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            1,
            1,
            hwnd,
            id as usize as _,
            null_mut(),
            null(),
        )
    };
    if child.is_null() {
        return false;
    }
    unsafe {
        SetWindowSubclass(child, Some(control_proc), 1, hwnd as usize);
    }
    true
}

unsafe extern "system" fn control_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    parent: usize,
) -> isize {
    // Dialog keyboard navigation changes pushbutton styles; retain our owner drawing.
    if msg == BM_SETSTYLE {
        return 0;
    }
    let id = unsafe { GetDlgCtrlID(hwnd) };
    if matches!(
        id,
        BODY | BODY_LABEL | BODY_SCROLLBAR | HEADING | SUBTITLE | PROGRESS_STATUS
    ) {
        unsafe {
            let parent = parent as HWND;
            let dialog = GetWindowLongPtrW(parent, GWLP_USERDATA) as *const Dialog;
            if let Some(dialog) = dialog.as_ref() {
                if id == BODY && dialog.progress.is_some() {
                    // Release notes are a reading surface. Keep keyboard scrolling and
                    // accessibility focus without activating the native editing caret.
                    match msg {
                        WM_SETCURSOR => {
                            SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
                            return 1;
                        }
                        WM_LBUTTONDOWN => {
                            SetFocus(hwnd);
                            return 0;
                        }
                        WM_SETFOCUS | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_MOUSEMOVE
                        | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_CONTEXTMENU => return 0,
                        WM_KEYDOWN => {
                            let command = match u16::try_from(wp).unwrap_or_default() {
                                VK_UP => Some(SB_LINEUP),
                                VK_DOWN => Some(SB_LINEDOWN),
                                VK_PRIOR => Some(scrollbar::SB_PAGEUP),
                                VK_NEXT => Some(SB_PAGEDOWN),
                                VK_HOME => Some(SB_TOP),
                                VK_END => Some(SB_BOTTOM),
                                _ => None,
                            };
                            if let Some(command) = command {
                                dialog.scrollbar.vscroll(
                                    GetDlgItem(parent, BODY_SCROLLBAR),
                                    hwnd,
                                    command,
                                );
                                return 0;
                            }
                        }
                        _ => {}
                    }
                }
                if id == BODY_SCROLLBAR {
                    if let Some(result) = dialog.scrollbar.message(
                        hwnd,
                        GetDlgItem(parent, BODY),
                        dialog,
                        msg,
                        wp,
                        lp,
                    ) {
                        return result;
                    }
                } else if id == BODY && msg == WM_MOUSEWHEEL {
                    dialog
                        .scrollbar
                        .wheel(GetDlgItem(parent, BODY_SCROLLBAR), hwnd, wp);
                    return 0;
                } else if id == BODY && msg == WM_VSCROLL {
                    let command = i32::try_from(wp & 0xffff).unwrap();
                    dialog
                        .scrollbar
                        .vscroll(GetDlgItem(parent, BODY_SCROLLBAR), hwnd, command);
                    return 0;
                } else if id == PROGRESS_STATUS
                    && let Some(progress) = &dialog.progress
                {
                    match msg {
                        // Keep the native accessibility text without the STATIC control's immediate repaint.
                        WM_SETTEXT => return DefWindowProcW(hwnd, msg, wp, lp),
                        WM_ERASEBKGND => return 1,
                        WM_PAINT => {
                            let mut paint = PAINTSTRUCT::default();
                            let dc = BeginPaint(hwnd, &raw mut paint);
                            paint_progress_status(hwnd, dc, dialog, progress);
                            EndPaint(hwnd, &paint);
                            return 0;
                        }
                        WM_PRINTCLIENT => {
                            paint_progress_status(hwnd, wp as HDC, dialog, progress);
                            return 0;
                        }
                        _ => {}
                    }
                }
            }
            if let Some(dialog) = dialog.as_ref()
                && (matches!(id, BODY_LABEL | HEADING | SUBTITLE)
                    || id == BODY && dialog.has_material())
            {
                let draw = |dc| {
                    if id == BODY {
                        paint_material_edit(hwnd, dc, dialog);
                    } else {
                        paint_label(hwnd, dc, dialog, id);
                    }
                };
                match msg {
                    WM_ERASEBKGND => return 1,
                    WM_PAINT => {
                        let mut paint = PAINTSTRUCT::default();
                        draw(BeginPaint(hwnd, &raw mut paint));
                        EndPaint(hwnd, &paint);
                        return 0;
                    }
                    WM_PRINTCLIENT => {
                        draw(wp as HDC);
                        return 0;
                    }
                    _ => {}
                }
            }
        }
    }
    let button = button_index(id);
    if msg == WM_ERASEBKGND && button.is_some() {
        return 1;
    }
    if msg == WM_TIMER && wp == POINTER_TIMER {
        unsafe {
            InvalidateRect(hwnd, null(), 0);
        }
        return 0;
    }
    if msg == WM_NCDESTROY && button.is_some() {
        unsafe {
            KillTimer(hwnd, POINTER_TIMER);
        }
    }
    if let Some(index) = button {
        if msg == WM_MOUSEMOVE {
            unsafe {
                let dialog = GetWindowLongPtrW(parent as HWND, GWLP_USERDATA) as *const Dialog;
                let mut bounds = RECT::default();
                GetClientRect(hwnd, &raw mut bounds);
                let point = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                let hover = PtInRect(&bounds, point) != 0;
                if !dialog.is_null() && (*dialog).button_hovered[index].replace(hover) != hover {
                    if hover {
                        crate::input::track_leave(hwnd);
                    }
                    InvalidateRect(hwnd, null(), 0);
                }
            }
        } else if matches!(msg, WM_MOUSELEAVE | WM_CAPTURECHANGED) {
            unsafe {
                let dialog = GetWindowLongPtrW(parent as HWND, GWLP_USERDATA) as *const Dialog;
                if !dialog.is_null()
                    && (msg == WM_CAPTURECHANGED || (*dialog).button_hovered[index].replace(false))
                {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
        }
    }
    if msg == WM_KEYDOWN && wp == b'C' as usize && unsafe { GetKeyState(VK_CONTROL as i32) } < 0 {
        // Preserve native selection copying inside the message body.
        let mut start = 0u32;
        let mut end = 0u32;
        if unsafe { GetDlgCtrlID(hwnd) } == BODY {
            unsafe {
                SendMessageW(
                    hwnd,
                    EM_GETSEL,
                    (&raw mut start) as usize,
                    (&raw mut end) as isize,
                );
            }
        }
        if start == end {
            unsafe {
                SendMessageW(parent as HWND, WM_COMMAND, COPY as usize, 0);
            }
            return 0;
        }
    }
    let result = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
    unsafe {
        if id == BODY {
            let parent = parent as HWND;
            let dialog = GetWindowLongPtrW(parent, GWLP_USERDATA) as *const Dialog;
            if let Some(dialog) = dialog.as_ref()
                && dialog.has_material()
                && (matches!(
                    msg,
                    WM_VSCROLL
                        | WM_MOUSEWHEEL
                        | WM_KEYDOWN
                        | WM_LBUTTONDOWN
                        | WM_LBUTTONUP
                        | WM_LBUTTONDBLCLK
                        | WM_SETFOCUS
                        | WM_KILLFOCUS
                        | WM_SETTEXT
                        | EM_LINESCROLL
                        | EM_SETSEL
                ) || (msg == WM_MOUSEMOVE && (wp & MK_LBUTTON) != 0))
            {
                InvalidateRect(hwnd, null(), 0);
            }
            if matches!(
                msg,
                WM_NCPAINT
                    | WM_VSCROLL
                    | WM_NCLBUTTONDOWN
                    | WM_NCMOUSEMOVE
                    | WM_NCMOUSELEAVE
                    | WM_CAPTURECHANGED
                    | WM_MOUSEWHEEL
                    | WM_KEYDOWN
                    | WM_LBUTTONUP
                    | EM_LINESCROLL
            ) {
                invalidate_scrollbar(parent);
            }
        }
    }
    result
}

unsafe fn paint_material_edit(hwnd: HWND, dc: HDC, dialog: &Dialog<'_>) {
    let mut rect = RECT::default();
    unsafe {
        GetClientRect(hwnd, &raw mut rect);
        dialog.paint_body_control(dc, rect, |mem_dc| {
            DefSubclassProc(hwnd, WM_PRINTCLIENT, mem_dc as usize, PRF_CLIENT as isize);
        });
    }
}

unsafe fn set_progress_notes(edit: HWND, dialog: &Dialog<'_>, notes: &[ProgressDialogNote]) {
    unsafe {
        let card = dialog.card_palette();
        if dialog.is_rich_edit()
            && notes::set_text(
                edit,
                notes,
                &dialog.renderer.family,
                dialog.body_ink_color(),
                colorref(card.ink),
                colorref(card.accent),
                dialog.card_background_color(),
            )
        {
            return;
        }
        SetWindowTextW(edit, wide(notes::plain_text(notes)).as_ptr());
    }
}

unsafe fn paint_progress_status(hwnd: HWND, dc: HDC, dialog: &Dialog<'_>, progress: &Progress<'_>) {
    let mut rect = RECT::default();
    let state = progress.state.borrow();
    let palette = dialog.footer_palette();
    let bar_tone = if state.status_tone == ProgressStatusTone::Success {
        Tone::Success
    } else {
        Tone::Accent
    };
    unsafe {
        GetClientRect(hwnd, &raw mut rect);
        dialog.paint(
            dc,
            rect,
            &palette,
            dialog.footer_surface(),
            |canvas, local| {
                if !state.status.is_empty() {
                    let text = wide(normalized(&state.status));
                    let mut label = local;
                    let line = dialog.px(PROGRESS_STATUS_HEIGHT);
                    let height = dialog.text_height(&text, Text::Status, local.right);
                    if state.download_percent.is_some() {
                        label.bottom -= dialog.px(PROGRESS_TRACK_HEIGHT + PROGRESS_TRACK_GAP);
                        label.top =
                            (label.bottom - height - (line - height).max(0) / 2).max(local.top);
                    } else {
                        label.top += (local.bottom - local.top + line - height).max(0) / 2;
                    }
                    canvas.label(label, &text, Text::Status, dialog.progress_status_rgb());
                }
                if state.download_percent.is_some() && progress.track_reveal.get() > 0.0 {
                    let mut track = canvas.bounds(RECT {
                        top: local.bottom - dialog.px(PROGRESS_TRACK_HEIGHT),
                        ..local
                    });
                    track.width *= progress.track_reveal.get();
                    ProgressBar::paint_fraction_with_tone(
                        canvas,
                        track,
                        progress.fill_fraction.get(),
                        bar_tone,
                    );
                }
            },
        );
    }
}

fn layout_details(
    dialog: &Dialog<'_>,
    details: &Details,
    width: i32,
    padding: i32,
    heading_left: i32,
    heading_width: i32,
    heading_bottom: i32,
) -> (RECT, i32) {
    let mut plan = DetailsLayout::default();
    let intro_h = dialog.text_height(&details.intro, Text::Body, heading_width);
    let card_top = if intro_h > 0 {
        let top = heading_bottom + dialog.px(6);
        plan.intro = RECT {
            left: heading_left,
            top,
            right: heading_left + heading_width,
            bottom: top + intro_h,
        };
        plan.intro.bottom + dialog.px(16)
    } else {
        heading_bottom + dialog.px(16)
    };
    let card_left = padding;
    let card_right = width - padding;
    let card_pad_x = dialog.px(CARD_PAD_X);
    let card_pad_y = dialog.px(CARD_PAD_Y);
    let inner_left = card_left + card_pad_x;
    let inner_right = card_right - card_pad_x;
    let inner_width = (inner_right - inner_left).max(1);
    let mut y = card_top + card_pad_y;
    for (index, row) in details.rows.iter().enumerate() {
        let divider_y = (index > 0).then(|| {
            let line_y = y + dialog.px(10);
            y = line_y + 1 + dialog.px(10);
            line_y
        });
        let label_h = dialog.text_height(&row.label, Text::Small, inner_width);
        let label = RECT {
            left: inner_left,
            top: y,
            right: inner_right,
            bottom: y + label_h,
        };
        if label_h > 0 {
            y += label_h + dialog.px(3);
        }
        let value_h = dialog.text_height(&row.value, Text::Body, inner_width);
        let value = RECT {
            left: inner_left,
            top: y,
            right: inner_right,
            bottom: y + value_h,
        };
        y += value_h;
        plan.rows.push(DetailRowLayout {
            label,
            value,
            divider_y,
        });
    }
    let card = RECT {
        left: card_left,
        top: card_top,
        right: card_right,
        bottom: y + card_pad_y,
    };
    let note_h = dialog.text_height(&details.note, Text::Small, inner_width);
    let content_bottom = if note_h > 0 {
        let top = card.bottom + dialog.px(12);
        plan.note = RECT {
            left: card_left,
            top,
            right: card_right,
            bottom: top + note_h,
        };
        plan.note.bottom
    } else {
        card.bottom
    };
    *details.layout.borrow_mut() = plan;
    (card, content_bottom)
}

fn paint_label(hwnd: HWND, dc: HDC, dialog: &Dialog<'_>, id: i32) {
    let mut rect = RECT::default();
    unsafe {
        GetClientRect(hwnd, &raw mut rect);
    }
    let palette = dialog.content_palette();
    let (text, role, rgb) = match id {
        HEADING => (&dialog.title, Text::Heading, palette.ink),
        BODY_LABEL => (&dialog.body, Text::Body, dialog.content_body_ink_rgb()),
        _ => (
            &dialog.progress.as_ref().unwrap().subtitle,
            Text::Small,
            palette.muted,
        ),
    };
    dialog.paint(
        dc,
        rect,
        &palette,
        dialog.content_surface(),
        |frame, local| {
            frame.label(local, text, role, rgb);
        },
    );
}

fn paint_dialog(hwnd: HWND, dc: HDC, dialog: &Dialog<'_>) {
    let mut client = RECT::default();
    unsafe {
        GetClientRect(hwnd, &raw mut client);
    }
    let palette = dialog.content_palette();
    let width = client.right;
    let size = dialog.px(16);
    let height = dialog.dip(style::CAPTION_HEIGHT);
    let left = dialog.px(12);
    let icon = dialog.caption_icon.borrow().bitmap.clone();
    let text_left = if icon.is_none() {
        left
    } else {
        left + size + dialog.px(8)
    };
    let bounds = RECT {
        left: text_left,
        top: 1,
        right: dialog.close_bounds(width).left - dialog.px(12),
        bottom: height,
    };
    dialog.paint(
        dc,
        client,
        &palette,
        dialog.content_surface(),
        |canvas, local| {
            let split = dialog.footer_top.get();
            if split > 0 && split < local.bottom {
                canvas.background(
                    RECT {
                        top: split,
                        ..local
                    },
                    dialog.footer_surface(),
                );
                canvas.fill_px(
                    RECT {
                        left: 1,
                        top: split,
                        right: width - 1,
                        bottom: split + 1,
                    },
                    0.0,
                    palette.divider(),
                );
            }
            if let Some(icon) = &icon {
                let top = (height - size) / 2;
                canvas.caption_icon(
                    RECT {
                        left,
                        top,
                        right: left + size,
                        bottom: top + size,
                    },
                    icon,
                );
            }
            canvas.label(bounds, &wide("LucidDesk"), Text::Caption, palette.muted);
            let (glyph, rgb) = dialog.heading_icon();
            canvas.badge(dialog.heading_icon_bounds(), glyph, rgb, dialog.dark);
            let scale = dialog.scale.get();
            if dialog.uses_card() {
                let card = dialog.card_rect.get();
                let radius = style::CARD_RADIUS * scale;
                let tinted =
                    dialog.has_material() || matches!(dialog.backdrop, Backdrop::Solid { .. });
                canvas.fill_px(card, radius, dialog.details_card_fill());
                canvas.stroke_px(card, radius, 1.0, palette.card_border_rgba(tinted));
            }
            if let Some(details) = &dialog.details {
                let card = dialog.card_palette();
                let plan = details.layout.borrow();
                canvas.label(
                    plan.intro,
                    &details.intro,
                    Text::Body,
                    dialog.content_body_ink_rgb(),
                );
                for (row, layout) in details.rows.iter().zip(&plan.rows) {
                    if let Some(top) = layout.divider_y {
                        canvas.fill_px(
                            RECT {
                                top,
                                bottom: top + 1,
                                ..layout.label
                            },
                            0.0,
                            card.divider(),
                        );
                    }
                    canvas.label(layout.label, &row.label, Text::Small, card.muted);
                    canvas.label(layout.value, &row.value, Text::Body, card.ink);
                }
                canvas.label(plan.note, &details.note, Text::Small, palette.muted);
            }
            canvas.rim(
                local,
                style::WINDOW_RADIUS * scale,
                style::panel_border_gradient(dialog.dark, 1.0),
            );
        },
    );
}

unsafe fn invalidate_scrollbar(dialog: HWND) {
    unsafe {
        let bar = GetDlgItem(dialog, BODY_SCROLLBAR);
        if !bar.is_null() {
            InvalidateRect(bar, null(), 0);
        }
    }
}

unsafe fn work_area(hwnd: HWND) -> RECT {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
            &raw mut monitor,
        );
    }
    monitor.rcWork
}

fn present_corners(hwnd: HWND, dialog: &Dialog<'_>) {
    let Ok(mut corners) = dialog.corners.try_borrow_mut() else {
        return;
    };
    if !corners.available() {
        return;
    }
    let mut bounds = RECT::default();
    if unsafe { IsWindowVisible(hwnd) == 0 || GetWindowRect(hwnd, &raw mut bounds) == 0 } {
        corners.hide();
        return;
    }
    let radius = style::WINDOW_RADIUS * dialog.scale.get();
    if !corners.present(
        bounds,
        radius,
        dialog.window_motion.opacity(),
        style::panel_border_gradient(dialog.dark, 1.0),
        [dialog.content_surface(), dialog.footer_surface()],
        dialog.close_fill.get(),
    ) {
        *corners = corners::Corners::default();
        material::apply_rounded_region(
            hwnd,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            radius,
            false,
        );
    }
}

fn sync_backdrop(hwnd: HWND, dialog: &Dialog<'_>) {
    let Ok(mut surface) = dialog.backdrop_surface.try_borrow_mut() else {
        return;
    };
    let Some(backdrop) = surface.as_mut() else {
        return;
    };
    // Set alpha before the backdrop can be shown at its first position.
    let failed = backdrop
        .set_opacity(dialog.window_motion.opacity())
        .and_then(|()| backdrop.sync(hwnd, style::WINDOW_RADIUS * dialog.scale.get()))
        .is_err();
    if failed {
        surface.take();
        drop(surface);
        dialog.live_backdrop.set(false);
        backdrop::redirect_foreground(hwnd, false);
        unsafe {
            InvalidateRect(hwnd, null(), 1);
            RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
        }
    }
}

fn schedule_backdrop(hwnd: HWND, dialog: &Dialog<'_>) {
    if dialog.backdrop_surface.borrow().is_some()
        && unsafe { SetTimer(hwnd, FIRST_FRAME_TIMER, USER_TIMER_MINIMUM, None) } == 0
    {
        dialog.backdrop_surface.borrow_mut().take();
        if dialog.live_backdrop.replace(false) {
            backdrop::redirect_foreground(hwnd, false);
        }
    }
}

fn dismiss_dialog(hwnd: HWND, dialog: &Dialog<'_>, result: isize) {
    if dialog.window_motion.closing() {
        return;
    }
    unsafe {
        KillTimer(hwnd, FIRST_FRAME_TIMER);
        // A quick cancel can beat the first reveal tick.
        if dialog.window_motion.opacity() == 0 {
            EndDialog(hwnd, result);
            return;
        }
    }
    dialog
        .window_motion
        .dismiss(hwnd, dialog.scale.get(), result);
}

unsafe fn position_dialog(
    hwnd: HWND,
    dialog: &Dialog<'_>,
    width: i32,
    height: i32,
    work: RECT,
    center: bool,
) {
    unsafe {
        let mut current = RECT::default();
        GetWindowRect(hwnd, &raw mut current);
        let max_y = (work.bottom - height).max(work.top);
        let (x, y) = if center {
            let owner = GetWindow(hwnd, GW_OWNER);
            let mut anchor = RECT::default();
            if owner.is_null()
                || IsIconic(owner) != 0
                || GetWindowRect(owner, &raw mut anchor) == 0
                || anchor.right <= anchor.left
                || anchor.bottom <= anchor.top
            {
                anchor = work;
            }
            luciddesk_window::centered_origin(work, anchor, width, height)
        } else if height > current.bottom - current.top {
            (current.left, current.top.min(max_y))
        } else {
            (current.left, current.top)
        };
        if (x, y, x + width, y + height)
            != (current.left, current.top, current.right, current.bottom)
        {
            if !center {
                dialog.window_motion.cancel_slide();
            }
            SetWindowPos(
                hwnd,
                null_mut(),
                x,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if center || (width, height) != (current.right - current.left, current.bottom - current.top)
        {
            let antialias = dialog.corners.borrow().available();
            material::apply_rounded_region(
                hwnd,
                width,
                height,
                style::WINDOW_RADIUS * dialog.scale.get(),
                antialias,
            );
            present_corners(hwnd, dialog);
        }
        if center || width != current.right - current.left {
            let close = dialog.close_bounds(width);
            MoveWindow(
                GetDlgItem(hwnd, CLOSE),
                close.left,
                close.top,
                close.right - close.left,
                close.bottom - close.top,
                1,
            );
        }
    }
}

unsafe fn layout_buttons(hwnd: HWND, dialog: &Dialog<'_>, width: i32, top: i32) -> i32 {
    unsafe {
        let padding = dialog.horizontal_padding();
        let control_height = dialog.dip(style::HEIGHT);

        // Labels may be considerably wider in translated locales.
        let gap = dialog.dip(style::BUTTON_GAP);
        let measure_button = |index: usize, min_w: i32, pad_x: f32| {
            let metrics = dialog.measure(&wide(dialog.label(index)), Text::Button, 100_000);
            (metrics.width.ceil() as i32 + dialog.dip(pad_x)).max(dialog.px(min_w))
        };
        let (primary_width, cancel_width, copy_width) =
            if dialog.progress.is_some() && dialog.confirmation {
                let reserve = if stacked_progress(dialog, width) {
                    0
                } else {
                    dialog.px(STATUS_GAP + 160)
                };
                let max_pair = (width - padding * 2 - gap - reserve).max(dialog.px(160));
                let mut primary_w = measure_button(0, 116, style::BUTTON_PADDING * 2.0 + 4.0);
                let mut cancel_w = measure_button(1, 96, style::BUTTON_PADDING * 2.0);
                if primary_w + cancel_w > max_pair {
                    primary_w = primary_w.min(max_pair / 2);
                    cancel_w = cancel_w.min(max_pair - primary_w);
                }
                (primary_w, cancel_w, 0)
            } else {
                let button_count = if dialog.confirmation && dialog.has_copy() {
                    3
                } else {
                    2
                };
                let button_width = (0..4)
                    .filter(|index| {
                        (*index != 1 || dialog.confirmation) && (*index < 2 || dialog.has_copy())
                    })
                    .map(|index| measure_button(index, 96, style::BUTTON_PADDING * 2.0))
                    .max()
                    .unwrap_or(dialog.px(96))
                    .min((width - padding * 2 - gap * (button_count - 1)) / button_count);
                (button_width, button_width, button_width)
            };

        let primary_left = width - padding - primary_width;
        if dialog.has_copy() {
            MoveWindow(
                GetDlgItem(hwnd, COPY),
                padding,
                top,
                copy_width,
                control_height,
                1,
            );
        }
        MoveWindow(
            GetDlgItem(hwnd, IDOK),
            primary_left,
            top,
            primary_width,
            control_height,
            1,
        );
        if dialog.confirmation {
            let cancel_left = primary_left - gap - cancel_width;
            MoveWindow(
                GetDlgItem(hwnd, IDCANCEL),
                cancel_left,
                top,
                cancel_width,
                control_height,
                1,
            );
            cancel_left
        } else {
            primary_left
        }
    }
}

// Animate only the buffered status control. Resizing the top-level HWND for
// every frame would recreate the glass backdrop and invalidate the notes.
unsafe fn progress_frame(hwnd: HWND, progress: &Progress<'_>, now: Instant) {
    let percent = progress.state.borrow().download_percent;
    let target = f32::from(percent.unwrap_or(0).min(100)) / 100.0;
    let sample = |animated| {
        let (reveal, opening) = progress.track_motion.borrow_mut().retarget(
            f32::from(percent.is_some()),
            now,
            animated,
            PROGRESS_BAR_DURATION,
        );
        let (fill, filling) = progress.fill_motion.borrow_mut().retarget(
            target,
            now,
            animated,
            PROGRESS_BAR_DURATION,
        );
        progress.track_reveal.set(reveal);
        progress.fill_fraction.set(fill);
        opening || filling
    };
    unsafe {
        if !sample(percent.is_some() && animations_enabled()) {
            KillTimer(hwnd, PROGRESS_FRAME_TIMER);
        } else if SetTimer(hwnd, PROGRESS_FRAME_TIMER, USER_TIMER_MINIMUM, None) == 0 {
            sample(false);
        }
        InvalidateRect(GetDlgItem(hwnd, PROGRESS_STATUS), null(), 0);
    }
}

fn stacked_progress(dialog: &Dialog<'_>, width: i32) -> bool {
    dialog.confirmation && width < dialog.px(500)
}

unsafe fn layout_progress_footer(
    hwnd: HWND,
    dialog: &Dialog<'_>,
    width: i32,
    work: RECT,
    center: bool,
) {
    let padding = dialog.horizontal_padding();
    let footer_padding = dialog.px(FOOTER_PADDING);
    let row_top = dialog.footer_top.get() + footer_padding;
    let button_height = dialog.dip(style::HEIGHT);
    let status_height =
        dialog.px(PROGRESS_STATUS_HEIGHT + PROGRESS_TRACK_GAP + PROGRESS_TRACK_HEIGHT);
    // Reserve a separate row on narrow displays before the download starts.
    let stacked = stacked_progress(dialog, width);
    let button_top = if stacked {
        row_top + status_height + dialog.px(10)
    } else {
        row_top
    };
    unsafe {
        position_dialog(
            hwnd,
            dialog,
            width,
            button_top + button_height + footer_padding,
            work,
            center,
        );
        let left = layout_buttons(hwnd, dialog, width, button_top);
        let right = if stacked {
            width - padding
        } else {
            left - dialog.px(STATUS_GAP)
        };
        let status = GetDlgItem(hwnd, PROGRESS_STATUS);
        let state = dialog.progress.as_ref().unwrap().state.borrow();
        let visible = state.download_percent.is_some() || !state.status.is_empty();
        // Long translations can wrap into the top padding without resizing the window.
        let extra_line = dialog.px(PROGRESS_STATUS_HEIGHT);
        let top = row_top + (button_height - status_height) / 2 - extra_line;
        SetWindowPos(
            status,
            null_mut(),
            padding,
            top,
            (right - padding).max(1),
            status_height + extra_line,
            SWP_NOZORDER
                | SWP_NOACTIVATE
                | if visible {
                    SWP_SHOWWINDOW
                } else {
                    SWP_HIDEWINDOW
                },
        );
    }
}

unsafe fn layout(hwnd: HWND, dialog: &Dialog<'_>, dpi: u32, work: RECT, center: bool) {
    unsafe {
        let dpi = dpi.max(96);
        dialog.scale.set(dpi as f32 / 96.0);
        dialog.update_caption_icon(hwnd, dpi);
        // Only the native selectable EDIT requires an HFONT. RichEdit uses
        // its own character formatting for release notes.
        let edit = GetDlgItem(hwnd, BODY);
        let mut line_height = dialog.dip(style::TEXT);
        if !edit.is_null()
            && !dialog.is_rich_edit()
            && let Some(font) = EditFont::clear_type(&dialog.renderer.family, line_height)
        {
            font.apply(edit, true);
            line_height =
                line_height.max(native_edit::line_height(edit, font.handle()).unwrap_or(0));
            dialog.edit_font.replace(Some(font));
        }
        let width = dialog
            .px(if dialog.progress.is_some() {
                580
            } else if dialog.compact {
                420
            } else {
                520
            })
            .min((work.right - work.left - dialog.px(32)).max(dialog.px(240)));
        let padding = dialog.horizontal_padding();
        let header_top = dialog.heading_top();
        let is_progress = dialog.progress.is_some();
        let heading_inset = dialog.dip(HEADING_ICON_SIZE as f32 + HEADING_ICON_GAP);
        let heading_left = padding + heading_inset;
        let heading_width = (width - heading_left - padding).max(1);
        let heading = dialog.measure(&dialog.title, Text::Heading, heading_width);
        let first_line = (heading.height / heading.lineCount.max(1) as f32).ceil() as i32;
        dialog
            .heading_row_height
            .set(first_line.max(dialog.px(HEADING_ICON_SIZE)));
        let heading_height = (heading.height.ceil() as i32).max(dialog.heading_row_height.get());
        let subtitle_height = dialog.progress.as_ref().map_or(0, |progress| {
            dialog.text_height(&progress.subtitle, Text::Small, heading_width)
        });
        if let Some(details) = &dialog.details {
            let (card, content_bottom) = layout_details(
                dialog,
                details,
                width,
                padding,
                heading_left,
                heading_width,
                header_top + heading_height,
            );
            let control_height = dialog.dip(style::HEIGHT);
            let footer_padding = dialog.px(FOOTER_PADDING);
            let divider = content_bottom + dialog.px(20);
            let bottom = divider + footer_padding;
            let height = bottom + control_height + footer_padding;
            dialog.body_scrolls.set(false);
            dialog.card_rect.set(card);
            dialog.body_rect.set(card);
            dialog.footer_top.set(divider);
            position_dialog(hwnd, dialog, width, height, work, center);
            layout_buttons(hwnd, dialog, width, bottom);
            MoveWindow(
                GetDlgItem(hwnd, HEADING),
                heading_left,
                header_top,
                heading_width,
                heading_height,
                1,
            );
            InvalidateRect(hwnd, null(), 1);
            return;
        }
        let card_pad_x = dialog.px(CARD_PAD_X);
        let card_pad_y = dialog.px(CARD_PAD_Y);
        let (subtitle_top, card_top, mut body_left, mut body_top, mut body_width) = if is_progress {
            let subtitle_top = header_top + heading_height + dialog.px(3);
            let card_top = subtitle_top + subtitle_height + dialog.px(16);
            (
                subtitle_top,
                card_top,
                padding + card_pad_x,
                card_top + card_pad_y,
                width - 2 * padding - 2 * card_pad_x,
            )
        } else {
            let body_top = header_top + heading_height + dialog.px(8);
            let card_top = header_top + heading_height + dialog.px(16);
            (body_top, card_top, heading_left, body_top, heading_width)
        };
        let work_height = work.bottom - work.top;
        // Allow for two footer rows on narrow screens.
        let footer_reserve = dialog.px(150);
        let body_limit = if is_progress {
            (work_height - body_top - footer_reserve).max(dialog.px(80))
        } else {
            (work_height * 2 / 3 - dialog.px(180)).max(dialog.px(52))
        };
        #[cfg(test)]
        let body_limit = tests::PREVIEW_BODY_LIMIT.with(|limit| {
            limit
                .get()
                .map_or(body_limit, |dip| body_limit.min(dialog.px(dip)))
        });
        // Measure the edit's own wrapped lines with the full text width before reserving a bar.
        MoveWindow(edit, body_left, body_top, body_width, body_limit, 0);
        let lines = SendMessageW(edit, EM_GETLINECOUNT, 0, 0) as i32;
        let text_height = if is_progress {
            0
        } else {
            dialog
                .text_height(&dialog.body, Text::Body, body_width)
                .max(lines.saturating_mul(line_height))
                .saturating_add(dialog.px(4))
        };
        let (card_height, body_height, scrolls) = if is_progress {
            let max_card = (work_height - card_top - footer_reserve).max(dialog.px(120));
            let card_h = dialog.px(340).min(max_card);
            let inner_h = (card_h - 2 * card_pad_y).max(dialog.px(52));
            MoveWindow(edit, body_left, body_top, body_width, inner_h, 0);
            let scrolls = dialog
                .scrollbar
                .measure(edit, line_height, dialog.is_rich_edit());
            (card_h, inner_h, scrolls)
        } else if text_height > body_limit {
            let max_card = (body_limit + 2 * card_pad_y).max(dialog.px(120));
            let card_h = (text_height + 2 * card_pad_y).min(max_card);
            let inner_h = (card_h - 2 * card_pad_y).max(dialog.px(52));
            body_left = padding + card_pad_x;
            body_top = card_top + card_pad_y;
            body_width = (width - 2 * padding - 2 * card_pad_x).max(1);
            MoveWindow(edit, body_left, body_top, body_width, inner_h, 0);
            let scrolls = dialog.scrollbar.measure(edit, line_height, false);
            (card_h, inner_h, scrolls)
        } else {
            let h = text_height
                .max(dialog.px(if dialog.compact { 20 } else { 44 }))
                .min(body_limit);
            (h, h, false)
        };
        dialog.body_scrolls.set(scrolls);
        let uses_card = dialog.uses_card();
        if uses_card {
            let card = RECT {
                left: padding,
                top: card_top,
                right: width - padding,
                bottom: card_top + card_height,
            };
            dialog.card_rect.set(card);
            dialog.body_rect.set(card);
            if is_progress {
                dialog.footer_top.set(card.bottom + dialog.px(18));
                layout_progress_footer(hwnd, dialog, width, work, center);
            } else {
                let control_height = dialog.dip(style::HEIGHT);
                let footer_padding = dialog.px(FOOTER_PADDING);
                let divider = card.bottom + dialog.px(20);
                let bottom = divider + footer_padding;
                let height = bottom + control_height + footer_padding;
                dialog.footer_top.set(divider);
                position_dialog(hwnd, dialog, width, height, work, center);
                layout_buttons(hwnd, dialog, width, bottom);
            }
        } else {
            dialog.card_rect.set(RECT::default());
            dialog.body_rect.set(RECT {
                left: body_left,
                top: body_top,
                right: body_left + body_width,
                bottom: body_top + body_height,
            });
            let control_height = dialog.dip(style::HEIGHT);
            let footer_padding = dialog.px(FOOTER_PADDING);
            let divider = body_top + body_height + dialog.px(20);
            let bottom = divider + footer_padding;
            let height = bottom + control_height + footer_padding;
            dialog.footer_top.set(divider);
            position_dialog(hwnd, dialog, width, height, work, center);
            layout_buttons(hwnd, dialog, width, bottom);
        }
        MoveWindow(
            GetDlgItem(hwnd, HEADING),
            heading_left,
            header_top,
            heading_width,
            heading_height,
            1,
        );
        let bar = GetDlgItem(hwnd, BODY_SCROLLBAR);
        let label = GetDlgItem(hwnd, BODY_LABEL);
        if uses_card {
            let card = dialog.card_rect.get();
            let gutter = if scrolls {
                dialog.dip(Scrollbar::GUTTER)
            } else {
                0
            };
            let edit_width = if scrolls {
                (card.right - gutter - dialog.px(4) - body_left).max(1)
            } else {
                body_width
            };
            if !label.is_null() {
                ShowWindow(label, SW_HIDE);
            }
            MoveWindow(edit, body_left, body_top, edit_width, body_height, 1);
            ShowWindow(edit, SW_SHOWNOACTIVATE);
            if scrolls {
                dialog
                    .scrollbar
                    .measure(edit, line_height, dialog.is_rich_edit());
                SetWindowPos(
                    bar,
                    null_mut(),
                    card.right - gutter - dialog.px(2),
                    card.top + dialog.px(6),
                    gutter,
                    card_height - dialog.px(12),
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                InvalidateRect(bar, null(), 0);
            } else {
                ShowWindow(bar, SW_HIDE);
            }
            if is_progress {
                MoveWindow(
                    GetDlgItem(hwnd, SUBTITLE),
                    heading_left,
                    subtitle_top,
                    heading_width,
                    subtitle_height,
                    1,
                );
            }
        } else {
            ShowWindow(edit, SW_HIDE);
            MoveWindow(label, body_left, body_top, body_width, body_height, 1);
            ShowWindow(label, SW_SHOWNOACTIVATE);
            ShowWindow(bar, SW_HIDE);
        }
        InvalidateRect(hwnd, null(), 1);
    }
}

unsafe fn refresh_progress(hwnd: HWND, dialog: &Dialog<'_>, event: Option<ProgressDialogEvent>) {
    let Some(progress) = &dialog.progress else {
        return;
    };
    let previous = if let Some(event) = event {
        {
            let state = progress.state.borrow();
            if matches!(event, ProgressDialogEvent::Primary) && !state.primary_enabled
                || matches!(event, ProgressDialogEvent::Cancel) && !state.cancel_enabled
            {
                return;
            }
        }
        let next = {
            let Some(callback) = &progress.update else {
                dismiss_dialog(hwnd, dialog, IDCANCEL as isize);
                return;
            };
            let Ok(mut update) = callback.try_borrow_mut() else {
                return;
            };
            update(event)
        };
        let Some(next) = next else {
            dismiss_dialog(hwnd, dialog, IDCANCEL as isize);
            return;
        };
        let mut state = progress.state.borrow_mut();
        if *state == next {
            return;
        }
        Some(std::mem::replace(&mut *state, next))
    } else {
        None
    };
    let (body, status, tone_changed, progress_changed, footer_changed, primary, cancel) = {
        let state = progress.state.borrow();
        let old = previous.as_ref();
        let body = old
            .filter(|old| old.details != state.details)
            .map(|_| state.details.clone());
        let status = old
            .is_none_or(|old| old.status != state.status)
            .then(|| wide(normalized(&state.status)));
        let tone_changed = old.is_none_or(|old| old.status_tone != state.status_tone);
        let progress_changed = old.is_none_or(|old| old.download_percent != state.download_percent);
        let footer_changed = old.is_some_and(|old| {
            old.primary != state.primary
                || old.cancel != state.cancel
                || old.status.is_empty() != state.status.is_empty()
                || old.download_percent.is_some() != state.download_percent.is_some()
        });
        (
            body,
            status,
            tone_changed,
            progress_changed,
            footer_changed,
            (state.primary, state.primary_enabled),
            (state.cancel, state.cancel_enabled),
        )
    };
    unsafe {
        let progress_hwnd = GetDlgItem(hwnd, PROGRESS_STATUS);
        if let Some(status) = &status {
            SetWindowTextW(progress_hwnd, status.as_ptr());
        }
        if progress_changed {
            progress_frame(hwnd, progress, Instant::now());
        }
        if let Some(body) = body {
            set_progress_notes(GetDlgItem(hwnd, BODY), dialog, &body);
            layout(hwnd, dialog, GetDpiForWindow(hwnd), work_area(hwnd), false);
        } else if footer_changed {
            let mut client = RECT::default();
            GetClientRect(hwnd, &raw mut client);
            layout_progress_footer(hwnd, dialog, client.right, work_area(hwnd), false);
        }
        if tone_changed {
            InvalidateRect(hwnd, &dialog.heading_icon_bounds(), 1);
        }
        if !progress_changed && (status.is_some() || tone_changed) {
            InvalidateRect(progress_hwnd, null(), 0);
        }
        let primary_hwnd = GetDlgItem(hwnd, IDOK);
        let cancel_hwnd = GetDlgItem(hwnd, IDCANCEL);
        let close_hwnd = GetDlgItem(hwnd, CLOSE);
        for (button, (label, enabled), old) in [
            (
                primary_hwnd,
                primary,
                previous
                    .as_ref()
                    .map(|old| (old.primary, old.primary_enabled)),
            ),
            (
                cancel_hwnd,
                cancel,
                previous
                    .as_ref()
                    .map(|old| (old.cancel, old.cancel_enabled)),
            ),
        ] {
            let label_changed = old.is_some_and(|(old, _)| old != label);
            let enabled_changed = old.is_none_or(|(_, old)| old != enabled);
            if label_changed {
                SetWindowTextW(button, wide(label).as_ptr());
            }
            if enabled_changed {
                EnableWindow(button, i32::from(enabled));
                if button == cancel_hwnd && !close_hwnd.is_null() {
                    EnableWindow(close_hwnd, i32::from(enabled));
                    InvalidateRect(close_hwnd, null(), 0);
                }
            }
            if label_changed || enabled_changed {
                InvalidateRect(button, null(), 0);
            }
        }
        let focus = GetFocus();
        if focus == primary_hwnd && !primary.1 || focus == cancel_hwnd && !cancel.1 {
            SetFocus(if cancel.1 {
                cancel_hwnd
            } else {
                GetDlgItem(hwnd, BODY)
            });
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        }
        let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog;
        if pointer.is_null() {
            return 0;
        }
        let dialog = &*pointer;
        if msg == WM_TIMER && wp == FIRST_FRAME_TIMER {
            if !dialog.window_motion.active() && IsWindowVisible(hwnd) != 0 {
                KillTimer(hwnd, FIRST_FRAME_TIMER);
                sync_backdrop(hwnd, dialog);
                present_corners(hwnd, dialog);
            }
            return 1;
        }
        if msg == WM_TIMER && wp == motion::TIMER {
            if IsWindowVisible(hwnd) == 0 && !dialog.window_motion.closing() {
                return 1;
            }
            dialog.window_motion.tick(hwnd);
            sync_backdrop(hwnd, dialog);
            present_corners(hwnd, dialog);
            return 1;
        }
        if dialog.window_motion.closing() && matches!(msg, WM_COMMAND | WM_CLOSE | WM_TIMER) {
            return 1;
        }
        match msg {
            render::FAILED => {
                EndDialog(hwnd, -1);
                1
            }
            WM_INITDIALOG => {
                dialog.renderer.hwnd.set(hwnd);
                let owner = GetWindow(hwnd, GW_OWNER);
                let screen = if owner.is_null() {
                    PlacementScreen::at_cursor()
                } else {
                    PlacementScreen::for_window(owner as isize)
                };
                SetWindowTextW(hwnd, windows_sys::w!("LucidDesk"));
                material::configure_frame(hwnd, dialog.dark);
                let kind = dialog.backdrop.kind();
                if backdrop::Backdrop::requested(kind)
                    && let Ok(background) = backdrop::Backdrop::new(hwnd, kind, dialog.dark)
                    && backdrop::redirect_foreground(hwnd, true)
                {
                    dialog.live_backdrop.set(true);
                    *dialog.backdrop_surface.borrow_mut() = Some(background);
                }
                *dialog.corners.borrow_mut() = corners::Corners::create(hwnd);
                let edit_style = WS_TABSTOP
                    | WS_CLIPSIBLINGS
                    | ES_MULTILINE as u32
                    | ES_READONLY as u32
                    | ES_AUTOVSCROLL as u32;
                let rich_edit = dialog.progress.as_ref().is_some_and(|progress| {
                    let created = progress.rich_edit.get()
                        && create(
                            hwnd,
                            BODY,
                            windows_sys::w!("RICHEDIT50W"),
                            null(),
                            edit_style,
                        );
                    progress.rich_edit.set(created);
                    created
                });
                let ok = create(
                    hwnd,
                    CLOSE,
                    windows_sys::w!("BUTTON"),
                    wide(&dialog.labels[1]).as_ptr(),
                    BS_OWNERDRAW as u32,
                ) && create(
                    hwnd,
                    HEADING,
                    windows_sys::w!("STATIC"),
                    dialog.title.as_ptr(),
                    0,
                ) && (dialog.details.is_some()
                    || rich_edit
                    || create(
                        hwnd,
                        BODY,
                        windows_sys::w!("EDIT"),
                        dialog.body.as_ptr(),
                        edit_style,
                    ))
                    && (dialog.details.is_some()
                        || create(hwnd, BODY_SCROLLBAR, windows_sys::w!("STATIC"), null(), 0))
                    && (dialog.progress.is_some()
                        || dialog.details.is_some()
                        || create(
                            hwnd,
                            BODY_LABEL,
                            windows_sys::w!("STATIC"),
                            dialog.body.as_ptr(),
                            0,
                        ))
                    && (!dialog.has_copy()
                        || create(
                            hwnd,
                            COPY,
                            windows_sys::w!("BUTTON"),
                            wide(&dialog.labels[2]).as_ptr(),
                            WS_TABSTOP | BS_OWNERDRAW as u32,
                        ))
                    && (!dialog.confirmation
                        || create(
                            hwnd,
                            IDCANCEL,
                            windows_sys::w!("BUTTON"),
                            wide(dialog.label(1)).as_ptr(),
                            WS_TABSTOP | BS_OWNERDRAW as u32,
                        ))
                    && create(
                        hwnd,
                        IDOK,
                        windows_sys::w!("BUTTON"),
                        wide(dialog.label(0)).as_ptr(),
                        WS_TABSTOP | BS_OWNERDRAW as u32,
                    )
                    && dialog.progress.as_ref().is_none_or(|progress| {
                        create(
                            hwnd,
                            SUBTITLE,
                            windows_sys::w!("STATIC"),
                            progress.subtitle.as_ptr(),
                            0,
                        ) && create(
                            hwnd,
                            PROGRESS_STATUS,
                            windows_sys::w!("STATIC"),
                            windows_sys::w!(""),
                            0,
                        )
                    });
                if !ok {
                    EndDialog(hwnd, -1);
                    return 1;
                }
                if rich_edit && let Some(progress) = &dialog.progress {
                    set_progress_notes(
                        GetDlgItem(hwnd, BODY),
                        dialog,
                        &progress.state.borrow().details,
                    );
                }
                let screen = screen.unwrap_or_else(|| PlacementScreen {
                    work: work_area(hwnd),
                    dpi: GetDpiForWindow(hwnd),
                });
                layout(hwnd, dialog, screen.dpi, screen.work, true);
                if dialog
                    .progress
                    .as_ref()
                    .is_some_and(|progress| progress.update.is_some())
                {
                    refresh_progress(hwnd, dialog, None);
                    if SetTimer(hwnd, PROGRESS_TIMER, 150, None) == 0 {
                        EndDialog(hwnd, -1);
                        return 1;
                    }
                }
                SendMessageW(
                    hwnd,
                    DM_SETDEFID,
                    if dialog.confirmation { IDCANCEL } else { IDOK } as usize,
                    0,
                );
                SetFocus(GetDlgItem(
                    hwnd,
                    if dialog.confirmation { IDCANCEL } else { IDOK },
                ));
                // Keep the controls on their native HWND throughout the fade. A DWM
                // thumbnail of an owned dialog can carry a second owner offset.
                if !dialog.window_motion.reveal(hwnd, dialog.scale.get()) {
                    schedule_backdrop(hwnd, dialog);
                }
                0
            }
            WM_COMMAND => {
                match (wp & 0xffff) as i32 {
                    BODY if matches!((wp >> 16) as u32, EN_VSCROLL | EN_UPDATE) => {
                        invalidate_scrollbar(hwnd);
                    }
                    IDOK => {
                        if dialog.progress.is_some() {
                            refresh_progress(hwnd, dialog, Some(ProgressDialogEvent::Primary));
                        } else {
                            dismiss_dialog(hwnd, dialog, IDOK as isize);
                        }
                    }
                    IDCANCEL => {
                        if dialog.progress.is_some() {
                            refresh_progress(hwnd, dialog, Some(ProgressDialogEvent::Cancel));
                        } else {
                            dismiss_dialog(hwnd, dialog, IDCANCEL as isize);
                        }
                    }
                    CLOSE => {
                        SendMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                    COPY if dialog.has_copy() => {
                        let status = CopyStatus::from_result(windows::checked::copy_wide_text(
                            windows::Win32::Foundation::HWND(hwnd),
                            &dialog.copy_text,
                        ));
                        dialog.copy_status.set(status);
                        if status == CopyStatus::Failed {
                            *dialog.copied_motion.borrow_mut() = ScalarMotion::settled(0.0);
                        }
                        SetTimer(hwnd, COPIED_TIMER, COPIED_FEEDBACK_MS, None);
                        let copy_button = GetDlgItem(hwnd, COPY);
                        if !copy_button.is_null() {
                            SetWindowTextW(copy_button, wide(dialog.label(2)).as_ptr());
                            InvalidateRect(copy_button, null(), 0);
                        }
                    }
                    _ => return 0,
                }
                1
            }
            WM_TIMER if wp == PROGRESS_FRAME_TIMER => {
                if let Some(progress) = &dialog.progress {
                    progress_frame(hwnd, progress, Instant::now());
                }
                1
            }
            WM_TIMER if wp == PROGRESS_TIMER => {
                refresh_progress(hwnd, dialog, Some(ProgressDialogEvent::Poll));
                1
            }
            WM_MOUSEWHEEL if dialog.body_scrolls.get() => {
                let mut point = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                ScreenToClient(hwnd, &raw mut point);
                if PtInRect(&dialog.body_rect.get(), point) != 0 {
                    dialog.scrollbar.wheel(
                        GetDlgItem(hwnd, BODY_SCROLLBAR),
                        GetDlgItem(hwnd, BODY),
                        wp,
                    );
                    return 1;
                }
                0
            }
            WM_TIMER if wp == COPIED_TIMER => {
                KillTimer(hwnd, COPIED_TIMER);
                dialog.copy_status.set(CopyStatus::Idle);
                let copy_button = GetDlgItem(hwnd, COPY);
                if !copy_button.is_null() {
                    SetWindowTextW(copy_button, wide(dialog.label(2)).as_ptr());
                    InvalidateRect(copy_button, null(), 0);
                }
                1
            }
            WM_CLOSE => {
                if dialog.progress.is_some() {
                    refresh_progress(hwnd, dialog, Some(ProgressDialogEvent::Cancel));
                } else {
                    dismiss_dialog(hwnd, dialog, IDCANCEL as isize);
                }
                1
            }
            WM_ENTERSIZEMOVE => {
                dialog.window_motion.cancel_slide();
                0
            }
            WM_SYSKEYDOWN if wp == VK_F4 as usize && lp & (1 << 29) != 0 => {
                SendMessageW(hwnd, WM_CLOSE, 0, 0);
                1
            }
            WM_NCHITTEST => {
                let mut point = POINT {
                    x: lp as i16 as i32,
                    y: (lp >> 16) as i16 as i32,
                };
                ScreenToClient(hwnd, &raw mut point);
                let mut client = RECT::default();
                GetClientRect(hwnd, &raw mut client);
                if point.y >= 0
                    && point.y < dialog.dip(style::CAPTION_HEIGHT)
                    && point.x >= 0
                    && point.x < client.right
                    && PtInRect(&dialog.close_bounds(client.right), point) == 0
                {
                    SetWindowLongPtrW(hwnd, DWLP_MSGRESULT as i32, HTCAPTION as isize);
                    return 1;
                }
                0
            }
            WM_DPICHANGED => {
                // The HWND may still belong to the old monitor during the initial move.
                let work = (lp as *const RECT)
                    .as_ref()
                    .and_then(|bounds| PlacementScreen::for_rect(*bounds))
                    .map_or_else(|| work_area(hwnd), |screen| screen.work);
                layout(hwnd, dialog, (wp & 0xffff) as u32, work, true);
                1
            }
            WM_WINDOWPOSCHANGED => {
                sync_backdrop(hwnd, dialog);
                present_corners(hwnd, dialog);
                0
            }
            WM_SHOWWINDOW if wp == 0 => {
                if let Ok(mut surface) = dialog.backdrop_surface.try_borrow_mut()
                    && let Some(backdrop) = surface.as_mut()
                {
                    backdrop.hide();
                }
                if let Ok(mut corners) = dialog.corners.try_borrow_mut() {
                    corners.hide();
                }
                0
            }
            WM_SETTINGCHANGE => {
                crate::controls::motion::refresh_animations_enabled();
                0
            }
            WM_CTLCOLORBTN => {
                if dialog.has_material() {
                    dialog.brushes.background.0 as isize
                } else {
                    dialog.brushes.footer.0 as isize
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let target = lp as HWND;
                let is_progress = dialog.progress.is_some();
                if dialog.uses_card() && target == GetDlgItem(hwnd, BODY) {
                    native_edit::set_colors(
                        wp as HDC,
                        dialog.body_ink_color(),
                        dialog.card_background_color(),
                    );
                    dialog.brushes.card.0 as isize
                } else if is_progress && target == GetDlgItem(hwnd, SUBTITLE) {
                    native_edit::set_colors(
                        wp as HDC,
                        colorref(dialog.content_palette().muted),
                        dialog.background_color(),
                    );
                    dialog.brushes.background.0 as isize
                } else {
                    let text_color = if target == GetDlgItem(hwnd, BODY) {
                        dialog.body_ink_color()
                    } else {
                        colorref(dialog.content_palette().ink)
                    };
                    native_edit::set_colors(wp as HDC, text_color, dialog.background_color());
                    dialog.brushes.background.0 as isize
                }
            }
            WM_ERASEBKGND => 1,
            WM_PRINTCLIENT => {
                paint_dialog(hwnd, wp as HDC, dialog);
                1
            }
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &raw mut paint);
                paint_dialog(hwnd, dc, dialog);
                present_corners(hwnd, dialog);
                EndPaint(hwnd, &paint);
                1
            }
            WM_DRAWITEM => {
                use crate::controls::Canvas as _;
                let item = &*(lp as *const DRAWITEMSTRUCT);
                let Some(index) = button_index(item.CtlID as i32) else {
                    return 0;
                };
                let enabled = item.itemState & ODS_DISABLED == 0;
                let mut point = POINT::default();
                let hovered = enabled
                    && GetCursorPos(&raw mut point) != 0
                    && (item.CtlID as i32 != CLOSE || WindowFromPoint(point) == item.hwndItem)
                    && ScreenToClient(item.hwndItem, &raw mut point) != 0
                    && PtInRect(&item.rcItem, point) != 0;
                if hovered && !dialog.button_hovered[index].replace(true) {
                    crate::input::track_leave(item.hwndItem);
                } else if !hovered {
                    dialog.button_hovered[index].set(false);
                }
                let pressed = enabled && item.itemState & ODS_SELECTED != 0;
                let now = Instant::now();
                let animated = animations_enabled();
                let (mut hover, hover_playing) =
                    dialog.button_motion.borrow_mut()[index].frame(hovered, pressed, now, animated);
                let (mut press, press_playing) =
                    dialog.button_press.borrow_mut()[index].frame(pressed, false, now, animated);
                let (mut copied_amount, copied_playing) = if index == 2 {
                    dialog.copied_motion.borrow_mut().retarget(
                        f32::from(u8::from(dialog.copy_status.get() == CopyStatus::Copied)),
                        now,
                        animated,
                        COPIED_MOTION_DURATION,
                    )
                } else {
                    (0.0, false)
                };
                if !(hover_playing || press_playing || copied_playing) {
                    KillTimer(item.hwndItem, POINTER_TIMER);
                } else if SetTimer(item.hwndItem, POINTER_TIMER, USER_TIMER_MINIMUM, None) == 0 {
                    hover = dialog.button_motion.borrow_mut()[index]
                        .frame(hovered, pressed, now, false)
                        .0;
                    press = dialog.button_press.borrow_mut()[index]
                        .frame(pressed, false, now, false)
                        .0;
                    if index == 2 {
                        copied_amount =
                            f32::from(u8::from(dialog.copy_status.get() == CopyStatus::Copied));
                    }
                }
                if item.CtlID as i32 == CLOSE {
                    let rect = item.rcItem;
                    let scale = dialog.scale.get();
                    let palette = dialog.content_palette();
                    let red = mix_rgb(style::CAPTION_CLOSE_HOVER, 0xa82518, press);
                    let opacity = (hover.max(press)).clamp(0.0, 1.0);
                    let rest_ink = if enabled {
                        palette.ink
                    } else {
                        palette.disabled
                    };
                    let ink = mix_rgb(rest_ink, 0xffffff, opacity);
                    let fill = Palette::rgba(red, opacity);
                    // Map the parent frame into button coordinates so the button fill
                    // clips cleanly to the top-right corner and continues the 1px rim.
                    let mut frame = RECT::default();
                    GetClientRect(hwnd, &raw mut frame);
                    MapWindowPoints(hwnd, item.hwndItem, (&raw mut frame).cast(), 2);
                    dialog.paint(
                        item.hDC,
                        rect,
                        &palette,
                        dialog.content_surface(),
                        |canvas, local| {
                            let radius = style::WINDOW_RADIUS * scale;
                            canvas.fill_px(frame, radius, fill);
                            canvas.rim(
                                frame,
                                radius,
                                style::panel_border_gradient(dialog.dark, 1.0),
                            );
                            canvas.icon(local, style::ICON_SIZE, style::CLOSE_ICON, ink);
                        },
                    );
                    if dialog.close_fill.replace(fill) != fill {
                        present_corners(hwnd, dialog);
                    }
                    return 1;
                }
                let kind = if index == 0 {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Secondary
                };
                let state = State {
                    enabled,
                    active: hovered || pressed || hover > 0.0,
                    focused: item.itemState & ODS_FOCUS != 0
                        && item.itemState & ODS_NOFOCUSRECT == 0,
                };
                let palette = dialog.button_palette(kind, enabled, hover, press);
                dialog.paint(
                    item.hDC,
                    item.rcItem,
                    &palette,
                    dialog.footer_surface(),
                    |canvas, paint_rect| {
                        let bounds = canvas.bounds(paint_rect);
                        let show_check = index == 2 && copied_amount >= 0.5;
                        let label = if show_check { "" } else { dialog.label(index) };
                        if dialog.has_material()
                            || matches!(dialog.backdrop, Backdrop::Solid { .. })
                        {
                            kind.paint_on_material(canvas, bounds, label, state, hover, press);
                        } else {
                            kind.paint_animated(canvas, bounds, label, state, hover, press);
                        }
                        if index == 2 && dialog.copy_status.get() == CopyStatus::Failed {
                            canvas.stroke_rgba(
                                bounds,
                                style::RADIUS,
                                1.0,
                                Palette::rgba(palette.danger, 0.85),
                            );
                        } else if index == 2 && copied_amount > 0.01 {
                            let glow = (if dialog.dark { 0.55 } else { 0.65 }) * copied_amount;
                            canvas.stroke_rgba(
                                bounds,
                                style::RADIUS,
                                1.0,
                                Palette::rgba(palette.success, glow),
                            );
                            if show_check {
                                canvas.icon(
                                    paint_rect,
                                    style::ICON_SIZE + 2.0,
                                    style::CHECK_MARK,
                                    palette.success,
                                );
                            }
                        }
                    },
                );
                1
            }
            WM_NCDESTROY => {
                KillTimer(hwnd, motion::TIMER);
                KillTimer(hwnd, COPIED_TIMER);
                KillTimer(hwnd, PROGRESS_TIMER);
                KillTimer(hwnd, PROGRESS_FRAME_TIMER);
                KillTimer(hwnd, FIRST_FRAME_TIMER);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                if let Ok(mut surface) = dialog.backdrop_surface.try_borrow_mut() {
                    surface.take();
                }
                if let Ok(mut corners) = dialog.corners.try_borrow_mut() {
                    *corners = corners::Corners::default();
                }
                0
            }
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests;
