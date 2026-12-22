//! Keep a pane icon's return to the desktop inside LucidDesk after OLE starts.
use super::{PaneDrag, is_desktop_drop, with_pane_drag};
use luciddesk_shell::{FileDrag, FileDragImage};
use std::sync::{Arc, Mutex, PoisonError};
use windows::{
    Win32::{
        Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, S_OK},
        System::{
            Ole::{DROPEFFECT, IDropSource, IDropSource_Impl},
            SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS},
        },
    },
    core::{BOOL, HRESULT, Result, implement},
};
use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};

pub(in crate::pane) fn run_pane_drag(
    data: &FileDrag,
    drag: PaneDrag,
    owner: HWND,
    image: Option<&FileDragImage>,
    desktop_view: Option<isize>,
) -> Result<Option<POINT>> {
    let desktop_drop = Arc::new(Mutex::new(None));
    // A pane can outlive its filter session during an Explorer restart.
    // Still intercept desktop drops rather than copying a file onto itself.
    let desktop_view = desktop_view
        .filter(|&view| unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(view as _) != 0 })
        .or_else(|| luciddesk_explorer::desktop_view().ok());
    let source = desktop_view.map(|view| -> IDropSource {
        PaneDropSource { view, desktop_drop: desktop_drop.clone() }.into()
    });
    with_pane_drag(data.data(), drag, || data.run_with_source(owner, image, source.as_ref()))?;
    Ok(desktop_drop.lock().unwrap_or_else(PoisonError::into_inner).take())
}

#[implement(IDropSource, Agile = false)]
struct PaneDropSource {
    view: isize,
    desktop_drop: Arc<Mutex<Option<POINT>>>,
}

impl PaneDropSource {
    fn continue_drag(
        &self,
        escape_pressed: bool,
        keys: MODIFIERKEYS_FLAGS,
        desktop_at_cursor: impl FnOnce() -> Option<POINT>,
    ) -> HRESULT {
        if escape_pressed {
            return DRAGDROP_S_CANCEL;
        }
        if (keys & MK_LBUTTON).0 != 0 {
            return S_OK;
        }
        // The file already lives on the desktop. Abort the Shell drop and let
        // the pane release its membership once the OLE loop is finished.
        if let Some(point) = desktop_at_cursor() {
            *self.desktop_drop.lock().unwrap_or_else(PoisonError::into_inner) = Some(point);
            return DRAGDROP_S_CANCEL;
        }
        DRAGDROP_S_DROP
    }
}

impl IDropSource_Impl for PaneDropSource_Impl {
    fn QueryContinueDrag(&self, escape_pressed: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        self.continue_drag(escape_pressed.as_bool(), keys, || {
            let mut point = POINT::default();
            let has_cursor = unsafe { GetCursorPos(&raw mut point) } != 0;
            (has_cursor && is_desktop_drop(self.view, point)).then_some(point)
        })
    }

    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_source_preserves_the_ole_status_codes() {
        let source: IDropSource = PaneDropSource { view: 0, desktop_drop: Arc::new(Mutex::new(None)) }.into();
        unsafe {
            assert_eq!(source.QueryContinueDrag(false, MK_LBUTTON), S_OK);
            assert_eq!(source.QueryContinueDrag(true, Default::default()), DRAGDROP_S_CANCEL);
            assert_eq!(source.QueryContinueDrag(false, Default::default()), DRAGDROP_S_DROP);
            assert_eq!(source.GiveFeedback(Default::default()), DRAGDROP_S_USEDEFAULTCURSORS);
        }
    }

    #[test]
    fn releasing_on_the_desktop_cancels_the_shell_drop_and_keeps_the_drop_point() {
        let source = PaneDropSource { view: 0, desktop_drop: Arc::new(Mutex::new(None)) };
        let point = POINT { x: -460, y: 140 };
        assert_eq!(source.continue_drag(false, Default::default(), || Some(point)), DRAGDROP_S_CANCEL);
        let returned = source.desktop_drop.lock().unwrap().take().unwrap();
        assert_eq!((returned.x, returned.y), (point.x, point.y));
    }

    #[test]
    fn holding_the_button_escape_and_external_drops_keep_their_ole_behavior() {
        let source = PaneDropSource { view: 0, desktop_drop: Arc::new(Mutex::new(None)) };
        assert_eq!(source.continue_drag(false, MK_LBUTTON, || panic!("button still pressed")), S_OK);
        assert_eq!(source.continue_drag(true, Default::default(), || panic!("drag cancelled")), DRAGDROP_S_CANCEL);
        assert_eq!(source.continue_drag(false, Default::default(), || None), DRAGDROP_S_DROP);
        assert!(source.desktop_drop.lock().unwrap().is_none());
    }

    #[test]
    #[ignore = "runs the native Shell drag loop with an isolated window on the interactive desktop"]
    fn native_shell_drag_hands_a_desktop_release_back_to_the_pane() {
        use luciddesk_core::{PanelId, PointDip, ShellIdentity};
        use windows_sys::Win32::UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
            WindowsAndMessaging::{
                HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_POPUP,
            },
        };

        let _apartment = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
        let file = tempfile::NamedTempFile::new().unwrap();
        let identity = ShellIdentity::FileSystem { path: file.path().to_owned(), volume_id: None, file_id: None };
        let items = vec![identity.clone()];
        let data = FileDrag::new(&items).unwrap();
        let pane = PaneDrag {
            source: PanelId::new(1),
            grabbed: identity,
            items,
            offset: PointDip::new(0.0, 0.0),
        };
        let target = windows_window::Window::new("LucidDesk test desktop drop surface")
            .style(WS_POPUP)
            .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
            .create()
            .unwrap();
        let hwnd = target.hwnd().cast();
        let mut point = POINT::default();
        unsafe {
            assert!(GetAsyncKeyState(i32::from(VK_LBUTTON)) >= 0, "release the mouse before running the test");
            assert_ne!(GetCursorPos(&raw mut point), 0);
            // Put the inert fixture under the cursor without clicking or moving it.
            assert_ne!(SetWindowPos(hwnd, HWND_TOPMOST, point.x - 20, point.y - 20, 40, 40,
                SWP_NOACTIVATE | SWP_SHOWWINDOW), 0);
        }
        assert!(is_desktop_drop(hwnd as isize, point));
        let image = FileDragImage {
            width: 16,
            height: 16,
            pixels: vec![255; 16 * 16 * 4],
            hotspot: windows::Win32::Foundation::POINT { x: 8, y: 8 },
        };
        let returned = run_pane_drag(&data, pane, HWND(hwnd), Some(&image), Some(hwnd as isize))
            .unwrap()
            .expect("the native Shell drag should yield the desktop drop point");
        assert_eq!((returned.x, returned.y), (point.x, point.y));
    }
}
