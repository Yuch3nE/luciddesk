//! Explorer hosts the compact menu against an isolated, validated Shell selection.
use luciddesk_core::ShellIdentity;
use luciddesk_explorer::filter::FilterSession;
use std::cell::RefCell;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetPropW, PostMessageW, RegisterWindowMessageW};

type MenuAction = Box<dyn FnOnce()>;

#[derive(Default)]
struct MenuQueue {
    running: bool,
    pending: Option<MenuAction>,
    host: Option<(isize, usize)>,
}

thread_local! {
    static MENUS: RefCell<MenuQueue> = RefCell::new(MenuQueue::default());
}

/// Native menu waits pump pane messages. Run the next request after the old
/// callback returns, including its Explorer FINISH and the app's EndItemMenu.
pub(super) fn dispatch(action: impl FnOnce() + 'static) {
    let mut action: Option<MenuAction> = Some(Box::new(action));
    let (replaced, dismiss) = MENUS.with(|menus| {
        let mut menus = menus.borrow_mut();
        if menus.running {
            let replaced = std::mem::replace(&mut menus.pending, action.take());
            let dismiss = if replaced.is_none() { menus.host } else { None };
            (replaced, dismiss)
        } else {
            menus.running = true;
            (None, None)
        }
    });
    drop(replaced);
    if let Some((host, invocation)) = dismiss {
        unsafe {
            let message = RegisterWindowMessageW(windows_sys::w!("LucidDesk.IsolatedMenu.Dismiss.v1"));
            if message != 0 {
                PostMessageW(host as _, message, invocation, 0);
            }
        }
    }
    while let Some(run) = action {
        run();
        action = MENUS.with(|menus| {
            let mut menus = menus.borrow_mut();
            let next = menus.pending.take();
            menus.running = next.is_some();
            next
        });
    }
}

/// Preparation, popup and cancellation may pump messages. The caller must hold
/// the session independently and release all app, model and event borrows.
/// Returns whether the selected item should enter the Pane rename editor.
pub fn show_many(
    owner: HWND,
    hook: &FilterSession,
    identities: &[ShellIdentity],
    point: POINT,
    keyboard: bool,
) -> Result<bool, String> {
    let names: Vec<_> = identities
        .iter()
        .map(|item| item.activation_name().to_string_lossy().into_owned())
        .collect();
    let started = std::time::Instant::now();
    let shown = hook
        .prepare_menu(owner as isize, &names, point.x, point.y)
        .and_then(|host| {
            let should_show = MENUS.with(|menus| {
                let mut menus = menus.borrow_mut();
                if menus.pending.is_some() {
                    return false;
                }
                let invocation = unsafe {
                    GetPropW(host as _, windows_sys::w!("LucidDesk.Menu.Invocation.v1")) as usize
                };
                if invocation != 0 {
                    menus.host = Some((host, invocation));
                }
                true
            });
            if !should_show {
                // Preparation pumped a newer request. Release this selection
                // normally so the next one can reuse its compact presenter.
                return Ok(());
            }
            {
                luciddesk_diagnostics::emit!(
                    luciddesk_diagnostics::Level::Debug,
                    "shell.menu",
                    "menu_prepare_us={}",
                    started.elapsed().as_micros()
                );
            }
            let result = luciddesk_shell::show_isolated_item_menu(
                windows::Win32::Foundation::HWND(owner),
                windows::Win32::Foundation::HWND(host as _),
                if keyboard {
                    luciddesk_shell::MenuInvocation::Keyboard
                } else {
                    luciddesk_shell::MenuInvocation::Mouse
                },
            )
            .map_err(|error| {
                crate::i18n::format(
                    "ui-could-not-open-explorer-icon-menu",
                    &[("error", format!("{}", error))],
                )
            });
            MENUS.with(|menus| menus.borrow_mut().host = None);
            record_presenter(host);
            result
        });
    // Always finish/cancel, including when preparation timed out. Keep the
    // original opening error if cleanup also fails; the Hook retains its token.
    let finished = if shown.is_err() {
        hook.cancel_menu().map(|()| false)
    } else {
        hook.finish_menu()
    };
    shown.and(finished)
}

fn record_presenter(host: isize) {
    if luciddesk_diagnostics::level() < luciddesk_diagnostics::Level::Warn {
        return;
    }
    use windows_sys::Win32::UI::WindowsAndMessaging::GetPropW;
    let (mode, error) = unsafe {
        (
            GetPropW(host as _, windows_sys::w!("LucidDesk.Menu.Presenter")) as usize,
            GetPropW(host as _, windows_sys::w!("LucidDesk.Menu.PresenterError")) as usize as u32,
        )
    };
    if mode == 2 {
        luciddesk_diagnostics::log(
            luciddesk_diagnostics::Level::Warn,
            "shell.menu",
            &format!("compact_menu_unavailable initialization_hresult=0x{error:08X}; using classic menu; retry on next invocation"),
        );
    }
    if luciddesk_diagnostics::level() < luciddesk_diagnostics::Level::Debug {
        return;
    }
    let values = unsafe {
        [
            "PrepareCalled",
            "PrepareResult",
            "ReadyCalled",
            "ReadyResult",
            "ShowCalled",
        ]
        .map(|name| {
            let key: Vec<u16> = format!("LucidDesk.Menu.{name}")
                .encode_utf16()
                .chain(Some(0))
                .collect();
            GetPropW(host as _, key.as_ptr()) as usize as u32
        })
    };
    luciddesk_diagnostics::log(
        luciddesk_diagnostics::Level::Debug,
        "shell.menu",
        &format!(
            "host={host:x} presenter={mode} initialization_hresult=0x{error:08X} prepare_called={} prepare_hresult=0x{:08X} ready_called={} ready={} show={}",
            values[0], values[1], values[2], values[3], values[4]
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, WS_POPUP};

    #[test]
    fn next_pane_menu_waits_for_cleanup_and_replaces_an_older_pending_click() {
        let window = windows_window::Window::new("Isolated menu handoff fixture")
            .style(WS_POPUP)
            .create().unwrap();
        let hwnd = window.hwnd().cast();
        let phase = Rc::new(Cell::new(0));
        let observed = phase.clone();

        dispatch(move || {
            MENUS.with(|menus| menus.borrow_mut().host = Some((hwnd as isize, 73)));
            dispatch(|| panic!("the latest right-click should replace this request"));
            let next = observed.clone();
            dispatch(move || {
                assert_eq!(next.get(), 1, "the first pane must finish its menu first");
                assert!(MENUS.with(|menus| menus.borrow().host.is_none()));
                next.set(2);
            });
            assert_eq!(observed.get(), 0);
            unsafe {
                let dismiss = RegisterWindowMessageW(windows_sys::w!("LucidDesk.IsolatedMenu.Dismiss.v1"));
                let mut message = MSG::default();
                assert_ne!(PeekMessageW(&raw mut message, hwnd, dismiss, dismiss, PM_REMOVE), 0);
                assert_eq!(message.wParam, 73);
                assert_eq!(PeekMessageW(&raw mut message, hwnd, dismiss, dismiss, PM_REMOVE), 0);
            }
            MENUS.with(|menus| menus.borrow_mut().host = None);
            observed.set(1);
        });

        assert_eq!(phase.get(), 2);
        assert!(!MENUS.with(|menus| menus.borrow().running));
    }
}
