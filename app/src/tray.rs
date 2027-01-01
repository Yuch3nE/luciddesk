//! Notification-area entry, owned by the same UI thread as the panes.
use luciddesk_ui::control_style as icon;
use crate::app_icon::Icon;
use luciddesk_window::visibility::HiddenWindow;
use std::{ptr::null_mut, rc::Rc};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Shell::*, WindowsAndMessaging::*},
};

const CALLBACK: u32 = WM_APP + 80;
const DISPATCH: u32 = WM_APP + 81;
const ICON_ID: u32 = 1;
// Shell headers define this macro as NIN_SELECT | NINF_KEY.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

#[derive(Clone, Copy)]
pub enum Action {
    ReconnectDesktop,
    Update,
    Settings,
    Search,
    Organize,
    Refresh,
    Show,
    New,
    NewFolder,
    Exit,
}

pub struct MenuState {
    pub theme: luciddesk_core::PanelTheme,
    pub backdrop: luciddesk_core::Backdrop,
    pub search_enabled: bool,
    pub show_shortcut: Option<String>,
    pub desktop_disconnected: bool,
    pub panels_hidden: bool,
    pub available_update: Option<String>,
}

pub struct Tray {
    window: HiddenWindow,
    _icon: Rc<Icon>,
}
impl Tray {
    pub fn new(
        mut appearance: impl FnMut() -> MenuState + 'static,
        mut action: impl FnMut(Action, HWND) + 'static,
    ) -> Result<Self, String> {
        let icon = Rc::new(make_icon()?);
        let callback_icon = Rc::clone(&icon);
        let recreated = unsafe { RegisterWindowMessageW(windows_sys::w!("TaskbarCreated")) };
        if recreated == 0 {
            return Err(crate::i18n::text("ui-could-not-register-tray-recovery-message").into());
        }
        let mut pending = None;
        // The installers find this top-level window by its class and title.
        let window = HiddenWindow::create(
            "LucidDesk Tray",
            (1, 1),
            WS_POPUP,
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            null_mut(),
            move |hwnd, message, wp, lp| {
                if message == WM_CLOSE {
                    action(Action::Exit, hwnd);
                    return Some(0);
                }
                if message == crate::i18n::CHANGED {
                    unsafe {
                        Shell_NotifyIconW(NIM_MODIFY, &data(hwnd, callback_icon.0));
                    }
                    return Some(0);
                }
                if message == recreated {
                    // Explorer discards all notification icons when rebuilding
                    // its taskbar. This re-adds ours without restarting Explorer.
                    let _ = add(hwnd, callback_icon.0);
                    return Some(0);
                }
                if message == DISPATCH {
                    if let Some((event, anchor)) = pending.take() {
                        match event {
                            NIN_SELECT | NIN_KEYSELECT => action(Action::Show, hwnd),
                            WM_CONTEXTMENU => {
                                // Read fresh settings after the synchronous Shell
                                // callback has returned, before pumping menu messages.
                                let state = appearance();
                                if let Some(command) = menu(hwnd, anchor, &state) {
                                    action(command, hwnd);
                                }
                            }
                            _ => {}
                        }
                    }
                    return Some(0);
                }
                if message != CALLBACK {
                    return None;
                }
                if ((lp as u32) >> 16) != ICON_ID {
                    return Some(0);
                }
                let event = lp as u32 & 0xffff;
                // Explorer can send callbacks during FilterSession's synchronous
                // IPC, while PaneApp is borrowed. Never run actions or pump a
                // modal menu on that stack. Coalesce callbacks until dispatch.
                if matches!(event, NIN_SELECT | NIN_KEYSELECT | WM_CONTEXTMENU)
                    && pending.is_none()
                    && unsafe { PostMessageW(hwnd, DISPATCH, 0, 0) } != 0
                {
                    pending = Some((event, wp));
                }
                Some(0)
            },
        )
        .map_err(|e| e.to_string())?;
        add(window.hwnd(), icon.0)?;
        Ok(Self {
            window,
            _icon: icon,
        })
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data(self.window.hwnd(), self._icon.0));
        }
    }
}

fn data(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: CALLBACK,
        hIcon: icon,
        ..Default::default()
    };
    for (slot, ch) in data
        .szTip
        .iter_mut()
        .zip(crate::i18n::text("ui-luciddesk-desktop-organization").encode_utf16())
    {
        *slot = ch;
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    data
}
fn add(hwnd: HWND, icon: HICON) -> Result<(), String> {
    let data = data(hwnd, icon);
    unsafe {
        if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
            return Err(crate::i18n::text("ui-could-not-add-luciddesk-tray-icon").into());
        }
        if Shell_NotifyIconW(NIM_SETVERSION, &data) == 0 {
            Shell_NotifyIconW(NIM_DELETE, &data);
            return Err(crate::i18n::text("ui-could-not-initialize-tray-interaction").into());
        }
    }
    Ok(())
}

fn menu(hwnd: HWND, anchor: usize, state: &MenuState) -> Option<Action> {
    use crate::pane::menu::show_tray_entries;
    use windows_sys::Win32::Foundation::POINT;

    // Version 4 packs signed screen coordinates in wParam.
    let mut position = POINT {
        x: i32::from(anchor as u16 as i16),
        y: i32::from((anchor >> 16) as u16 as i16),
    };
    unsafe {
        if position.x == -1 && position.y == -1 {
            let id = NOTIFYICONIDENTIFIER {
                cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: hwnd,
                uID: ICON_ID,
                ..Default::default()
            };
            let mut rect = windows_sys::Win32::Foundation::RECT::default();
            if Shell_NotifyIconGetRect(&id, &raw mut rect) >= 0 {
                position.x = rect.left + (rect.right - rect.left) / 2;
                position.y = rect.top;
            } else {
                GetCursorPos(&raw mut position);
            }
        }
        // Keep the tray command's source monitor even for keyboard invocation
        // or if the cursor moves before the command opens its window.
        SetWindowPos(
            hwnd,
            null_mut(),
            position.x,
            position.y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        SetForegroundWindow(hwnd);
    }
    let command = show_tray_entries(
        hwnd,
        position,
        state.theme,
        state.backdrop,
        menu_entries(state),
    );
    unsafe {
        PostMessageW(hwnd, WM_NULL, 0, 0);
        // A selected command may need the foreground (notably Show). Return
        // focus to Explorer only when dismissing the menu without a command.
        if command == 0 {
            Shell_NotifyIconW(NIM_SETFOCUS, &data(hwnd, null_mut()));
        }
    }
    menu_action(command)
}

fn menu_action(command: i32) -> Option<Action> {
    match command {
        1 => Some(Action::Show),
        2 => Some(Action::New),
        3 => Some(Action::Exit),
        4 => Some(Action::Settings),
        5 => Some(Action::NewFolder),
        6 => Some(Action::Search),
        7 => Some(Action::Refresh),
        9 => Some(Action::Organize),
        10 => Some(Action::ReconnectDesktop),
        11 => Some(Action::Update),
        _ => None,
    }
}

fn menu_entries(state: &MenuState) -> Vec<crate::pane::menu::Entry> {
    use crate::pane::menu::entry;
    use std::borrow::Cow;

    let shortcut: Cow<'static, str> = match state.show_shortcut.as_deref() {
        Some(value) if !value.is_empty() => Cow::Owned(value.replace(" + ", "+")),
        _ => Cow::Borrowed(""),
    };
    let mut rows = Vec::new();
    if state.desktop_disconnected {
        rows.push(entry(
            10,
            crate::i18n::text("tray-desktop-disconnected"),
            icon::WARNING,
            "",
        ));
        rows.push(entry(0, "", "", ""));
    }
    let (show_label, show_icon) = if state.panels_hidden {
        (crate::i18n::text("tray-show-hidden-panels"), icon::PREVIEW_ICON)
    } else {
        (crate::i18n::text("ui-show-panels"), icon::SHOW_PANELS_ICON)
    };
    rows.push(entry(1, show_label, show_icon, shortcut));
    if state.search_enabled {
        rows.push(entry(6, crate::i18n::text("tray-search"), icon::SEARCH_ICON, ""));
    }
    rows.extend([
        entry(9, crate::i18n::text("classification-run"), icon::RULES_ICON, ""),
        entry(7, crate::i18n::text("tray-refresh-all"), icon::REFRESH_ICON, ""),
        entry(0, "", "", ""),
        entry(2, crate::i18n::text("ui-new-group-panel"), icon::ADD_ICON, ""),
        entry(5, crate::i18n::text("ui-new-folder-panel"), icon::NEW_FOLDER_ICON, ""),
        entry(0, "", "", ""),
    ]);
    if let Some(version) = state
        .available_update
        .as_deref()
        .map(|value| value.trim().trim_start_matches(['v', 'V']))
        .filter(|value| !value.is_empty())
    {
        rows.push(entry(
            11,
            crate::i18n::format("tray-update-available", &[("version", version.to_owned())]),
            icon::DOWNLOAD_ICON,
            "",
        ));
    }
    rows.extend([
        entry(4, crate::i18n::text("ui-settings"), icon::SETTINGS_ICON, ""),
        entry(0, "", "", ""),
        entry(3, crate::i18n::text("ui-exit-luciddesk"), icon::EXIT_ICON, ""),
    ]);
    rows
}

fn make_icon() -> Result<Icon, String> {
    crate::app_icon::load(unsafe { GetSystemMetrics(SM_CXSMICON) }, unsafe {
        GetSystemMetrics(SM_CYSMICON)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn test_state() -> MenuState {
        MenuState {
            theme: luciddesk_core::PanelTheme::System,
            backdrop: luciddesk_core::Backdrop::Mica,
            search_enabled: false,
            show_shortcut: None,
            desktop_disconnected: false,
            panels_hidden: false,
            available_update: None,
        }
    }

    #[test]
    #[ignore = "Requires the interactive Windows notification area; run alone with --ignored"]
    fn native_close_requests_normal_exit_without_destroying_tray_early() {
        let exits = Rc::new(Cell::new(0));
        let observed = Rc::clone(&exits);
        let tray = Tray::new(
            test_state,
            move |action, _| {
                if matches!(action, Action::Exit) {
                    observed.set(observed.get() + 1);
                }
            },
        )
        .unwrap();
        let hwnd = tray.window.hwnd();
        unsafe {
            assert_eq!(
                FindWindowW(
                    windows_sys::w!("LucidDesk.HiddenWindow"),
                    windows_sys::w!("LucidDesk Tray"),
                ),
                hwnd
            );
            assert_eq!(IsWindowVisible(hwnd), 0);
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        assert_eq!(exits.get(), 1);
        assert_ne!(
            unsafe { IsWindow(hwnd) },
            0,
            "Tray stays alive until normal application teardown"
        );
    }

    #[test]
    fn common_actions_follow_search_setting_and_exit_is_separate() {
        for enabled in [false, true] {
            let mut state = test_state();
            state.search_enabled = enabled;
            state.show_shortcut = Some("Ctrl + Shift + D".into());
            let rows = menu_entries(&state);
            assert!(rows.iter().any(|row| row.id == 9));
            assert!(matches!(menu_action(9), Some(Action::Organize)));
            assert!(menu_action(8).is_none());
            assert_eq!(rows[0].id, 1);
            assert_eq!(rows[0].trailing.as_ref(), "Ctrl+Shift+D");
            assert_eq!(
                rows.iter().filter(|r| r.id == 6).count(),
                usize::from(enabled)
            );
            for id in [1, 2, 3, 4, 5, 7, 9] {
                assert_eq!(rows.iter().filter(|r| r.id == id).count(), 1);
            }
            for id in [8, 10, 11] {
                assert!(!rows.iter().any(|r| r.id == id));
            }
            assert_eq!(rows.last().unwrap().id, 3);
            assert_eq!(rows[rows.len() - 2].id, 0);
            let icons: Vec<&str> = rows
                .iter()
                .filter(|row| row.id != 0)
                .map(|row| row.icon)
                .collect();
            let unique: std::collections::BTreeSet<&str> = icons.iter().copied().collect();
            assert_eq!(unique.len(), icons.len(), "tray menu icons must be distinct");
        }
        let without_shortcut = menu_entries(&test_state());
        assert!(without_shortcut[0].trailing.is_empty());
    }

    #[test]
    fn conditional_statuses_appear_only_when_active_with_distinct_icons() {
        let mut state = test_state();
        state.search_enabled = true;
        state.desktop_disconnected = true;
        state.panels_hidden = true;
        state.available_update = Some("v0.29.0".into());

        let rows = menu_entries(&state);
        assert_eq!(rows[0].id, 10);
        assert_eq!(rows[1].id, 0);
        assert_eq!(rows[2].id, 1);
        assert_eq!(rows[2].label, crate::i18n::text("tray-show-hidden-panels"));
        assert!(matches!(menu_action(10), Some(Action::ReconnectDesktop)));
        assert!(matches!(menu_action(11), Some(Action::Update)));
        let update = rows.iter().find(|row| row.id == 11).unwrap();
        assert!(update.label.contains("v0.29.0"));
        assert!(!update.label.contains("vv0.29.0"));
        assert!(!rows.windows(2).any(|pair| pair[0].id == 0 && pair[1].id == 0));

        let icons: Vec<&str> = rows
            .iter()
            .filter(|row| row.id != 0)
            .map(|row| row.icon)
            .collect();
        let unique: std::collections::BTreeSet<&str> = icons.iter().copied().collect();
        assert_eq!(unique.len(), icons.len(), "tray menu icons must be distinct");
    }

    #[test]
    #[ignore = "Requires the interactive Windows notification area; run with --ignored"]
    fn tray_registers_handles_keyboard_selection_readds_and_removes() {
        let calls = Rc::new(Cell::new(0));
        let observed = Rc::clone(&calls);
        let tray = Tray::new(
            test_state,
            move |action, _| {
                if matches!(action, Action::Show) {
                    observed.set(observed.get() + 1);
                }
            },
        )
        .unwrap();
        let hwnd = tray.window.hwnd();
        let id = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            ..Default::default()
        };
        let mut rect = windows_sys::Win32::Foundation::RECT::default();
        unsafe {
            assert!(Shell_NotifyIconGetRect(&id, &raw mut rect) >= 0);
            SendMessageW(
                hwnd,
                CALLBACK,
                0,
                ((ICON_ID << 16) | NIN_KEYSELECT) as isize,
            );
            assert_eq!(
                calls.get(),
                0,
                "Shell callbacks must defer application work"
            );
            dispatch_pending(hwnd);
            assert_eq!(calls.get(), 1);
            SendMessageW(hwnd, CALLBACK, 0, ((2 << 16) | NIN_SELECT) as isize);
            assert_eq!(calls.get(), 1, "Another icon's callback must be ignored");
            Shell_NotifyIconW(NIM_DELETE, &data(hwnd, tray._icon.0));
            let recreated = RegisterWindowMessageW(windows_sys::w!("TaskbarCreated"));
            SendMessageW(hwnd, recreated, 0, 0);
            assert!(Shell_NotifyIconGetRect(&id, &raw mut rect) >= 0);
        }
        drop(tray);
        assert!(unsafe { Shell_NotifyIconGetRect(&id, &raw mut rect) } < 0);
    }

    fn dispatch_pending(hwnd: HWND) {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&raw mut message, hwnd, DISPATCH, DISPATCH, PM_REMOVE) != 0 {
                DispatchMessageW(&raw const message);
            }
        }
    }

    #[test]
    #[ignore = "Requires the interactive Windows notification area; run with --ignored"]
    fn sent_clicks_defer_until_state_is_released_and_coalesce() {
        let state = Rc::new(std::cell::RefCell::new(0));
        let observed = Rc::clone(&state);
        let tray = Tray::new(
            test_state,
            move |_, _| *observed.borrow_mut() += 1,
        )
        .unwrap();
        let hwnd = tray.window.hwnd();
        for _ in 0..10 {
            // Model a Shell callback delivered while synchronous Hook IPC
            // has the application's state borrowed on the same UI thread.
            let borrowed = state.borrow_mut();
            for event in [NIN_SELECT, NIN_KEYSELECT, NIN_SELECT, NIN_KEYSELECT] {
                unsafe {
                    SendMessageW(hwnd, CALLBACK, 0, ((ICON_ID << 16) | event) as isize);
                }
            }
            drop(borrowed);
            dispatch_pending(hwnd);
        }
        assert_eq!(*state.borrow(), 10);
    }
}
