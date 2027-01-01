//! Hidden native controls exercise real capture ownership and EDIT messages.
use crate::controls::{Bounds, Scrollbar};
use crate::{
    input::{ScrollDrag, scrollbar_at},
    native_edit,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::{
        Input::KeyboardAndMouse::{GetCapture, SetCapture},
        WindowsAndMessaging::{
            DestroyWindow, GetLayeredWindowAttributes, LWA_ALPHA, LWA_COLORKEY, SetWindowTextW,
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
        },
    },
};

struct Editor(HWND);

impl Editor {
    fn new(owner: HWND) -> Self {
        let hwnd = native_edit::create_search_popup(owner);
        assert!(!hwnd.is_null());
        Self(hwnd)
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

#[test]
fn native_edit_round_trips_unicode_colors_and_resize() {
    let owner = Editor::new(std::ptr::null_mut());
    let edit = Editor::new(owner.0);
    let text = "面板 😀 Göteborg";
    let wide = windows_sys::wide(text);
    assert_ne!(unsafe { SetWindowTextW(edit.0, wide.as_ptr()) }, 0);
    assert_eq!(native_edit::text(edit.0), text);
    assert_eq!(native_edit::read_text(edit.0, &mut []), "");
    assert_eq!(native_edit::read_text(edit.0, &mut [0; 1]), "");
    assert_eq!(native_edit::read_text(edit.0, &mut [0; 3]), "面板");
    assert!(native_edit::position_popup(
        owner.0,
        edit.0,
        POINT::default(),
        150,
        32,
        0
    ));
    assert!(!native_edit::position_popup(
        owner.0,
        edit.0,
        POINT::default(),
        150,
        32,
        0
    ));
    for (dark, alpha) in [(false, None), (true, Some(131)), (false, Some(255))] {
        assert!(native_edit::set_key(edit.0, dark, alpha));
        let (mut key, mut opacity, mut flags) = (0, 0, 0);
        assert_ne!(
            unsafe {
                GetLayeredWindowAttributes(edit.0, &raw mut key, &raw mut opacity, &raw mut flags)
            },
            0
        );
        assert_eq!(key, native_edit::color_key(dark));
        assert_ne!(flags & LWA_COLORKEY, 0);
        if let Some(expected) = alpha {
            assert_ne!(flags & LWA_ALPHA, 0);
            assert_eq!(opacity, expected);
        }
    }
}

#[test]
fn scrollbar_drag_keeps_its_index_and_respects_capture_transfer() {
    let owner = Editor::new(std::ptr::null_mut());
    let popup = Editor::new(owner.0);
    let bars = [
        None,
        Scrollbar::new(Bounds::new(0.0, 0.0, 160.0, 200.0), 320.0, 0.0),
    ];
    let hover = scrollbar_at(&bars, 156.0, 10.0);
    assert_eq!(hover, Some(1));
    let mut drag = ScrollDrag::default();
    drag.pointer(owner.0, &bars, WM_LBUTTONDOWN, hover, 10.0);
    assert_eq!(unsafe { GetCapture() }, owner.0);
    assert_eq!(
        drag.pointer(owner.0, &bars, WM_MOUSEMOVE, None, 500.0),
        Some((1, 320.0))
    );
    assert_eq!(
        drag.pointer(owner.0, &bars, WM_LBUTTONUP, None, 0.0),
        Some((1, 0.0))
    );
    assert!(drag.active().is_none());
    assert!(unsafe { GetCapture() }.is_null());

    drag.pointer(owner.0, &bars, WM_LBUTTONDOWN, hover, 10.0);
    unsafe {
        SetCapture(popup.0);
    }
    drag.cancel(owner.0);
    assert_eq!(unsafe { GetCapture() }, popup.0);
    crate::input::release_capture(popup.0);

    drag.pointer(owner.0, &bars, WM_LBUTTONDOWN, hover, 10.0);
    assert!(
        drag.pointer(owner.0, &[], WM_MOUSEMOVE, None, 15.0)
            .is_none()
    );
    assert!(drag.active().is_none());
    assert!(unsafe { GetCapture() }.is_null());
}

#[test]
fn light_text_roles_remain_distinct_on_cards_and_on_glass_over_black() {
    use crate::control_style::{Palette, contrast_ratio};

    let palette = Palette::defaults(false);
    let veil = luciddesk_window::composition::materials::window_glass_veil(false);
    let channel = |v: u8| (u32::from(v) * u32::from(veil.A) + 127) / 255;
    let glass = channel(veil.R) << 16 | channel(veil.G) << 8 | channel(veil.B);
    for bg in [glass, palette.page_background, palette.card, palette.flyout] {
        let primary = contrast_ratio(palette.ink, bg);
        let secondary = contrast_ratio(palette.muted, bg);
        let disabled = contrast_ratio(palette.disabled, bg);
        assert!(primary > secondary && secondary > disabled);
        assert!(secondary >= 4.5 && disabled >= 3.0, "background #{bg:06x}");
    }
}

#[test]
#[ignore = "Run alone: checks the process-wide GDI handle count"]
fn repeated_surface_and_font_use_releases_handles() {
    use crate::native_edit::{EditFont, line_height_on};
    use luciddesk_window::interop::bitmap::with_dib;
    use std::ptr::null_mut;
    use windows_sys::Win32::Graphics::Gdi::GdiFlush;
    use windows_sys::Win32::System::Threading::{
        GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources,
    };
    let count = || unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
    let exercise = || {
        let font = EditFont::new("Segoe UI", 16).unwrap();
        assert!(with_dib(null_mut(), 32, 32, |dib| {
            assert!(line_height_on(dib.dc(), font.handle()).unwrap() > 0);
            dib.pixels()[0] = 0xff00_00ff;
            true
        }));
    };
    exercise();
    let before = count();
    for _ in 0..256 {
        exercise();
    }
    unsafe {
        GdiFlush();
    }
    assert_eq!(count(), before);
}
