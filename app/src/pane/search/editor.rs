//! Native text input, IME, focus and the transparent editor popup.
use super::*;

const EDIT_PROPERTY: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.SearchInput");
pub(super) fn edit(hwnd: HWND) -> HWND {
    unsafe { GetPropW(hwnd, EDIT_PROPERTY) }
}

// A color-keyed EDIT exposes the pane backdrop while retaining native IME,
// caret and selection. The owner forwards clicks through transparent pixels.
pub(super) struct Editor {
    pub(super) hwnd: HWND,
    font: Option<EditFont>,
    font_family: String,
    dark: bool,
    dpi: u32,
    pub(super) line_height: i32,
    alpha: u8,
}
impl Editor {
    pub(super) fn new(owner: HWND) -> Result<Self, String> {
        let hwnd = native_edit::create_search_popup(owner);
        if hwnd.is_null() {
            return Err(crate::i18n::text("ui-could-not-create-search-box").into());
        }
        unsafe {
            SetPropW(owner, EDIT_PROPERTY, hwnd);
            SetWindowSubclass(owner, Some(input_color_proc), 1, 0);
            SetWindowSubclass(hwnd, Some(input_proc), 1, 0);
            SendMessageW(hwnd, EM_SETLIMITTEXT, 16384, 0);
        }
        Ok(Self { hwnd, font: None, font_family: String::new(), dark: false, dpi: 0, line_height: 24, alpha: 255 })
    }
    pub(super) fn appearance(&mut self, owner: HWND, dark: bool) {
        let dpi = common::dpi(owner);
        let family = crate::pane::fonts::family();
        if self.dpi == dpi && self.dark == dark && self.font_family == family {
            return;
        }
        if let Some(font) = EditFont::new(&family, (14 * dpi / 96).cast_signed()) {
            font.apply(self.hwnd, false);
            self.font = Some(font);
            self.font_family = family;
        }
        native_edit::set_key(self.hwnd, dark, Some(self.alpha));
        self.dark = dark;
        self.dpi = dpi;
        if let Some(font) = &self.font
            && let Some(height) = native_edit::line_height(self.hwnd, font.handle())
        {
            self.line_height = height;
        }
        self.position(owner);
        invalidate(self.hwnd);
    }
    pub(super) fn opacity(&mut self, opacity: f32) {
        self.alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        native_edit::set_key(self.hwnd, self.dark, Some(self.alpha));
    }
    pub(super) fn position(&self, owner: HWND) {
        position_editor(owner, self.hwnd, self.line_height);
    }
}
pub(super) fn position_editor(owner: HWND, editor: HWND, line_height: i32) {
    let s = scale(owner);
    let r = common::client(owner);
    let origin = POINT { x: (44.0 * s) as i32, y: (((TOP * s).round() as i32 - line_height) / 2).max(0) };
    let width = (r.right - (90.0 * s) as i32).max(1);
    native_edit::position_popup(owner, editor, origin, width, line_height, SWP_NOZORDER);
}
impl Drop for Editor {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
// Color requests can reenter the owner while its application callback is busy
// forwarding focus/mouse messages. Handle them before that callback, without
// borrowing its state, so EDIT never falls back to the system white brush.
unsafe extern "system" fn input_color_proc(
    owner: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> LRESULT {
    let editor = edit(owner);
    if msg == WM_WINDOWPOSCHANGED && !editor.is_null() {
        unsafe {
            let topmost = GetWindowLongW(owner, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            let editor_topmost = GetWindowLongW(editor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            let mut previous = GetWindow(owner, GW_HWNDPREV);
            if topmost != editor_topmost || previous != editor {
                if previous == editor {
                    previous = GetWindow(editor, GW_HWNDPREV);
                }
                let after = if topmost {
                    if previous.is_null() { HWND_TOPMOST } else { previous }
                } else if previous.is_null() || GetWindowLongW(previous, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 {
                    HWND_NOTOPMOST
                } else {
                    previous
                };
                SetWindowPos(
                    editor,
                    after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }
    if msg == WM_MOUSEACTIVATE && !editor.is_null() && unsafe { GetFocus() } == editor {
        return MA_NOACTIVATE as isize;
    }
    if matches!(msg, WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC) && !editor.is_null() && lp == editor as isize {
        return unsafe { input_background(editor, wp as HDC) } as isize;
    }
    unsafe { DefSubclassProc(owner, msg, wp, lp) }
}

unsafe fn input_background(hwnd: HWND, dc: HDC) -> HBRUSH {
    native_edit::keyed_colors(hwnd, dc, true, |dark| if dark { 0x00f0_f0f0 } else { 0x0020_2020 })
}

unsafe extern "system" fn input_proc(hwnd: HWND, msg: u32, wp: usize, lp: isize, _: usize, _: usize) -> LRESULT {
    let owner = unsafe { GetParent(hwnd) };
    if msg == WM_WINDOWPOSCHANGING {
        let position = unsafe { &mut *(lp as *mut WINDOWPOS) };
        if position.flags & SWP_NOZORDER == 0
            && crate::pane::window::is_desktop_layer(owner)
            && !crate::pane::window::following_desktop(owner, position.flags)
        {
            // Focusing the popup EDIT must not lift it out of the pane's band.
            // Keep it immediately above the owner instead of above applications.
            unsafe {
                let mut previous = GetWindow(owner, GW_HWNDPREV);
                if previous == hwnd {
                    previous = GetWindow(hwnd, GW_HWNDPREV);
                }
                position.hwndInsertAfter =
                    if previous.is_null() || GetWindowLongW(previous, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 {
                        HWND_TOP
                    } else {
                        previous
                    };
                position.flags |= SWP_NOOWNERZORDER;
            }
        }
    }
    // The native EDIT is an owned popup, so its clicks do not reach the pane's
    // borderless subclass. Apply the same desktop-band ordering before focus
    // handling, including clicks while the editor already holds focus.
    if matches!(msg, WM_MOUSEACTIVATE | WM_LBUTTONDOWN) {
        crate::pane::window::raise_among_peers(owner);
    }
    if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) {
        invalidate(owner);
    }
    if msg == WM_MOUSEACTIVATE && unsafe { GetFocus() } == hwnd {
        return MA_NOACTIVATE as isize;
    }
    if msg == WM_SETCURSOR {
        unsafe {
            SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_IBEAM));
        }
        return 1;
    }
    if msg == WM_ERASEBKGND {
        unsafe {
            let mut rect = RECT::default();
            GetClientRect(hwnd, &raw mut rect);
            let dc = wp as HDC;
            FillRect(dc, &rect, input_background(hwnd, dc));
        }
        return 1;
    }
    if msg == WM_MOUSEWHEEL {
        unsafe {
            PostMessageW(owner, msg, wp, lp);
        }
        return 0;
    }
    const COMPOSING: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.SearchComposing");
    if msg == WM_IME_STARTCOMPOSITION {
        unsafe {
            SetPropW(hwnd, COMPOSING, 1usize as _);
        }
    }
    if msg == WM_IME_ENDCOMPOSITION {
        unsafe {
            RemovePropW(hwnd, COMPOSING);
        }
    }
    if msg == WM_KEYDOWN && unsafe { GetPropW(hwnd, COMPOSING) }.is_null() {
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
        match wp as u16 {
            VK_ESCAPE => {
                unsafe {
                    SetWindowTextW(hwnd, windows_sys::w!(""));
                }
                return 0;
            }
            VK_DOWN => {
                unsafe {
                    SetFocus(owner);
                    PostMessageW(owner, NAVIGATE, VK_DOWN as usize, 0);
                }
                return 0;
            }
            VK_RETURN | VK_F5 => {
                unsafe {
                    PostMessageW(owner, WM_COMMAND, REFRESH, 0);
                }
                return 0;
            }
            0x41 | 0x4c if ctrl => {
                unsafe {
                    SendMessageW(hwnd, EM_SETSEL, 0, -1);
                }
                return 0;
            }
            _ => {}
        }
    }
    let result = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
    if matches!(msg, WM_CHAR | WM_PASTE | WM_CUT | WM_CLEAR | WM_UNDO | WM_SETTEXT | WM_IME_ENDCOMPOSITION) {
        unsafe {
            PostMessageW(owner, INPUT, 0, 0);
        }
    }
    result
}

pub(super) fn editor_light_text(model: &GroupModel) -> bool {
    crate::pane::theme::panel_contrast(model.backdrop, model.dark, model.options.text, true).light_text
}

pub(super) fn sync_editor(
    input: &RefCell<Option<Editor>>,
    hwnd: HWND,
    model: &RefCell<GroupModel>,
    override_light: Option<bool>,
) {
    if let Some(input) = input.borrow_mut().as_mut() {
        let light_text = override_light.unwrap_or_else(|| editor_light_text(&model.borrow()));
        input.appearance(hwnd, light_text);
    }
}
