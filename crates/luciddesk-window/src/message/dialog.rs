//! Shared, themed dialog used by the desktop client and the standalone updater.
//! Native controls retain keyboard navigation, selection and accessibility names.
use super::{MessageKind, ProgressDialogEvent, ProgressDialogNote, ProgressDialogState, ProgressStatusTone, normalized};
use crate::PlacementScreen;
use crate::control_style::{self as style, Palette, colorref};
use crate::controls::{
    ButtonKind, ProgressBar, Scrollbar, State, Tone,
    gdi::{self, GdiCanvas},
    motion::{PointerMotion, ScalarMotion, animations_enabled},
};
use luciddesk_core::{Backdrop, BackdropKind};
mod backdrop;
mod corners;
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
    Win32::{
        Graphics::Gdi::{HBRUSH as Brush, HFONT as Font},
        UI::WindowsAndMessaging::HICON as Icon,
    },
    core::Owned,
};
use windows_sys::wide;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

const COPY: i32 = 100;
const HEADING: i32 = 101;
const BODY: i32 = 102;
const BODY_SCROLLBAR: i32 = 103;
const SUBTITLE: i32 = 104;
const PROGRESS_STATUS: i32 = 105;
const CLOSE: i32 = 106;
const BODY_LABEL: i32 = 107;
const BODY_LABEL_FORMAT: DRAW_TEXT_FORMAT = DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL;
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
    LABELS.with(|labels| *labels.borrow_mut() = [ok.into(), cancel.into(), copy.into(), retry_copy.into()]);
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
                luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "ui.dialog.copy", &error.to_string());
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

#[derive(Default)]
struct DialogFonts {
    body: Owned<Font>,
    heading: Owned<Font>,
    subtitle: Owned<Font>,
}

struct Dialog<'a> {
    title: Vec<u16>,
    body: Vec<u16>,
    copy_text: Vec<u16>,
    labels: [String; 4],
    family: Vec<u16>,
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
    fonts: RefCell<DialogFonts>,
    caption_icon: RefCell<Owned<Icon>>,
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
    fn body_font(&self) -> HFONT {
        self.fonts.borrow().body.0
    }

    fn heading_font(&self) -> HFONT {
        self.fonts.borrow().heading.0
    }

    fn subtitle_font(&self) -> HFONT {
        self.fonts.borrow().subtitle.0
    }

    fn pack_rgba(color: [f32; 4]) -> u32 {
        let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        (ch(color[0]) << 16) | (ch(color[1]) << 8) | ch(color[2])
    }

    fn liquid_glass_worst_content(&self) -> Option<[f32; 4]> {
        if self.backdrop.base() != Backdrop::LiquidGlass {
            return None;
        }
        let veil = crate::composition::materials::window_glass_veil(self.dark);
        let glass = [
            f32::from(veil.R) / 255.0,
            f32::from(veil.G) / 255.0,
            f32::from(veil.B) / 255.0,
            f32::from(veil.A) / 255.0,
        ];
        let worst_behind = if self.dark { [1.0, 1.0, 1.0, 1.0] } else { [0.0, 0.0, 0.0, 1.0] };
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
            BackdropKind::Acrylic | BackdropKind::LiquidGlass | BackdropKind::Mica => Some(palette.background),
            BackdropKind::MicaAlt => Some(palette.page_background),
            BackdropKind::Solid | BackdropKind::Translucent => None,
        }
    }

    fn content_rgb(&self) -> u32 {
        match self.backdrop {
            Backdrop::Solid { color, .. } => color & 0x00ff_ffff,
            _ => self.material_color().unwrap_or(Palette::for_theme(self.dark).page_background),
        }
    }

    fn card_rgb(&self) -> u32 {
        if self.progress.is_some() && self.backdrop.base() == Backdrop::LiquidGlass {
            // Use the glass tint for both the native controls' matte and the opaque fallback.
            let veil = crate::composition::materials::window_glass_veil(self.dark);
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
            self.material_color().unwrap_or(Palette::for_theme(self.dark).page_background),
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
        let brush = if self.uses_card() { self.brushes.card.0 } else { self.brushes.background.0 };
        let paint = |memory, local| {
            unsafe { FillRect(memory, &raw const local, brush); }
            draw(memory);
        };
        if self.progress.is_some() && self.live_backdrop.get()
            && material::paint_notes_control(dc, rect, self.card_rgb(), self.details_card_surface(), paint)
        {
            return;
        }
        unsafe { gdi::paint_opaque_buffered(dc, rect, paint); }
    }

    fn uses_card(&self) -> bool {
        self.progress.is_some() || self.details.is_some() || self.body_scrolls.get()
    }

    fn is_rich_edit(&self) -> bool {
        self.progress.as_ref().is_some_and(|progress| progress.rich_edit.get())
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

    fn paint_footer_control(&self, dc: HDC, rect: RECT, draw: impl Fn(HDC, RECT, bool)) {
        if self.has_material()
            && material::paint_over_backdrop(dc, rect, self.footer_material_surface(), |dc, local| {
                draw(dc, local, true)
            })
        {
            return;
        }
        unsafe {
            gdi::paint_opaque_buffered(dc, rect, |dc, local| {
                FillRect(dc, &raw const local, self.brushes.footer.0);
                draw(dc, local, false);
            });
        }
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
        if matches!(self.backdrop, Backdrop::Solid { .. }) || self.backdrop.base() == Backdrop::LiquidGlass {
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
        let surface = self.content_contrast_rgb().unwrap_or_else(|| self.content_rgb());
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
            .map_or(ProgressStatusTone::Neutral, |progress| progress.state.borrow().status_tone)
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
    fn progress_status_color(&self) -> u32 {
        colorref(self.progress_status_rgb())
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
                self.caption_icon.replace(Owned::new(Icon(icon)));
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
    show_dialog(owner, title, body, kind, buttons, BACKDROP.get(), None, None)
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
    let buttons = if update.is_some() { Buttons::Confirm } else { Buttons::Dismiss(None) };
    show_dialog(owner, title, &body, MessageKind::Information, buttons, backdrop, Some(Progress {
        subtitle: wide(subtitle),
        state: RefCell::new(initial),
        update: update.map(RefCell::new),
        track_motion: RefCell::default(),
        fill_motion: RefCell::default(),
        track_reveal: Cell::default(),
        fill_fraction: Cell::default(),
        rich_edit: Cell::new(library.is_some()),
    }), None)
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
    let _apartment = backdrop::Backdrop::requested(backdrop).then(crate::composition::ComApartment::enter);
    let backdrop = backdrop.window_backdrop(dark);
    let _antialiasing = gdi::Antialiasing::start();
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
    let mut dialog = Dialog {
        title: wide(title),
        body: wide(body),
        copy_text: wide(copy_text(title, body, details)),
        labels,
        family: FONT_FAMILY.with(|family| family.borrow().clone()),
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
        fonts: RefCell::default(),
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
    // Emergency fallback only: never silently discard an error if window creation fails.
    if result == -1 {
        if dialog.progress.is_some() {
            return false;
        }
        return unsafe {
            MessageBoxW(
                owner as HWND,
                dialog.body.as_ptr(),
                dialog.title.as_ptr(),
                if confirmation {
                    MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING
                } else {
                    MB_OK | MB_ICONERROR
                },
            )
        } == IDOK;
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
    if matches!(id, BODY | BODY_LABEL | BODY_SCROLLBAR | HEADING | SUBTITLE | PROGRESS_STATUS) {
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
                                dialog.scrollbar.vscroll(GetDlgItem(parent, BODY_SCROLLBAR), hwnd, command);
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
                    dialog.scrollbar.wheel(GetDlgItem(parent, BODY_SCROLLBAR), hwnd, wp);
                    return 0;
                } else if id == BODY && msg == WM_VSCROLL {
                    let command = i32::try_from(wp & 0xffff).unwrap();
                    dialog.scrollbar.vscroll(GetDlgItem(parent, BODY_SCROLLBAR), hwnd, command);
                    return 0;
                } else if id == PROGRESS_STATUS && let Some(progress) = &dialog.progress {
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
                && (id == BODY_LABEL || dialog.has_material() && matches!(id, BODY | HEADING | SUBTITLE))
            {
                let draw = |dc| {
                    if id == BODY {
                        paint_material_edit(hwnd, dc, dialog);
                    } else {
                        paint_material_label(hwnd, dc, dialog, id);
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
    if msg == WM_TIMER && wp == gdi::POINTER_TIMER {
        unsafe { InvalidateRect(hwnd, null(), 0); }
        return 0;
    }
    if msg == WM_NCDESTROY && button.is_some() {
        unsafe { KillTimer(hwnd, gdi::POINTER_TIMER); }
    }
    if let Some(index) = button {
        if msg == WM_MOUSEMOVE {
            unsafe {
                let dialog = GetWindowLongPtrW(parent as HWND, GWLP_USERDATA) as *const Dialog;
                let mut bounds = RECT::default();
                GetClientRect(hwnd, &raw mut bounds);
                let point = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
                let hover = PtInRect(&bounds, point) != 0;
                if !dialog.is_null() && (*dialog).button_hovered[index].replace(hover) != hover {
                    if hover {
                        let mut tracking = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&raw mut tracking);
                    }
                    InvalidateRect(hwnd, null(), 0);
                }
            }
        } else if matches!(msg, WM_MOUSELEAVE | WM_CAPTURECHANGED) {
            unsafe {
                let dialog = GetWindowLongPtrW(parent as HWND, GWLP_USERDATA) as *const Dialog;
                if !dialog.is_null() && (msg == WM_CAPTURECHANGED || (*dialog).button_hovered[index].replace(false)) {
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
                    WM_VSCROLL | WM_MOUSEWHEEL | WM_KEYDOWN | WM_LBUTTONDOWN | WM_LBUTTONUP
                        | WM_LBUTTONDBLCLK | WM_SETFOCUS | WM_KILLFOCUS | WM_SETTEXT
                        | EM_LINESCROLL | EM_SETSEL
                ) || (msg == WM_MOUSEMOVE && (wp & MK_LBUTTON) != 0))
            {
                InvalidateRect(hwnd, null(), 0);
            }
            if matches!(
                msg,
                WM_NCPAINT | WM_VSCROLL | WM_NCLBUTTONDOWN | WM_NCMOUSEMOVE | WM_NCMOUSELEAVE
                    | WM_CAPTURECHANGED | WM_MOUSEWHEEL | WM_KEYDOWN | WM_LBUTTONUP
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
                &dialog.family,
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
        dialog.paint_footer_control(dc, rect, |mem_dc, local, _| {
            if !state.status.is_empty() {
                let text = wide(normalized(&state.status));
                let mut label = local;
                let line = dialog.px(PROGRESS_STATUS_HEIGHT);
                let flags = DT_WORDBREAK | DT_NOPREFIX;
                let height = measure_text_height(mem_dc, dialog.subtitle_font(), &text,
                    local.right - local.left, flags);
                if state.download_percent.is_some() {
                    label.bottom -= dialog.px(PROGRESS_TRACK_HEIGHT + PROGRESS_TRACK_GAP);
                    label.top = (label.bottom - height - (line - height).max(0) / 2).max(local.top);
                } else {
                    label.top += (local.bottom - local.top + line - height).max(0) / 2;
                }
                let old = SelectObject(mem_dc, dialog.subtitle_font());
                SetBkMode(mem_dc, TRANSPARENT as i32);
                SetTextColor(mem_dc, dialog.progress_status_color());
                DrawTextW(
                    mem_dc,
                    text.as_ptr(),
                    -1,
                    &raw mut label,
                    flags | DT_END_ELLIPSIS,
                );
                SelectObject(mem_dc, old);
            }
            if state.download_percent.is_some() && progress.track_reveal.get() > 0.0 {
                let mut canvas = GdiCanvas { dc: mem_dc, scale: dialog.scale.get(), palette: &palette };
                let mut track = canvas.bounds(RECT { top: local.bottom - dialog.px(PROGRESS_TRACK_HEIGHT), ..local });
                track.width *= progress.track_reveal.get();
                ProgressBar::paint_fraction_with_tone(&mut canvas, track, progress.fill_fraction.get(), bar_tone);
            }
        });
    }
}

unsafe fn measure_text_height(
    dc: HDC,
    font: HFONT,
    text: &[u16],
    width: i32,
    format: DRAW_TEXT_FORMAT,
) -> i32 {
    if text.len() <= 1 || width <= 0 {
        return 0;
    }
    unsafe {
        let old = SelectObject(dc, font);
        let mut rect = RECT { right: width, ..RECT::default() };
        let height = DrawTextW(dc, text.as_ptr(), -1, &raw mut rect, format | DT_CALCRECT);
        SelectObject(dc, old);
        height.max(rect.bottom)
    }
}

unsafe fn paint_text_block(
    dc: HDC,
    rect: RECT,
    text: &[u16],
    font: HFONT,
    rgb: u32,
    format: DRAW_TEXT_FORMAT,
    material_surface: Option<[f32; 4]>,
) {
    if rect.right <= rect.left || rect.bottom <= rect.top || text.len() <= 1 {
        return;
    }
    let draw = |target, mut bounds: RECT, color| unsafe {
        let old = SelectObject(target, font);
        SetBkMode(target, TRANSPARENT as i32);
        SetTextColor(target, colorref(color));
        DrawTextW(target, text.as_ptr(), -1, &raw mut bounds, format);
        SelectObject(target, old);
    };
    if let Some(surface) = material_surface
        && material::paint_mask(dc, rect, rgb, surface, draw)
    {
        return;
    }
    draw(dc, rect, rgb);
}

unsafe fn layout_details(
    dc: HDC,
    dialog: &Dialog<'_>,
    details: &Details,
    width: i32,
    padding: i32,
    heading_left: i32,
    heading_width: i32,
    heading_bottom: i32,
) -> (RECT, i32) {
    let mut plan = DetailsLayout::default();
    let intro_h = unsafe {
        measure_text_height(
            dc,
            dialog.body_font(),
            &details.intro,
            heading_width,
            DT_WORDBREAK | DT_NOPREFIX,
        )
    };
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
        let label_h = unsafe {
            measure_text_height(
                dc,
                dialog.subtitle_font(),
                &row.label,
                inner_width,
                DT_WORDBREAK | DT_NOPREFIX,
            )
        };
        let label = RECT {
            left: inner_left,
            top: y,
            right: inner_right,
            bottom: y + label_h,
        };
        if label_h > 0 {
            y += label_h + dialog.px(3);
        }
        let value_h = unsafe {
            measure_text_height(
                dc,
                dialog.body_font(),
                &row.value,
                inner_width,
                BODY_LABEL_FORMAT,
            )
        };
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
    let note_h = unsafe {
        measure_text_height(
            dc,
            dialog.subtitle_font(),
            &details.note,
            (card_right - card_left).max(1),
            DT_WORDBREAK | DT_NOPREFIX,
        )
    };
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

unsafe fn paint_material_label(hwnd: HWND, dc: HDC, dialog: &Dialog<'_>, id: i32) {
    let mut rect = RECT::default();
    unsafe { GetClientRect(hwnd, &raw mut rect); }
    let palette = dialog.content_palette();
    let (text, font, rgb) = match id {
        HEADING => (dialog.title.as_slice(), dialog.heading_font(), palette.ink),
        BODY_LABEL => (
            dialog.body.as_slice(),
            dialog.body_font(),
            dialog.content_body_ink_rgb(),
        ),
        _ => (
            dialog.progress.as_ref().unwrap().subtitle.as_slice(),
            dialog.subtitle_font(),
            palette.muted,
        ),
    };
    let draw = |target, mut bounds: RECT, color| unsafe {
        let old = SelectObject(target, font);
        SetBkMode(target, TRANSPARENT as i32);
        SetTextColor(target, colorref(color));
        // The compact body is measured with a multiline edit control. Use its
        // wrapping rules when painting the label, including for long paths.
        let format = if id == BODY_LABEL {
            BODY_LABEL_FORMAT
        } else {
            DT_WORDBREAK | DT_NOPREFIX
        };
        DrawTextW(target, text.as_ptr(), -1, &raw mut bounds, format);
        SelectObject(target, old);
    };
    if !dialog.has_material() || !material::paint_mask(dc, rect, rgb, dialog.material_surface(), draw) {
        unsafe { FillRect(dc, &raw const rect, dialog.brushes.background.0); }
        draw(dc, rect, rgb);
    }
}

fn paint_caption(dc: HDC, width: i32, dialog: &Dialog<'_>, palette: &Palette) {
    let size = dialog.px(16);
    let height = dialog.dip(style::CAPTION_HEIGHT);
    let left = dialog.px(12);
    let icon = dialog.caption_icon.borrow().0;
    let text_left = if icon.is_null() { left } else { left + size + dialog.px(8) };
    let bounds = RECT { left: text_left, top: 1,
        right: dialog.close_bounds(width).left - dialog.px(12), bottom: height };
    let draw = |dc, mut rect: RECT, ink| unsafe {
        let font = SelectObject(dc, dialog.subtitle_font());
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, colorref(ink));
        DrawTextW(dc, windows_sys::w!("LucidDesk"), -1, &raw mut rect,
            DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(dc, font);
    };
    if !icon.is_null() {
        let top = (height - size) / 2;
        let icon_rect = RECT { left, top, right: left + size, bottom: top + size };
        if !dialog.has_material()
            || !material::paint_over_backdrop(dc, icon_rect, dialog.material_surface(), |target, _| unsafe {
                DrawIconEx(target, 0, 0, icon, size, size, 0, null_mut(), DI_NORMAL);
            })
        {
            unsafe { DrawIconEx(dc, left, top, icon, size, size, 0, null_mut(), DI_NORMAL); }
        }
    }
    if !dialog.has_material()
        || !material::paint_mask(dc, bounds, palette.muted, dialog.material_surface(), draw)
    {
        draw(dc, bounds, palette.muted);
    }
}

fn mix_rgb(from: u32, to: u32, progress: f32) -> u32 {
    let t = progress.clamp(0.0, 1.0);
    let blend = |shift: u32| {
        let a = ((from >> shift) & 255) as f32;
        let b = ((to >> shift) & 255) as f32;
        (a + (b - a) * t).round() as u32
    };
    (blend(16) << 16) | (blend(8) << 8) | blend(0)
}

fn paint_frame_border(dc: HDC, bounds: RECT, dialog: &Dialog<'_>) {
    let split = dialog.footer_top.get();
    let top_surface = dialog.content_surface();
    let bottom_surface = dialog.footer_surface();
    material::paint_frame_rim(
        dc,
        bounds,
        style::WINDOW_RADIUS * dialog.scale.get(),
        1.0,
        style::panel_border_gradient(dialog.dark, 1.0),
        |y| if y < split { top_surface } else { bottom_surface },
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
    unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &raw mut monitor); }
    monitor.rcWork
}

fn present_corners(hwnd: HWND, dialog: &Dialog<'_>) {
    let Ok(mut corners) = dialog.corners.try_borrow_mut() else { return; };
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
            hwnd, bounds.right - bounds.left, bounds.bottom - bounds.top, radius, false,
        );
    }
}

fn sync_backdrop(hwnd: HWND, dialog: &Dialog<'_>) {
    let Ok(mut surface) = dialog.backdrop_surface.try_borrow_mut() else { return; };
    let Some(backdrop) = surface.as_mut() else { return; };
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
    dialog.window_motion.dismiss(hwnd, dialog.scale.get(), result);
}

unsafe fn position_dialog(hwnd: HWND, dialog: &Dialog<'_>, width: i32, height: i32, work: RECT, center: bool) {
    unsafe {
        let mut current = RECT::default();
        GetWindowRect(hwnd, &raw mut current);
        let max_y = (work.bottom - height).max(work.top);
        let (x, y) = if center {
            let owner = GetWindow(hwnd, GW_OWNER);
            let mut anchor = RECT::default();
            if owner.is_null() || IsIconic(owner) != 0 || GetWindowRect(owner, &raw mut anchor) == 0
                || anchor.right <= anchor.left || anchor.bottom <= anchor.top
            {
                anchor = work;
            }
            crate::monitors::centered_origin(work, anchor, width, height)
        } else if height > current.bottom - current.top {
            (current.left, current.top.min(max_y))
        } else {
            (current.left, current.top)
        };
        if (x, y, x + width, y + height) != (current.left, current.top, current.right, current.bottom) {
            if !center {
                dialog.window_motion.cancel_slide();
            }
            SetWindowPos(hwnd, null_mut(), x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if center || (width, height) != (current.right - current.left, current.bottom - current.top) {
            let antialias = dialog.corners.borrow().available();
            material::apply_rounded_region(
                hwnd, width, height, style::WINDOW_RADIUS * dialog.scale.get(), antialias,
            );
            present_corners(hwnd, dialog);
        }
        if center || width != current.right - current.left {
            let close = dialog.close_bounds(width);
            MoveWindow(GetDlgItem(hwnd, CLOSE), close.left, close.top,
                close.right - close.left, close.bottom - close.top, 1);
        }
    }
}

unsafe fn layout_buttons(hwnd: HWND, dialog: &Dialog<'_>, width: i32, top: i32) -> i32 {
    unsafe {
        let padding = dialog.horizontal_padding();
        let control_height = dialog.dip(style::HEIGHT);
        let dc = GetDC(hwnd);
        let old = SelectObject(dc, dialog.body_font());
        // Labels may be considerably wider in translated locales.
        let gap = dialog.dip(style::BUTTON_GAP);
        let measure_button = |index: usize, min_w: i32, pad_x: f32| {
            let mut rect = RECT::default();
            DrawTextW(dc, wide(dialog.label(index)).as_ptr(), -1, &raw mut rect,
                DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            (rect.right + dialog.dip(pad_x)).max(dialog.px(min_w))
        };
        let (primary_width, cancel_width, copy_width) = if dialog.progress.is_some() && dialog.confirmation {
            let reserve = if stacked_progress(dialog, width) { 0 } else { dialog.px(STATUS_GAP + 160) };
            let max_pair = (width - padding * 2 - gap - reserve).max(dialog.px(160));
            let mut primary_w = measure_button(0, 116, style::BUTTON_PADDING * 2.0 + 4.0);
            let mut cancel_w = measure_button(1, 96, style::BUTTON_PADDING * 2.0);
            if primary_w + cancel_w > max_pair {
                primary_w = primary_w.min(max_pair / 2);
                cancel_w = cancel_w.min(max_pair - primary_w);
            }
            (primary_w, cancel_w, 0)
        } else {
            let button_count = if dialog.confirmation && dialog.has_copy() { 3 } else { 2 };
            let button_width = (0..4)
                .filter(|index| (*index != 1 || dialog.confirmation) && (*index < 2 || dialog.has_copy()))
                .map(|index| measure_button(index, 96, style::BUTTON_PADDING * 2.0))
                .max()
                .unwrap_or(dialog.px(96))
                .min((width - padding * 2 - gap * (button_count - 1)) / button_count);
            (button_width, button_width, button_width)
        };
        SelectObject(dc, old);
        ReleaseDC(hwnd, dc);
        let primary_left = width - padding - primary_width;
        if dialog.has_copy() {
            MoveWindow(GetDlgItem(hwnd, COPY), padding, top, copy_width, control_height, 1);
        }
        MoveWindow(GetDlgItem(hwnd, IDOK), primary_left, top, primary_width, control_height, 1);
        if dialog.confirmation {
            let cancel_left = primary_left - gap - cancel_width;
            MoveWindow(GetDlgItem(hwnd, IDCANCEL), cancel_left, top, cancel_width, control_height, 1);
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
        let (reveal, opening) = progress.track_motion.borrow_mut()
            .retarget(f32::from(percent.is_some()), now, animated, PROGRESS_BAR_DURATION);
        let (fill, filling) = progress.fill_motion.borrow_mut()
            .retarget(target, now, animated, PROGRESS_BAR_DURATION);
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

unsafe fn layout_progress_footer(hwnd: HWND, dialog: &Dialog<'_>, width: i32, work: RECT, center: bool) {
    let padding = dialog.horizontal_padding();
    let footer_padding = dialog.px(FOOTER_PADDING);
    let row_top = dialog.footer_top.get() + footer_padding;
    let button_height = dialog.dip(style::HEIGHT);
    let status_height = dialog.px(PROGRESS_STATUS_HEIGHT + PROGRESS_TRACK_GAP + PROGRESS_TRACK_HEIGHT);
    // Reserve a separate row on narrow displays before the download starts.
    let stacked = stacked_progress(dialog, width);
    let button_top = if stacked { row_top + status_height + dialog.px(10) } else { row_top };
    unsafe {
        position_dialog(hwnd, dialog, width, button_top + button_height + footer_padding, work, center);
        let left = layout_buttons(hwnd, dialog, width, button_top);
        let right = if stacked { width - padding } else { left - dialog.px(STATUS_GAP) };
        let status = GetDlgItem(hwnd, PROGRESS_STATUS);
        let state = dialog.progress.as_ref().unwrap().state.borrow();
        let visible = state.download_percent.is_some() || !state.status.is_empty();
        // Long translations can wrap into the top padding without resizing the window.
        let extra_line = dialog.px(PROGRESS_STATUS_HEIGHT);
        let top = row_top + (button_height - status_height) / 2 - extra_line;
        SetWindowPos(status, null_mut(), padding, top, (right - padding).max(1), status_height + extra_line,
            SWP_NOZORDER | SWP_NOACTIVATE | if visible { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW });
    }
}

unsafe fn layout(hwnd: HWND, dialog: &Dialog<'_>, dpi: u32, work: RECT, center: bool) {
    unsafe {
        let dpi = dpi.max(96);
        dialog.scale.set(dpi as f32 / 96.0);
        dialog.update_caption_icon(hwnd, dpi);
        let font = |height, weight| {
            Owned::new(Font(CreateFontW(
                -dialog.dip(height),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                dialog.family.as_ptr(),
            )))
        };
        // Keep the previous fonts alive until all controls have switched.
        let previous = dialog.fonts.replace(DialogFonts {
            body: font(style::TEXT, FW_NORMAL.cast_signed()),
            heading: font(20.0, FW_SEMIBOLD.cast_signed()),
            subtitle: font(12.0, FW_NORMAL.cast_signed()),
        });
        for id in [IDOK, IDCANCEL, COPY, BODY, HEADING, SUBTITLE, PROGRESS_STATUS] {
            let child = GetDlgItem(hwnd, id);
            if child.is_null() {
                continue;
            }
            if id == BODY && dialog.progress.as_ref().is_some_and(|progress| progress.rich_edit.get()) {
                continue;
            }
            let handle = match id {
                HEADING => dialog.heading_font(),
                SUBTITLE | PROGRESS_STATUS => dialog.subtitle_font(),
                _ => dialog.body_font(),
            };
            SendMessageW(child, WM_SETFONT, handle as usize, 1);
        }
        drop(previous);
        let width = dialog
            .px(if dialog.progress.is_some() { 580 } else if dialog.compact { 420 } else { 520 })
            .min((work.right - work.left - dialog.px(32)).max(dialog.px(240)));
        let padding = dialog.horizontal_padding();
        let header_top = dialog.heading_top();
        let is_progress = dialog.progress.is_some();
        let heading_inset = dialog.dip(HEADING_ICON_SIZE as f32 + HEADING_ICON_GAP);
        let heading_left = padding + heading_inset;
        let heading_width = (width - heading_left - padding).max(1);
        let dc = GetDC(hwnd);
        let old = SelectObject(dc, dialog.heading_font());
        let mut metrics = TEXTMETRICW::default();
        GetTextMetricsW(dc, &raw mut metrics);
        // Keep the icon centered on the first heading line in every dialog.
        dialog
            .heading_row_height
            .set(metrics.tmHeight.max(dialog.px(HEADING_ICON_SIZE)));
        let mut heading_rect = RECT {
            left: 0,
            top: 0,
            right: heading_width,
            bottom: 0,
        };
        DrawTextW(
            dc,
            dialog.title.as_ptr(),
            -1,
            &raw mut heading_rect,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
        );
        let subtitle_height = dialog.progress.as_ref().map_or(0, |progress| {
            SelectObject(dc, dialog.subtitle_font());
            let mut rect = RECT { right: heading_width, ..RECT::default() };
            DrawTextW(dc, progress.subtitle.as_ptr(), -1, &raw mut rect,
                DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
            rect.bottom
        });
        SelectObject(dc, dialog.body_font());
        GetTextMetricsW(dc, &raw mut metrics);
        SelectObject(dc, old);
        ReleaseDC(hwnd, dc);
        let heading_height = heading_rect.bottom.max(dialog.heading_row_height.get());
        if let Some(details) = &dialog.details {
            let dc = GetDC(hwnd);
            let (card, content_bottom) = layout_details(
                dc,
                dialog,
                details,
                width,
                padding,
                heading_left,
                heading_width,
                header_top + heading_height,
            );
            ReleaseDC(hwnd, dc);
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
            (subtitle_top, card_top, padding + card_pad_x, card_top + card_pad_y, width - 2 * padding - 2 * card_pad_x)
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
        let edit = GetDlgItem(hwnd, BODY);
        MoveWindow(edit, body_left, body_top, body_width, body_limit, 0);
        let line_height = metrics.tmHeight.max(dialog.dip(style::TEXT));
        let lines = SendMessageW(edit, EM_GETLINECOUNT, 0, 0) as i32;
        let text_height = lines.saturating_mul(line_height).saturating_add(dialog.px(4));
        let (card_height, body_height, scrolls) = if is_progress {
            let max_card = (work_height - card_top - footer_reserve).max(dialog.px(120));
            let card_h = dialog.px(340).min(max_card);
            let inner_h = (card_h - 2 * card_pad_y).max(dialog.px(52));
            MoveWindow(edit, body_left, body_top, body_width, inner_h, 0);
            let scrolls = dialog.scrollbar.measure(edit, line_height, dialog.is_rich_edit());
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
            let h = text_height.max(dialog.px(if dialog.compact { 20 } else { 44 })).min(body_limit);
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
            let gutter = if scrolls { dialog.dip(Scrollbar::GUTTER) } else { 0 };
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
                dialog.scrollbar.measure(edit, line_height, dialog.is_rich_edit());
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
                MoveWindow(GetDlgItem(hwnd, SUBTITLE), heading_left, subtitle_top, heading_width, subtitle_height, 1);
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
    let Some(progress) = &dialog.progress else { return; };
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
            let Ok(mut update) = callback.try_borrow_mut() else { return; };
            update(event)
        };
        let Some(next) = next else {
            dismiss_dialog(hwnd, dialog, IDCANCEL as isize);
            return;
        };
        let mut state = progress.state.borrow_mut();
        if *state == next { return; }
        Some(std::mem::replace(&mut *state, next))
    } else {
        None
    };
    let (body, status, tone_changed, progress_changed, footer_changed, primary, cancel) = {
        let state = progress.state.borrow();
        let old = previous.as_ref();
        let body = old.filter(|old| old.details != state.details)
            .map(|_| state.details.clone());
        let status = old.is_none_or(|old| old.status != state.status)
            .then(|| wide(normalized(&state.status)));
        let tone_changed = old.is_none_or(|old| old.status_tone != state.status_tone);
        let progress_changed = old.is_none_or(|old| old.download_percent != state.download_percent);
        let footer_changed = old.is_some_and(|old| old.primary != state.primary || old.cancel != state.cancel
            || old.status.is_empty() != state.status.is_empty()
            || old.download_percent.is_some() != state.download_percent.is_some());
        (body, status, tone_changed, progress_changed, footer_changed, (state.primary, state.primary_enabled), (state.cancel, state.cancel_enabled))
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
            (primary_hwnd, primary, previous.as_ref().map(|old| (old.primary, old.primary_enabled))),
            (cancel_hwnd, cancel, previous.as_ref().map(|old| (old.cancel, old.cancel_enabled))),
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
            SetFocus(if cancel.1 { cancel_hwnd } else { GetDlgItem(hwnd, BODY) });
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
            WM_INITDIALOG => {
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
                let edit_style = WS_TABSTOP | WS_CLIPSIBLINGS | ES_MULTILINE as u32
                    | ES_READONLY as u32 | ES_AUTOVSCROLL as u32;
                let rich_edit = dialog.progress.as_ref().is_some_and(|progress| {
                    let created = progress.rich_edit.get()
                        && create(hwnd, BODY, windows_sys::w!("RICHEDIT50W"), null(), edit_style);
                    progress.rich_edit.set(created);
                    created
                });
                let ok = create(
                    hwnd, CLOSE, windows_sys::w!("BUTTON"), wide(&dialog.labels[1]).as_ptr(),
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
                        || create(hwnd, BODY_LABEL, windows_sys::w!("STATIC"), dialog.body.as_ptr(), 0))
                    && (!dialog.has_copy() || create(
                    hwnd,
                    COPY,
                    windows_sys::w!("BUTTON"),
                    wide(&dialog.labels[2]).as_ptr(),
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                )) && (!dialog.confirmation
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
                    ) && dialog.progress.as_ref().is_none_or(|progress| {
                        create(hwnd, SUBTITLE, windows_sys::w!("STATIC"), progress.subtitle.as_ptr(), 0)
                            && create(hwnd, PROGRESS_STATUS, windows_sys::w!("STATIC"), windows_sys::w!(""), 0)
                    });
                if !ok {
                    EndDialog(hwnd, -1);
                    return 1;
                }
                if rich_edit && let Some(progress) = &dialog.progress {
                    set_progress_notes(GetDlgItem(hwnd, BODY), dialog, &progress.state.borrow().details);
                }
                let screen = screen.unwrap_or_else(|| PlacementScreen {
                    work: work_area(hwnd),
                    dpi: GetDpiForWindow(hwnd),
                });
                layout(hwnd, dialog, screen.dpi, screen.work, true);
                if dialog.progress.as_ref().is_some_and(|progress| progress.update.is_some()) {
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
                    CLOSE => { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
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
                let mut point = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
                ScreenToClient(hwnd, &raw mut point);
                if PtInRect(&dialog.body_rect.get(), point) != 0 {
                    dialog.scrollbar.wheel(GetDlgItem(hwnd, BODY_SCROLLBAR), GetDlgItem(hwnd, BODY), wp);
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
                let mut point = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
                ScreenToClient(hwnd, &raw mut point);
                let mut client = RECT::default();
                GetClientRect(hwnd, &raw mut client);
                if point.y >= 0 && point.y < dialog.dip(style::CAPTION_HEIGHT)
                    && point.x >= 0 && point.x < client.right
                    && PtInRect(&dialog.close_bounds(client.right), point) == 0
                {
                    SetWindowLongPtrW(hwnd, DWLP_MSGRESULT as i32, HTCAPTION as isize);
                    return 1;
                }
                0
            }
            WM_DPICHANGED => {
                // The HWND may still belong to the old monitor during the initial move.
                let work = (lp as *const RECT).as_ref()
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
            WM_CTLCOLORBTN => if dialog.has_material() {
                dialog.brushes.background.0 as isize
            } else {
                dialog.brushes.footer.0 as isize
            },
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let target = lp as HWND;
                let is_progress = dialog.progress.is_some();
                if dialog.uses_card() && target == GetDlgItem(hwnd, BODY) {
                    SetTextColor(wp as HDC, dialog.body_ink_color());
                    SetBkColor(wp as HDC, dialog.card_background_color());
                    dialog.brushes.card.0 as isize
                } else if is_progress && target == GetDlgItem(hwnd, SUBTITLE) {
                    SetTextColor(wp as HDC, colorref(dialog.content_palette().muted));
                    SetBkColor(wp as HDC, dialog.background_color());
                    dialog.brushes.background.0 as isize
                } else {
                    let text_color = if target == GetDlgItem(hwnd, BODY) {
                        dialog.body_ink_color()
                    } else {
                        colorref(dialog.content_palette().ink)
                    };
                    SetTextColor(wp as HDC, text_color);
                    SetBkColor(wp as HDC, dialog.background_color());
                    dialog.brushes.background.0 as isize
                }
            }
            WM_ERASEBKGND => {
                let mut rect = RECT::default();
                GetClientRect(hwnd, &raw mut rect);
                let split = dialog.footer_top.get().clamp(rect.top, rect.bottom);
                let content = RECT { bottom: split, ..rect };
                if dialog.has_material() {
                    if !material::fill_surface(wp as HDC, content, dialog.material_surface()) {
                        FillRect(wp as HDC, &raw const content, dialog.brushes.background.0);
                    }
                    if split < rect.bottom {
                        let footer = RECT { top: split, ..rect };
                        if !material::fill_surface(wp as HDC, footer, dialog.footer_material_surface()) {
                            FillRect(wp as HDC, &raw const footer, dialog.brushes.footer.0);
                        }
                    }
                    return 1;
                }
                FillRect(wp as HDC, &raw const content, dialog.brushes.background.0);
                if split < rect.bottom {
                    let footer = RECT { top: split, ..rect };
                    FillRect(wp as HDC, &raw const footer, dialog.brushes.footer.0);
                }
                1
            }
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &raw mut paint);
                let palette = dialog.content_palette();
                let card_palette = dialog.card_palette();
                let mut client = RECT::default();
                GetClientRect(hwnd, &raw mut client);
                if paint.rcPaint.top < dialog.dip(style::CAPTION_HEIGHT) {
                    paint_caption(dc, client.right, dialog, &palette);
                }
                let scale = dialog.scale.get();
                let bounds = dialog.heading_icon_bounds();
                if paint.rcPaint.top < bounds.bottom && paint.rcPaint.bottom > bounds.top {
                    let (glyph, rgb) = dialog.heading_icon();
                    if !material::paint_icon_badge(
                        dc, bounds, rgb, dialog.dark, dialog.content_surface(),
                        |dc, rect, factor| {
                            GdiCanvas { dc, scale: scale * factor, palette: &palette }
                                .icons(HEADING_GLYPH_SIZE, [(rect, glyph, 0xffffff)]);
                        },
                    ) {
                        GdiCanvas { dc, scale, palette: &palette }
                            .icons(HEADING_GLYPH_SIZE, [(bounds, glyph, rgb)]);
                    }
                }
                if dialog.uses_card() && paint.rcPaint.top < dialog.card_rect.get().bottom {
                    material::paint_card(
                        dc,
                        dialog.card_rect.get(),
                        style::CARD_RADIUS * scale,
                        1.0,
                        dialog.details_card_fill(),
                        palette.card_border_rgba(dialog.has_material() || matches!(dialog.backdrop, Backdrop::Solid { .. })),
                        dialog.content_surface(),
                    );
                }
                if let Some(details) = &dialog.details {
                    let plan = details.layout.borrow();
                    let bg_surface = dialog.has_material().then(|| dialog.material_surface());
                    let card_surface = dialog.details_card_surface();
                    paint_text_block(
                        dc,
                        plan.intro,
                        &details.intro,
                        dialog.body_font(),
                        dialog.content_body_ink_rgb(),
                        DT_WORDBREAK | DT_NOPREFIX,
                        bg_surface,
                    );
                    for (row, row_layout) in details.rows.iter().zip(plan.rows.iter()) {
                        if let Some(divider_y) = row_layout.divider_y {
                            material::paint_divider(
                                dc,
                                RECT {
                                    left: row_layout.label.left,
                                    top: divider_y,
                                    right: row_layout.label.right,
                                    bottom: divider_y + 1,
                                },
                                card_palette.divider(),
                                card_surface,
                            );
                        }
                        paint_text_block(
                            dc,
                            row_layout.label,
                            &row.label,
                            dialog.subtitle_font(),
                            card_palette.muted,
                            DT_WORDBREAK | DT_NOPREFIX,
                            Some(card_surface),
                        );
                        paint_text_block(
                            dc,
                            row_layout.value,
                            &row.value,
                            dialog.body_font(),
                            card_palette.ink,
                            BODY_LABEL_FORMAT,
                            Some(card_surface),
                        );
                    }
                    paint_text_block(
                        dc,
                        plan.note,
                        &details.note,
                        dialog.subtitle_font(),
                        palette.muted,
                        DT_WORDBREAK | DT_NOPREFIX,
                        bg_surface,
                    );
                }
                let divider_y = dialog.footer_top.get();
                if divider_y > 0 && divider_y < client.bottom {
                    material::paint_divider(
                        dc,
                        RECT { left: 1, top: divider_y, right: (client.right - 1).max(1), bottom: divider_y + 1 },
                        palette.divider(),
                        dialog.footer_surface(),
                    );
                }
                paint_frame_border(dc, client, dialog);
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
                    let mut tracking = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: item.hwndItem,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&raw mut tracking);
                } else if !hovered {
                    dialog.button_hovered[index].set(false);
                }
                let pressed = enabled && item.itemState & ODS_SELECTED != 0;
                let now = Instant::now();
                let animated = animations_enabled();
                let (mut hover, hover_playing) = dialog.button_motion.borrow_mut()[index]
                    .frame(hovered, pressed, now, animated);
                let (mut press, press_playing) = dialog.button_press.borrow_mut()[index]
                    .frame(pressed, false, now, animated);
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
                    KillTimer(item.hwndItem, gdi::POINTER_TIMER);
                } else if SetTimer(item.hwndItem, gdi::POINTER_TIMER, USER_TIMER_MINIMUM, None) == 0 {
                    hover = dialog.button_motion.borrow_mut()[index].frame(hovered, pressed, now, false).0;
                    press = dialog.button_press.borrow_mut()[index].frame(pressed, false, now, false).0;
                    if index == 2 {
                        copied_amount = f32::from(u8::from(dialog.copy_status.get() == CopyStatus::Copied));
                    }
                }
                if item.CtlID as i32 == CLOSE {
                    let rect = item.rcItem;
                    let scale = dialog.scale.get();
                    let palette = dialog.content_palette();
                    let red = mix_rgb(style::CAPTION_CLOSE_HOVER, 0xa82518, press);
                    let opacity = (hover.max(press)).clamp(0.0, 1.0);
                    let rest_ink = if enabled { palette.ink } else { palette.disabled };
                    let ink = mix_rgb(rest_ink, 0xffffff, opacity);
                    let fill = Palette::rgba(red, opacity);
                    // Map the parent frame into button coordinates so the button fill
                    // clips cleanly to the top-right corner and continues the 1px rim.
                    let mut frame = RECT::default();
                    GetClientRect(hwnd, &raw mut frame);
                    MapWindowPoints(hwnd, item.hwndItem, (&raw mut frame).cast(), 2);
                    material::paint_close_button(
                        item.hDC,
                        rect,
                        frame,
                        style::WINDOW_RADIUS * scale,
                        1.0,
                        fill,
                        style::panel_border_gradient(dialog.dark, 1.0),
                        ink,
                        dialog.content_surface(),
                        |dc, rect| {
                            GdiCanvas { dc, scale, palette: &palette }
                                .icons(style::ICON_SIZE, [(rect, "\u{e8bb}", 0xffffff)]);
                        },
                    );
                    if dialog.close_fill.replace(fill) != fill {
                        present_corners(hwnd, dialog);
                    }
                    return 1;
                }
                let kind = if index == 0 { ButtonKind::Primary } else { ButtonKind::Secondary };
                let state = State {
                    enabled,
                    active: hovered || pressed || hover > 0.0,
                    focused: item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0,
                };
                dialog.paint_footer_control(item.hDC, item.rcItem, |target_dc, paint_rect, over_material| {
                    let font = SelectObject(target_dc, dialog.body_font());
                    let palette = dialog.button_palette(kind, enabled, hover, press);
                    let mut canvas = GdiCanvas {
                        dc: target_dc,
                        scale: dialog.scale.get(),
                        palette: &palette,
                    };
                    let bounds = canvas.bounds(paint_rect);
                    let show_check = index == 2 && copied_amount >= 0.5;
                    let label = if show_check { "" } else { dialog.label(index) };
                    if over_material || matches!(dialog.backdrop, Backdrop::Solid { .. }) {
                        kind.paint_on_material(&mut canvas, bounds, label, state, hover, press);
                    } else {
                        kind.paint_animated(&mut canvas, bounds, label, state, hover, press);
                    }
                    if index == 2 && dialog.copy_status.get() == CopyStatus::Failed {
                        canvas.stroke_rgba(bounds, style::RADIUS, 1.0, Palette::rgba(palette.danger, 0.85));
                    } else if index == 2 && copied_amount > 0.01 {
                        let glow = (if dialog.dark { 0.55 } else { 0.65 }) * copied_amount;
                        canvas.stroke_rgba(
                            bounds,
                            style::RADIUS,
                            1.0,
                            Palette::rgba(palette.success, glow),
                        );
                        if show_check {
                            canvas.icons(
                                style::ICON_SIZE + 2.0,
                                [(paint_rect, style::CHECK_MARK, palette.success)],
                            );
                        }
                    }
                    SelectObject(target_dc, font);
                });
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
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Dwm::*;

    // Twice the center error in physical pixels, including half-pixel differences.
    fn ink_center_error(dib: &mut material::Dib, rect: RECT, ink: impl Fn(u32) -> bool) -> i32 {
        unsafe { GdiFlush(); }
        let (width, height) = (rect.right, rect.bottom);
        let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
        for (i, &pixel) in dib.pixels().iter().enumerate() {
            if !ink(pixel) { continue; }
            let i = i32::try_from(i).unwrap();
            let (x, y) = (i % width, i / width);
            left = left.min(x);
            right = right.max(x + 1);
            top = top.min(y);
            bottom = bottom.max(y + 1);
        }
        assert!(left < right && top < bottom);
        (left + right - width).abs().max((top + bottom - height).abs())
    }

    #[test]
    fn clipboard_failure_is_visible_and_a_later_retry_can_succeed() {
        let denied = windows::core::Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED);
        let failed = CopyStatus::from_result(Err(denied));
        assert_eq!(failed, CopyStatus::Failed);
        assert!(luciddesk_diagnostics::recent_report().contains("ui.dialog.copy"));
        assert_eq!(CopyStatus::from_result(Ok(())), CopyStatus::Copied);
    }

    #[test]
    fn caption_close_and_copy_feedback_center_in_their_buttons() {
        let palette = Palette::for_theme(true);
        for quarters in 4_u8..=8 {
            let scale = f32::from(quarters) / 4.0;
            for (glyph, font, w, h) in [
                ("\u{e8bb}", style::ICON_SIZE, 46, 40),
                (style::CHECK_MARK, style::ICON_SIZE + 2.0, 96, 32),
            ] {
                let width = (w * i32::from(quarters) + 2) / 4;
                let height = (h * i32::from(quarters) + 2) / 4;
                let rect = RECT { right: width, bottom: height, ..RECT::default() };
                assert!(material::with_dib(null_mut(), width, height, |dib| {
                    dib.pixels().fill(0);
                    GdiCanvas { dc: dib.dc, scale, palette: &palette }
                        .icons(font, [(rect, glyph, 0xff_ff_ff)]);
                    let error = ink_center_error(dib, rect, |p| p & 255 > 16);
                    assert!(error <= 1, "{glyph:?} at {scale}: {error}/2 px");
                    true
                }));
            }
        }
    }

    #[test]
    fn heading_badges_center_real_glyphs_at_common_dpi_scales() {
        let palette = Palette::for_theme(true);
        for quarters in 4_u8..=8 {
            let scale = f32::from(quarters) / 4.0;
            let size = HEADING_ICON_SIZE * i32::from(quarters) / 4;
            let rect = RECT { right: size, bottom: size, ..RECT::default() };
            for glyph in [style::HISTORY_ICON, style::DOWNLOAD_ICON, style::CHECK_MARK, style::WARNING, style::ERROR_BADGE, style::INFO] {
                assert!(material::with_dib(null_mut(), size, size, |dib| {
                    assert!(material::paint_icon_badge(dib.dc, rect, 0xff_ff_ff, true, [0.0; 4],
                        |dc, bounds, factor| {
                            GdiCanvas { dc, scale: scale * factor, palette: &palette }
                                .icons(HEADING_GLYPH_SIZE, [(bounds, glyph, 0xff_ff_ff)]);
                        }));
                    // The translucent fill and ring are below the ink threshold.
                    let error = ink_center_error(dib, rect, |p| p >> 24 > 110);
                    assert!(error <= 3, "{glyph:?} at {scale}: {error}/2 px");
                    true
                }));
            }
        }
    }

    #[test]
    fn compact_body_wraps_unbroken_paths() {
        let path = wide(r"C:\Users\Demo\AppData\Local\Programs\LucidDesk\luciddesk.exe");
        let width = 140;
        let mut rect = RECT {
            right: width,
            ..RECT::default()
        };
        let mut metrics = TEXTMETRICW::default();
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            assert!(!dc.is_null());
            let measured = GetTextMetricsW(dc, &raw mut metrics);
            let height = DrawTextW(
                dc,
                path.as_ptr(),
                -1,
                &raw mut rect,
                BODY_LABEL_FORMAT | DT_CALCRECT,
            );
            DeleteDC(dc);
            assert_ne!(measured, 0);
            assert!(height > metrics.tmHeight);
        }
        assert!(rect.right <= width);
    }

    #[test]
    fn details_layout_wraps_paths_inside_card_with_clean_hierarchy() {
        let details = Details {
            intro: wide("Update login startup to launch this copy of LucidDesk instead."),
            rows: vec![
                DetailRow {
                    label: wide("Current path"),
                    value: wide(r"C:\Users\Demo\AppData\Local\Programs\LucidDesk\OldVersion\luciddesk.exe"),
                },
                DetailRow {
                    label: wide("New path"),
                    value: wide(r"C:\Users\Demo\AppData\Local\Programs\LucidDesk\luciddesk.exe"),
                },
            ],
            note: wide("Your Windows Startup apps setting will stay unchanged."),
            layout: RefCell::new(DetailsLayout::default()),
        };
        let dialog = Dialog {
            title: wide("Switch startup version"),
            body: wide(""),
            copy_text: wide(""),
            labels: ["Switch".into(), "Cancel".into(), "Copy".into(), "Retry copy".into()],
            family: wide("Segoe UI"),
            confirmation: true,
            compact: false,
            dark: false,
            kind: MessageKind::Information,
            backdrop: Backdrop::Mica,
            progress: None,
            details: Some(details),
            scrollbar: BodyScrollbar::default(),
            window_motion: motion::DialogMotion::default(),
            backdrop_surface: RefCell::default(),
            live_backdrop: Cell::new(false),
            corners: RefCell::default(),
            close_fill: Cell::default(),
            brushes: DialogBrushes::default(),
            fonts: RefCell::default(),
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
        assert!(dialog.uses_card());
        assert!(!dialog.has_copy());
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            assert!(!dc.is_null());
            let (card, content_bottom) = layout_details(
                dc,
                &dialog,
                dialog.details.as_ref().unwrap(),
                520,
                24,
                54,
                442,
                84,
            );
            DeleteDC(dc);
            let plan = dialog.details.as_ref().unwrap().layout.borrow();
            assert!(plan.intro.bottom > plan.intro.top);
            assert!(card.top > plan.intro.bottom);
            assert_eq!(card.left, 24);
            assert_eq!(card.right, 496);
            assert_eq!(plan.rows.len(), 2);
            assert!(plan.rows[0].divider_y.is_none());
            let divider_y = plan.rows[1].divider_y.unwrap();
            assert!(divider_y > plan.rows[0].value.bottom);
            assert!(plan.rows[1].label.top > divider_y);
            assert!(card.bottom > plan.rows[1].value.bottom);
            assert!(plan.note.top > card.bottom);
            assert_eq!(content_bottom, plan.note.bottom);
        }
    }

    #[test]
    fn fluent_dialog_surfaces_separate_content_footer_and_translucent_details_card() {
        for dark in [false, true] {
            let mut dialog = Dialog {
                title: wide("Confirm"),
                body: wide("Body"),
                copy_text: wide("Body"),
                labels: ["OK".into(), "Cancel".into(), "Copy".into(), "Retry copy".into()],
                family: wide("Segoe UI"),
                confirmation: true,
                compact: true,
                dark,
                kind: MessageKind::Warning,
                backdrop: Backdrop::LiquidGlass,
                progress: None,
                details: Some(Details {
                    intro: wide(""),
                    rows: Vec::new(),
                    note: wide(""),
                    layout: RefCell::new(DetailsLayout::default()),
                }),
                scrollbar: BodyScrollbar::default(),
                window_motion: motion::DialogMotion::default(),
                backdrop_surface: RefCell::default(),
                live_backdrop: Cell::new(true),
                corners: RefCell::default(),
                close_fill: Cell::default(),
                brushes: DialogBrushes::default(),
                fonts: RefCell::default(),
                caption_icon: RefCell::default(),
                heading_row_height: Cell::new(26),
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
            // Live material: content stays transparent, footer gets recessed veil, details card is translucent.
            assert_eq!(dialog.material_surface(), [0.0; 4]);
            let footer = dialog.footer_surface();
            assert!(footer[3] > 0.0 && footer[3] < 0.25);
            let card_fill = dialog.details_card_fill();
            assert!(card_fill[3] > 0.0 && card_fill[3] < 1.0);
            // Custom solid color drives content, footer, and card surfaces distinctly.
            let custom = if dark { 0x162438 } else { 0xf4efe6 };
            dialog.backdrop = Backdrop::Solid { color: custom, opacity: 1.0 };
            dialog.live_backdrop.set(false);
            assert_eq!(dialog.content_rgb(), custom);
            assert_ne!(dialog.footer_rgb(), custom);
            assert_ne!(dialog.card_rgb(), custom);
            assert_eq!(dialog.details_card_fill()[3], 1.0);
        }
        // Extreme solid surfaces (including cross-polarity colors) still separate footer and card cleanly.
        for (dark, color) in [(true, 0x000000), (false, 0xffffff), (true, 0xffffff), (false, 0x000000)] {
            let dialog = Dialog {
                title: wide(""),
                body: wide(""),
                copy_text: wide(""),
                labels: ["OK".into(), "Cancel".into(), "Copy".into(), "Retry copy".into()],
                family: wide("Segoe UI"),
                confirmation: true,
                compact: true,
                dark,
                kind: MessageKind::Information,
                backdrop: Backdrop::Solid { color, opacity: 1.0 },
                progress: None,
                details: None,
                scrollbar: BodyScrollbar::default(),
                window_motion: motion::DialogMotion::default(),
                backdrop_surface: RefCell::default(),
                live_backdrop: Cell::new(false),
                corners: RefCell::default(),
                close_fill: Cell::default(),
                brushes: DialogBrushes::default(),
                fonts: RefCell::default(),
                caption_icon: RefCell::default(),
                heading_row_height: Cell::new(26),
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
            assert_ne!(dialog.footer_rgb(), color);
            assert_ne!(dialog.card_rgb(), color);
        }
    }

    #[test]
    fn dialog_background_depends_only_on_material_kind_and_theme() {
        for dark in [false, true] {
            for base in [Backdrop::LiquidGlass, Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt] {
                for strength in [0, 50, 100] {
                    assert_eq!(base.with_strength(strength).kind().window_backdrop(dark), base);
                }
            }
            let solid = Backdrop::Solid { color: if dark { 0xffffff } else { 0 }, opacity: 0.2 };
            assert_eq!(
                solid.kind().window_backdrop(dark),
                Backdrop::Solid { color: if dark { 0x202020 } else { 0xf3f3f3 }, opacity: 1.0 },
            );
        }
    }

    #[test]
    fn custom_solid_surfaces_keep_content_card_and_footer_text_legible() {
        for color in [0x777777, 0x676767, 0x666666, 0x767676, 0x888888, 0x000000, 0xffffff, 0x2e8b57, 0xf4efe6] {
            for dark in [false, true] {
            let dialog = Dialog {
                title: wide("Update"),
                body: wide("Body"),
                copy_text: wide("Body"),
                labels: ["OK".into(), "Cancel".into(), "Copy".into(), "Retry copy".into()],
                family: wide("Segoe UI"),
                confirmation: true,
                compact: false,
                dark,
                kind: MessageKind::Warning,
                backdrop: Backdrop::Solid { color, opacity: 1.0 },
                progress: None,
                details: Some(Details {
                    intro: wide(""),
                    rows: Vec::new(),
                    note: wide(""),
                    layout: RefCell::new(DetailsLayout::default()),
                }),
                scrollbar: BodyScrollbar::default(),
                window_motion: motion::DialogMotion::default(),
                backdrop_surface: RefCell::default(),
                live_backdrop: Cell::new(false),
                corners: RefCell::default(),
                close_fill: Cell::default(),
                brushes: DialogBrushes::default(),
                fonts: RefCell::default(),
                caption_icon: RefCell::default(),
                heading_row_height: Cell::new(26),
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
            let content_bg = dialog.content_rgb();
            let content_pal = dialog.content_palette();
            assert!(style::contrast_ratio(content_pal.ink, content_bg) >= 4.5);
            assert!(style::contrast_ratio(content_pal.muted, content_bg) >= 4.5);
            assert!(style::contrast_ratio(dialog.body_ink_rgb_for(content_bg), content_bg) >= 4.5);
            assert!(style::contrast_ratio(dialog.heading_icon().1, content_bg) >= 4.5);

            let card_bg = dialog.card_rgb();
            let card_pal = dialog.card_palette();
            assert!(style::contrast_ratio(card_pal.ink, card_bg) >= 4.5);
            assert!(style::contrast_ratio(card_pal.muted, card_bg) >= 4.5);
            assert!(style::contrast_ratio(card_pal.scroll_thumb, card_bg) >= 3.0);
            for (hover, dragging, min_ratio) in [
                (0.0f32, false, 3.0f32),
                (0.5, false, 3.0),
                (1.0, false, 4.5),
                (0.0, true, 4.5),
            ] {
                let rgba = scrollbar::thumb_rgba(card_bg, card_pal.scroll_thumb, dark, hover, dragging);
                let painted = mix_rgb(card_bg, Dialog::pack_rgba(rgba), rgba[3]);
                assert!(
                    style::contrast_ratio(painted, card_bg) >= min_ratio,
                    "composited scrollbar thumb contrast too low on #{color:06X} (dark={dark}, card=#{card_bg:06X}, hover={hover}, dragging={dragging}, painted=#{painted:06X})"
                );
            }
            assert!(style::contrast_ratio(dialog.body_ink_rgb_for(card_bg), card_bg) >= 4.5);

            let footer_bg = dialog.footer_rgb();
            let footer_pal = dialog.footer_palette();
            assert!(style::contrast_ratio(footer_pal.ink, footer_bg) >= 4.5);
            assert!(style::contrast_ratio(footer_pal.muted, footer_bg) >= 4.5);
            assert!(style::contrast_ratio(footer_pal.success, footer_bg) >= 4.5);
            assert!(style::contrast_ratio(footer_pal.danger, footer_bg) >= 4.5);

            for (hover, press) in [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0)] {
                let sec_fill = ButtonKind::material_fill(dark, true, hover, press);
                let sec_fill_rgb = (((sec_fill[0] * 255.0).round() as u32) << 16)
                    | (((sec_fill[1] * 255.0).round() as u32) << 8)
                    | ((sec_fill[2] * 255.0).round() as u32);
                let secondary_bg = mix_rgb(footer_bg, sec_fill_rgb, sec_fill[3]);
                let secondary_pal = dialog.button_palette(ButtonKind::Secondary, true, hover, press);
                assert!(
                    style::contrast_ratio(secondary_pal.ink, secondary_bg) >= 4.5,
                    "secondary button contrast too low on #{color:06X} (hover={hover}, press={press}, bg=#{secondary_bg:06X})"
                );
            }

            // Disabled Primary and Secondary buttons compute contrast against their actual disabled fill.
            let disabled_fill = ButtonKind::material_fill(dark, false, 0.0, 0.0);
            let disabled_fill_rgb = (((disabled_fill[0] * 255.0).round() as u32) << 16)
                | (((disabled_fill[1] * 255.0).round() as u32) << 8)
                | ((disabled_fill[2] * 255.0).round() as u32);
            let disabled_bg = mix_rgb(footer_bg, disabled_fill_rgb, disabled_fill[3]);
            for kind in [ButtonKind::Primary, ButtonKind::Secondary] {
                let disabled_pal = dialog.button_palette(kind, false, 0.0, 0.0);
                assert!(
                    style::contrast_ratio(disabled_pal.disabled, disabled_bg) >= 3.0,
                    "disabled button contrast too low on #{color:06X} (bg=#{disabled_bg:06X})"
                );
            }
            }
        }
    }

    #[test]
    fn liquid_glass_dialog_maintains_contrast_across_content_card_footer_and_buttons() {
        for dark in [false, true] {
            let dialog = Dialog {
                title: wide("Switch startup"),
                body: wide(""),
                copy_text: wide(""),
                labels: ["OK".into(), "Cancel".into(), "Copy".into(), "Retry copy".into()],
                family: wide("Segoe UI"),
                confirmation: true,
                compact: false,
                dark,
                kind: MessageKind::Information,
                backdrop: BackdropKind::LiquidGlass.window_backdrop(dark),
                progress: None,
                details: Some(Details {
                    intro: wide(""),
                    rows: Vec::new(),
                    note: wide(""),
                    layout: RefCell::new(DetailsLayout::default()),
                }),
                scrollbar: BodyScrollbar::default(),
                window_motion: motion::DialogMotion::default(),
                backdrop_surface: RefCell::default(),
                live_backdrop: Cell::new(true),
                corners: RefCell::default(),
                close_fill: Cell::default(),
                brushes: DialogBrushes::default(),
                fonts: RefCell::default(),
                caption_icon: RefCell::default(),
                heading_row_height: Cell::new(26),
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
            let veil = crate::composition::materials::window_glass_veil(dark);
            let glass_rgba = [
                f32::from(veil.R) / 255.0,
                f32::from(veil.G) / 255.0,
                f32::from(veil.B) / 255.0,
                f32::from(veil.A) / 255.0,
            ];
            let content_pal = dialog.content_palette();
            let card_pal = dialog.card_palette();
            let footer_pal = dialog.footer_palette();
            let body_rgb = dialog.content_body_ink_rgb();
            for behind in [[0.0, 0.0, 0.0, 1.0], [1.0; 4]] {
                let after_veil = material::source_over(glass_rgba, behind);
                let content_rgb = Dialog::pack_rgba(after_veil);
                assert!(
                    style::contrast_ratio(content_pal.ink, content_rgb) >= 4.5,
                    "heading contrast too low (dark={dark}, content=#{content_rgb:06X})"
                );
                assert!(
                    style::contrast_ratio(body_rgb, content_rgb) >= 4.5,
                    "body contrast too low (dark={dark}, content=#{content_rgb:06X})"
                );
                assert!(
                    style::contrast_ratio(content_pal.muted, content_rgb) >= 4.5,
                    "note/subtitle contrast too low (dark={dark}, content=#{content_rgb:06X})"
                );

                let card_rgb = Dialog::pack_rgba(material::source_over(dialog.details_card_fill(), after_veil));
                assert!(
                    style::contrast_ratio(card_pal.ink, card_rgb) >= 4.5,
                    "path contrast too low (dark={dark}, card=#{card_rgb:06X})"
                );
                assert!(
                    style::contrast_ratio(card_pal.muted, card_rgb) >= 4.5,
                    "label contrast too low (dark={dark}, card=#{card_rgb:06X})"
                );

                let after_footer = material::source_over(dialog.footer_veil(), after_veil);
                let footer_rgb = Dialog::pack_rgba(after_footer);
                assert!(
                    style::contrast_ratio(footer_pal.muted, footer_rgb) >= 4.5,
                    "footer status contrast too low (dark={dark}, footer=#{footer_rgb:06X})"
                );
                assert!(
                    style::contrast_ratio(footer_pal.success, footer_rgb) >= 4.5,
                    "footer success contrast too low (dark={dark}, footer=#{footer_rgb:06X})"
                );
                assert!(
                    style::contrast_ratio(footer_pal.danger, footer_rgb) >= 4.5,
                    "footer danger contrast too low (dark={dark}, footer=#{footer_rgb:06X})"
                );

                let cancel_fill = ButtonKind::material_fill(dark, true, 0.0, 0.0);
                let cancel_rgb = Dialog::pack_rgba(material::source_over(cancel_fill, after_footer));
                let cancel_pal = dialog.button_palette(ButtonKind::Secondary, true, 0.0, 0.0);
                assert!(
                    style::contrast_ratio(cancel_pal.ink, cancel_rgb) >= 4.5,
                    "cancel button contrast too low (dark={dark}, btn=#{cancel_rgb:06X})"
                );

                let disabled_fill = ButtonKind::material_fill(dark, false, 0.0, 0.0);
                let disabled_rgb = Dialog::pack_rgba(material::source_over(disabled_fill, after_footer));
                for kind in [ButtonKind::Primary, ButtonKind::Secondary] {
                    let disabled_pal = dialog.button_palette(kind, false, 0.0, 0.0);
                    assert!(
                        style::contrast_ratio(disabled_pal.disabled, disabled_rgb) >= 3.0,
                        "disabled button contrast too low (dark={dark}, btn=#{disabled_rgb:06X})"
                    );
                }
            }
        }
    }

    fn child_is_shown(hwnd: HWND) -> bool {
        // Startup show state can hide the modal's parent in a test process.
        // The child style still records the layout's visibility decision.
        unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0 }
    }

    fn capture_window_dib(target: HWND, draw: impl FnOnce(HDC, RECT)) -> (i32, i32, Vec<u8>) {
        unsafe {
            let mut bounds = RECT::default();
            GetClientRect(target, &raw mut bounds);
            let (width, height) = (bounds.right, bounds.bottom);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let screen_dc = GetDC(target);
            let dc = CreateCompatibleDC(screen_dc);
            let mut bits = null_mut();
            let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &raw mut bits, null_mut(), 0);
            if dib.is_null() {
                DeleteDC(dc);
                ReleaseDC(target, screen_dc);
                return (0, 0, Vec::new());
            }
            let old = SelectObject(dc, dib);
            let len = (width * height * 4) as usize;
            std::ptr::write_bytes(bits.cast::<u8>(), 0, len);
            draw(dc, bounds);
            GdiFlush();
            let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
            SelectObject(dc, old);
            DeleteObject(dib);
            ReleaseDC(target, screen_dc);
            DeleteDC(dc);
            (width, height, pixels)
        }
    }

    #[test]
    fn copying_diagnostics_excludes_localized_window_text() {
        assert_eq!(copy_text("Title", "Visible message", None), "Title\r\n\r\nVisible message");
        assert_eq!(
            copy_text("操作未完成", "请稍后重试", Some("Diagnostic ID: 100-9\nfirst\0second")),
            "Diagnostic ID: 100-9\r\nfirst␀second",
        );
    }
    use std::cell::Cell;
    thread_local! {
        static OBSERVED: Cell<bool> = const { Cell::new(false) };
        static PROGRESS_BACKDROP: Cell<Option<Backdrop>> = const { Cell::new(None) };
        static ACTION: Cell<u32> = const { Cell::new(0) };
        static DEFAULT_CANCEL: Cell<bool> = const { Cell::new(false) };
        static BODY_PRESENT: Cell<bool> = const { Cell::new(false) };
        static BUTTON_LAYOUT: Cell<bool> = const { Cell::new(false) };
        static SCROLLBAR_WORKS: Cell<bool> = const { Cell::new(false) };
        static CARD_SURFACE_UNIFIED: Cell<bool> = const { Cell::new(false) };
        static FIT: Cell<Option<(bool, bool, bool, i32, i32)>> = const { Cell::new(None) };
        static COMPACT_ALIGNMENT: Cell<bool> = const { Cell::new(false) };
        static CLIENT_FRAME: Cell<bool> = const { Cell::new(false) };
        pub(super) static PREVIEW_BODY_LIMIT: Cell<Option<i32>> = const { Cell::new(None) };
    }
    unsafe extern "system" fn inspect(_: HWND, _: u32, timer: usize, _: u32) {
        unsafe {
            let hwnd = GetActiveWindow();
            if GetDlgItem(hwnd, BODY).is_null() {
                return;
            }
            KillTimer(null_mut(), timer);
            DEFAULT_CANCEL.with(|value| value.set(GetFocus() == GetDlgItem(hwnd, IDCANCEL)));
            let bounds = |id| {
                let mut rect = RECT::default();
                GetWindowRect(GetDlgItem(hwnd, id), &raw mut rect);
                rect
            };
            let (copy, cancel, confirm) = (bounds(COPY), bounds(IDCANCEL), bounds(IDOK));
            let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            BUTTON_LAYOUT.with(|value| {
                value.set(
                    copy.right <= cancel.left
                        && cancel.right <= confirm.left
                        && GetNextDlgTabItem(hwnd, GetDlgItem(hwnd, IDCANCEL), 0)
                            == GetDlgItem(hwnd, IDOK)
                        && [copy, cancel, confirm].iter().all(|rect| {
                            rect.top == copy.top
                                && rect.bottom - rect.top == (style::HEIGHT * scale).round() as i32
                        }),
                )
            });
            BODY_PRESENT
                .with(|value| value.set(GetWindowTextLengthW(GetDlgItem(hwnd, BODY)) > 1000));
            let edit = GetDlgItem(hwnd, BODY);
            let scrollbar = GetDlgItem(hwnd, BODY_SCROLLBAR);
            let mut bar_bounds = RECT::default();
            GetClientRect(scrollbar, &raw mut bar_bounds);
            let palette = Palette::for_theme(message_is_dark());
            let card_bgra = {
                let [b, g, r, _] = palette.card.to_le_bytes();
                [b, g, r, 255]
            };
            let (bw, bh, bar_pixels) = capture_window_dib(scrollbar, |dc, _| {
                SendMessageW(scrollbar, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
            });
            let bar_sample = ((bh / 2) * bw * 4) as usize;
            let unified_gutter = GetWindowLongW(edit, GWL_STYLE) as u32 & WS_VSCROLL == 0
                && bar_bounds.right == (Scrollbar::GUTTER * scale).round() as i32
                && !bar_pixels.is_empty()
                && bar_pixels[bar_sample..bar_sample + 4] == card_bgra
                && bar_pixels.chunks_exact(4).all(|px| px[3] == 255);
            CARD_SURFACE_UNIFIED.set(unified_gutter);
            let first_line = || SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
            SendMessageW(edit, WM_VSCROLL, SB_LINEDOWN as usize, 0);
            let down_one = first_line() == 1;
            SendMessageW(edit, WM_VSCROLL, SB_LINEUP as usize, 0);
            let up_one = first_line() == 0;
            SendMessageW(edit, WM_MOUSEWHEEL, usize::from(-120i16 as u16) << 16, 0);
            let after_wheel = first_line();
            let at = |y: i32| ((y as isize) << 16) | (bar_bounds.right / 2) as isize;
            SendMessageW(scrollbar, WM_LBUTTONDOWN, 1, at((10.0 * scale).round() as i32));
            SendMessageW(scrollbar, WM_MOUSEMOVE, 1, at(bar_bounds.bottom));
            SendMessageW(scrollbar, WM_LBUTTONUP, 0, at(bar_bounds.bottom));
            let after_drag = first_line();
            SendMessageW(edit, WM_VSCROLL, SB_TOP as usize, 0);
            let before = first_line();
            SendMessageW(edit, WM_VSCROLL, SB_PAGEDOWN as usize, 0);
            let moved = first_line() > before;
            SendMessageW(edit, WM_VSCROLL, SB_TOP as usize, 0);
            SCROLLBAR_WORKS.with(|value| {
                let visible = bar_bounds.right > bar_bounds.left && child_is_shown(scrollbar);
                let at_top = first_line() == 0;
                let works = visible && down_one && up_one && after_wheel > 0 && after_drag > after_wheel && moved && at_top;
                if !works {
                    eprintln!("scrollbar visible={visible} down={down_one} up={up_one} wheel={after_wheel} drag={after_drag} page={moved} top={at_top}");
                }
                value.set(works);
            });
            OBSERVED.with(|value| value.set(true));
            match ACTION.with(Cell::get) {
                1 => {
                    PostMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
                }
                2 => {
                    PostMessageW(GetFocus(), WM_KEYDOWN, VK_RETURN as usize, 0);
                }
                3 => {
                    SetFocus(GetDlgItem(hwnd, BODY));
                    PostMessageW(GetFocus(), WM_KEYDOWN, VK_RETURN as usize, 0);
                }
                _ => {
                    PostMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
                }
            }
        }
    }
    #[test]
    #[ignore = "Interactive modal keyboard test; run alone on a Windows desktop"]
    fn confirmation_defaults_to_cancel_and_preserves_long_text() {
        let prior_theme = THEME.load(Ordering::Relaxed);
        for action in 0..4 {
            set_message_theme(Some(action % 2 != 0));
            ACTION.with(|value| value.set(action));
            OBSERVED.with(|value| value.set(false));
            unsafe {
                assert_ne!(SetTimer(null_mut(), 0, 100, Some(inspect)), 0);
            }
            let text = "Long message C:\\文件\\workspace.db\r\n".repeat(100);
            assert_eq!(
                super::super::confirm_message(0, "Dialog regression", &text, MessageKind::Warning),
                action == 1
            );
            assert!(OBSERVED.with(Cell::get));
            assert!(DEFAULT_CANCEL.with(Cell::get));
            assert!(BODY_PRESENT.with(Cell::get));
            assert!(BUTTON_LAYOUT.with(Cell::get));
            assert!(SCROLLBAR_WORKS.with(Cell::get));
            assert!(CARD_SURFACE_UNIFIED.with(Cell::get));
        }
        THEME.store(prior_theme, Ordering::Relaxed);
    }

    unsafe extern "system" fn inspect_fit(_: HWND, _: u32, timer: usize, _: u32) {
        unsafe {
            let hwnd = GetActiveWindow();
            let edit = GetDlgItem(hwnd, BODY);
            if edit.is_null() {
                return;
            }
            KillTimer(null_mut(), timer);
            let dialog = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Dialog);
            let mut bounds = RECT::default();
            GetClientRect(hwnd, &raw mut bounds);
            let region = CreateRectRgn(0, 0, 0, 0);
            let mut corners = DWMWCP_DEFAULT;
            let rounded = !region.is_null() && GetWindowRgn(hwnd, region) == COMPLEXREGION
                && PtInRegion(region, 0, 0) == 0 && PtInRegion(region, bounds.right / 2, 0) != 0
                && PtInRegion(region, bounds.right - 1, bounds.bottom / 2) != 0
                && PtInRegion(region, bounds.right / 2, bounds.bottom - 1) != 0;
            let system_rounding_disabled = DwmGetWindowAttribute(
                hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw mut corners).cast(), size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            ) < 0 || corners == DWMWCP_DONOTROUND;
            let mut non_client = 0i32;
            let non_client_disabled = DwmGetWindowAttribute(
                hwnd, DWMWA_NCRENDERING_ENABLED as u32,
                (&raw mut non_client).cast(), size_of::<i32>() as u32,
            ) < 0 || non_client == 0;
            if !region.is_null() { DeleteObject(region); }
            let mut backdrop = DWMSBT_NONE;
            let supported = DwmGetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&raw mut backdrop).cast(), size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32) >= 0;
            let material_matches = !supported || backdrop == DWMSBT_NONE;
            let mut color = 0u32;
            let border_disabled = DwmGetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32,
                (&raw mut color).cast(), size_of::<u32>() as u32) < 0 || color == 0xffff_fffe;
            let scrolls = dialog.body_scrolls.get();
            let label = GetDlgItem(hwnd, BODY_LABEL);
            let label_visible = child_is_shown(label);
            let edit_visible = child_is_shown(edit);
            let button = GetDlgItem(hwnd, CLOSE);
            let mut close = RECT::default();
            let close_laid_out = GetWindowRect(button, &raw mut close) != 0;
            MapWindowPoints(null_mut(), hwnd, (&raw mut close).cast(), 2);
            let expected_close = dialog.close_bounds(bounds.right);
            let (close_width, close_height, pixels) = capture_window_dib(button, |dc, rect| {
                let item = DRAWITEMSTRUCT {
                    CtlID: CLOSE as u32,
                    itemState: ODS_DISABLED,
                    hwndItem: button,
                    hDC: dc,
                    rcItem: rect,
                    ..Default::default()
                };
                SendMessageW(hwnd, WM_DRAWITEM, CLOSE as usize, (&raw const item) as isize);
            });
            let sample = |x, y| {
                let offset = ((y * close_width + x) * 4) as usize;
                &pixels[offset..offset + 4]
            };
            let close_follows_frame = close_width > 10 && close_height > 10
                && sample(5, 0) != sample(5, 1)
                && sample(5, 1) == sample(5, 2)
                && sample(close_width - 1, close_height - 5) != sample(close_width - 2, close_height - 5)
                && sample(close_width - 2, close_height - 5) == sample(close_width - 3, close_height - 5);
            let close_laid_out = close_laid_out
                && close_follows_frame
                && [close.left, close.top, close.right, close.bottom] == [expected_close.left,
                    expected_close.top, expected_close.right, expected_close.bottom];
            let custom_frame = GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == 0
                && close_laid_out;
            let correct = rounded && system_rounding_disabled && non_client_disabled
                && material_matches && border_disabled && custom_frame
                && label_visible != scrolls && edit_visible == scrolls;
            if !correct {
                eprintln!("frame rounded={rounded} material={material_matches} border={border_disabled} custom={custom_frame} scrolls={scrolls} label={label_visible} edit={edit_visible}");
                eprintln!("system rounding disabled={system_rounding_disabled}, non-client rendering disabled={non_client_disabled}");
                eprintln!("close bounds={:?} expected={:?} continuous border={close_follows_frame}",
                    [close.left, close.top, close.right, close.bottom],
                    [expected_close.left, expected_close.top, expected_close.right, expected_close.bottom]);
            }
            CLIENT_FRAME.set(correct);
            let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            let copy = !GetDlgItem(hwnd, COPY).is_null();
            let native_bar = GetWindowLongW(edit, GWL_STYLE) as u32 & WS_VSCROLL != 0;
            let themed_bar = child_is_shown(GetDlgItem(hwnd, BODY_SCROLLBAR));
            let height = (bounds.bottom as f32 / scale).round() as i32;
            let lines = SendMessageW(edit, EM_GETLINECOUNT, 0, 0) as i32;
            FIT.with(|value| value.set(Some((copy, native_bar, themed_bar, height, lines))));
            let client_bounds = |child| {
                let mut rect = RECT::default();
                GetWindowRect(child, &raw mut rect);
                MapWindowPoints(null_mut(), hwnd, (&raw mut rect).cast(), 2);
                rect
            };
            let heading = client_bounds(GetDlgItem(hwnd, HEADING));
            let confirm = client_bounds(GetDlgItem(hwnd, IDOK));
            COMPACT_ALIGNMENT.with(|value| {
                let divider_gap = dialog.px(20);
                let footer_pad = dialog.px(FOOTER_PADDING);
                if scrolls {
                    let card = dialog.card_rect.get();
                    value.set(
                        card.left == dialog.horizontal_padding()
                            && card.right == confirm.right
                            && card.top - heading.bottom == (16.0 * scale).round() as i32
                            && dialog.footer_top.get() - card.bottom == divider_gap
                            && confirm.top - dialog.footer_top.get() == footer_pad,
                    );
                } else {
                    let body = client_bounds(label);
                    value.set(
                        heading.left == body.left && heading.right == body.right
                            && body.right == confirm.right
                            && body.top - heading.bottom == (8.0 * scale).round() as i32
                            && dialog.footer_top.get() - body.bottom == divider_gap
                            && confirm.top - dialog.footer_top.get() == footer_pad,
                    );
                }
            });
            PostMessageW(hwnd, WM_COMMAND, IDCANCEL as usize, 0);
        }
    }

    #[test]
    #[ignore = "Interactive native layout test; run alone on a Windows desktop"]
    fn actions_fit_short_and_wrapped_text_and_scroll_only_on_overflow() {
        let prior_theme = THEME.load(Ordering::Relaxed);
        let short = "删除第 1 条规则（目标分组「开发」）？";
        let wrapped = format!("Delete the rule for “{}”?", "Desktop workspace ".repeat(8).trim());
        let long = "Long message C:\\文件\\workspace.db\r\n".repeat(100);
        let inspect = |body: &str, compact| {
            FIT.with(|value| value.set(None));
            CLIENT_FRAME.set(false);
            unsafe { assert_ne!(SetTimer(null_mut(), 0, 100, Some(inspect_fit)), 0); }
            let result = if compact {
                super::super::confirm_action(0, "删除规则", body, MessageKind::Warning, "删除")
            } else {
                super::super::confirm_message(0, "删除规则", body, MessageKind::Warning)
            };
            assert!(!result);
            assert!(CLIENT_FRAME.get(), "expected the selected material and client-painted frame");
            if compact {
                assert!(COMPACT_ALIGNMENT.with(Cell::get));
            }
            FIT.with(Cell::get).expect("dialog must open")
        };
        for dark in [false, true] {
            set_message_theme(Some(dark));
            set_message_backdrop(if dark { BackdropKind::Acrylic } else { BackdropKind::Solid });
            let (copy, native, themed, standard_height, _) = inspect(short, false);
            assert!(copy && !native && !themed);
            let (copy, native, themed, compact_height, lines) = inspect(short, true);
            assert!(!copy && !native && !themed);
            assert_eq!(lines, 1);
            assert!(compact_height < standard_height);
            let (copy, native, themed, wrapped_height, lines) = inspect(&wrapped, true);
            assert!(!copy && !native && !themed);
            assert!(lines > 1 && wrapped_height > compact_height);
            let (copy, native, themed, height, _) = inspect(&long, true);
            assert!(!copy && !native && themed && height > wrapped_height);
        }
        THEME.store(prior_theme, Ordering::Relaxed);
        set_message_backdrop(BackdropKind::Mica);
    }

    #[derive(Clone, Copy)]
    struct DialogPixels {
        corners: [u32; 4],
        blended_edge: bool,
        controls: [u32; 4],
        redirected_controls: bool,
        live_material: bool,
    }

    thread_local! {
        static CORNER_PIXELS: Cell<Option<DialogPixels>> = const { Cell::new(None) };
    }

    unsafe extern "system" fn inspect_corner_pixels(_: HWND, _: u32, timer: usize, _: u32) {
        unsafe {
            let hwnd = GetActiveWindow();
            if GetDlgItem(hwnd, CLOSE).is_null() {
                return;
            }
            KillTimer(null_mut(), timer);
            windows_sys::Win32::Graphics::Dwm::DwmFlush();
            let dialog = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Dialog);
            let mut bounds = RECT::default();
            GetWindowRect(hwnd, &raw mut bounds);
            let local = RECT { left: 0, top: 0, right: bounds.right - bounds.left, bottom: bounds.bottom - bounds.top };
            let dc = GetDC(null_mut());
            let sample = |x, y| GetPixel(dc, bounds.left + x, bounds.top + y);
            let radius = style::WINDOW_RADIUS * dialog.scale.get();
            let cap = radius.ceil() as i32;
            let edge = (0..cap).any(|y| (0..cap).any(|x| {
                let d = material::rounded_sdf(x as f32 + 0.5, y as f32 + 0.5, local, radius);
                // The mostly uncovered band should blend the dark rim with white.
                (0.0..0.35).contains(&d) && {
                    let [red, green, blue, _] = sample(x, y).to_le_bytes();
                    [blue, green, red].iter().all(|value| (110..245).contains(value))
                }
            }));
            let children = [HEADING, BODY, IDOK, IDCANCEL].map(|id| GetDlgItem(hwnd, id));
            let controls = children.map(|child| {
                let mut rect = RECT::default();
                if GetWindowRect(child, &raw mut rect) == 0 {
                    return u32::MAX;
                }
                GetPixel(dc, rect.right - 8, (rect.top + rect.bottom) / 2)
            });
            CORNER_PIXELS.set(Some(DialogPixels {
                corners: [sample(-2, -2), sample(0, 0), sample(1, 1), sample(cap, cap)],
                blended_edge: edge,
                controls,
                redirected_controls: GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP == 0
                    && children.iter().all(|child| GetWindowLongW(*child, GWL_EXSTYLE) as u32 & WS_EX_LAYERED == 0),
                live_material: dialog.live_backdrop.get(),
            }));
            ReleaseDC(null_mut(), dc);
            PostMessageW(hwnd, WM_COMMAND, IDCANCEL as usize, 0);
        }
    }

    #[test]
    #[ignore = "Samples dialog corners and native controls on the interactive desktop"]
    fn dialog_corners_blend_with_the_desktop_without_an_opaque_square() {
        let _apartment = crate::composition::ComApartment::enter();
        unsafe {
            let prior_dpi = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let work = work_area(null_mut());
            let class = windows_sys::w!("LucidDesk.DialogCornerTestBackground");
            let module = GetModuleHandleW(null());
            let brush = CreateSolidBrush(0xffffff);
            assert!(!brush.is_null());
            let window_class = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: module,
                hbrBackground: brush,
                lpszClassName: class,
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&window_class), 0);
            let width = (work.right - work.left).min(1400);
            let height = (work.bottom - work.top).min(1000);
            let owner = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST, class, null(), WS_POPUP,
                (work.left + work.right - width) / 2, (work.top + work.bottom - height) / 2,
                width, height, null_mut(), null_mut(), module, null(),
            );
            assert!(!owner.is_null());
            ShowWindow(owner, SW_SHOW);
            UpdateWindow(owner);
            let prior_theme = THEME.load(Ordering::Relaxed);
            let effects_enabled = backdrop::Backdrop::requested(BackdropKind::Acrylic)
                && windows::UI::ViewManagement::UISettings::new()
                    .and_then(|settings| settings.AdvancedEffectsEnabled()).unwrap_or(true);
            let mut acrylic_sample = None;
            for (dark, backdrop) in [
                (false, BackdropKind::Mica), (true, BackdropKind::Solid), (false, BackdropKind::Solid),
                (true, BackdropKind::Acrylic), (true, BackdropKind::Mica), (true, BackdropKind::MicaAlt),
            ] {
                set_message_theme(Some(dark));
                set_message_backdrop(backdrop);
                CORNER_PIXELS.set(None);
                assert_ne!(SetTimer(null_mut(), 0, 350, Some(inspect_corner_pixels)), 0);
                assert!(!super::super::confirm_message(
                    owner as isize, "Dialog corners", "Check the outside of the rounded frame.", MessageKind::Information,
                ));
                let pixels = CORNER_PIXELS.take().unwrap();
                let [background, corner, diagonal, interior] = pixels.corners;
                assert_eq!(background, 0xffffff, "white fixture for {backdrop:?}");
                assert_eq!([corner, diagonal], [background; 2], "transparent corner for {backdrop:?}");
                assert_ne!(interior, background, "dialog interior for {backdrop:?}");
                if backdrop == BackdropKind::Solid {
                    assert_eq!(interior, if dark { 0x202020 } else { 0xf3f3f3 });
                }
                if dark {
                    assert!(pixels.blended_edge, "intermediate alpha in the corner for {backdrop:?}");
                }
                assert!(pixels.redirected_controls, "dialog and child HWNDs must use ordinary Win32 painting");
                assert_eq!(pixels.live_material, effects_enabled && backdrop != BackdropKind::Solid,
                    "expected a live material for {backdrop:?} when transparency effects are enabled");
                assert!(pixels.controls.iter().all(|pixel| *pixel != 0 && *pixel != u32::MAX),
                    "heading, body and buttons must paint without black boxes for {backdrop:?}: {:?}", pixels.controls);
                if backdrop == BackdropKind::Acrylic {
                    acrylic_sample = Some(interior);
                }
            }
            if effects_enabled {
                const GCLP_HBRBACKGROUND: i32 = -10;
                let blue = CreateSolidBrush(0xff0000);
                assert!(!blue.is_null());
                SetClassLongPtrW(owner, GCLP_HBRBACKGROUND, blue as _);
                InvalidateRect(owner, null(), 1);
                UpdateWindow(owner);
                set_message_backdrop(BackdropKind::Acrylic);
                CORNER_PIXELS.set(None);
                assert_ne!(SetTimer(null_mut(), 0, 350, Some(inspect_corner_pixels)), 0);
                assert!(!super::super::confirm_message(owner as isize, "Acrylic backdrop",
                    "The dialog samples the window behind it.", MessageKind::Information));
                let other = CORNER_PIXELS.take().unwrap();
                assert_eq!(other.corners[0], 0xff0000, "blue fixture");
                assert_eq!(other.corners[1], 0xff0000, "transparent rounded corner");
                assert_ne!(Some(other.corners[3]), acrylic_sample, "acrylic must sample its backdrop");
                SetClassLongPtrW(owner, GCLP_HBRBACKGROUND, brush as _);
                DeleteObject(blue);
            }
            THEME.store(prior_theme, Ordering::Relaxed);
            set_message_backdrop(BackdropKind::Mica);
            DestroyWindow(owner);
            UnregisterClassW(class, module);
            DeleteObject(brush);
            SetThreadDpiAwarenessContext(prior_dpi);
        }
    }

    fn notes_card_matches_theme(dialog: &Dialog<'_>) -> bool {
        let fill = dialog.details_card_fill();
        if (fill[3] < 1.0) != dialog.live_backdrop.get() {
            return false;
        }
        let background = dialog.liquid_glass_worst_content()
            .unwrap_or_else(|| material::opaque_surface(dialog.content_rgb()));
        let card = Dialog::pack_rgba(material::source_over(fill, background));
        let palette = dialog.card_palette();
        [dialog.body_ink_rgb(), palette.ink, palette.accent]
            .into_iter().all(|ink| style::contrast_ratio(ink, card) >= 4.5)
    }

    #[test]
    #[ignore = "Interactive release notes test; run alone on a Windows desktop"]
    fn installed_release_notes_have_one_close_button_and_restore_the_owner() {
        unsafe extern "system" fn inspect_notes(_: HWND, _: u32, timer: usize, _: u32) {
            unsafe {
                let hwnd = GetActiveWindow();
                if GetDlgItem(hwnd, BODY).is_null() { return; }
                KillTimer(null_mut(), timer);
                let dialog = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Dialog);
                OBSERVED.set(
                    dialog.heading_icon().0 == style::HISTORY_ICON
                        && notes_card_matches_theme(dialog)
                        && dialog.label(0) == "Close"
                        && GetFocus() == GetDlgItem(hwnd, IDOK)
                        && GetDlgItem(hwnd, IDCANCEL).is_null()
                        && GetDlgItem(hwnd, COPY).is_null()
                        && !child_is_shown(GetDlgItem(hwnd, PROGRESS_STATUS))
                        && child_is_shown(GetDlgItem(hwnd, BODY_SCROLLBAR))
                        && KillTimer(hwnd, PROGRESS_TIMER) == 0
                        && IsWindowEnabled(GetWindow(hwnd, GW_OWNER)) == 0,
                );
                PostMessageW(hwnd, WM_COMMAND, ACTION.get() as usize, 0);
            }
        }

        unsafe {
            let owner = CreateWindowExW(0, windows_sys::w!("STATIC"), null(), WS_POPUP, 0, 0, 400, 400,
                null_mut(), null_mut(), null_mut(), null());
            assert!(!owner.is_null());
            for (command, backdrop) in [
                (IDOK, BackdropKind::Mica),
                (IDCANCEL, BackdropKind::LiquidGlass),
                (CLOSE, BackdropKind::LiquidGlass),
            ] {
                OBSERVED.set(false);
                ACTION.set(command.cast_unsigned());
                assert_ne!(SetTimer(null_mut(), 0, 150, Some(inspect_notes)), 0);
                assert!(super::super::show_release_notes(
                    owner as isize, "What’s new", "LucidDesk v1.2.3", backdrop,
                    (0..60).map(|i| ProgressDialogNote::Bullet(format!("Change {i}"))).collect(), "Close",
                ));
                assert!(OBSERVED.get());
                assert_ne!(IsWindowEnabled(owner), 0);
            }
            DestroyWindow(owner);
        }
    }

    unsafe extern "system" fn inspect_progress(_: HWND, _: u32, timer: usize, _: u32) {
        const EM_LINEINDEX: u32 = 0x00bb;
        const EM_POSFROMCHAR: u32 = 0x00d6;
        const CFE_BOLD: u32 = 1;
        unsafe {
            let hwnd = GetActiveWindow();
            let status = GetDlgItem(hwnd, PROGRESS_STATUS);
            if status.is_null() {
                return;
            }
            KillTimer(null_mut(), timer);
            let dialog = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Dialog);
            let progress = dialog.progress.as_ref().unwrap();
            let mut backdrop = DWMSBT_NONE;
            let backdrop_supported = DwmGetWindowAttribute(
                hwnd, DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&raw mut backdrop).cast(), size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            ) >= 0;
            PROGRESS_BACKDROP.set(Some(dialog.backdrop));
            let material_matches = dialog.has_material() == !matches!(dialog.backdrop, Backdrop::Solid { .. } | Backdrop::Translucent { .. })
                && (!backdrop_supported || backdrop == DWMSBT_NONE);
            let primary = GetDlgItem(hwnd, IDOK);
            let report = |id| {
                let mut text = [0u16; 64];
                let count = GetWindowTextW(id, text.as_mut_ptr(), text.len() as i32) as usize;
                String::from_utf16_lossy(&text[..count])
            };
            let edit = GetDlgItem(hwnd, BODY);
            let bar = GetDlgItem(hwnd, BODY_SCROLLBAR);
            let bullet = SendMessageW(edit, EM_LINEINDEX, 1, 0);
            let wrapped = SendMessageW(edit, EM_LINEINDEX, 2, 0);
            let char_position = |index| {
                let mut point = POINT::default();
                SendMessageW(edit, EM_POSFROMCHAR, (&raw mut point) as usize, index);
                point
            };
            let heading_format = notes::format_at(edit, 0);
            let bullet_format = notes::format_at(edit, (bullet + 2).max(0) as usize);
            SendMessageW(edit, EM_SETSEL, 0, 0);
            let (marker, text, continuation) = (char_position(bullet), char_position(bullet + 2), char_position(wrapped));
            let notes_formatted = progress.rich_edit.get()
                && report(edit).starts_with("Release highlights {更新} \\ 🙂")
                && heading_format.effects & CFE_BOLD != 0
                && bullet_format.effects & CFE_BOLD == 0
                && heading_format.height > bullet_format.height
                && marker.x < text.x && continuation.x == text.x && continuation.y > text.y;
            let initial = report(primary) == "Download update"
                && child_is_shown(bar)
                && !child_is_shown(status);
            let child_bounds = |child| {
                let mut rect = RECT::default();
                GetWindowRect(child, &raw mut rect);
                MapWindowPoints(null_mut(), hwnd, (&raw mut rect).cast(), 2);
                (rect.left, rect.top, rect.right, rect.bottom)
            };
            let icon = dialog.heading_icon_bounds();
            let heading = child_bounds(GetDlgItem(hwnd, HEADING));
            let subtitle = child_bounds(GetDlgItem(hwnd, SUBTITLE));
            let shared_header = heading.0 == dialog.horizontal_padding()
                + dialog.dip(HEADING_ICON_SIZE as f32 + HEADING_ICON_GAP)
                && heading.1 == dialog.heading_top()
                && icon.bottom - icon.top == dialog.px(HEADING_ICON_SIZE)
                && icon.top >= heading.1
                && subtitle.0 == heading.0 && subtitle.1 > heading.3
                && dialog.heading_icon().0 == style::DOWNLOAD_ICON;
            let client_height = || {
                let mut rect = RECT::default();
                GetClientRect(hwnd, &raw mut rect);
                rect.bottom
            };
            let initial_height = client_height();
            let initial_button_top = child_bounds(primary).1;
            let footer_compact = initial_button_top == dialog.footer_top.get() + dialog.px(FOOTER_PADDING);
            let mut bar_bounds = RECT::default();
            GetClientRect(bar, &raw mut bar_bounds);
            let scale = GetDpiForWindow(bar).max(96) as f32 / 96.0;
            let capture_dib = |target: HWND, msg: u32, lp: isize| {
                capture_window_dib(target, |dc, _| {
                    SendMessageW(target, msg, dc as usize, lp);
                })
            };
            let palette = dialog.footer_palette();
            let control_matches = |target| {
                let bg = material::encode_bgra(dialog.details_card_surface());
                let (_, _, pixels) = capture_dib(target, WM_PRINTCLIENT, PRF_CLIENT as isize);
                let mut background = 0;
                let mut ink = false;
                let (pixels, _) = pixels.as_chunks::<4>();
                for &px in pixels {
                    if px == bg {
                        background += 1;
                    } else if px[3] < bg[3] || px[0].max(px[1]).max(px[2]) > px[3] {
                        return false;
                    } else if px[3] == 255 {
                        ink = true;
                    }
                }
                ink && background > pixels.len() / 2
            };
            let footer_bgra = material::encode_bgra(dialog.footer_surface());
            let gutter_is_themed = GetWindowLongW(edit, GWL_STYLE) as u32 & WS_VSCROLL == 0
                && bar_bounds.right == (Scrollbar::GUTTER * scale).round() as i32
                && control_matches(bar);
            let surfaces_match = if dialog.has_material() {
                let edit_matches = control_matches(edit);
                let live = dialog.live_backdrop.replace(false);
                let fallback_matches = notes_card_matches_theme(dialog) && control_matches(edit) && control_matches(bar);
                dialog.live_backdrop.set(live);
                let (dw, dh, erase_pixels) = capture_window_dib(hwnd, |dc, rect| {
                    assert!(material::fill_surface(dc, rect, [1.0; 4]));
                    SendMessageW(hwnd, WM_ERASEBKGND, dc as usize, 0);
                });
                let footer_y = (dialog.footer_top.get() + 4).min(dh - 1);
                let footer_idx = ((footer_y * dw + 4) * 4) as usize;
                let footer_transparent = erase_pixels[footer_idx..footer_idx + 4] == footer_bgra;
                edit_matches && fallback_matches && footer_transparent
            } else {
                true
            };
            let first_line = || SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
            let start = first_line();
            let cursor = GetCursor();
            SendMessageW(edit, WM_SETCURSOR, edit as usize, isize::try_from(HTCLIENT).unwrap());
            let reading_cursor = GetCursor() == LoadCursorW(null_mut(), IDC_ARROW);
            SetCursor(cursor);
            SendMessageW(edit, WM_LBUTTONDOWN, MK_LBUTTON, 0);
            SendMessageW(edit, WM_LBUTTONUP, 0, 0);
            SendMessageW(edit, WM_KEYDOWN, VK_NEXT as usize, 0);
            let page_scrolled = first_line() > start;
            SendMessageW(edit, WM_KEYDOWN, VK_HOME as usize, 0);
            let reading_works = reading_cursor && page_scrolled && first_line() == start;
            SendMessageW(edit, WM_MOUSEWHEEL, usize::from(-120i16 as u16) << 16, 0);
            let after_wheel = first_line();
            let at = |y: i32| ((y as isize) << 16) | (bar_bounds.right / 2) as isize;
            SendMessageW(bar, WM_LBUTTONDOWN, 1, at((10.0 * scale).round() as i32));
            SendMessageW(bar, WM_MOUSEMOVE, 1, at(bar_bounds.bottom));
            SendMessageW(bar, WM_LBUTTONUP, 0, at(bar_bounds.bottom));
            let scrolling_works = after_wheel > start && first_line() > after_wheel
                && (!dialog.has_material() || (control_matches(edit) && control_matches(bar)));
            let notes_layout = || (child_bounds(edit), child_bounds(bar), first_line(),
                SendMessageW(edit, EM_GETLINECOUNT, 0, 0), SendMessageW(edit, EM_LINEINDEX, 1, 0));
            let initial_notes = notes_layout();
            RedrawWindow(hwnd, null(), null_mut(), RDW_UPDATENOW | RDW_ALLCHILDREN);
            SendMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
            let now = Instant::now();
            progress_frame(hwnd, progress, now + Duration::from_millis(50));
            let partial_width = progress.track_reveal.get();
            let partial_fill = progress.fill_fraction.get();
            let animated = !animations_enabled() || (partial_width > 0.0 && partial_width < 1.0
                && partial_fill > 0.0 && partial_fill < 0.42);
            progress_frame(hwnd, progress, now + PROGRESS_BAR_DURATION);
            RedrawWindow(hwnd, null(), null_mut(), RDW_UPDATENOW | RDW_ALLCHILDREN);
            let downloading = child_is_shown(status) && IsWindowEnabled(primary) == 0
                && report(status) == "Downloading… 42%";
            let downloading_height = client_height();
            let downloading_button_top = child_bounds(primary).1;
            let footer_stable = downloading_button_top == initial_button_top
                && downloading_height == initial_height
                && child_bounds(status).2 < child_bounds(GetDlgItem(hwnd, IDCANCEL)).0;
            let notes_stable = initial_notes == notes_layout();
            let (sw, sh, download_pixels) = capture_dib(status, WM_PRINTCLIENT, PRF_CLIENT as isize);
            let track_y = sh - dialog.px(PROGRESS_TRACK_HEIGHT) / 2 - 1;
            let track_index = |percent| ((track_y * sw + sw * percent / 100) * 4) as usize;
            let lead = track_index(25);
            let tail = track_index(75);
            let [b, g, r, _] = palette.accent.to_le_bytes();
            let accent_bgra = [b, g, r, 255];
            let percent_drawn = download_pixels[lead..lead + 4] == accent_bgra
                && download_pixels[tail..tail + 4] != accent_bgra
                && download_pixels[tail..tail + 4] != footer_bgra;
            let label_height = sh - dialog.px(PROGRESS_TRACK_HEIGHT + PROGRESS_TRACK_GAP);
            let label_pixels = &download_pixels[..usize::try_from(sw * label_height * 4).unwrap()];
            let label_drawn = label_pixels.chunks_exact(sw as usize * 4)
                .all(|row| row[row.len() - 4..] == footer_bgra)
                && label_pixels.chunks_exact(4).any(|px| px != footer_bgra)
                && (dialog.has_material() || download_pixels.chunks_exact(4).all(|px| px[3] == 255));
            SendMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
            SendMessageW(hwnd, WM_TIMER, PROGRESS_TIMER, 0);
            let ready = IsWindowEnabled(primary) != 0 && report(primary) == "Install and restart"
                && dialog.heading_icon().0 == style::CHECK_MARK;
            let layout_stable = notes_stable && initial_notes == notes_layout()
                && downloading_height == client_height() && downloading_button_top == child_bounds(primary).1;
            let progress_matches = initial && gutter_is_themed && surfaces_match && notes_card_matches_theme(dialog)
                && scrolling_works && downloading && ready && percent_drawn && material_matches
                && footer_compact && footer_stable && label_drawn && layout_stable && notes_formatted
                && shared_header && animated && reading_works;
            if !progress_matches {
                eprintln!("animated={animated}, reading={reading_works}, partial_width={partial_width}, partial_fill={partial_fill}");
                eprintln!("progress initial={initial} gutter={gutter_is_themed} surfaces={surfaces_match} scroll={scrolling_works} downloading={downloading} ready={ready} track={percent_drawn} material={material_matches} compact={footer_compact} stable_footer={footer_stable} label={label_drawn} stable={layout_stable} formatted={notes_formatted} header={shared_header}");
            }
            OBSERVED.set(progress_matches);
            PostMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
        }
    }

    #[test]
    #[ignore = "Interactive modal layout and command test; run alone on a Windows desktop"]
    fn progress_dialog_updates_the_same_window_and_guards_disabled_actions() {
        let prior_theme = THEME.load(Ordering::Relaxed);
        for (dark, backdrop) in [
            (true, BackdropKind::Acrylic), (false, BackdropKind::Acrylic),
            (true, BackdropKind::Mica), (false, BackdropKind::Mica),
            (true, BackdropKind::MicaAlt), (false, BackdropKind::MicaAlt),
            (true, BackdropKind::LiquidGlass), (false, BackdropKind::LiquidGlass),
            (true, BackdropKind::Translucent), (false, BackdropKind::Translucent),
            (false, BackdropKind::Solid), (true, BackdropKind::Solid),
        ] {
            set_message_font(if dark { "苹方-简" } else { "Segoe UI" });
            set_message_theme(Some(dark));
            OBSERVED.with(|value| value.set(false));
            let mut phase = 0;
            let state = |phase| ProgressDialogState {
                details: std::iter::once(ProgressDialogNote::Heading("Release highlights {更新} \\ 🙂".into()))
                    .chain((0..50).map(|_| ProgressDialogNote::Bullet(
                        "Release notes with enough words to wrap in the notes card and verify the original line breaks. ".repeat(2),
                    )))
                    .collect(),
                status: match phase {
                    1 => "Downloading… 42%",
                    2 => "Verified and ready",
                    _ => "",
                }.into(),
                status_tone: match phase {
                    1 => ProgressStatusTone::Accent,
                    2 => ProgressStatusTone::Success,
                    _ => ProgressStatusTone::Neutral,
                },
                download_percent: match phase { 1 => Some(42), 2 => Some(100), _ => None },
                primary: if phase == 2 { "Install and restart" } else { "Download update" },
                cancel: if phase == 0 { "Later" } else { "Cancel" },
                primary_enabled: phase != 1,
                cancel_enabled: true,
            };
            unsafe { assert_ne!(SetTimer(null_mut(), 0, 100, Some(inspect_progress)), 0); }
            assert!(super::super::show_progress_dialog(
                0, "LucidDesk v0.28.1", "Current version v0.28.0",
                backdrop,
                state(phase), |event| match event {
                    ProgressDialogEvent::Primary if phase == 2 => {
                        phase = 3;
                        None
                    }
                    ProgressDialogEvent::Primary => {
                        assert_eq!(phase, 0);
                        phase = 1;
                        Some(state(phase))
                    }
                    ProgressDialogEvent::Poll => {
                        if phase == 1 { phase = 2; }
                        Some(state(phase))
                    }
                    ProgressDialogEvent::Cancel => None,
                },
            ));
            assert_eq!(phase, 3);
            assert_eq!(PROGRESS_BACKDROP.take(), Some(backdrop.window_backdrop(dark)));
            assert!(OBSERVED.with(Cell::get), "progress dialog for {backdrop:?}, dark={dark}");
        }
        THEME.store(prior_theme, Ordering::Relaxed);
    }

}
