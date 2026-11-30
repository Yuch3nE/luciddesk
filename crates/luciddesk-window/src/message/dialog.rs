//! Shared, themed dialog used by the desktop client and the standalone updater.
//! Native controls retain keyboard navigation, selection and accessibility names.
use super::{MessageKind, ProgressDialogEvent, ProgressDialogNote, ProgressDialogState, ProgressStatusTone, normalized};
use crate::control_style::{self as style, Palette, colorref};
use crate::controls::{
    ButtonKind, ProgressBar, Scrollbar, State, Tone,
    gdi::{self, GdiCanvas},
    motion::PointerMotion,
};
use luciddesk_core::BackdropKind;
mod material;
mod notes;
mod scrollbar;
use scrollbar::NotesScrollbar;
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    ptr::{null, null_mut},
    sync::atomic::{AtomicI8, Ordering},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Registry::*},
    UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

const COPY: i32 = 100;
const HEADING: i32 = 101;
const BODY: i32 = 102;
const BODY_SCROLLBAR: i32 = 103;
const SUBTITLE: i32 = 104;
const PROGRESS_STATUS: i32 = 105;
const COPIED_TIMER: usize = 0x4c48;
const PROGRESS_TIMER: usize = 0x4c49;
const COPIED_FEEDBACK_MS: u32 = 1800;
const EM_LINESCROLL: u32 = 0x00b6;
const MK_LBUTTON: usize = 0x0001;
const APP_ICON_RESOURCE: u16 = 1;
const PADDING: i32 = 24;
const HEADING_ICON_SIZE: i32 = 20;
const PROGRESS_BADGE_SIZE: i32 = 40;
const PROGRESS_BADGE_GAP: i32 = 14;
const PROGRESS_STATUS_HEIGHT: i32 = 18;
const PROGRESS_TRACK_GAP: i32 = 8;
const PROGRESS_TRACK_HEIGHT: i32 = 6;
const FOOTER_PADDING: i32 = 16;
static THEME: AtomicI8 = AtomicI8::new(-1);
thread_local! {
    static LABELS: RefCell<[String; 3]> = RefCell::new(["OK".into(), "Cancel".into(), "Copy".into()]);
    static FONT_FAMILY: RefCell<Vec<u16>> = RefCell::new(wide("Segoe UI"));
}
pub fn set_message_labels(ok: &str, cancel: &str, copy: &str) {
    LABELS.with(|labels| *labels.borrow_mut() = [ok.into(), cancel.into(), copy.into()]);
}
pub fn set_message_theme(dark: Option<bool>) {
    THEME.store(dark.map_or(-1, i8::from), Ordering::Relaxed);
}
pub fn set_message_font(family: &str) {
    FONT_FAMILY.with(|font| *font.borrow_mut() = wide(family));
}
pub fn message_is_dark() -> bool {
    match THEME.load(Ordering::Relaxed) {
        0 => false,
        1 => true,
        _ => {
            let mut light = 1u32;
            let mut size = size_of::<u32>() as u32;
            unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    windows_sys::w!(
                        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
                    ),
                    windows_sys::w!("AppsUseLightTheme"),
                    RRF_RT_REG_DWORD,
                    null_mut(),
                    (&raw mut light).cast(),
                    &raw mut size,
                );
            }
            light == 0
        }
    }
}
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}
pub(super) enum Buttons<'a> {
    Dismiss(Option<&'a str>),
    Confirm,
    Action(&'a str),
}

struct Progress<'a> {
    subtitle: Vec<u16>,
    backdrop: BackdropKind,
    state: RefCell<ProgressDialogState>,
    update: RefCell<&'a mut dyn FnMut(ProgressDialogEvent) -> Option<ProgressDialogState>>,
    scrollbar: NotesScrollbar,
    rich_edit: Cell<bool>,
}

struct Dialog<'a> {
    title: Vec<u16>,
    body: Vec<u16>,
    copy_text: Vec<u16>,
    labels: [String; 3],
    family: Vec<u16>,
    confirmation: bool,
    compact: bool,
    dark: bool,
    kind: MessageKind,
    progress: Option<Progress<'a>>,
    background: HBRUSH,
    card_background: HBRUSH,
    footer_background: HBRUSH,
    glass_background: Cell<HBRUSH>,
    font: Cell<HFONT>,
    heading_font: Cell<HFONT>,
    subtitle_font: Cell<HFONT>,
    notes_font: Cell<HFONT>,
    caption_icon: Cell<HICON>,
    heading_row_height: Cell<i32>,
    badge_rect: Cell<RECT>,
    card_rect: Cell<RECT>,
    footer_top: Cell<i32>,
    body_rect: Cell<RECT>,
    body_scrolls: Cell<bool>,
    copied: Cell<bool>,
    scale: Cell<f32>,
    button_hovered: [Cell<bool>; 3],
    button_motion: RefCell<[PointerMotion; 3]>,
    button_press: RefCell<[PointerMotion; 3]>,
}
fn button_index(id: i32) -> Option<usize> {
    match id {
        IDOK => Some(0),
        IDCANCEL => Some(1),
        COPY => Some(2),
        _ => None,
    }
}
impl Dialog<'_> {
    fn has_material(&self) -> bool {
        !self.glass_background.get().is_null()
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
        &self.labels[index]
    }

    fn has_copy(&self) -> bool {
        !self.compact && self.progress.is_none()
    }

    fn background_color(&self) -> u32 {
        colorref(Palette::for_theme(self.dark).page_background)
    }
    fn card_background_color(&self) -> u32 {
        colorref(Palette::for_theme(self.dark).card)
    }
    fn footer_background_color(&self) -> u32 {
        let palette = Palette::for_theme(self.dark);
        colorref(if self.compact {
            palette.page_background
        } else {
            palette.background
        })
    }
    fn body_ink_color(&self) -> u32 {
        colorref(if self.progress.is_some() {
            if self.dark { 0xe6e6e6 } else { 0x2b2b2b }
        } else if self.dark {
            0xdcdcdc
        } else {
            0x3a3a3a
        })
    }
    fn progress_tone(&self) -> ProgressStatusTone {
        self.progress
            .as_ref()
            .map_or(ProgressStatusTone::Neutral, |progress| progress.state.borrow().status_tone)
    }
    fn progress_status_color(&self) -> u32 {
        let palette = Palette::for_theme(self.dark);
        colorref(match self.progress_tone() {
            ProgressStatusTone::Danger => palette.danger,
            ProgressStatusTone::Success => palette.success,
            ProgressStatusTone::Accent => palette.ink,
            ProgressStatusTone::Neutral => palette.muted,
        })
    }
    fn progress_badge_style(&self) -> (&'static str, [f32; 4], [f32; 4], u32) {
        let palette = Palette::for_theme(self.dark);
        let dark = self.dark;
        match self.progress_tone() {
            ProgressStatusTone::Success => (
                style::CHECK_MARK,
                Palette::rgba(palette.success, if dark { 0.16 } else { 0.11 }),
                Palette::rgba(palette.success, if dark { 0.28 } else { 0.22 }),
                palette.success,
            ),
            ProgressStatusTone::Danger => (
                style::WARNING,
                Palette::rgba(palette.danger, if dark { 0.16 } else { 0.11 }),
                Palette::rgba(palette.danger, if dark { 0.28 } else { 0.22 }),
                palette.danger,
            ),
            ProgressStatusTone::Accent | ProgressStatusTone::Neutral => (
                style::DOWNLOAD_ICON,
                Palette::rgba(palette.accent, if dark { 0.16 } else { 0.10 }),
                Palette::rgba(palette.accent, if dark { 0.28 } else { 0.20 }),
                palette.accent_ink,
            ),
        }
    }
    fn heading_icon(&self) -> (&'static str, u32) {
        if self.progress.is_some() {
            return (style::DOWNLOAD_ICON, Palette::for_theme(self.dark).accent);
        }
        match self.kind {
            MessageKind::Error => (
                style::ERROR_BADGE,
                if self.dark { 0xff99a4 } else { 0xc42b1c },
            ),
            MessageKind::Warning => (style::WARNING, if self.dark { 0xf4c468 } else { 0x9d5d00 }),
            MessageKind::Information => (style::INFO, Palette::for_theme(self.dark).accent),
        }
    }
    fn horizontal_padding(&self) -> i32 {
        self.px(if self.compact { 20 } else { PADDING })
    }
    fn vertical_padding(&self) -> i32 {
        self.px(if self.compact {
            16
        } else if self.progress.is_some() {
            20
        } else {
            PADDING
        })
    }

    fn update_caption_icon(&self, hwnd: HWND, dpi: u32) {
        unsafe {
            // LucidDesk and the updater both embed the app icon at resource ID 1.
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
                let previous = self.caption_icon.replace(icon);
                if !previous.is_null() {
                    DestroyIcon(previous);
                }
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
impl Drop for Dialog<'_> {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.background);
            DeleteObject(self.card_background);
            DeleteObject(self.footer_background);
            if self.has_material() {
                DeleteObject(self.glass_background.get());
            }
            DeleteObject(self.font.get());
            DeleteObject(self.heading_font.get());
            DeleteObject(self.subtitle_font.get());
            DeleteObject(self.notes_font.get());
            if !self.caption_icon.get().is_null() {
                DestroyIcon(self.caption_icon.get());
            }
        }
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
    show_dialog(owner, title, body, kind, buttons, None)
}

pub(super) fn show_progress(
    owner: isize,
    title: &str,
    subtitle: &str,
    backdrop: BackdropKind,
    initial: ProgressDialogState,
    update: &mut dyn FnMut(ProgressDialogEvent) -> Option<ProgressDialogState>,
) -> bool {
    let library = notes::Library::load();
    let body = notes::plain_text(&initial.details);
    show_dialog(owner, title, &body, MessageKind::Information, Buttons::Confirm, Some(Progress {
        subtitle: wide(subtitle),
        backdrop,
        state: RefCell::new(initial),
        update: RefCell::new(update),
        scrollbar: NotesScrollbar::default(),
        rich_edit: Cell::new(library.is_some()),
    }))
}

fn show_dialog(
    owner: isize,
    title: &str,
    body: &str,
    kind: MessageKind,
    buttons: Buttons<'_>,
    progress: Option<Progress<'_>>,
) -> bool {
    let _antialiasing = gdi::Antialiasing::start();
    let confirmation = !matches!(buttons, Buttons::Dismiss(_));
    let details = match &buttons {
        Buttons::Dismiss(details) => *details,
        _ => None,
    };
    let mut labels = LABELS.with(|labels| labels.borrow().clone());
    let compact = if let Buttons::Action(action) = buttons {
        labels[0] = action.to_owned();
        true
    } else {
        false
    };
    let mut dialog = Dialog {
        title: wide(title),
        body: wide(body),
        copy_text: wide(&copy_text(title, body, details)),
        labels,
        family: FONT_FAMILY.with(|family| family.borrow().clone()),
        confirmation,
        compact,
        dark: message_is_dark(),
        kind,
        progress,
        background: null_mut(),
        card_background: null_mut(),
        footer_background: null_mut(),
        glass_background: Cell::new(null_mut()),
        font: Cell::new(null_mut()),
        heading_font: Cell::new(null_mut()),
        subtitle_font: Cell::new(null_mut()),
        notes_font: Cell::new(null_mut()),
        caption_icon: Cell::new(null_mut()),
        heading_row_height: Cell::new(0),
        badge_rect: Cell::new(RECT::default()),
        card_rect: Cell::new(RECT::default()),
        footer_top: Cell::new(0),
        body_rect: Cell::new(RECT::default()),
        body_scrolls: Cell::new(false),
        copied: Cell::new(false),
        scale: Cell::new(1.0),
        button_hovered: [const { Cell::new(false) }; 3],
        button_motion: RefCell::default(),
        button_press: RefCell::default(),
    };
    dialog.background = unsafe { CreateSolidBrush(dialog.background_color()) };
    dialog.card_background = unsafe { CreateSolidBrush(dialog.card_background_color()) };
    dialog.footer_background = unsafe { CreateSolidBrush(dialog.footer_background_color()) };
    let template = Template {
        header: DLGTEMPLATE {
            style: WS_POPUP | WS_CAPTION | WS_SYSMENU
                | if dialog.progress.is_some() { WS_CLIPCHILDREN } else { 0 },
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
                if details.is_some() { dialog.copy_text.as_ptr() } else { dialog.body.as_ptr() },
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
        Some(details) => format!("{title}\r\n\r\n{body}\r\n\r\n{}", normalized(details)),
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
    if matches!(id, BODY | BODY_SCROLLBAR | HEADING | SUBTITLE | PROGRESS_STATUS) {
        unsafe {
            let parent = parent as HWND;
            let dialog = GetWindowLongPtrW(parent, GWLP_USERDATA) as *const Dialog;
            if let Some(dialog) = dialog.as_ref() && let Some(progress) = &dialog.progress {
                if id == BODY_SCROLLBAR {
                    if let Some(result) = progress.scrollbar.message(
                        hwnd, GetDlgItem(parent, BODY), dialog.dark, msg, wp, lp,
                    ) {
                        return result;
                    }
                } else if id == BODY && msg == WM_MOUSEWHEEL {
                    progress.scrollbar.wheel(GetDlgItem(parent, BODY_SCROLLBAR), hwnd, wp);
                    return 0;
                } else if id == BODY && dialog.has_material() {
                    match msg {
                        WM_ERASEBKGND => return 1,
                        WM_PAINT => {
                            let mut paint = PAINTSTRUCT::default();
                            let dc = BeginPaint(hwnd, &raw mut paint);
                            paint_opaque_edit(hwnd, dc, dialog);
                            EndPaint(hwnd, &paint);
                            return 0;
                        }
                        WM_PRINTCLIENT => {
                            paint_opaque_edit(hwnd, wp as HDC, dialog);
                            return 0;
                        }
                        _ => {}
                    }
                } else if id == PROGRESS_STATUS {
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
                } else if matches!(id, HEADING | SUBTITLE) && dialog.has_material() {
                    match msg {
                        WM_ERASEBKGND => return 1,
                        WM_PAINT => {
                            let mut paint = PAINTSTRUCT::default();
                            let dc = BeginPaint(hwnd, &raw mut paint);
                            paint_material_label(hwnd, dc, dialog, id);
                            EndPaint(hwnd, &paint);
                            return 0;
                        }
                        WM_PRINTCLIENT => {
                            paint_material_label(hwnd, wp as HDC, dialog, id);
                            return 0;
                        }
                        _ => {}
                    }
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
    if msg == WM_NCMOUSEMOVE && id == BODY {
        unsafe {
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&raw mut tracking);
        }
    }
    if let Some(index) = button {
        if msg == WM_MOUSEMOVE {
            unsafe {
                let dialog = GetWindowLongPtrW(parent as HWND, GWLP_USERDATA) as *const Dialog;
                if !dialog.is_null() && !(*dialog).button_hovered[index].replace(true) {
                    let mut tracking = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&raw mut tracking);
                    InvalidateRect(hwnd, null(), 0);
                }
            }
        } else if msg == WM_MOUSELEAVE {
            unsafe {
                let dialog = GetWindowLongPtrW(parent as HWND, GWLP_USERDATA) as *const Dialog;
                if !dialog.is_null() && (*dialog).button_hovered[index].replace(false) {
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

unsafe fn paint_opaque_edit(hwnd: HWND, dc: HDC, dialog: &Dialog<'_>) {
    let mut rect = RECT::default();
    unsafe {
        GetClientRect(hwnd, &raw mut rect);
        gdi::paint_opaque_buffered(dc, rect, |mem_dc, local| {
            FillRect(mem_dc, &local, dialog.card_background);
            DefSubclassProc(hwnd, WM_PRINTCLIENT, mem_dc as usize, PRF_CLIENT as isize);
        });
    }
}

unsafe fn set_progress_notes(edit: HWND, dialog: &Dialog<'_>, notes: &[ProgressDialogNote]) {
    unsafe {
        if dialog.progress.as_ref().is_some_and(|progress| progress.rich_edit.get())
            && notes::set_text(edit, notes, &dialog.family, dialog.body_ink_color(),
                colorref(Palette::for_theme(dialog.dark).ink), dialog.card_background_color())
        {
            return;
        }
        SetWindowTextW(edit, wide(&notes::plain_text(notes)).as_ptr());
    }
}

unsafe fn paint_progress_status(hwnd: HWND, dc: HDC, dialog: &Dialog<'_>, progress: &Progress<'_>) {
    let mut rect = RECT::default();
    let state = progress.state.borrow();
    let palette = Palette::for_theme(dialog.dark);
    let bar_tone = if state.status_tone == ProgressStatusTone::Success {
        Tone::Success
    } else {
        Tone::Accent
    };
    unsafe {
        GetClientRect(hwnd, &raw mut rect);
        gdi::paint_opaque_buffered(dc, rect, |mem_dc, local| {
            FillRect(mem_dc, &local, dialog.footer_background);
            if !state.status.is_empty() {
                let text = wide(&normalized(&state.status));
                let mut label = RECT { bottom: local.top + dialog.px(PROGRESS_STATUS_HEIGHT), ..local };
                let old = SelectObject(mem_dc, dialog.subtitle_font.get());
                SetBkMode(mem_dc, TRANSPARENT as i32);
                SetTextColor(mem_dc, dialog.progress_status_color());
                DrawTextW(
                    mem_dc,
                    text.as_ptr(),
                    -1,
                    &raw mut label,
                    DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
                SelectObject(mem_dc, old);
            }
            if let Some(percent) = state.download_percent {
                let mut canvas = GdiCanvas { dc: mem_dc, scale: dialog.scale.get(), palette: &palette };
                let track = canvas.bounds(RECT { top: local.bottom - dialog.px(PROGRESS_TRACK_HEIGHT), ..local });
                ProgressBar::paint_with_tone(&mut canvas, track, percent, bar_tone);
            }
        });
    }
}

unsafe fn paint_material_label(hwnd: HWND, dc: HDC, dialog: &Dialog<'_>, id: i32) {
    let mut rect = RECT::default();
    unsafe { GetClientRect(hwnd, &raw mut rect); }
    let palette = Palette::for_theme(dialog.dark);
    let (text, font, rgb) = if id == HEADING {
        (dialog.title.as_slice(), dialog.heading_font.get(), palette.ink)
    } else {
        (dialog.progress.as_ref().unwrap().subtitle.as_slice(), dialog.subtitle_font.get(), palette.muted)
    };
    let draw = |target, mut bounds: RECT, color| unsafe {
        let old = SelectObject(target, font);
        SetBkMode(target, TRANSPARENT as i32);
        SetTextColor(target, colorref(color));
        DrawTextW(target, text.as_ptr(), -1, &raw mut bounds, DT_WORDBREAK | DT_NOPREFIX);
        SelectObject(target, old);
    };
    if !material::paint_mask(dc, rect, rgb, |dc, bounds, mask_rgb| draw(dc, bounds, mask_rgb)) {
        unsafe { FillRect(dc, &rect, dialog.background); }
        draw(dc, rect, rgb);
    }
}

unsafe fn invalidate_scrollbar(dialog: HWND) {
    unsafe {
        let bar = GetDlgItem(dialog, BODY_SCROLLBAR);
        if !bar.is_null() {
            InvalidateRect(bar, null(), 0);
        }
    }
}

unsafe fn clipboard(hwnd: HWND, value: &[u16]) -> bool {
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return false;
        }
        let mut copied = false;
        let memory = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(value));
        if !memory.is_null() {
            let address = GlobalLock(memory);
            if !address.is_null() {
                std::ptr::copy_nonoverlapping(value.as_ptr(), address.cast(), value.len());
                GlobalUnlock(memory);
                copied = EmptyClipboard() != 0 && !SetClipboardData(13, memory).is_null();
                if !copied {
                    GlobalFree(memory);
                }
            } else {
                GlobalFree(memory);
            }
        }
        CloseClipboard();
        copied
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

unsafe fn position_dialog(hwnd: HWND, dpi: u32, width: i32, height: i32, work: RECT, center: bool) {
    unsafe {
        let mut frame = RECT { left: 0, top: 0, right: width, bottom: height };
        AdjustWindowRectExForDpi(
            &raw mut frame,
            GetWindowLongW(hwnd, GWL_STYLE) as u32,
            0,
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
            dpi,
        );
        let outer_width = frame.right - frame.left;
        let outer_height = frame.bottom - frame.top;
        let mut current = RECT::default();
        GetWindowRect(hwnd, &raw mut current);
        let max_y = (work.bottom - outer_height).max(work.top);
        let (x, y) = if center {
            let owner = GetWindow(hwnd, GW_OWNER);
            let mut anchor = work;
            if !owner.is_null() && IsIconic(owner) == 0 {
                GetWindowRect(owner, &raw mut anchor);
            }
            let x = (anchor.left + anchor.right - outer_width) / 2;
            let y = (anchor.top + anchor.bottom - outer_height) / 2;
            (x.clamp(work.left, (work.right - outer_width).max(work.left)), y.clamp(work.top, max_y))
        } else if outer_height > current.bottom - current.top {
            (current.left, current.top.min(max_y))
        } else {
            (current.left, current.top)
        };
        if (x, y, x + outer_width, y + outer_height) != (current.left, current.top, current.right, current.bottom) {
            SetWindowPos(hwnd, null_mut(), x, y, outer_width, outer_height, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

unsafe fn layout_buttons(hwnd: HWND, dialog: &Dialog<'_>, width: i32, top: i32) {
    unsafe {
        let padding = dialog.horizontal_padding();
        let control_height = dialog.dip(style::HEIGHT);
        let dc = GetDC(hwnd);
        let old = SelectObject(dc, dialog.font.get());
        // Labels may be considerably wider in translated locales.
        let gap = dialog.dip(style::BUTTON_GAP);
        let measure_button = |index: usize, min_w: i32, pad_x: f32| {
            let mut rect = RECT::default();
            DrawTextW(dc, wide(dialog.label(index)).as_ptr(), -1, &raw mut rect,
                DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            (rect.right + dialog.dip(pad_x)).max(dialog.px(min_w))
        };
        let (primary_width, cancel_width, copy_width) = if dialog.progress.is_some() {
            let max_pair = (width - padding * 2 - gap).max(dialog.px(160));
            let mut primary_w = measure_button(0, 116, style::BUTTON_PADDING * 2.0 + 4.0);
            let mut cancel_w = measure_button(1, 96, style::BUTTON_PADDING * 2.0);
            if primary_w + cancel_w > max_pair {
                primary_w = primary_w.min(max_pair / 2);
                cancel_w = cancel_w.min(max_pair - primary_w);
            }
            (primary_w, cancel_w, 0)
        } else {
            let button_count = if dialog.confirmation && dialog.has_copy() { 3 } else { 2 };
            let button_width = (0..3)
                .filter(|index| (*index != 1 || dialog.confirmation) && (*index != 2 || dialog.has_copy()))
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
            MoveWindow(GetDlgItem(hwnd, IDCANCEL), primary_left - gap - cancel_width,
                top, cancel_width, control_height, 1);
        }
    }
}

fn progress_status_height(dialog: &Dialog<'_>, state: &ProgressDialogState) -> i32 {
    if state.download_percent.is_some() {
        dialog.px(PROGRESS_STATUS_HEIGHT) + dialog.px(PROGRESS_TRACK_GAP) + dialog.px(PROGRESS_TRACK_HEIGHT)
    } else if !state.status.is_empty() {
        dialog.px(PROGRESS_STATUS_HEIGHT)
    } else {
        0
    }
}

unsafe fn layout_progress_footer(hwnd: HWND, dialog: &Dialog<'_>, width: i32, dpi: u32, work: RECT, center: bool) {
    let progress = dialog.progress.as_ref().unwrap();
    let status_height = progress_status_height(dialog, &progress.state.borrow());
    let footer_top = dialog.footer_top.get();
    let footer_padding = dialog.px(FOOTER_PADDING);
    let status_top = footer_top + dialog.px(14);
    let button_top = if status_height == 0 {
        footer_top + footer_padding
    } else {
        status_top + status_height + dialog.px(14)
    };
    let height = button_top + dialog.dip(style::HEIGHT) + footer_padding;
    unsafe {
        position_dialog(hwnd, dpi, width, height, work, center);
        let status = GetDlgItem(hwnd, PROGRESS_STATUS);
        if status_height == 0 {
            ShowWindow(status, SW_HIDE);
        } else {
            let padding = dialog.horizontal_padding();
            SetWindowPos(status, null_mut(), padding, status_top, width - 2 * padding, status_height,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        layout_buttons(hwnd, dialog, width, button_top);
    }
}

unsafe fn layout(hwnd: HWND, dialog: &Dialog<'_>, dpi: u32, center: bool) {
    unsafe {
        let dpi = dpi.max(96);
        dialog.scale.set(dpi as f32 / 96.0);
        dialog.update_caption_icon(hwnd, dpi);
        let font = |height, weight| {
            CreateFontW(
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
            )
        };
        let old_font = dialog.font.replace(font(style::TEXT, FW_NORMAL as i32));
        let old_heading = dialog.heading_font.replace(font(20.0, FW_SEMIBOLD as i32));
        let old_subtitle = dialog.subtitle_font.replace(font(12.5, FW_NORMAL as i32));
        let old_notes = dialog.notes_font.replace(font(style::TEXT, FW_NORMAL as i32));
        for id in [IDOK, IDCANCEL, COPY, BODY, HEADING, SUBTITLE, PROGRESS_STATUS] {
            let child = GetDlgItem(hwnd, id);
            if child.is_null() {
                continue;
            }
            if id == BODY && dialog.progress.as_ref().is_some_and(|progress| progress.rich_edit.get()) {
                continue;
            }
            let handle = match id {
                HEADING => dialog.heading_font.get(),
                SUBTITLE | PROGRESS_STATUS => dialog.subtitle_font.get(),
                BODY if dialog.progress.is_some() => dialog.notes_font.get(),
                _ => dialog.font.get(),
            };
            SendMessageW(child, WM_SETFONT, handle as usize, 1);
        }
        DeleteObject(old_font);
        DeleteObject(old_heading);
        DeleteObject(old_subtitle);
        DeleteObject(old_notes);
        let owner = GetWindow(hwnd, GW_OWNER);
        let work = work_area(if center && !owner.is_null() { owner } else { hwnd });
        let width = dialog
            .px(if dialog.progress.is_some() { 580 } else if dialog.compact { 400 } else { 520 })
            .min((work.right - work.left - dialog.px(32)).max(dialog.px(240)));
        let padding = dialog.horizontal_padding();
        let vertical_padding = dialog.vertical_padding();
        let is_progress = dialog.progress.is_some();
        let badge_size = dialog.px(PROGRESS_BADGE_SIZE);
        let heading_inset = if is_progress {
            badge_size + dialog.px(PROGRESS_BADGE_GAP)
        } else {
            dialog.dip(HEADING_ICON_SIZE as f32 + if dialog.compact { style::ICON_GAP } else { 10.0 })
        };
        let heading_left = padding + heading_inset;
        let heading_width = (width - heading_left - padding).max(1);
        let body_left = if dialog.compact { heading_left } else { padding };
        let body_width = width - body_left - padding;
        let dc = GetDC(hwnd);
        let old = SelectObject(dc, dialog.heading_font.get());
        let mut metrics = TEXTMETRICW::default();
        GetTextMetricsW(dc, &raw mut metrics);
        // Keep the icon centered on the first heading line in standard/compact layouts.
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
            SelectObject(dc, dialog.subtitle_font.get());
            let mut rect = RECT { right: heading_width, ..RECT::default() };
            DrawTextW(dc, progress.subtitle.as_ptr(), -1, &raw mut rect,
                DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
            rect.bottom
        });
        SelectObject(dc, if is_progress { dialog.notes_font.get() } else { dialog.font.get() });
        GetTextMetricsW(dc, &raw mut metrics);
        SelectObject(dc, old);
        ReleaseDC(hwnd, dc);
        let heading_height = heading_rect.bottom.max(dialog.heading_row_height.get());
        let (heading_top, subtitle_top, card_top, body_left, body_top, body_width) = if is_progress {
            let sub_gap = dialog.px(3);
            let text_block = heading_height + if subtitle_height > 0 { sub_gap + subtitle_height } else { 0 };
            let header_height = text_block.max(badge_size);
            let heading_top = vertical_padding + (header_height - text_block) / 2;
            let badge_top = vertical_padding + (header_height - badge_size) / 2;
            dialog.badge_rect.set(RECT {
                left: padding,
                top: badge_top,
                right: padding + badge_size,
                bottom: badge_top + badge_size,
            });
            let subtitle_top = heading_top + heading_height + sub_gap;
            let card_top = vertical_padding + header_height + dialog.px(16);
            let pad_x = dialog.px(14);
            let pad_y = dialog.px(12);
            (heading_top, subtitle_top, card_top, padding + pad_x, card_top + pad_y, width - 2 * padding - 2 * pad_x)
        } else {
            let subtitle_top = vertical_padding + heading_height + dialog.px(if dialog.compact { 4 } else { 10 });
            (vertical_padding, subtitle_top, subtitle_top, body_left, subtitle_top, body_width)
        };
        let work_height = work.bottom - work.top;
        // Plan the card against the expanded footer so revealing progress never shrinks the notes.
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
        if !is_progress {
            ShowScrollBar(edit, SB_VERT, 0);
        }
        MoveWindow(edit, body_left, body_top, body_width, body_limit, 0);
        let line_height = metrics.tmHeight.max(dialog.dip(style::TEXT));
        let lines = SendMessageW(edit, EM_GETLINECOUNT, 0, 0) as i32;
        let text_height = lines.saturating_mul(line_height).saturating_add(dialog.px(4));
        let card_pad_y = dialog.px(12);
        let (card_height, body_height) = if is_progress {
            let max_card = (work_height - card_top - footer_reserve).max(dialog.px(120));
            let card_h = dialog.px(292).min(max_card);
            let inner_h = (card_h - 2 * card_pad_y).max(dialog.px(52));
            (card_h, inner_h)
        } else {
            let h = text_height.max(dialog.px(if dialog.compact { 20 } else { 52 })).min(body_limit);
            (h, h)
        };
        let scrolls = if let Some(progress) = &dialog.progress {
            MoveWindow(edit, body_left, body_top, body_width, body_height, 0);
            progress.scrollbar.measure(edit, line_height)
        } else {
            text_height > body_height
        };
        dialog.body_scrolls.set(scrolls);
        if is_progress {
            let card = RECT {
                left: padding,
                top: card_top,
                right: width - padding,
                bottom: card_top + card_height,
            };
            dialog.card_rect.set(card);
            dialog.body_rect.set(card);
            dialog.footer_top.set(card.bottom + dialog.px(16));
            layout_progress_footer(hwnd, dialog, width, dpi, work, center);
        } else {
            dialog.body_rect.set(RECT {
                left: body_left,
                top: body_top,
                right: body_left + body_width,
                bottom: body_top + body_height,
            });
            let control_height = dialog.dip(style::HEIGHT);
            let footer_padding = dialog.px(FOOTER_PADDING);
            let bottom = body_top + body_height + dialog.px(if dialog.compact { 16 } else { 20 + FOOTER_PADDING });
            let height = bottom + control_height + if dialog.compact { vertical_padding } else { footer_padding };
            dialog.footer_top.set(if dialog.compact { height } else { bottom - footer_padding });
            position_dialog(hwnd, dpi, width, height, work, center);
            layout_buttons(hwnd, dialog, width, bottom);
        }
        MoveWindow(
            GetDlgItem(hwnd, HEADING),
            heading_left,
            heading_top,
            heading_width,
            heading_height,
            1,
        );
        let bar = GetDlgItem(hwnd, BODY_SCROLLBAR);
        if let Some(progress) = &dialog.progress {
            let card = dialog.card_rect.get();
            let gutter = if scrolls { dialog.dip(Scrollbar::GUTTER) } else { 0 };
            let edit_width = if scrolls {
                (card.right - gutter - dialog.px(4) - body_left).max(1)
            } else {
                body_width
            };
            MoveWindow(edit, body_left, body_top, edit_width, body_height, 1);
            if scrolls {
                progress.scrollbar.measure(edit, line_height);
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
            MoveWindow(GetDlgItem(hwnd, SUBTITLE), heading_left, subtitle_top, heading_width, subtitle_height, 1);
        } else {
            MoveWindow(edit, body_left, body_top, body_width, body_height, 1);
            if scrolls {
                ShowScrollBar(edit, SB_VERT, 1);
                gdi::position_edit_scrollbar(hwnd, edit, bar);
            } else {
                ShowWindow(bar, SW_HIDE);
            }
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
            let Ok(mut update) = progress.update.try_borrow_mut() else { return; };
            update(event)
        };
        let Some(next) = next else {
            unsafe { EndDialog(hwnd, IDCANCEL as isize); }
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
            .then(|| wide(&normalized(&state.status)));
        let tone_changed = old.is_none_or(|old| old.status_tone != state.status_tone);
        let progress_changed = old.is_none_or(|old| old.download_percent != state.download_percent);
        let footer_changed = old.is_some_and(|old| old.primary != state.primary || old.cancel != state.cancel
            || progress_status_height(dialog, old) != progress_status_height(dialog, &state));
        (body, status, tone_changed, progress_changed, footer_changed, (state.primary, state.primary_enabled), (state.cancel, state.cancel_enabled))
    };
    unsafe {
        let progress_hwnd = GetDlgItem(hwnd, PROGRESS_STATUS);
        if let Some(status) = &status {
            SetWindowTextW(progress_hwnd, status.as_ptr());
        }
        if let Some(body) = body {
            set_progress_notes(GetDlgItem(hwnd, BODY), dialog, &body);
            layout(hwnd, dialog, GetDpiForWindow(hwnd), false);
        } else if footer_changed {
            let mut client = RECT::default();
            GetClientRect(hwnd, &raw mut client);
            layout_progress_footer(hwnd, dialog, client.right, GetDpiForWindow(hwnd).max(96), work_area(hwnd), false);
        }
        if tone_changed {
            InvalidateRect(hwnd, &dialog.badge_rect.get(), 1);
        }
        if status.is_some() || progress_changed || tone_changed {
            InvalidateRect(progress_hwnd, null(), 0);
        }
        let primary_hwnd = GetDlgItem(hwnd, IDOK);
        let cancel_hwnd = GetDlgItem(hwnd, IDCANCEL);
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
        match msg {
            WM_INITDIALOG => {
                SetWindowTextW(hwnd, windows_sys::w!("LucidDesk"));
                let dark = i32::from(dialog.dark);
                let corner = 2i32;
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                    (&raw const dark).cast(),
                    4,
                );
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&raw const corner).cast(),
                    4,
                );
                if let Some(progress) = &dialog.progress {
                    let brush = CreateSolidBrush(0);
                    if !brush.is_null() {
                        if material::enable(hwnd, progress.backdrop) {
                            dialog.glass_background.set(brush);
                        } else {
                            DeleteObject(brush);
                        }
                    }
                }
                let color = if dialog.has_material() { u32::MAX } else { dialog.background_color() };
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CAPTION_COLOR as u32,
                    (&raw const color).cast(),
                    4,
                );
                let caption_text = colorref(Palette::for_theme(dialog.dark).muted);
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_TEXT_COLOR as u32,
                    (&raw const caption_text).cast(),
                    4,
                );
                let edit_style = WS_TABSTOP | WS_CLIPSIBLINGS | ES_MULTILINE as u32
                    | ES_READONLY as u32 | ES_AUTOVSCROLL as u32;
                let rich_edit = dialog.progress.as_ref().is_some_and(|progress| {
                    let created = progress.rich_edit.get()
                        && create(hwnd, BODY, windows_sys::w!("RICHEDIT50W"), null(), edit_style);
                    progress.rich_edit.set(created);
                    created
                });
                let ok = create(
                    hwnd,
                    HEADING,
                    windows_sys::w!("STATIC"),
                    dialog.title.as_ptr(),
                    0,
                ) && (rich_edit || create(
                    hwnd,
                    BODY,
                    windows_sys::w!("EDIT"),
                    dialog.body.as_ptr(),
                    edit_style | if dialog.progress.is_none() { WS_VSCROLL } else { 0 },
                )) && (!dialog.has_copy() || create(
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
                            && create(hwnd, BODY_SCROLLBAR, windows_sys::w!("STATIC"), null(), 0)
                    });
                if !ok {
                    EndDialog(hwnd, -1);
                    return 1;
                }
                if dialog.progress.is_none() {
                    gdi::add_edit_scrollbar(hwnd, GetDlgItem(hwnd, BODY), BODY_SCROLLBAR, dialog.dark);
                }
                if rich_edit && let Some(progress) = &dialog.progress {
                    set_progress_notes(GetDlgItem(hwnd, BODY), dialog, &progress.state.borrow().details);
                }
        let owner = GetWindow(hwnd, GW_OWNER);
                layout(
                    hwnd,
                    dialog,
                    GetDpiForWindow(if owner.is_null() { hwnd } else { owner }),
                    true,
                );
                if dialog.progress.is_some() {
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
                            EndDialog(hwnd, IDOK as isize);
                        }
                    }
                    IDCANCEL => {
                        if dialog.progress.is_some() {
                            refresh_progress(hwnd, dialog, Some(ProgressDialogEvent::Cancel));
                        } else {
                            EndDialog(hwnd, IDCANCEL as isize);
                        }
                    }
                    COPY if dialog.has_copy() => {
                        let copied = clipboard(hwnd, &dialog.copy_text);
                        dialog.copied.set(copied);
                        if copied {
                            SetTimer(hwnd, COPIED_TIMER, COPIED_FEEDBACK_MS, None);
                        }
                        let copy_button = GetDlgItem(hwnd, COPY);
                        if !copy_button.is_null() {
                            InvalidateRect(copy_button, null(), 0);
                        }
                    }
                    _ => return 0,
                }
                1
            }
            WM_TIMER if wp == PROGRESS_TIMER => {
                refresh_progress(hwnd, dialog, Some(ProgressDialogEvent::Poll));
                1
            }
            WM_MOUSEWHEEL if let Some(progress) = &dialog.progress => {
                let mut point = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
                ScreenToClient(hwnd, &raw mut point);
                if PtInRect(&dialog.body_rect.get(), point) != 0 {
                    progress.scrollbar.wheel(GetDlgItem(hwnd, BODY_SCROLLBAR), GetDlgItem(hwnd, BODY), wp);
                    return 1;
                }
                0
            }
            WM_TIMER if wp == COPIED_TIMER => {
                KillTimer(hwnd, COPIED_TIMER);
                dialog.copied.set(false);
                let copy_button = GetDlgItem(hwnd, COPY);
                if !copy_button.is_null() {
                    InvalidateRect(copy_button, null(), 0);
                }
                1
            }
            WM_CLOSE => {
                if dialog.progress.is_some() {
                    refresh_progress(hwnd, dialog, Some(ProgressDialogEvent::Cancel));
                } else {
                    EndDialog(hwnd, IDCANCEL as isize);
                }
                1
            }
            WM_DPICHANGED => {
                layout(hwnd, dialog, (wp & 0xffff) as u32, true);
                1
            }
            WM_CTLCOLORBTN => dialog.footer_background as isize,
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let target = lp as HWND;
                let is_progress = dialog.progress.is_some();
                if is_progress && target == GetDlgItem(hwnd, BODY) {
                    SetTextColor(wp as HDC, dialog.body_ink_color());
                    SetBkColor(wp as HDC, dialog.card_background_color());
                    dialog.card_background as isize
                } else if is_progress && target == GetDlgItem(hwnd, SUBTITLE) {
                    SetTextColor(wp as HDC, colorref(Palette::for_theme(dialog.dark).muted));
                    SetBkColor(wp as HDC, dialog.background_color());
                    dialog.background as isize
                } else {
                    let text_color = if target == GetDlgItem(hwnd, BODY) {
                        dialog.body_ink_color()
                    } else {
                        colorref(Palette::for_theme(dialog.dark).ink)
                    };
                    SetTextColor(wp as HDC, text_color);
                    SetBkColor(wp as HDC, dialog.background_color());
                    dialog.background as isize
                }
            }
            WM_ERASEBKGND => {
                let mut rect = RECT::default();
                GetClientRect(hwnd, &raw mut rect);
                let split = dialog.footer_top.get().clamp(rect.top, rect.bottom);
                let content = RECT { bottom: split, ..rect };
                let background = if dialog.has_material() { dialog.glass_background.get() } else { dialog.background };
                FillRect(wp as HDC, &content, background);
                if split < rect.bottom {
                    let footer = RECT { top: split, ..rect };
                    if !dialog.has_material()
                        || !material::fill_opaque(
                            wp as HDC,
                            footer,
                            Palette::for_theme(dialog.dark).background,
                        )
                    {
                        FillRect(wp as HDC, &footer, dialog.footer_background);
                    }
                }
                1
            }
            WM_PAINT => {
                use crate::controls::{Bounds, Canvas as _};
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &raw mut paint);
                let palette = Palette::for_theme(dialog.dark);
                let mut canvas = GdiCanvas {
                    dc,
                    scale: dialog.scale.get(),
                    palette: &palette,
                };
                if dialog.progress.is_some() {
                    let badge = dialog.badge_rect.get();
                    let (glyph, fill, border, icon_rgb) = dialog.progress_badge_style();
                    let scale = dialog.scale.get();
                    let backdrop = (!dialog.has_material()).then_some(palette.page_background);
                    material::paint_badge(
                        dc,
                        badge,
                        10.0 * scale,
                        scale.max(1.0),
                        fill,
                        border,
                        icon_rgb,
                        backdrop,
                        |target, rect| {
                            GdiCanvas { dc: target, scale, palette: &palette }
                                .icons(18.0, [(rect, glyph, 0xffffff)]);
                        },
                    );
                    let frame = canvas.bounds(dialog.card_rect.get());
                    canvas.fill_rgba(frame, 8.0, Palette::rgba(palette.card, 1.0));
                    canvas.stroke_rgba(frame, 8.0, 1.0, palette.card_border_rgba(dialog.has_material()));
                } else {
                    let (glyph, rgb) = dialog.heading_icon();
                    let left = dialog.horizontal_padding();
                    let top = dialog.vertical_padding();
                    let bounds = RECT {
                        left,
                        top,
                        right: left + dialog.px(HEADING_ICON_SIZE),
                        bottom: top + dialog.heading_row_height.get(),
                    };
                    if !dialog.has_material() || !material::paint_mask(dc, bounds, rgb, |dc, rect, mask_rgb| {
                        GdiCanvas { dc, scale: dialog.scale.get(), palette: &palette }
                            .icons(HEADING_ICON_SIZE as f32, [(rect, glyph, mask_rgb)]);
                    }) {
                        canvas.icons(HEADING_ICON_SIZE as f32, [(bounds, glyph, rgb)]);
                    }
                    if dialog.body_scrolls.get() {
                        let body = dialog.body_rect.get();
                        let scale = dialog.scale.get();
                        let frame = Bounds::new(
                            (body.left as f32 / scale - 6.0).max(2.0),
                            body.top as f32 / scale - 4.0,
                            (body.right - body.left) as f32 / scale + 12.0,
                            (body.bottom - body.top) as f32 / scale + 8.0,
                        );
                        canvas.stroke_rgba(frame, 6.0, 1.0, palette.card_border_rgba(true));
                    }
                }
                if !dialog.compact {
                    let mut client = RECT::default();
                    GetClientRect(hwnd, &raw mut client);
                    let scale = dialog.scale.get();
                    let divider_y = dialog.footer_top.get() as f32 / scale;
                    canvas.fill_rgba(
                        Bounds::new(0.0, divider_y, client.right as f32 / scale, 1.0 / scale),
                        0.0,
                        palette.divider(),
                    );
                }
                EndPaint(hwnd, &paint);
                1
            }
            WM_DRAWITEM => {
                use crate::controls::{Canvas as _, motion::animations_enabled};
                let item = &*(lp as *const DRAWITEMSTRUCT);
                let (kind, index) = match item.CtlID as i32 {
                    IDOK => (ButtonKind::Primary, 0),
                    IDCANCEL => (ButtonKind::Secondary, 1),
                    COPY => (ButtonKind::Secondary, 2),
                    _ => return 0,
                };
                let mut point = POINT::default();
                GetCursorPos(&raw mut point);
                ScreenToClient(item.hwndItem, &raw mut point);
                let enabled = item.itemState & ODS_DISABLED == 0;
                let hovered = enabled && PtInRect(&item.rcItem, point) != 0;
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
                let now = std::time::Instant::now();
                let animated = animations_enabled();
                let (mut hover, hover_playing) = dialog.button_motion.borrow_mut()[index]
                    .frame(hovered, pressed, now, animated);
                let (mut press, press_playing) = dialog.button_press.borrow_mut()[index]
                    .frame(pressed, false, now, animated);
                if !(hover_playing || press_playing) {
                    KillTimer(item.hwndItem, gdi::POINTER_TIMER);
                } else if SetTimer(item.hwndItem, gdi::POINTER_TIMER, USER_TIMER_MINIMUM, None) == 0 {
                    hover = dialog.button_motion.borrow_mut()[index].frame(hovered, pressed, now, false).0;
                    press = dialog.button_press.borrow_mut()[index].frame(pressed, false, now, false).0;
                }
                let state = State {
                    enabled,
                    active: hovered || pressed || hover > 0.0,
                    focused: item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0,
                };
                gdi::paint_opaque_buffered(item.hDC, item.rcItem, |target_dc, paint_rect| {
                    FillRect(target_dc, &paint_rect, dialog.footer_background);
                    let font = SelectObject(target_dc, dialog.font.get());
                    let palette = Palette::for_theme(dialog.dark);
                    let mut canvas = GdiCanvas {
                        dc: target_dc,
                        scale: dialog.scale.get(),
                        palette: &palette,
                    };
                    let bounds = canvas.bounds(paint_rect);
                    if index == 2 && dialog.copied.get() {
                        kind.paint_animated(&mut canvas, bounds, "", state, hover, press);
                        canvas.stroke_rgba(
                            bounds,
                            style::RADIUS,
                            1.0,
                            Palette::rgba(palette.success, if dialog.dark { 0.55 } else { 0.65 }),
                        );
                        canvas.icons(
                            style::ICON_SIZE + 2.0,
                            [(paint_rect, style::CHECK_MARK, palette.success)],
                        );
                    } else {
                        kind.paint_animated(
                            &mut canvas,
                            bounds,
                            dialog.label(index),
                            state,
                            hover,
                            press,
                        );
                    }
                    SelectObject(target_dc, font);
                });
                1
            }
            WM_NCDESTROY => {
                KillTimer(hwnd, COPIED_TIMER);
                KillTimer(hwnd, PROGRESS_TIMER);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                0
            }
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_details_are_appended_to_the_clipboard_payload_only() {
        assert_eq!(copy_text("Title", "Visible message", None), "Title\r\n\r\nVisible message");
        assert_eq!(
            copy_text("Title", "Visible message", Some("Diagnostic ID: 100-9\nfirst\0second")),
            "Title\r\n\r\nVisible message\r\n\r\nDiagnostic ID: 100-9\r\nfirst␀second",
        );
    }
    use std::cell::Cell;
    thread_local! {
        static OBSERVED: Cell<bool> = const { Cell::new(false) };
        static ACTION: Cell<u32> = const { Cell::new(0) };
        static DEFAULT_CANCEL: Cell<bool> = const { Cell::new(false) };
        static BODY_PRESENT: Cell<bool> = const { Cell::new(false) };
        static BUTTON_LAYOUT: Cell<bool> = const { Cell::new(false) };
        static SCROLLBAR_WORKS: Cell<bool> = const { Cell::new(false) };
        static ARROWS_MATCH_SCROLL_POSITION: Cell<bool> = const { Cell::new(false) };
        static FIT: Cell<Option<(bool, bool, bool, i32, i32)>> = const { Cell::new(None) };
        static COMPACT_ALIGNMENT: Cell<bool> = const { Cell::new(false) };
        pub(super) static PREVIEW_BODY_LIMIT: Cell<Option<i32>> = const { Cell::new(None) };
    }
    unsafe fn arrow_contrast(scrollbar: HWND, arrow_height: i32, background: u32) -> [u32; 2] {
        unsafe {
            let mut bounds = RECT::default();
            GetClientRect(scrollbar, &raw mut bounds);
            let window_dc = GetDC(scrollbar);
            let dc = CreateCompatibleDC(window_dc);
            let bitmap = CreateCompatibleBitmap(window_dc, bounds.right, bounds.bottom);
            ReleaseDC(scrollbar, window_dc);
            let old = SelectObject(dc, bitmap);
            SendMessageW(scrollbar, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
            let background = colorref(background);
            // Font rasterization blends arrow edges with the background.
            let result = [0, bounds.bottom - arrow_height].map(|top| {
                let mut contrast = 0_u32;
                for y in top..top + arrow_height {
                    for x in 0..bounds.right {
                        let pixel = GetPixel(dc, x, y);
                        let difference = [0, 8, 16]
                            .into_iter()
                            .map(|shift| {
                                ((pixel >> shift) & 255).abs_diff((background >> shift) & 255)
                            })
                            .sum();
                        contrast = contrast.max(difference);
                    }
                }
                contrast
            });
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            result
        }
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
            let bar = bounds(BODY_SCROLLBAR);
            let mut info = SCROLLBARINFO {
                cbSize: size_of::<SCROLLBARINFO>() as u32,
                ..Default::default()
            };
            let native_bar = GetScrollBarInfo(edit, OBJID_VSCROLL, &raw mut info) != 0;
            let arrow_height = info.dxyLineButton;
            let hit = |target, y| {
                let packed =
                    ((y as u16 as usize) << 16) | ((bar.left + bar.right) / 2) as u16 as usize;
                SendMessageW(target, WM_NCHITTEST, 0, packed as isize)
            };
            let arrows_hit = [bar.top + arrow_height / 2, bar.bottom - arrow_height / 2]
                .into_iter()
                .all(|y| {
                    hit(scrollbar, y) == HTTRANSPARENT as isize
                        && hit(edit, y) == HTVSCROLL as isize
                });
            let first_line = || SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
            let palette = Palette::for_theme(message_is_dark());
            let contrast = || arrow_contrast(scrollbar, arrow_height, palette.page_background);
            let [up_at_top, down_at_top] = contrast();
            SendMessageW(edit, WM_VSCROLL, SB_LINEDOWN as usize, 0);
            let down_one = first_line() == 1;
            let [up_in_middle, down_in_middle] = contrast();
            SendMessageW(edit, WM_VSCROLL, SB_LINEUP as usize, 0);
            let up_one = first_line() == 0;
            SendMessageW(edit, WM_VSCROLL, SB_BOTTOM as usize, 0);
            let [up_at_bottom, down_at_bottom] = contrast();
            SendMessageW(edit, WM_VSCROLL, SB_TOP as usize, 0);
            ARROWS_MATCH_SCROLL_POSITION.with(|value| {
                value.set(
                    up_at_top > 0
                        && up_at_top < up_in_middle.min(up_at_bottom)
                        && down_at_bottom > 0
                        && down_at_bottom < down_in_middle.min(down_at_top),
                )
            });
            let before = first_line();
            SendMessageW(edit, WM_VSCROLL, SB_PAGEDOWN as usize, 0);
            let moved = first_line() > before;
            SendMessageW(edit, WM_VSCROLL, SB_TOP as usize, 0);
            SCROLLBAR_WORKS.with(|value| {
                value.set(
                    native_bar
                        && bar.right > bar.left
                        && IsWindowVisible(scrollbar) != 0
                        && arrows_hit
                        && down_one
                        && up_one
                        && moved
                        && first_line() == 0,
                )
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
            assert!(ARROWS_MATCH_SCROLL_POSITION.with(Cell::get));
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
            let mut bounds = RECT::default();
            GetClientRect(hwnd, &raw mut bounds);
            let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            let copy = !GetDlgItem(hwnd, COPY).is_null();
            let native_bar = GetWindowLongW(edit, GWL_STYLE) as u32 & WS_VSCROLL != 0;
            let themed_bar = IsWindowVisible(GetDlgItem(hwnd, BODY_SCROLLBAR)) != 0;
            let height = (bounds.bottom as f32 / scale).round() as i32;
            let lines = SendMessageW(edit, EM_GETLINECOUNT, 0, 0) as i32;
            FIT.with(|value| value.set(Some((copy, native_bar, themed_bar, height, lines))));
            let screen_bounds = |child| {
                let mut rect = RECT::default();
                GetWindowRect(child, &raw mut rect);
                rect
            };
            let heading = screen_bounds(GetDlgItem(hwnd, HEADING));
            let body = screen_bounds(edit);
            let confirm = screen_bounds(GetDlgItem(hwnd, IDOK));
            COMPACT_ALIGNMENT.with(|value| value.set(
                heading.left == body.left && heading.right == body.right
                    && body.right == confirm.right
                    && body.top - heading.bottom == (4.0 * scale).round() as i32
                    && confirm.top - body.bottom == (16.0 * scale).round() as i32,
            ));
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
            unsafe { assert_ne!(SetTimer(null_mut(), 0, 100, Some(inspect_fit)), 0); }
            let result = if compact {
                super::super::confirm_action(0, "删除规则", body, MessageKind::Warning, "删除")
            } else {
                super::super::confirm_message(0, "删除规则", body, MessageKind::Warning)
            };
            assert!(!result);
            if compact {
                assert!(COMPACT_ALIGNMENT.with(Cell::get));
            }
            FIT.with(Cell::get).expect("dialog must open")
        };
        for dark in [false, true] {
            set_message_theme(Some(dark));
            let (copy, native, themed, standard_height, _) = inspect(short, false);
            assert!(copy && !native && !themed);
            let (copy, native, themed, compact_height, lines) = inspect(short, true);
            assert!(!copy && !native && !themed);
            assert_eq!(lines, 1);
            assert!(compact_height + 40 < standard_height);
            let (copy, native, themed, wrapped_height, lines) = inspect(&wrapped, true);
            assert!(!copy && !native && !themed);
            assert!(lines > 1 && wrapped_height > compact_height);
            let (copy, native, themed, height, _) = inspect(&long, true);
            assert!(!copy && native && themed && height > wrapped_height);
        }
        THEME.store(prior_theme, Ordering::Relaxed);
    }

    unsafe extern "system" fn inspect_progress(_: HWND, _: u32, timer: usize, _: u32) {
        const EM_LINEINDEX: u32 = 0x00bb;
        const EM_POSFROMCHAR: u32 = 0x00d6;
        const EM_GETCHARFORMAT: u32 = 0x0400 + 58;
        const SCF_SELECTION: usize = 1;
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
            let material_matches = if backdrop_supported {
                dialog.has_material() && backdrop == material::system_backdrop(progress.backdrop)
            } else {
                !dialog.has_material()
            };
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
            #[repr(C)]
            #[derive(Default)]
            struct CharacterFormat {
                size: u32,
                mask: u32,
                effects: u32,
                height: i32,
                offset: i32,
                color: u32,
                charset: u8,
                pitch_and_family: u8,
                face: [u16; 32],
            }
            let char_format = |index: usize| {
                let mut format = CharacterFormat { size: size_of::<CharacterFormat>() as u32, ..Default::default() };
                SendMessageW(edit, EM_SETSEL, index, (index + 1) as isize);
                SendMessageW(edit, EM_GETCHARFORMAT, SCF_SELECTION, (&raw mut format) as isize);
                format
            };
            let heading_format = char_format(0);
            let bullet_format = char_format((bullet + 2).max(0) as usize);
            SendMessageW(edit, EM_SETSEL, 0, 0);
            let (marker, text, continuation) = (char_position(bullet), char_position(bullet + 2), char_position(wrapped));
            let notes_formatted = progress.rich_edit.get()
                && report(edit).starts_with("Release highlights {更新} \\ 🙂")
                && heading_format.effects & CFE_BOLD != 0
                && bullet_format.effects & CFE_BOLD == 0
                && heading_format.height > bullet_format.height
                && marker.x < text.x && continuation.x == text.x && continuation.y > text.y;
            let initial = report(primary) == "Download update"
                && IsWindowVisible(bar) != 0
                && IsWindowVisible(status) == 0;
            let child_bounds = |child| {
                let mut rect = RECT::default();
                GetWindowRect(child, &raw mut rect);
                MapWindowPoints(null_mut(), hwnd, (&raw mut rect).cast(), 2);
                (rect.left, rect.top, rect.right, rect.bottom)
            };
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
            let capture_dib = |target: HWND, msg: u32, lp: isize| -> (i32, i32, Vec<u8>) {
                let mut bounds = RECT::default();
                GetClientRect(target, &raw mut bounds);
                let (w, h) = (bounds.right, bounds.bottom);
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let screen_dc = GetDC(target);
                let mem_dc = CreateCompatibleDC(screen_dc);
                let mut bits = null_mut();
                let dib = CreateDIBSection(mem_dc, &info, DIB_RGB_COLORS, &raw mut bits, null_mut(), 0);
                let old = SelectObject(mem_dc, dib);
                let len = (w * h * 4) as usize;
                std::ptr::write_bytes(bits.cast::<u8>(), 0, len);
                SendMessageW(target, msg, mem_dc as usize, lp);
                GdiFlush();
                let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
                SelectObject(mem_dc, old);
                DeleteObject(dib);
                ReleaseDC(target, screen_dc);
                DeleteDC(mem_dc);
                (w, h, pixels)
            };
            let palette = Palette::for_theme(message_is_dark());
            let card_bgra = {
                let [b, g, r, _] = palette.card.to_le_bytes();
                [b, g, r, 255]
            };
            let footer_bgra = {
                let [b, g, r, _] = palette.background.to_le_bytes();
                [b, g, r, 255]
            };
            let (bw, bh, bar_pixels) = capture_dib(bar, WM_PRINTCLIENT, PRF_CLIENT as isize);
            let bar_sample = ((bh / 2) * bw * 4) as usize;
            let gutter_is_themed = GetWindowLongW(edit, GWL_STYLE) as u32 & WS_VSCROLL == 0
                && bar_bounds.right == (Scrollbar::GUTTER * scale).round() as i32
                && bar_pixels[bar_sample..bar_sample + 4] == card_bgra
                && bar_pixels.chunks_exact(4).all(|px| px[3] == 255);
            let opaque_surfaces = if dialog.has_material() {
                let (_, _, edit_pixels) = capture_dib(edit, WM_PRINTCLIENT, PRF_CLIENT as isize);
                let edit_opaque = !edit_pixels.is_empty()
                    && edit_pixels.chunks_exact(4).all(|px| px[3] == 255)
                    && edit_pixels.chunks_exact(4).any(|px| px == card_bgra)
                    && edit_pixels.chunks_exact(4).any(|px| px != card_bgra);
                let (dw, dh, erase_pixels) = capture_dib(hwnd, WM_ERASEBKGND, 0);
                let footer_y = (dialog.footer_top.get() + 4).min(dh - 1);
                let footer_idx = ((footer_y * dw + 4) * 4) as usize;
                let footer_opaque = erase_pixels[footer_idx..footer_idx + 4] == footer_bgra;
                edit_opaque && footer_opaque
            } else {
                true
            };
            let first_line = || SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
            let start = first_line();
            SendMessageW(edit, WM_MOUSEWHEEL, usize::from(-120i16 as u16) << 16, 0);
            let after_wheel = first_line();
            let at = |y: i32| ((y as isize) << 16) | (bar_bounds.right / 2) as isize;
            SendMessageW(bar, WM_LBUTTONDOWN, 1, at((10.0 * scale).round() as i32));
            SendMessageW(bar, WM_MOUSEMOVE, 1, at(bar_bounds.bottom));
            SendMessageW(bar, WM_LBUTTONUP, 0, at(bar_bounds.bottom));
            let scrolling_works = after_wheel > start && first_line() > after_wheel;
            let notes_layout = || (child_bounds(edit), child_bounds(bar), first_line(),
                SendMessageW(edit, EM_GETLINECOUNT, 0, 0), SendMessageW(edit, EM_LINEINDEX, 1, 0));
            let initial_notes = notes_layout();
            SendMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
            let downloading = IsWindowVisible(status) != 0 && IsWindowEnabled(primary) == 0
                && report(status) == "Downloading… 42%";
            let downloading_height = client_height();
            let downloading_button_top = child_bounds(primary).1;
            let footer_expands = downloading_button_top > initial_button_top
                && downloading_height - initial_height == downloading_button_top - initial_button_top;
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
            let label_pixels = &download_pixels[..(sw * dialog.px(PROGRESS_STATUS_HEIGHT) * 4) as usize];
            let label_drawn = label_pixels.chunks_exact(sw as usize * 4)
                .all(|row| row[row.len() - 4..] == footer_bgra)
                && label_pixels.chunks_exact(4).any(|px| px != footer_bgra)
                && download_pixels.chunks_exact(4).all(|px| px[3] == 255);
            SendMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
            SendMessageW(hwnd, WM_TIMER, PROGRESS_TIMER, 0);
            let ready = IsWindowEnabled(primary) != 0 && report(primary) == "Install and restart";
            let layout_stable = notes_stable && initial_notes == notes_layout()
                && downloading_height == client_height() && downloading_button_top == child_bounds(primary).1;
            OBSERVED.with(|observed| observed.set(initial && gutter_is_themed && opaque_surfaces
                && scrolling_works && downloading && ready && percent_drawn && material_matches
                && footer_compact && footer_expands && label_drawn && layout_stable && notes_formatted));
            PostMessageW(hwnd, WM_COMMAND, IDOK as usize, 0);
        }
    }

    #[test]
    #[ignore = "Interactive modal layout and command test; run alone on a Windows desktop"]
    fn progress_dialog_updates_the_same_window_and_guards_disabled_actions() {
        let prior_theme = THEME.load(Ordering::Relaxed);
        for dark in [false, true] {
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
                if dark { BackdropKind::Mica } else { BackdropKind::Acrylic },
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
            assert!(OBSERVED.with(Cell::get));
        }
        THEME.store(prior_theme, Ordering::Relaxed);
    }

    #[test]
    #[ignore = "Manual visual preview; dismiss the dialog to finish"]
    fn visual_preview() {
        struct RestoreDpi(DPI_AWARENESS_CONTEXT);
        impl Drop for RestoreDpi {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        SetThreadDpiAwarenessContext(self.0);
                    }
                }
            }
        }
        let _dpi = RestoreDpi(unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
        });
        set_message_font("Microsoft YaHei UI");
        set_message_labels("安装更新", "取消", "复制详情");
        set_message_theme(Some(
            std::env::var("LUCIDDESK_DIALOG_THEME").as_deref() != Ok("light"),
        ));
        let body = "已验证新版本。现在退出 LucidDesk、安装更新并重新打开？\n\n你的配置、面板布局和个人文件会保留。";
        let long_sample = std::env::var_os("LUCIDDESK_DIALOG_LONG_SAMPLE").is_some();
        PREVIEW_BODY_LIMIT.with(|limit| limit.set(long_sample.then_some(280)));
        let details = if long_sample {
            format!(
                "{body}\n\n安装检查详情\n{}",
                (1..=30)
                    .map(|index| format!("已验证第 {index} 项更新文件\n"))
                    .collect::<String>()
            )
        } else {
            body.to_owned()
        };
        super::super::confirm_message(0, "准备安装更新", &details, MessageKind::Information);
        PREVIEW_BODY_LIMIT.with(|limit| limit.set(None));
    }
}
