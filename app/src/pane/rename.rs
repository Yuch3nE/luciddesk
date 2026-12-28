//! Native inline EDIT with its own redirected surface above the composition pane.
#![allow(
    clippy::wildcard_imports,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
use super::GroupModel;
use super::native_editor::{self, wide};
use luciddesk_core::ShellIdentity;
use std::{cell::{Cell, RefCell}, rc::Rc};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    System::SystemServices::MK_LBUTTON,
    UI::{
        Controls::*,
        HiDpi::SystemParametersInfoForDpi,
        Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
const PROPERTY: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.RenameEdit");
const SUBCLASS: usize = 0x4c50_524e;
const FINISH: u32 = WM_APP + 71;
const INVALID_TIMER: usize = 0x4c50_494e;
mod emoji;

fn editor_light_text(model: &GroupModel) -> bool {
    super::theme::panel_contrast(
        model.backdrop,
        model.dark,
        model.options.text,
        model.native_material,
    )
    .light_text
}

fn title_colors(light_text: bool) -> (u32, u32) {
    let ink = if light_text { 0x00f7_f7f7 } else { 0x001a_1a1a };
    (ink, native_editor::color_key(light_text))
}

#[derive(Clone, Copy)]
struct EditAppearance {
    light_text: bool,
    background: HBRUSH,
}

impl EditAppearance {
    unsafe fn apply(edit: HWND, light_text: bool) -> Option<Self> {
        let (_, key) = title_colors(light_text);
        let background = unsafe { CreateSolidBrush(key) };
        if background.is_null() {
            return None;
        }
        if !native_editor::set_key(edit, light_text, None) {
            unsafe { DeleteObject(background); }
            return None;
        }
        Some(Self { light_text, background })
    }
}

struct Name {
    text: String,
    suffix: String,
    selection: usize,
}
impl Name {
    fn new(identity: &ShellIdentity, label: &str) -> Self {
        let mut text = label.to_string();
        let mut suffix = String::new();
        let mut selection = text.encode_utf16().count();
        if let ShellIdentity::FileSystem { path, .. } = identity {
            if let Some(filename) = path.file_name() {
                text = filename.to_string_lossy().into_owned();
                if !path.is_dir()
                    && let Some(dot) = text.rfind('.').filter(|&i| i > 0)
                {
                    if text[..dot] == *label {
                        suffix = text[dot..].to_string();
                        text.truncate(dot);
                    }
                    selection = text[..dot.min(text.len())].encode_utf16().count();
                } else {
                    selection = text.encode_utf16().count();
                }
            }
        }
        Self {
            text,
            suffix,
            selection,
        }
    }
    fn committed(&self, value: &str) -> String {
        format!("{value}{}", self.suffix)
    }
}
struct Editor {
    owner: HWND,
    identity: ShellIdentity,
    model: Rc<RefCell<GroupModel>>,
    name: Name,
    font: HFONT,
    composing: bool,
    finishing: bool,
    title_target: Option<luciddesk_core::PanelId>,
    title_commit: Option<Box<dyn Fn(String) -> Result<(), String>>>,
    item_commit: Option<Rc<dyn Fn(&ShellIdentity, &str) -> Result<bool, String>>>,
    appearance: Cell<Option<EditAppearance>>,
    emoji: Option<emoji::Painter>,
}
pub(super) fn show_title(
    owner: HWND,
    model: Rc<RefCell<GroupModel>>,
    commit: Box<dyn Fn(String) -> Result<(), String>>,
) -> Result<(), String> {
    show_tab_title(owner, model, None, commit)
}
pub(super) fn show_tab_title(
    owner: HWND, model: Rc<RefCell<GroupModel>>, target: Option<luciddesk_core::PanelId>,
    commit: Box<dyn Fn(String) -> Result<(), String>>,
) -> Result<(), String> {
    let title = {
        let m = model.borrow();
        target.and_then(|id| m.tabs.iter().find(|(tab, _)| *tab == id).map(|(_, title)| title.clone()))
            .unwrap_or_else(|| m.title.clone())
    };
    show_editor(owner, &ShellIdentity::Namespace { parsing_name: String::new() }, &title, model, Some(commit), None, target)
}
pub(super) fn active(owner: HWND) -> bool {
    unsafe { !GetPropW(owner, PROPERTY).is_null() }
}

pub(super) fn cancel(owner: HWND) {
    let edit = unsafe { GetPropW(owner, PROPERTY) };
    if !edit.is_null() { unsafe { DestroyWindow(edit); } }
}

#[cfg(test)]
pub(super) fn show(
    owner: HWND,
    identity: &ShellIdentity,
    label: &str,
    model: Rc<RefCell<GroupModel>>,
) -> Result<(), String> {
    show_editor(owner, identity, label, model, None, None, None)
}
pub(super) fn show_managed(
    owner: HWND, identity: &ShellIdentity, label: &str, model: Rc<RefCell<GroupModel>>,
    commit: Rc<dyn Fn(&ShellIdentity, &str) -> Result<bool, String>>,
) -> Result<(), String> {
    show_editor(owner, identity, label, model, None, Some(commit), None)
}
fn show_editor(
    owner: HWND,
    identity: &ShellIdentity,
    label: &str,
    model: Rc<RefCell<GroupModel>>,
    title_commit: Option<Box<dyn Fn(String) -> Result<(), String>>>,
    item_commit: Option<Rc<dyn Fn(&ShellIdentity, &str) -> Result<bool, String>>>,
    title_target: Option<luciddesk_core::PanelId>,
) -> Result<(), String> {
    unsafe {
        if active(owner) {
            SetFocus(GetPropW(owner, PROPERTY));
            return Ok(());
        }
        let dpi = crate::pane::window::common::dpi(owner);
        if title_commit.is_none() {
            let mut pane = model.borrow_mut();
            if pane.is_list() && let Some(index) = pane.items.iter().position(|item| &item.identity == identity) {
                let grid = super::window::grid(owner, &pane);
                let (_, y) = pane.cell(grid, index);
                // The owned editor is outside the pane's clip. Scroll a
                // partially visible first row down before placing the editor.
                if y < grid.content_top && y + grid.cell_height > grid.content_top {
                    pane.ensure_visible(grid, index, dpi as f32 / 96.0);
                }
            }
        }
        let mut logical_font = LOGFONTW::default();
        if SystemParametersInfoForDpi(
            SPI_GETICONTITLELOGFONT,
            size_of::<LOGFONTW>() as u32,
            (&raw mut logical_font).cast(),
            0,
            dpi,
        ) == 0
        {
            return Err(crate::i18n::text("ui-could-not-read-desktop-font").into());
        }
        super::assets::use_ui_font(&mut logical_font);
        let title = title_commit.is_some();
        let styled = title || model.borrow().is_list();
        if title && model.borrow().tabs.len() > 1 {
            // Match the 12 DIP tab label (Semibold for active tab, Regular for inactive).
            let active_edit = title_target.is_none_or(|id| id == model.borrow().active_tab);
            logical_font.lfHeight = -(12.0 * dpi as f32 / 96.0).round() as i32;
            logical_font.lfWeight = if active_edit { 600 } else { 400 };
            logical_font.lfQuality = ANTIALIASED_QUALITY as u8;
        } else if title {
            logical_font.lfHeight -= (dpi as f32 / 96.0).round() as i32;
            logical_font.lfWeight = 600;
            logical_font.lfQuality = ANTIALIASED_QUALITY as u8;
        } else if styled {
            logical_font.lfQuality = ANTIALIASED_QUALITY as u8;
        } else {
            logical_font.lfHeight = (logical_font.lfHeight as f32
                * if model.borrow().icon_display.icon_only { 1.0 } else { model.borrow().options.grid_scale / 100.0 }).round() as i32;
        }
        let font = CreateFontIndirectW(&raw const logical_font);
        if font.is_null() {
            return Err(crate::i18n::text("ui-could-not-create-rename-font").into());
        }
        let name = Name::new(identity, label);
        let text = wide(&name.text);
        let edit = CreateWindowExW(
            WS_EX_TOOLWINDOW | if styled { WS_EX_LAYERED } else { 0 },
            windows_sys::w!("EDIT"),
            text.as_ptr(),
            WS_POPUP
                | if styled { 0 } else { WS_BORDER }
                | WS_TABSTOP
                | if title {
                    ES_CENTER as u32 | ES_AUTOHSCROLL as u32
                } else if model.borrow().is_list() {
                    ES_LEFT as u32 | ES_AUTOHSCROLL as u32
                } else {
                    ES_CENTER as u32
                }
                | ES_MULTILINE as u32
                | ES_AUTOVSCROLL as u32,
            0,
            0,
            1,
            1,
            owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if edit.is_null() {
            DeleteObject(font);
            return Err(crate::i18n::text("ui-could-not-create-icon-name-editor").into());
        }
        let appearance = if styled {
            let light_text = editor_light_text(&model.borrow());
            let Some(appearance) = EditAppearance::apply(edit, light_text) else {
                DestroyWindow(edit);
                DeleteObject(font);
                return Err(crate::i18n::text("ui-could-not-create-icon-name-editor").into());
            };
            Some(appearance)
        } else {
            None
        };
        let editor = Box::new(Editor {
            owner,
            identity: identity.clone(),
            model: model.clone(),
            name,
            font,
            composing: false,
            finishing: false,
            emoji: if title {
                match emoji::Painter::new(&logical_font) {
                    Ok(painter) => Some(painter),
                    Err(error) => {
                        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Warn,
                            "pane.rename.emoji", "Color emoji renderer unavailable: {error}");
                        None
                    }
                }
            } else { None },
            title_commit,
            title_target,
            item_commit,
            appearance: Cell::new(appearance),
        });
        let selection = editor.name.selection;
        let pointer = Box::into_raw(editor);
        if SetWindowSubclass(edit, Some(edit_proc), SUBCLASS, pointer as usize) == 0 {
            if let Some(appearance) = (*pointer).appearance.get() {
                DeleteObject(appearance.background);
            }
            drop(Box::from_raw(pointer));
            DestroyWindow(edit);
            DeleteObject(font);
            return Err(crate::i18n::text("ui-could-not-attach-name-editor").into());
        }
        if SetPropW(owner, PROPERTY, edit) == 0
            || SetWindowSubclass(owner, Some(owner_proc), SUBCLASS, pointer as usize) == 0
        {
            DestroyWindow(edit);
            return Err(crate::i18n::text("ui-could-not-attach-group-editing-state").into());
        }
        if title {
            model.borrow_mut().title_editing = Some(super::model::TitleEditing {
                target: title_target,
                invalid: false,
            });
        } else {
            model.borrow_mut().renaming = Some(identity.clone());
        }
        SendMessageW(edit, WM_SETFONT, font as usize, 0);
        SendMessageW(edit, EM_LIMITTEXT, 255, 0);
        resize(edit, pointer);
        ShowWindow(edit, SW_SHOW);
        InvalidateRect(owner, std::ptr::null(), 0);
        SetForegroundWindow(edit);
        SetFocus(edit);
        SendMessageW(
            edit,
            EM_SETSEL,
            0,
            isize::try_from(selection).unwrap_or(isize::MAX),
        );
        Ok(())
    }
}
fn text(edit: HWND) -> String {
    native_editor::read_text(edit, &mut [0; 256])
}

unsafe fn sync_appearance(owner: HWND, edit: HWND, pointer: *mut Editor) {
    let editor = unsafe { &*pointer };
    let Some(appearance) = editor.appearance.get() else { return; };
    let Ok(model) = editor.model.try_borrow() else { return; };
    let light_text = editor_light_text(&model);
    drop(model);
    if light_text == appearance.light_text {
        return;
    }
    unsafe {
        if let Some(next) = EditAppearance::apply(edit, light_text) {
            if GetPropW(owner, PROPERTY) != edit {
                DeleteObject(next.background);
                return;
            }
            if let Some(previous) = (*pointer).appearance.replace(Some(next)) {
                DeleteObject(previous.background);
            }
            InvalidateRect(edit, std::ptr::null(), 1);
        }
    }
}

unsafe fn resize(edit: HWND, pointer: *mut Editor) {
    let editor = unsafe { &*pointer };
    let Ok(model) = editor.model.try_borrow() else { return; };
    let mut client = RECT::default();
    unsafe { GetClientRect(editor.owner, &raw mut client); }
    let scale = super::window::common::scale(editor.owner);
    let title = editor.title_commit.is_some();
    let list = model.is_list();
    let (owner, font) = (editor.owner, editor.font);
    let (origin, width, height) = if title {
        let bounds = model.title_edit_bounds(client.right as f32 / scale, editor.title_target);
        drop(model);
        let origin = POINT {
            x: (bounds.x * scale).round() as i32,
            y: (bounds.y * scale).round() as i32,
        };
        let width = (bounds.width * scale).round().max(1.0) as i32;
        let height = (bounds.height * scale).round().max(1.0) as i32;
        (origin, width, height)
    } else {
        let Some(index) = model.items.iter().position(|item| item.identity == editor.identity) else {
            unsafe { PostMessageW(edit, FINISH, 0, 0); }
            return;
        };
        let grid = model.grid(client.right as f32 / scale, client.bottom as f32 / scale);
        let (x, y) = model.cell(grid, index);
        let (left, available, top) = if list {
            let columns = model.list_columns(grid.cell_width);
            (x + columns[0], columns[1] - columns[0] - 8.0, y + 2.0)
        } else {
            (x, grid.cell_width,
                y + grid.icon_top() + grid.icon_size + super::layout::LABEL_OFFSET - 2.0 - 2.0 / scale)
        };
        drop(model);
        let center = (left + available / 2.0) * scale;
        let maximum = (available * scale).round() as i32;
        let (width, height) = if list {
            (maximum.max(24), ((super::layout::LIST_ROW - 4.0) * scale).round() as i32)
        } else {
            unsafe { icon_editor_size(edit, font, maximum) }
        };
        let origin = POINT {
            x: ((center - width as f32 / 2.0).round() as i32).clamp(0, (client.right - width).max(0)),
            y: (top * scale).round() as i32,
        };
        (origin, width, height)
    };
    // Reapplying EM_SETRECT erases the layered EDIT even when nothing moved.
    let resized = super::window::position_editor(owner, edit, origin, width, height, 0);
    if !resized || !(title || list) {
        return;
    }
    unsafe {
        let dc = GetDC(edit);
        let old = SelectObject(dc, font);
        let mut metrics = TEXTMETRICW::default();
        GetTextMetricsW(dc, &raw mut metrics);
        SelectObject(dc, old);
        ReleaseDC(edit, dc);
        let padding = if title { (8.0 * scale).min(width as f32 * 0.15) } else { 6.0 * scale };
        let padding = padding.round() as i32;
        let top = ((height - metrics.tmHeight) / 2).max(1);
        let format = RECT {
            left: padding,
            top,
            right: (width - padding).max(padding + 1),
            bottom: (height - 1).max(top + 1),
        };
        let message = if title { EM_SETRECT } else { EM_SETRECTNP };
        SendMessageW(edit, message, 0, (&raw const format) as isize);
    }
}

// Only icon labels wrap and grow with the text entered by the user.
unsafe fn icon_editor_size(edit: HWND, font: HFONT, maximum: i32) -> (i32, i32) {
    unsafe {
        let dc = GetDC(edit);
        let old = SelectObject(dc, font);
        let mut metrics = TEXTMETRICW::default();
        GetTextMetricsW(dc, &raw mut metrics);
        let mut value = wide(&text(edit));
        let mut bounds = RECT {
            right: (maximum - 8).max(12),
            bottom: 4096,
            ..Default::default()
        };
        DrawTextW(
            dc,
            value.as_mut_ptr(),
            -1,
            &raw mut bounds,
            DT_CALCRECT | DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        ReleaseDC(edit, dc);
        let width = (bounds.right - bounds.left + 8).clamp(24, maximum.max(24));
        let height = (bounds.bottom - bounds.top)
            .max(metrics.tmHeight)
            .min(metrics.tmHeight.max(1) * 6)
            + 4;
        (width, height)
    }
}

unsafe fn set_title_invalid(edit: HWND, pointer: *mut Editor, invalid: bool) {
    let editor = unsafe { &*pointer };
    if editor.title_commit.is_none() {
        return;
    }
    if let Ok(mut model) = editor.model.try_borrow_mut()
        && let Some(editing) = model.title_editing.as_mut()
        && editing.invalid != invalid
    {
        editing.invalid = invalid;
        drop(model);
        unsafe {
            InvalidateRect(editor.owner, std::ptr::null(), 0);
        }
    }
    unsafe {
        if invalid {
            SetTimer(edit, INVALID_TIMER, 900, None);
        } else {
            KillTimer(edit, INVALID_TIMER);
        }
    }
}

unsafe fn finish(edit: HWND, pointer: *mut Editor, commit: bool) {
    if unsafe { (*pointer).finishing } {
        return;
    }
    unsafe {
        (*pointer).finishing = true;
    }
    let owner = unsafe { (*pointer).owner };
    if !commit {
        unsafe {
            DestroyWindow(edit);
        }
        return;
    }
    let value = text(edit);
    if value.trim().is_empty() {
        unsafe {
            (*pointer).finishing = false;
            set_title_invalid(edit, pointer, true);
            SetFocus(edit);
        }
        return;
    }
    if unsafe { (*pointer).title_commit.is_some() } {
        let title = value.replace(['\r', '\n'], " ").trim().to_string();
        let result = unsafe { (*pointer).title_commit.as_ref().unwrap()(title) };
        unsafe {
            if let Err(error) = result {
                (*pointer).finishing = false;
                let message = crate::i18n::format("ui-rename-failed-9e1f", &[("error", error)]);
                crate::error_report::show(edit as isize, "pane.rename", crate::i18n::text("ui-rename-failed"), &message, luciddesk_window::MessageKind::Error);
                SetFocus(edit);
            } else {
                DestroyWindow(edit);
            }
        }
        return;
    }
    let (identity, name, unchanged) = unsafe {
        (
            (*pointer).identity.clone(),
            (*pointer).name.committed(&value),
            value == (*pointer).name.text,
        )
    };
    // Retain the callback independently: Shell may close the editor while pumping.
    let item_commit = unsafe { (*pointer).item_commit.clone() };
    let result = if unchanged {
        Ok(true)
    } else if let Some(commit) = item_commit {
        commit(&identity, &name)
    } else {
        luciddesk_shell::rename_shell_identity(
            windows::Win32::Foundation::HWND(owner),
            &identity,
            &name,
        ).map_err(shell_rename_error)
    };
    // Shell can pump messages, including closing the owning pane.
    if unsafe { GetPropW(owner, PROPERTY) } != edit {
        return;
    }
    match result {
        Ok(true) => unsafe {
            DestroyWindow(edit);
        },
        outcome => unsafe {
            if let Err(error) = outcome {
                let message = crate::i18n::format("ui-rename-failed-9e1f", &[("error", error)]);
                crate::error_report::show(owner as isize, "shell.rename", crate::i18n::text("ui-rename-failed"), &message, luciddesk_window::MessageKind::Error);
            }
            if GetPropW(owner, PROPERTY) == edit {
                (*pointer).finishing = false;
                SetFocus(edit);
            }
        },
    }
}

pub(super) fn shell_rename_error(error: luciddesk_shell::RenameError) -> String {
    use luciddesk_shell::RenameError;
    luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Warn, "pane.rename", "{error}");
    match error {
        RenameError::InvalidName => crate::i18n::text("ui-rename-invalid-item-name").into(),
        RenameError::MissingResult => crate::i18n::text("ui-rename-no-shell-result").into(),
        RenameError::Shell(error) => error.to_string(),
    }
}

unsafe extern "system" fn edit_proc(
    edit: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    data: usize,
) -> isize {
    let pointer = data as *mut Editor;
    match msg {
        WM_PAINT if unsafe { (*pointer).appearance.get().is_some() } => unsafe {
            let result = DefSubclassProc(edit, msg, wp, lp);
            let dc = GetDC(edit);
            paint_emoji(edit, pointer, dc);
            ReleaseDC(edit, dc);
            return result;
        },
        WM_TIMER if wp == INVALID_TIMER => unsafe {
            set_title_invalid(edit, pointer, false);
            return 0;
        },
        WM_PRINTCLIENT if wp != 0 => unsafe {
            let result = DefSubclassProc(edit, msg, wp, lp);
            paint_emoji(edit, pointer, wp as HDC);
            return result;
        },
        WM_ERASEBKGND => unsafe {
            if let Some(appearance) = (*pointer).appearance.get() {
                let mut rect = RECT::default();
                GetClientRect(edit, &raw mut rect);
                FillRect(wp as HDC, &rect, appearance.background);
                return 1;
            }
        },
        WM_IME_STARTCOMPOSITION => unsafe {
            (*pointer).composing = true;
        },
        WM_IME_ENDCOMPOSITION => unsafe {
            (*pointer).composing = false;
        },
        WM_KEYDOWN if [usize::from(VK_RETURN), usize::from(VK_ESCAPE)].contains(&wp) => {
            if !unsafe { (*pointer).composing } {
                unsafe {
                    PostMessageW(edit, FINISH, usize::from(wp == usize::from(VK_RETURN)), 0);
                }
                return 0;
            }
        }
        WM_CHAR if wp == 13 || wp == 27 => return 0,
        WM_GETDLGCODE => return (DLGC_WANTALLKEYS | DLGC_WANTCHARS) as isize,
        WM_KILLFOCUS => {
            if !unsafe { (*pointer).finishing } {
                unsafe {
                    PostMessageW(edit, FINISH, 1, 0);
                }
            }
        }
        FINISH => {
            unsafe {
                finish(edit, pointer, wp != 0);
            }
            return 0;
        }
        WM_NCDESTROY => {
            let editor = unsafe { Box::from_raw(pointer) };
            unsafe {
                RemoveWindowSubclass(edit, Some(edit_proc), SUBCLASS);
                RemoveWindowSubclass(editor.owner, Some(owner_proc), SUBCLASS);
                RemovePropW(editor.owner, PROPERTY);
                if let Ok(mut model) = editor.model.try_borrow_mut() {
                    model.renaming = None;
                    model.title_editing = None;
                }
                KillTimer(edit, INVALID_TIMER);
                let result = DefSubclassProc(edit, msg, wp, lp);
                DeleteObject(editor.font);
                if let Some(appearance) = editor.appearance.get() {
                    DeleteObject(appearance.background);
                }
                InvalidateRect(editor.owner, std::ptr::null(), 0);
                PostMessageW(editor.owner, super::window::SYNC_POINTER, 0, 0);
                return result;
            }
        }
        _ => {}
    }
    let result = unsafe { DefSubclassProc(edit, msg, wp, lp) };
    // EDIT can draw selection/scroll changes directly, without WM_PAINT. Queue
    // our color pass after those native operations; the native caret and IME
    // remain responsible for editing and UTF-16 hit testing.
    if matches!(msg, WM_KEYDOWN | WM_CHAR | WM_LBUTTONDOWN | WM_LBUTTONUP
        | WM_HSCROLL | EM_SETSEL | EM_REPLACESEL | WM_SETTEXT
        | WM_IME_ENDCOMPOSITION)
        || (msg == WM_MOUSEMOVE && wp & MK_LBUTTON as usize != 0)
    {
        unsafe { InvalidateRect(edit, std::ptr::null(), 0); }
    }
    result
}

unsafe fn paint_emoji(edit: HWND, pointer: *mut Editor, dc: HDC) {
    unsafe {
        if super::interface_flags::TITLE_EMOJI.get() && !(*pointer).composing
            && let Some(painter) = &(*pointer).emoji
            && let Some(appearance) = (*pointer).appearance.get() {
                let (_, key) = title_colors(appearance.light_text);
                HideCaret(edit);
                if let Err(error) = painter.paint(edit, dc, &text(edit), appearance.light_text, key) {
                    luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Warn,
                        "pane.rename.emoji", "Color emoji paint failed: {error}");
                }
                ShowCaret(edit);
        }
    }
}

unsafe fn point_in_edit(edit: HWND, screen: POINT) -> bool {
    let mut rect = RECT::default();
    unsafe {
        GetWindowRect(edit, &raw mut rect) != 0
            && screen.x >= rect.left
            && screen.x < rect.right
            && screen.y >= rect.top
            && screen.y < rect.bottom
    }
}

unsafe extern "system" fn owner_proc(
    owner: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    data: usize,
) -> isize {
    let edit = unsafe { GetPropW(owner, PROPERTY) };
    let pointer = data as *mut Editor;
    let appearance = unsafe { (*pointer).appearance.get() };
    if let Some(appearance) = appearance.filter(|_| msg == WM_CTLCOLOREDIT && lp == edit as isize) {
        let (fg, bg) = title_colors(appearance.light_text);
        unsafe {
            SetTextColor(wp as HDC, fg);
            SetBkColor(wp as HDC, bg);
        }
        return appearance.background as isize;
    }
    if appearance.is_some() && !edit.is_null() {
        unsafe {
            match msg {
                WM_NCHITTEST => {
                    let screen = POINT {
                        x: i32::from((lp as u16).cast_signed()),
                        y: i32::from(((lp >> 16) as u16).cast_signed()),
                    };
                    if point_in_edit(edit, screen) {
                        return HTCLIENT as isize;
                    }
                }
                WM_SETCURSOR => {
                    let mut cursor = POINT::default();
                    if GetCursorPos(&raw mut cursor) != 0 && point_in_edit(edit, cursor) {
                        SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_IBEAM));
                        return 1;
                    }
                }
                WM_MOUSEACTIVATE => {
                    let mut cursor = POINT::default();
                    if GetCursorPos(&raw mut cursor) != 0 && point_in_edit(edit, cursor) {
                        return MA_NOACTIVATE as isize;
                    }
                }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP => {
                    let mut pt = POINT {
                        x: i32::from((lp as u16).cast_signed()),
                        y: i32::from(((lp >> 16) as u16).cast_signed()),
                    };
                    ClientToScreen(owner, &raw mut pt);
                    if point_in_edit(edit, pt) {
                        ScreenToClient(edit, &raw mut pt);
                        let mapped =
                            (pt.x as u16 as usize | ((pt.y as u16 as usize) << 16)) as isize;
                        if msg != WM_RBUTTONUP {
                            SetFocus(edit);
                        }
                        if GetPropW(owner, PROPERTY) == edit {
                            SendMessageW(edit, msg, wp, mapped);
                        }
                        return 0;
                    }
                }
                _ => {}
            }
        }
    }
    let result = unsafe { DefSubclassProc(owner, msg, wp, lp) };
    if edit.is_null() || unsafe { GetPropW(owner, PROPERTY) } != edit {
        return result;
    }
    if msg == WM_PAINT {
        // The owner updates its material and contrast during this paint.
        unsafe { sync_appearance(owner, edit, pointer); }
        if unsafe { GetPropW(owner, PROPERTY) } != edit {
            return result;
        }
    }
    if msg == WM_COMMAND && lp == edit as isize && (wp >> 16) == EN_CHANGE as usize {
        unsafe {
            set_title_invalid(edit, pointer, false);
        }
    }
    if [WM_PAINT, WM_SIZE, WM_MOVE, WM_DPICHANGED, WM_MOUSEWHEEL, WM_MOUSEHWHEEL].contains(&msg)
        || (msg == WM_COMMAND && lp == edit as isize && (wp >> 16) == EN_CHANGE as usize)
    {
        unsafe {
            resize(edit, pointer);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe fn assert_hover_preserves_editor(owner: HWND, edit: HWND, model: &RefCell<GroupModel>) {
        unsafe {
            SendMessageW(edit, EM_SETSEL, 0, 1);
            crate::pane::test_support::assert_editor_stable(edit, || {
                for item in [Some(0), None, Some(0), None] {
                    model.borrow_mut().hovered_item = item;
                    SendMessageW(owner, WM_PAINT, 0, 0);
                    UpdateWindow(edit);
                }
            });
        }
    }

    unsafe fn assert_format_tracks_width(owner: HWND, edit: HWND) {
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
            let mut format = RECT::default();
            SendMessageW(edit, EM_GETRECT, 0, (&raw mut format) as isize);
            SetWindowPos(owner, HWND_TOP, 0, 0, 520, 300, flags);
            let mut wider = RECT::default();
            SendMessageW(edit, EM_GETRECT, 0, (&raw mut wider) as isize);
            assert!(wider.right > format.right, "a wider pane must expand the text area");
            SetWindowPos(owner, HWND_TOP, 0, 0, 400, 300, flags);
        }
    }

    unsafe extern "system" fn record_right_click(
        edit: HWND, msg: u32, wp: usize, lp: isize, _: usize, data: usize,
    ) -> isize {
        if matches!(msg, WM_RBUTTONDOWN | WM_RBUTTONUP) {
            let events = unsafe { &*(data as *const RefCell<Vec<(u32, isize)>>) };
            events.borrow_mut().push((msg, lp));
            // Observe routing without entering the native menu's modal loop.
            return 0;
        }
        unsafe { DefSubclassProc(edit, msg, wp, lp) }
    }

    unsafe fn assert_styled_editor_appearance(owner: HWND, edit: HWND, light_text: bool) {
        unsafe {
            let (fg, bg) = title_colors(light_text);
            let mut key = 0;
            let mut flags = 0;
            assert_ne!(GetLayeredWindowAttributes(edit, &raw mut key, std::ptr::null_mut(), &raw mut flags), 0);
            assert_eq!((key, flags), (bg, LWA_COLORKEY));

            let dc = CreateCompatibleDC(std::ptr::null_mut());
            assert!(!dc.is_null());
            let edit_dc = GetDC(edit);
            let bitmap = CreateCompatibleBitmap(edit_dc, 1, 1);
            ReleaseDC(edit, edit_dc);
            assert!(!bitmap.is_null());
            let previous = SelectObject(dc, bitmap);
            let brush = SendMessageW(owner, WM_CTLCOLOREDIT, dc as usize, edit as isize) as HBRUSH;
            assert_eq!(SetTextColor(dc, 0), fg);
            assert_eq!(GetBkColor(dc), bg);
            let pixel = RECT { left: 0, top: 0, right: 1, bottom: 1 };
            assert_ne!(FillRect(dc, &raw const pixel, brush), 0);
            assert_eq!(GetPixel(dc, 0, 0), bg);
            SelectObject(dc, previous);
            DeleteObject(bitmap);
            DeleteDC(dc);
        }
    }

    #[test]
    fn title_and_list_editors_use_layered_overlay_without_gdi_region_clipping() {
        let identity = identity("网易云音乐.lnk");
        let model = Rc::new(RefCell::new(GroupModel {
            monitor: None,
            merge_preview: Vec::new(),
            merge_occluded: false,
            tabs: Vec::new(),
            active_tab: luciddesk_core::PanelId::new(0),
            sort_orders: Default::default(),
            folder_sort: (0, false),
            folder_columns: None,
            folder_visible_columns: 15,
            folder_columns_inherited: false,
            folder_navigation: [false; 2],
            list_view: true,
            icon_display: Default::default(),
            fixed_grid: false,
            free_layout: false,
            folder: None,
            folder_status: None,
            options: luciddesk_core::PaneOptions::default(),
            tab_style: crate::pane::interface_flags::TabStyle::Tab,
            tab_underline_accent: false,
            tab_left_aligned: false,
            header_divider: true,
            show_background: true,
            app_theme: luciddesk_core::PanelTheme::System,
            theme: luciddesk_core::PanelTheme::System,
            dark: true,
            hovered_item: None,
            hovered_column: None,
            scrollbar: Default::default(),
            focused: true,
            auto_hide: false,
            auto_hide_hover: true,
            locked: false,
            reveal: 1.0,
            hovered_tab: None,
            hovered_button: None,
            pressed_button: None,
            backdrop: luciddesk_core::Backdrop::Acrylic,
            native_material: false,
            material_preview: None,
            title: "测试".into(),
            items: vec![super::super::Item {
                details: Default::default(),
                identity: identity.clone(),
                label: "网易云音乐".into(),
                image: None,
            }],
            items_revision: 0,
            image_revision: 0,
            icon_size: 48.0,
            selected: Some(0),
            selection: [0].into_iter().collect(),
            selection_anchor: Some(0),
            renaming: None,
            title_editing: None,
            scroll: 0,
            scroll_x: 0.0,
            geometry_cache: Default::default(),
            collapsed: false,
            loading: false,
        }));
        unsafe {
            let owner = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP,
                windows_sys::w!("STATIC"),
                windows_sys::w!("Layered rename fixture"),
                WS_POPUP,
                0,
                0,
                400,
                300,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!owner.is_null());
            show(owner, &identity, "网易云音乐", model.clone()).unwrap();
            let edit = GetPropW(owner, PROPERTY);
            assert_ne!(GetWindowLongW(edit, GWL_EXSTYLE) as u32 & WS_EX_LAYERED, 0);
            let region = CreateRectRgn(0, 0, 0, 0);
            assert_eq!(GetWindowRgn(edit, region), 0, "list rename must not apply aliased GDI region clipping");
            DeleteObject(region);
            assert_hover_preserves_editor(owner, edit, &model);
            assert_format_tracks_width(owner, edit);

            let events = RefCell::new(Vec::<(u32, isize)>::new());
            assert_ne!(SetWindowSubclass(edit, Some(record_right_click), 1, (&raw const events) as usize), 0);
            let mut point = POINT { x: 2, y: 2 };
            ClientToScreen(edit, &raw mut point);
            ScreenToClient(owner, &raw mut point);
            let position = (point.x as u16 as usize | ((point.y as u16 as usize) << 16)) as isize;
            SendMessageW(owner, WM_RBUTTONDOWN, 0, position);
            SendMessageW(owner, WM_RBUTTONUP, 0, position);
            RemoveWindowSubclass(edit, Some(record_right_click), 1);
            let edit_position = (2 << 16) | 2;
            assert_eq!(events.into_inner(), [(WM_RBUTTONDOWN, edit_position), (WM_RBUTTONUP, edit_position)]);

            assert_styled_editor_appearance(owner, edit, true);
            model.borrow_mut().dark = false;
            SendMessageW(owner, WM_PAINT, 0, 0);
            assert_styled_editor_appearance(owner, edit, false);
            assert_eq!(text(edit), "网易云音乐");
            cancel(owner);
            DestroyWindow(owner);
        }
    }

    fn identity(name: &str) -> ShellIdentity {
        ShellIdentity::FileSystem {
            path: std::env::temp_dir().join(name),
            volume_id: None,
            file_id: None,
        }
    }
    #[test]
    fn hidden_extensions_are_preserved_and_visible_extensions_are_not_preselected() {
        let name = Name::new(&identity("网易云音乐.lnk"), "网易云音乐");
        assert_eq!(name.text, "网易云音乐");
        assert_eq!(name.selection, 5);
        assert_eq!(name.committed("音乐"), "音乐.lnk");
        let name = Name::new(&identity("报告.终稿.TXT"), "报告.终稿");
        assert_eq!(name.text, "报告.终稿");
        assert_eq!(name.committed("报告.签字版"), "报告.签字版.TXT");
        let name = Name::new(&identity("报告.txt"), "报告.txt");
        assert_eq!(name.text, "报告.txt");
        assert_eq!(name.selection, 2);
        assert_eq!(name.committed("新报告.txt"), "新报告.txt");
    }
    #[test]
    fn inline_editor_tracks_label_and_escape_cleans_up_without_a_dialog() {
        let identity = identity("网易云音乐.lnk");
        let model = Rc::new(RefCell::new(GroupModel {
            monitor: None,
            merge_preview: Vec::new(),
        merge_occluded: false,
            tabs: Vec::new(),
            active_tab: luciddesk_core::PanelId::new(0),
            sort_orders: Default::default(),
        folder_sort: (0, false),
            folder_columns: None,
            folder_visible_columns: 15,
            folder_columns_inherited: false,
        folder_navigation: [false; 2],
            list_view: false,
        icon_display: Default::default(),
            fixed_grid: false,
            free_layout: false,
            folder: None,
            folder_status: None,
            options: luciddesk_core::PaneOptions::default(),
            tab_style: crate::pane::interface_flags::TabStyle::Tab,
            tab_underline_accent: false,
            tab_left_aligned: false,
            header_divider: true,
            show_background: true,
            app_theme: luciddesk_core::PanelTheme::System,
            theme: luciddesk_core::PanelTheme::System,
            dark: true,

            hovered_item: None,
            hovered_column: None,
            scrollbar: Default::default(),
            focused: true,
            auto_hide: false,
            auto_hide_hover: true,
            locked: false,
            reveal: 1.0,
            hovered_tab: None,
            hovered_button: None,
            pressed_button: None,
            backdrop: luciddesk_core::Backdrop::Acrylic,
            native_material: false,
            material_preview: None,
            title: "测试".into(),
            items: vec![super::super::Item {
                details: Default::default(),
                identity: identity.clone(),
                label: "网易云音乐".into(),
                image: None,
            }],
            items_revision: 0,
            image_revision: 0,
            icon_size: 48.0,
            selected: Some(0),
            selection: [0].into_iter().collect(),
            selection_anchor: Some(0),
            renaming: None,
            title_editing: None,
            scroll: 0,
        scroll_x: 0.0,
        geometry_cache: Default::default(),
            collapsed: false,
            loading: false,
        }));
        unsafe {
            let owner = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP,
                windows_sys::w!("STATIC"),
                windows_sys::w!("Inline rename fixture"),
                WS_POPUP,
                0,
                0,
                400,
                300,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!owner.is_null());
            show(owner, &identity, "网易云音乐", model.clone()).unwrap();
            let edit = GetPropW(owner, PROPERTY);
            assert_eq!(GetParent(edit), owner);
            assert_eq!(GetWindowLongW(edit, GWL_STYLE) as u32 & WS_CHILD, 0);
            assert_ne!(GetWindowLongW(edit, GWL_STYLE) as u32 & WS_POPUP, 0);
            assert_eq!(
                GetWindowLongW(edit, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP,
                0
            );
            assert_eq!(text(edit), "网易云音乐");
            assert_eq!(model.borrow().renaming.as_ref(), Some(&identity));
            let mut bounds = RECT::default();
            GetWindowRect(edit, &raw mut bounds);
            MapWindowPoints(std::ptr::null_mut(), owner, (&raw mut bounds).cast(), 2);
            let dpi = crate::pane::window::common::scale(owner);
            assert_eq!(
                bounds.top,
                ((super::super::layout::HEADER
                    + super::super::layout::PADDING
                    + 48.0
                    + super::super::layout::LABEL_OFFSET)
                    * dpi)
                    .round() as i32
                    - 2
            );
            let mut start = 99u32;
            let mut end = 99u32;
            SendMessageW(
                edit,
                EM_GETSEL,
                (&raw mut start) as usize,
                (&raw mut end) as isize,
            );
            assert_eq!((start, end), (0, 5));
            assert_hover_preserves_editor(owner, edit, &model);
            let mut original = RECT::default();
            GetWindowRect(edit, &raw mut original);
            SetWindowPos(
                owner,
                std::ptr::null_mut(),
                137,
                81,
                400,
                300,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let mut moved = RECT::default();
            GetWindowRect(edit, &raw mut moved);
            assert_eq!(
                (moved.left - original.left, moved.top - original.top),
                (137, 81)
            );
            SetWindowTextW(edit, windows_sys::w!("取消后不能提交"));
            SendMessageW(edit, WM_KEYDOWN, VK_ESCAPE as usize, 0);
            let mut message = MSG::default();
            while PeekMessageW(&raw mut message, edit, FINISH, FINISH, PM_REMOVE) != 0 {
                DispatchMessageW(&raw const message);
            }
            assert!(!active(owner));
            assert!(model.borrow().renaming.is_none());
            assert_eq!(IsWindow(edit), 0);
            show(owner, &identity, "网易云音乐", model.clone()).unwrap();
            let edit = GetPropW(owner, PROPERTY);
            SendMessageW(edit, WM_IME_STARTCOMPOSITION, 0, 0);
            SendMessageW(edit, WM_KEYDOWN, VK_RETURN as usize, 0);
            assert_eq!(
                PeekMessageW(&raw mut message, edit, FINISH, FINISH, PM_REMOVE),
                0,
                "IME confirmation must not finish rename"
            );
            SendMessageW(edit, WM_IME_ENDCOMPOSITION, 0, 0);
            SendMessageW(edit, WM_KEYDOWN, VK_RETURN as usize, 0);
            while PeekMessageW(&raw mut message, edit, FINISH, FINISH, PM_REMOVE) != 0 {
                DispatchMessageW(&raw const message);
            }
            assert!(
                !active(owner),
                "Enter must finish unchanged names without a Shell operation"
            );
            let committed = Rc::new(RefCell::new(String::new()));
            let saved = committed.clone();
            show_title(
                owner,
                model.clone(),
                Box::new(move |title| {
                    *saved.borrow_mut() = title;
                    Ok(())
                }),
            )
            .unwrap();
            let edit = GetPropW(owner, PROPERTY);
            assert_ne!(
                GetWindowLongW(edit, GWL_EXSTYLE) as u32 & WS_EX_LAYERED,
                0,
                "title editor uses a layered colorkey overlay over the D2D chrome"
            );
            assert_eq!(
                model.borrow().title_editing,
                Some(super::super::model::TitleEditing {
                    target: None,
                    invalid: false,
                })
            );
            assert_styled_editor_appearance(owner, edit, true);
            model.borrow_mut().dark = false;
            SendMessageW(owner, WM_PAINT, 0, 0);
            assert_styled_editor_appearance(owner, edit, false);
            model.borrow_mut().dark = true;
            SendMessageW(owner, WM_PAINT, 0, 0);
            assert_styled_editor_appearance(owner, edit, true);
            let mut bounds = RECT::default();
            GetWindowRect(edit, &raw mut bounds);
            MapWindowPoints(std::ptr::null_mut(), owner, (&raw mut bounds).cast(), 2);
            let mut owner_bounds = RECT::default();
            GetClientRect(owner, &raw mut owner_bounds);
            assert!((bounds.left + bounds.right - owner_bounds.right).abs() <= 1);
            assert_eq!(bounds.top, (super::super::layout::HEADER_INSET * dpi).round() as i32);
            let mut format = RECT::default();
            SendMessageW(edit, EM_GETRECT, 0, (&raw mut format) as isize);
            assert_eq!(
                format.left,
                (8.0 * dpi).min((bounds.right - bounds.left) as f32 * 0.15).round() as i32
            );
            assert!(format.top > 0, "title text has vertical padding");
            assert_hover_preserves_editor(owner, edit, &model);
            assert_format_tracks_width(owner, edit);
            // Empty commit flags invalid state without closing the editor.
            SetWindowTextW(edit, windows_sys::w!("   "));
            SendMessageW(edit, FINISH, 1, 0);
            assert!(active(owner));
            assert!(model.borrow().title_editing.is_some_and(|e| e.invalid));
            SetWindowTextW(edit, windows_sys::w!("🎮 游戏"));
            SendMessageW(edit, EM_SETSEL, 0, -1);
            UpdateWindow(edit);
            let mut client = RECT::default();
            GetClientRect(edit, &raw mut client);
            let print_dc = CreateCompatibleDC(std::ptr::null_mut());
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: client.right,
                    biHeight: -client.bottom,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                print_dc,
                &raw const info,
                DIB_RGB_COLORS,
                &raw mut bits,
                std::ptr::null_mut(),
                0,
            );
            assert!(!bitmap.is_null());
            let old_bmp = SelectObject(print_dc, bitmap);
            SendMessageW(edit, WM_PRINTCLIENT, print_dc as usize, PRF_CLIENT as isize);
            GdiFlush();
            let pixels = std::slice::from_raw_parts(
                bits.cast::<u32>(),
                (client.right * client.bottom) as usize,
            );
            let red_pixels = pixels
                .iter()
                .filter(|pixel| {
                    let p = **pixel & 0x00ff_ffff;
                    let red = (p >> 16) & 255;
                    let blue = p & 255;
                    red > blue + 30
                })
                .count();
            SelectObject(print_dc, old_bmp);
            DeleteObject(bitmap);
            DeleteDC(print_dc);
            assert!(red_pixels > 1, "selected title emoji must retain its color layers");
            SetWindowTextW(edit, windows_sys::w!("  工作分组  "));
            SendMessageW(edit, WM_IME_STARTCOMPOSITION, 0, 0);
            SendMessageW(edit, WM_KEYDOWN, VK_RETURN as usize, 0);
            assert_eq!(
                PeekMessageW(&raw mut message, edit, FINISH, FINISH, PM_REMOVE),
                0
            );
            SendMessageW(edit, WM_IME_ENDCOMPOSITION, 0, 0);
            SendMessageW(edit, FINISH, 1, 0);
            assert_eq!(&*committed.borrow(), "工作分组");
            assert!(!active(owner));
            assert!(model.borrow().title_editing.is_none());
            {
                let mut m = model.borrow_mut();
                m.tabs = vec![(luciddesk_core::PanelId::new(1), "工作".into()), (luciddesk_core::PanelId::new(2), "资料".into())];
                m.active_tab = luciddesk_core::PanelId::new(2);
            }
            show_tab_title(
                owner,
                model.clone(),
                Some(luciddesk_core::PanelId::new(1)),
                Box::new(|_| panic!("cancel must not commit")),
            )
            .unwrap();
            let edit = GetPropW(owner, PROPERTY);
            assert_eq!(model.borrow().active_tab, luciddesk_core::PanelId::new(2));
            let expected = super::super::tabs::strip(&model.borrow(), owner_bounds.right as f32 / dpi).into_iter()
                .find(|(id, _)| *id == luciddesk_core::PanelId::new(1)).unwrap().1;
            GetWindowRect(edit, &raw mut bounds);
            MapWindowPoints(std::ptr::null_mut(), owner, (&raw mut bounds).cast(), 2);
            assert_eq!(bounds.left, (expected.x * dpi).round() as i32);
            assert_eq!(bounds.right - bounds.left, (expected.width * dpi).round() as i32);
            SendMessageW(edit, EM_GETRECT, 0, (&raw mut format) as isize);
            assert_eq!(format.left, (8.0 * dpi).min((bounds.right - bounds.left) as f32 * 0.15).round() as i32);
            assert_ne!(GetWindowLongW(edit, GWL_STYLE) as u32 & ES_CENTER as u32, 0);
            assert_hover_preserves_editor(owner, edit, &model);
            SendMessageW(GetPropW(owner, PROPERTY), FINISH, 0, 0);
            assert!(!active(owner));
            show(owner, &identity, "网易云音乐", model.clone()).unwrap();
            DestroyWindow(owner);
            assert!(
                model.borrow().renaming.is_none(),
                "Destroying the pane must release the editor"
            );
        }
    }
}
