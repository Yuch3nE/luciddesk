//! Common right-click routing for panes and search results. Non-default Shell
//! handlers live in the menu host. The pane owns the Windows 11 flyout.
use luciddesk_window::control_style as icon;
use super::interface_flags::COMPACT_MENU;
use super::menu::{ActionBar, ActionButton, Anchor, Entry, FlyoutMaterial};
use luciddesk_core::{PanelTheme, ShellIdentity};
use luciddesk_shell::{
    ItemMenuAction, ModernContextMenu, ModernMenuItem, ModernMenuOptions, QuickActionKind,
};
use std::{
    cell::{Cell, RefCell},
    sync::Once,
};
use windows_sys::Win32::Foundation::HWND;

pub(super) mod press;
mod session;
pub(crate) use session::run_menu_host;
pub(super) use session::{prewarm_host, run_folder};

type MenuAction = Box<dyn FnOnce()>;

#[derive(Default)]
struct MenuQueue {
    running: bool,
    pending: Option<MenuAction>,
}

thread_local! {
    static MENUS: RefCell<MenuQueue> = RefCell::new(MenuQueue::default());
    static SETTLING_ITEMS: Cell<bool> = const { Cell::new(false) };
    static ITEM_MENU_OWNER: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
}

/// Read the owning input queue before deferred dispatch or a trip to the host.
pub(super) fn extended_requested() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
    unsafe { GetKeyState(i32::from(VK_SHIFT)) < 0 }
}

/// The host may have expired when the user switches menu mode. Its worker
/// already coalesces startup calls. Only in-process metadata is once per run.
pub(super) fn prewarm_if_enabled() {
    static COMPACT: Once = Once::new();
    session::prewarm_host();
    if !COMPACT_MENU.get() {
        return;
    }
    COMPACT.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("menu-prewarm".into())
            .spawn(|| {
                let Ok(_sta) = luciddesk_shell::ShellApartment::initialize_sta() else {
                    return;
                };
                super::win11_svg::prewarm();
                let _ = ModernContextMenu::prewarm();
            });
    });
}

/// Leave the window procedure before a popup can pump messages back into it.
pub(super) fn defer(action: impl FnOnce() + 'static) {
    if let Err(error) = super::window::try_defer_action(move || dispatch(action)) {
        crate::error_report::with_cause(0, "shell.menu.schedule", crate::i18n::text("error-operation-title"),
            &crate::error_report::open_failed(crate::i18n::text("ui-context-menu")), &error);
    }
}

/// Native and composition menu loops pump pane messages. Serialize deferred
/// requests so the latest right-click runs cleanly after the active menu closes.
fn dispatch(action: impl FnOnce() + 'static) {
    session::dismiss_native();
    let mut action: Option<MenuAction> = Some(Box::new(action));
    let replaced = MENUS.with(|menus| {
        let mut menus = menus.borrow_mut();
        if menus.running {
            std::mem::replace(&mut menus.pending, action.take())
        } else {
            menus.running = true;
            None
        }
    });
    drop(replaced);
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

// The view owns the verb. Fold it in place once for both the SVG and its
// fallback glyph. The command table retains the original Shell spelling.
fn verb_icons(mut verb: String) -> (&'static str, Option<&'static str>) {
    verb.make_ascii_lowercase();
    match verb.as_str() {
        "open" | "explore" => (icon::OPEN_ICON, None),
        "edit" => (icon::EDIT_ICON, None),
        "windows.sendtomyphone" | "sendtomyphone" => {
            (icon::SEND_TO_PHONE_ICON, Some("windows.sendtomyphone.svg"))
        }
        "windows.share" | "share" => (icon::SHARE_ICON, Some("Windows.ModernShare.svg")),
        "runas" => (icon::SHIELD_ICON, Some("RunAsAdmin.svg")),
        "openas" => (icon::OPEN_WITH_ICON, Some("windows.openwith.svg")),
        "opencontaining" | "openlocation" | "findtarget" | "openfilelocation" => {
            (icon::OPEN_LOCATION_ICON, Some("windows.shortcut.opencontaining.svg"))
        }
        "opennewwindow" => (icon::EXTERNAL_LINK, Some("windows.opennewwindow.svg")),
        "pintostartscreen" => (icon::PIN_ICON, Some("PinToStartScreen.svg")),
        "unpinfromstartscreen" => ("", Some("windows.unpinfromstartscreen.svg")),
        "pintohome" => (icon::PIN_ICON, Some("windows.pintohome.svg")),
        "unpinfromhome" => ("", Some("windows.unpinfromhome.svg")),
        "windows.pintohomefile"
        | "pintohomefile"
        | "unpinfromhomefile"
        | "windows.addtofavorites"
        | "addtofavorites" => (icon::FAVORITE_ICON, Some("windows.pintohomefile.svg")),
        "windows.compressto" | "compress" | "windows.compressedfolder.compressto" => {
            (icon::ZIP_ICON, Some("Windows.Zip.Action.svg"))
        }
        "extract" | "windows.compressedfolder.extractall" => {
            (icon::ZIP_ICON, Some("windows.compressedfile.extract.svg"))
        }
        "copyaspath" | "windows.copyaspath" => (icon::COPY_PATH_ICON, Some("windows.copyaspath.svg")),
        "properties" => (icon::PROPERTIES_ICON, Some("windows.properties.svg")),
        "print" => (icon::PRINT_ICON, Some("print.svg")),
        "mount" => ("", Some("windows.mount.svg")),
        "eject" => ("", Some("windows.eject.svg")),
        "empty" => (icon::DELETE, Some("windows.recyclebin.empty.svg")),
        "showmoreoptions" => MORE_ICONS,
        _ => ("", None),
    }
}

const MORE_ICONS: (&str, Option<&str>) = (icon::EXTERNAL_LINK, Some("expandtoclassic.svg"));

fn convert_item(item: ModernMenuItem) -> Entry {
    match item {
        ModernMenuItem::Separator => super::menu::entry(0, "", "", ""),
        ModernMenuItem::Command {
            id,
            label,
            enabled,
            is_default,
            checked,
            icon,
            canonical_verb,
            trailing,
            children,
        } => {
            let (fallback, svg) = verb_icons(canonical_verb.unwrap_or_default());
            let svg_icon = svg.filter(|name| super::win11_svg::has_svg(name));
            // Prefer a native two-tone SVG, otherwise move the Shell pixels directly.
            let bitmap = icon.filter(|_| svg_icon.is_none());
            let glyph = if bitmap.is_some() {
                ""
            } else if checked {
                icon::CHECK_MARK
            } else {
                fallback
            };
            let mut row = super::menu::entry(id.cast_signed(), label, glyph, trailing);
            row.enabled = enabled;
            row.svg_icon = svg_icon;
            row.bitmap = bitmap;
            row.bold = is_default;
            row.children = children.into_iter().map(convert_item).collect();
            row
        }
    }
}

fn build_action_bar(
    actions: impl IntoIterator<Item = luciddesk_shell::QuickAction>,
) -> Option<ActionBar> {
    let buttons: Vec<_> = actions
        .into_iter()
        .map(|action| {
            let (icon, svg) = match action.kind {
                QuickActionKind::Cut => (icon::CUT_ICON, "windows.cut.svg"),
                QuickActionKind::Copy => (icon::COPY_ICON, "windows.copy.svg"),
                QuickActionKind::Rename => (icon::RENAME_ICON, "windows.rename.svg"),
                QuickActionKind::Share => (icon::SHARE_ICON, "Windows.ModernShare.svg"),
                QuickActionKind::Delete => (icon::DELETE, "windows.recycle.svg"),
            };
            ActionButton {
                id: action.id.cast_signed(),
                enabled: action.enabled,
                icon,
                svg_icon: Some(svg),
                shortcut: action.shortcut(),
                label: action.label.into(),
            }
        })
        .collect();
    (!buttons.is_empty()).then_some(ActionBar {
        buttons,
        bottom: false,
    })
}

// The flyout and menu host both take foreground focus. Keep the owner's selected
// rows visually active through focus changes and the handoff to the classic menu.
struct ItemMenuHighlight<'a> {
    owner: &'a super::window::MenuOwner,
    previous: HWND,
}

impl<'a> ItemMenuHighlight<'a> {
    fn begin(owner: &'a super::window::MenuOwner) -> Self {
        Self {
            owner,
            previous: ITEM_MENU_OWNER.replace(owner.hwnd()),
        }
    }
}

impl Drop for ItemMenuHighlight<'_> {
    fn drop(&mut self) {
        ITEM_MENU_OWNER.set(self.previous);
        if self.owner.is_current() {
            super::window::common::invalidate(self.owner.hwnd());
        }
    }
}

pub(super) fn owns_item_menu(hwnd: HWND) -> bool {
    !hwnd.is_null() && ITEM_MENU_OWNER.get() == hwnd
}

pub(super) fn animate_item_highlights() -> bool {
    !SETTLING_ITEMS.get()
}

// The native menu loop can suspend animation ticks. Paint the final hover and
// selection now, restoring normal motion before either menu starts pumping messages.
pub(super) fn with_settled_item_highlights<T>(paint: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            SETTLING_ITEMS.set(self.0);
        }
    }
    let _restore = Restore(SETTLING_ITEMS.replace(true));
    paint()
}

fn menu_options(allow_rename: bool) -> ModernMenuOptions<'static> {
    ModernMenuOptions {
        cut_label: crate::i18n::text("ui-cut"),
        copy_label: crate::i18n::text("ui-copy"),
        rename_label: crate::i18n::text("ui-rename-panel"),
        share_label: crate::i18n::text("ui-share"),
        delete_label: crate::i18n::text("ui-delete-8907"),
        open_location_label: crate::i18n::text("ui-open-file-location"),
        copy_as_path_label: crate::i18n::text("ui-copy-as-path"),
        show_more_options_label: crate::i18n::text("ui-show-more-options"),
        allow_rename,
        include_open_location: true,
        include_copy_as_path: true,
    }
}

/// Both button-down prediction and the actual request must use the same
/// routing rules. A cross-folder selection always uses the batch commands.
fn item_kind(
    items: &[ShellIdentity],
    allow_rename: bool,
    extended: bool,
    theme: PanelTheme,
) -> session::MenuKind<'static> {
    let batch = luciddesk_shell::selection_spans_folders(items);
    if COMPACT_MENU.get() && !extended && !batch {
        session::MenuKind::Compact(menu_options(allow_rename))
    } else {
        classic_kind(allow_rename, extended, batch, theme)
    }
}

fn classic_kind(
    allow_rename: bool,
    extended: bool,
    batch: bool,
    theme: PanelTheme,
) -> session::MenuKind<'static> {
    session::MenuKind::Classic(luciddesk_shell::ClassicMenuOptions {
        theme: super::theme::resolved(theme),
        open_location_label: crate::i18n::text("ui-open-file-location"),
        allow_rename,
        extended,
        batch: batch.then(|| luciddesk_shell::BatchMenuLabels {
            cut: crate::i18n::text("ui-cut"),
            copy: crate::i18n::text("ui-copy"),
            delete: crate::i18n::text("ui-delete-8907"),
        }),
    })
}

/// Snapshot pane data before entering a message loop. Never keep a model
/// borrow across the flyout, an extension call or the native popup.
pub(super) struct ItemMenu<'a> {
    pub owner: &'a super::window::MenuOwner,
    pub anchor: Anchor,
    pub items: &'a [ShellIdentity],
    pub theme: PanelTheme,
    pub backdrop: FlyoutMaterial,
    pub allow_rename: bool,
    pub extended: bool,
}

impl ItemMenu<'_> {
    pub(super) fn show(
        &self,
        prepared: Option<press::Prepared>,
        selection_is_current: impl Fn() -> bool,
    ) -> ItemMenuAction {
        let current = || self.owner.is_current() && selection_is_current();
        if self.items.is_empty() || !current() {
            return ItemMenuAction::None;
        }
        let _highlight = ItemMenuHighlight::begin(self.owner);
        let kind = item_kind(self.items, self.allow_rename, self.extended, self.theme);
        let mut action = self.open(kind, prepared, &current);
        if action == ItemMenuAction::ShowMoreOptions && current() {
            // The flyout has closed. Sample Shift again for the new gesture.
            action = self.open(
                classic_kind(self.allow_rename, extended_requested(), false, self.theme),
                None,
                &current,
            );
        }
        match action {
            ItemMenuAction::ShowMoreOptions => ItemMenuAction::None,
            ItemMenuAction::Rename if !self.allow_rename || !current() => ItemMenuAction::None,
            _ => action,
        }
    }

    fn open(
        &self,
        kind: session::MenuKind<'static>,
        prepared: Option<press::Prepared>,
        current: &impl Fn() -> bool,
    ) -> ItemMenuAction {
        let owner = self.owner.hwnd();
        let classic = matches!(kind, session::MenuKind::Classic(_));
        super::window::common::invalidate(owner);
        if classic {
            with_settled_item_highlights(|| unsafe {
                windows_sys::Win32::Graphics::Gdi::UpdateWindow(owner);
            });
        }
        luciddesk_shell::clear_file_menu_busy_cursor();
        let result = session::run_items(self, kind, prepared, current);
        // Detaching the temporary owner may restore the worker's wait cursor.
        if classic {
            luciddesk_shell::clear_file_menu_busy_cursor();
        }
        result.unwrap_or_else(|error| {
            let area = if classic {
                "shell.menu.classic"
            } else {
                "shell.menu"
            };
            crate::error_report::error_in(0, area, &error);
            ItemMenuAction::None
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[test]
    fn classic_file_theme_survives_prediction_handoff_and_host_serialization() {
        let items = [
            ShellIdentity::from_path(r"C:\One\a.txt"),
            ShellIdentity::from_path(r"C:\Two\b.txt"),
        ];
        for theme in [PanelTheme::System, PanelTheme::Light, PanelTheme::Dark, PanelTheme::Wallpaper] {
            for kind in [
                item_kind(&items[..1], true, true, theme),
                item_kind(&items, false, false, theme),
                classic_kind(false, false, false, theme),
            ] {
                let message = serde_json::to_value(kind).unwrap();
                let received = session::MenuKind::deserialize(&message).unwrap();
                let session::MenuKind::Classic(options) = received else {
                    panic!("expected the classic host menu");
                };
                assert_eq!(options.theme, crate::pane::theme::resolved(theme));
                assert_ne!(options.theme, PanelTheme::Wallpaper);
                assert!(kind == received);
            }
        }
        // Prepared::matches compares the full kind, including the saved theme.
        assert!(
            item_kind(&items, false, false, PanelTheme::Light)
                != item_kind(&items, false, false, PanelTheme::Dark)
        );
    }
}
