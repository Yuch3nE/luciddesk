//! One background read per wallpaper, shared by all theme consumers on the UI thread.
use super::{PaneApp, common, refraction};
use crate::pane::theme;
use luciddesk_core::PanelTheme;
use std::{
    cell::RefCell,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{KillTimer, SetTimer},
};

pub(super) const TIMER: usize = 0x004c_5205;

#[derive(Default)]
struct Palette {
    owner: HWND,
    dark: Option<bool>,
    requested: bool,
    reading: Option<Receiver<Option<bool>>>,
    stale: bool,
}

thread_local! {
    static PALETTE: RefCell<Palette> = RefCell::new(Palette::default());
}

impl Palette {
    fn start(&mut self) {
        self.requested = true;
        if self.owner.is_null() {
            return; // Startup can resolve dialog colors before the supervisor exists.
        }
        if self.reading.is_some() {
            self.stale = true;
            return;
        }
        // Only poll while a worker is outstanding. The worker never owns a
        // window handle and can safely finish after the supervisor is gone.
        if unsafe { SetTimer(self.owner, TIMER, 50, None) } != 0 {
            let (send, receive) = mpsc::sync_channel(1);
            self.reading = Some(receive);
            let previous = self.dark;
            let _ = std::thread::Builder::new()
                .name("wallpaper-theme".into())
                .spawn(move || {
                    let _ = send.send(refraction::primary_is_dark(previous).ok());
                });
        }
    }
}

pub(in crate::pane) fn wallpaper_dark() -> Option<bool> {
    PALETTE.with_borrow_mut(|p| {
        if !p.requested {
            p.start();
        }
        p.dark
    })
}

pub(super) fn attach(hwnd: HWND) {
    PALETTE.with_borrow_mut(|p| {
        p.owner = hwnd;
        if p.requested {
            p.start();
        }
    });
}

pub(super) fn detach(hwnd: HWND) {
    PALETTE.with_borrow_mut(|p| {
        if p.owner == hwnd {
            *p = Palette::default();
        }
    });
}

pub(super) fn desktop_changed(app: &PaneApp) {
    PALETTE.with_borrow_mut(|p| {
        if app.workspace.appearance_or_default().0 == PanelTheme::Wallpaper
            || app
                .workspace
                .panels()
                .iter()
                .any(|panel| panel.theme() == PanelTheme::Wallpaper)
        {
            p.start();
        } else {
            // A later switch back to Wallpaper must not reuse the previous image.
            *p = Palette {
                owner: p.owner,
                ..Palette::default()
            };
        }
    });
}

pub(super) fn complete(hwnd: HWND, app: &PaneApp) {
    // A nested message loop can own a pane model. Leave the result and timer
    // intact until every pane can adopt the new palette in the same dispatch.
    if app
        .views
        .iter()
        .any(|view| view.model.try_borrow_mut().is_err())
    {
        return;
    }
    let changed = PALETTE.with_borrow_mut(|p| {
        if p.owner != hwnd {
            return false;
        }
        let result = match p.reading.as_ref().map(Receiver::try_recv) {
            Some(Err(TryRecvError::Empty)) => return false,
            Some(Err(TryRecvError::Disconnected)) => None,
            Some(Ok(dark)) => dark,
            None => {
                unsafe {
                    KillTimer(hwnd, TIMER);
                }
                return false;
            }
        };
        unsafe {
            KillTimer(hwnd, TIMER);
        }
        p.reading = None;
        if std::mem::take(&mut p.stale) {
            p.start();
            return false;
        }
        std::mem::replace(&mut p.dark, result) != result
    });
    if !changed {
        return;
    }
    theme::refresh_wallpaper_dialogs();
    for view in &app.views {
        let mut model = view.model.borrow_mut();
        if model.theme == PanelTheme::Wallpaper {
            model.refresh_theme();
            drop(model);
            common::invalidate(view.window.hwnd());
        }
    }
    if let Some(window) = &app.settings {
        common::invalidate(window.hwnd());
    }
    app.refresh_panel_settings();
    app.invalidate_organizer();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::{create_view, runtime, test_support, tests::test_state};
    use luciddesk_core::{Backdrop, PanelId};
    use std::rc::Rc;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_TIMER};

    #[test]
    #[ignore = "Requires an accessible Windows wallpaper on the primary display"]
    fn current_wallpaper_resolves_without_a_glass_surface() {
        use std::time::{Duration, Instant};

        let _sta = test_support::apartment();
        let state = Rc::new(RefCell::new(test_state()));
        let supervisor = runtime::supervisor(&state).unwrap();
        let hwnd = supervisor.hwnd();
        assert_eq!(wallpaper_dark(), None);
        let deadline = Instant::now() + Duration::from_secs(10);
        while PALETTE.with_borrow(|p| p.reading.is_some()) {
            assert!(
                Instant::now() < deadline,
                "wallpaper sampling did not finish"
            );
            std::thread::sleep(Duration::from_millis(25));
            unsafe {
                SendMessageW(hwnd, WM_TIMER, TIMER, 0);
            }
        }
        let palette = theme::resolved(PanelTheme::Wallpaper);
        assert_ne!(palette, PanelTheme::System);
        eprintln!("Primary wallpaper resolved to {palette:?}");
    }

    #[test]
    fn wallpaper_result_refreshes_followers_only_and_discards_an_outdated_read() {
        let _sta = test_support::apartment();
        let state = Rc::new(RefCell::new(test_state()));
        let [one, two] = [1, 2].map(PanelId::new);
        {
            let mut app = state.borrow_mut();
            app.workspace
                .set_appearance(PanelTheme::Wallpaper, Backdrop::Acrylic);
            app.workspace
                .panel_mut(two)
                .unwrap()
                .set_theme(PanelTheme::Light);
        }
        create_view(&state, one).unwrap();
        create_view(&state, two).unwrap();
        assert_eq!(theme::resolved(PanelTheme::Wallpaper), PanelTheme::System);
        let supervisor = runtime::supervisor(&state).unwrap();
        let hwnd = supervisor.hwnd();
        let deliver = || unsafe { SendMessageW(hwnd, WM_TIMER, TIMER, 0) };
        let queue = |dark| {
            let (send, receive) = mpsc::channel();
            send.send(dark).unwrap();
            PALETTE.with_borrow_mut(|p| {
                assert_eq!(p.owner, hwnd);
                p.reading = Some(receive);
            });
        };
        let check = |expected| {
            let app = state.borrow();
            assert_eq!(app.views[0].model.borrow().dark, expected);
            assert!(!app.views[1].model.borrow().dark);
            assert_eq!(
                app.workspace.appearance_or_default().0,
                PanelTheme::Wallpaper
            );
        };
        queue(Some(true));
        let hold = state.borrow_mut();
        deliver();
        assert_eq!(wallpaper_dark(), None);
        drop(hold);
        deliver();
        check(true);
        assert_eq!(theme::resolved(PanelTheme::Wallpaper), PanelTheme::Dark);
        queue(Some(false));
        desktop_changed(&state.borrow());
        deliver();
        check(true);
        PALETTE.with_borrow(|p| assert!(p.reading.is_some() && !p.stale));
        queue(Some(false));
        deliver();
        check(false);
        assert_eq!(theme::resolved(PanelTheme::Wallpaper), PanelTheme::Light);
        queue(None);
        deliver();
        check(theme::is_dark(PanelTheme::System));
        assert_eq!(theme::resolved(PanelTheme::Wallpaper), PanelTheme::System);
        PALETTE.with_borrow(|p| assert!(p.reading.is_none()));

        // A wallpaper-driven panel may change while the app and its menus stay light.
        {
            let mut app = state.borrow_mut();
            app.workspace.set_panel_theme_override(Some(PanelTheme::Wallpaper));
            app.workspace.set_appearance(PanelTheme::Light, Backdrop::Acrylic);
            for view in &app.views {
                crate::pane::tabs::sync_panel(&app.workspace, view.id, &mut view.model.borrow_mut());
            }
        }
        for dark in [true, false] {
            queue(Some(dark));
            deliver();
            let app = state.borrow();
            let follower = app.views[0].model.borrow();
            assert_eq!(follower.dark, dark);
            assert_eq!(follower.app_theme, PanelTheme::Light);
            assert!(!app.views[1].model.borrow().dark);
        }
    }
}
