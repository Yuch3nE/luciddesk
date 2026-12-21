//! OLE drop registration, drag previews, and temporary drop descriptions.
mod description;
pub(super) mod image;
mod source;
pub(super) mod target;

pub(super) use source::run_pane_drag;

use luciddesk_core::{PanelId, PointDip, ShellIdentity};
use std::{cell::RefCell, mem::DropGuard, rc::Rc};
use windows::{
    Win32::{Foundation::E_UNEXPECTED, System::Com::IDataObject},
    core::{Error, IUnknown, Interface, Result},
};

#[derive(Clone)]
pub(super) struct PaneDrag {
    pub source: PanelId,
    pub grabbed: ShellIdentity,
    pub items: Vec<ShellIdentity>,
    pub offset: PointDip,
}

thread_local! {
    static ACTIVE_DRAG: RefCell<Option<(IUnknown, Rc<PaneDrag>)>> = const { RefCell::new(None) };
}

/// Associate pane state with the exact Shell object for the duration of the OLE loop.
pub(super) fn with_pane_drag(
    data: &IDataObject,
    drag: PaneDrag,
    run: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let identity = data.cast::<IUnknown>()?;
    ACTIVE_DRAG.with(|slot| {
        let mut active = slot.borrow_mut();
        if active.is_some() {
            return Err(Error::from_hresult(E_UNEXPECTED));
        }
        *active = Some((identity, Rc::new(drag)));
        Ok(())
    })?;
    let _reset = DropGuard::new((), |()| {
        let active = ACTIVE_DRAG.with(|slot| slot.borrow_mut().take());
        drop(active);
    });
    run()
}

fn pane_drag(data: &IDataObject) -> Option<Rc<PaneDrag>> {
    let (source, drag) = ACTIVE_DRAG.with(|slot| slot.borrow().clone())?;
    let identity = data.cast::<IUnknown>().ok()?;
    (source.as_raw() == identity.as_raw()).then_some(drag)
}

pub(super) fn is_desktop_drop(view: isize, point: windows_sys::Win32::Foundation::POINT) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GA_ROOT, GetAncestor, GetParent, WindowFromPoint,
    };
    unsafe {
        let desktop = view as windows_sys::Win32::Foundation::HWND;
        let hit = WindowFromPoint(point);
        !desktop.is_null() && !hit.is_null()
            && (hit == desktop || hit == GetParent(desktop) || hit == GetAncestor(desktop, GA_ROOT))
    }
}

/// Keep the lightweight pane preview until the pointer leaves this process.
/// Explorer needs the same OLE DragEnter/DragOver as any other drop target
/// to display its insertion mark, even when we intercept the final drop.
pub(super) fn over_external_window(point: windows_sys::Win32::Foundation::POINT) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::WindowFromPoint;
    shell_drag_target(unsafe { WindowFromPoint(point) })
}

fn shell_drag_target(hit: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GA_ROOT, GetAncestor, GetWindowThreadProcessId,
    };
    unsafe {
        let target = GetAncestor(hit, GA_ROOT);
        let mut process = 0;
        !target.is_null()
            && GetWindowThreadProcessId(target, &mut process) != 0
            && process != GetCurrentProcessId()
    }
}

#[cfg(test)]
mod tests {
    use super::shell_drag_target;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetParent};

    #[test]
    fn a_local_window_and_an_empty_hit_keep_the_pane_preview() {
        let pane = windows_window::Window::new("LucidDesk drag source").create().unwrap();
        assert!(!shell_drag_target(pane.hwnd().cast()));
        assert!(!shell_drag_target(std::ptr::null_mut()));
    }

    #[test]
    #[ignore = "requires a running Explorer desktop"]
    fn direct_desktop_hits_start_a_shell_drag() {
        let list = luciddesk_explorer::desktop_view().unwrap() as windows_sys::Win32::Foundation::HWND;
        let (parent, root) = unsafe { (GetParent(list), GetAncestor(list, GA_ROOT)) };
        for hit in [list, parent, root] {
            assert!(shell_drag_target(hit), "desktop hit {hit:?} stayed in the pane drag loop");
        }
    }
}
