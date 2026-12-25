//! Windows 11-style Fluent 2 menus. Isolate non-default Shell handlers in a menu host.
use super::menu::{ActionBar, ActionButton, Anchor, BitmapIcon, Entry, FlyoutMaterial};
use luciddesk_core::{PanelTheme, ShellIdentity};
use luciddesk_shell::{
    ModernContextMenu, ModernMenuAction, ModernMenuItem, ModernMenuOptions, QuickActionKind,
};
use std::{borrow::Cow, cell::{Cell, RefCell}, sync::{Arc, Once}};
use windows_sys::Win32::Foundation::{HWND, POINT};

pub(super) mod press;
mod session;
pub(crate) use session::run_menu_host;
pub(super) use session::run_folder;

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

pub(super) fn use_compact() -> bool {
    super::interface_flags::COMPACT_MENU.get()
}

/// Never wait for Shell extensions on startup or gate a real click on this job.
/// Disabled menus must not consume the one opportunity to warm up on enable.
pub(super) fn prewarm_if_enabled() {
    static STARTED: Once = Once::new();
    if !use_compact() {
        return;
    }
    STARTED.call_once(|| {
        session::prewarm_host();
        let _ = std::thread::Builder::new()
            .name("menu-prewarm".into())
            .spawn(|| {
                let Ok(_sta) = luciddesk_shell::ShellApartment::initialize_sta() else { return };
                let started = std::time::Instant::now();
                super::win11_svg::prewarm();
                let result = ModernContextMenu::prewarm();
                luciddesk_diagnostics::emit!(
                    luciddesk_diagnostics::Level::Debug, "shell.menu",
                    "prewarm success={} elapsed_ms={}", result.is_ok(), started.elapsed().as_millis(),
                );
            });
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ModernOutcome {
    Finished { rename: bool, deleted: bool },
    ShowMoreOptions,
}

/// Native and composition menu loops pump pane messages. Serialize deferred
/// requests so the latest right-click runs cleanly after the active menu closes.
pub(super) fn dispatch(action: impl FnOnce() + 'static) {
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

fn quick_action_glyph(kind: QuickActionKind) -> &'static str {
    match kind {
        QuickActionKind::Cut => "\u{e8c6}",
        QuickActionKind::Copy => "\u{e8c8}",
        QuickActionKind::Rename => "\u{e8ac}",
        QuickActionKind::Share => "\u{e72d}",
        QuickActionKind::Delete => "\u{e74d}",
    }
}

fn quick_action_svg(kind: QuickActionKind) -> &'static str {
    match kind {
        QuickActionKind::Cut => "windows.cut.svg",
        QuickActionKind::Copy => "windows.copy.svg",
        QuickActionKind::Rename => "windows.rename.svg",
        QuickActionKind::Share => "Windows.ModernShare.svg",
        QuickActionKind::Delete => "windows.recycle.svg",
    }
}

fn verb_svg_icon(verb: Option<&str>) -> Option<&'static str> {
    let verb = verb?;
    if verb.eq_ignore_ascii_case("Windows.SendToMyPhone")
        || verb.eq_ignore_ascii_case("sendtomyphone")
    {
        Some("windows.sendtomyphone.svg")
    } else if verb.eq_ignore_ascii_case("Windows.Share") || verb.eq_ignore_ascii_case("share") {
        Some("Windows.ModernShare.svg")
    } else if verb.eq_ignore_ascii_case("runas") {
        Some("RunAsAdmin.svg")
    } else if verb.eq_ignore_ascii_case("openas") {
        Some("windows.openwith.svg")
    } else if verb.eq_ignore_ascii_case("opencontaining")
        || verb.eq_ignore_ascii_case("openlocation")
        || verb.eq_ignore_ascii_case("findtarget")
        || verb.eq_ignore_ascii_case("openfilelocation")
    {
        Some("windows.shortcut.opencontaining.svg")
    } else if verb.eq_ignore_ascii_case("opennewwindow") {
        Some("windows.opennewwindow.svg")
    } else if verb.eq_ignore_ascii_case("pintostartscreen") {
        Some("PinToStartScreen.svg")
    } else if verb.eq_ignore_ascii_case("unpinfromstartscreen") {
        Some("windows.unpinfromstartscreen.svg")
    } else if verb.eq_ignore_ascii_case("pintohome") {
        Some("windows.pintohome.svg")
    } else if verb.eq_ignore_ascii_case("unpinfromhome") {
        Some("windows.unpinfromhome.svg")
    } else if verb.eq_ignore_ascii_case("Windows.PinToHomeFile")
        || verb.eq_ignore_ascii_case("pintohomefile")
        || verb.eq_ignore_ascii_case("unpinfromhomefile")
        || verb.eq_ignore_ascii_case("Windows.AddToFavorites")
        || verb.eq_ignore_ascii_case("addtofavorites")
    {
        Some("windows.pintohomefile.svg")
    } else if verb.eq_ignore_ascii_case("Windows.CompressTo")
        || verb.eq_ignore_ascii_case("compress")
        || verb.eq_ignore_ascii_case("Windows.CompressedFolder.CompressTo")
    {
        Some("Windows.Zip.Action.svg")
    } else if verb.eq_ignore_ascii_case("extract")
        || verb.eq_ignore_ascii_case("Windows.CompressedFolder.ExtractAll")
    {
        Some("windows.compressedfile.extract.svg")
    } else if verb.eq_ignore_ascii_case("copyaspath")
        || verb.eq_ignore_ascii_case("Windows.CopyAsPath")
    {
        Some("windows.copyaspath.svg")
    } else if verb.eq_ignore_ascii_case("properties") {
        Some("windows.properties.svg")
    } else if verb.eq_ignore_ascii_case("print") {
        Some("print.svg")
    } else if verb.eq_ignore_ascii_case("mount") {
        Some("windows.mount.svg")
    } else if verb.eq_ignore_ascii_case("eject") {
        Some("windows.eject.svg")
    } else if verb.eq_ignore_ascii_case("empty") {
        Some("windows.recyclebin.empty.svg")
    } else if verb.eq_ignore_ascii_case("showmoreoptions") {
        Some("expandtoclassic.svg")
    } else {
        None
    }
}

fn verb_fallback_glyph(verb: Option<&str>) -> &'static str {
    let Some(verb) = verb else {
        return "";
    };
    if verb.eq_ignore_ascii_case("open") || verb.eq_ignore_ascii_case("explore") {
        "\u{e8e5}"
    } else if verb.eq_ignore_ascii_case("Windows.SendToMyPhone")
        || verb.eq_ignore_ascii_case("sendtomyphone")
    {
        "\u{e8ea}"
    } else if verb.eq_ignore_ascii_case("Windows.Share") || verb.eq_ignore_ascii_case("share") {
        "\u{e72d}"
    } else if verb.eq_ignore_ascii_case("runas") {
        "\u{ea18}"
    } else if verb.eq_ignore_ascii_case("opencontaining")
        || verb.eq_ignore_ascii_case("openlocation")
        || verb.eq_ignore_ascii_case("findtarget")
        || verb.eq_ignore_ascii_case("openfilelocation")
    {
        "\u{ed25}"
    } else if verb.eq_ignore_ascii_case("opennewwindow") {
        "\u{e8a7}"
    } else if verb.eq_ignore_ascii_case("openas") {
        "\u{e7ac}"
    } else if verb.eq_ignore_ascii_case("edit") {
        "\u{e70f}"
    } else if verb.eq_ignore_ascii_case("print") {
        "\u{e749}"
    } else if verb.eq_ignore_ascii_case("pintohome")
        || verb.eq_ignore_ascii_case("pintostartscreen")
    {
        "\u{e718}"
    } else if verb.eq_ignore_ascii_case("Windows.PinToHomeFile")
        || verb.eq_ignore_ascii_case("pintohomefile")
        || verb.eq_ignore_ascii_case("unpinfromhomefile")
        || verb.eq_ignore_ascii_case("Windows.AddToFavorites")
        || verb.eq_ignore_ascii_case("addtofavorites")
    {
        "\u{e734}"
    } else if verb.eq_ignore_ascii_case("copyaspath")
        || verb.eq_ignore_ascii_case("Windows.CopyAsPath")
    {
        "\u{e756}"
    } else if verb.eq_ignore_ascii_case("Windows.CompressTo")
        || verb.eq_ignore_ascii_case("extract")
        || verb.eq_ignore_ascii_case("Windows.CompressedFolder.ExtractAll")
        || verb.eq_ignore_ascii_case("compress")
        || verb.eq_ignore_ascii_case("Windows.CompressedFolder.CompressTo")
    {
        "\u{f012}"
    } else if verb.eq_ignore_ascii_case("properties") {
        "\u{e90f}"
    } else if verb.eq_ignore_ascii_case("empty") {
        "\u{e74d}"
    } else if verb.eq_ignore_ascii_case("showmoreoptions") {
        "\u{e8a7}"
    } else {
        ""
    }
}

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
            let svg_icon = verb_svg_icon(canonical_verb.as_deref())
                .filter(|name| super::win11_svg::has_svg(name));
            // Prefer the crisp native Win11 dual-tone SVG (e.g. `RunAsAdmin.svg`) over a legacy
            // stock bitmap when available; keep real colored app/extension bitmaps (like `open`
            // and packaged `IExplorerCommand`s) intact.
            let bitmap = if svg_icon.is_some() {
                None
            } else {
                icon.map(|bmp| BitmapIcon {
                    width: bmp.width,
                    height: bmp.height,
                    bgra: Arc::from(bmp.bgra),
                })
            };
            let glyph = if bitmap.is_some() {
                ""
            } else if checked {
                "\u{e73e}"
            } else {
                verb_fallback_glyph(canonical_verb.as_deref())
            };
            let mut row = super::menu::entry(
                id.cast_signed(),
                Cow::Owned(label),
                glyph,
                Cow::Owned(trailing),
            );
            row.enabled = enabled;
            row.svg_icon = svg_icon;
            row.bitmap = bitmap;
            row.bold = is_default;
            row.children = children.into_iter().map(convert_item).collect();
            row
        }
    }
}

fn build_action_bar(actions: Vec<luciddesk_shell::QuickAction>) -> Option<ActionBar> {
    let buttons: Vec<ActionButton> = actions
        .into_iter()
        .map(|action| ActionButton {
            id: action.id.cast_signed(),
            enabled: action.enabled,
            icon: quick_action_glyph(action.kind),
            svg_icon: Some(quick_action_svg(action.kind)),
            shortcut: action.shortcut(),
            label: Cow::Owned(action.label),
        })
        .collect();
    (!buttons.is_empty()).then_some(ActionBar {
        buttons,
        bottom: false,
    })
}

fn anchor_point(anchor: Anchor) -> POINT {
    match anchor {
        Anchor::Point(pt) => pt,
        Anchor::Button(rect) => POINT {
            x: rect.right,
            y: rect.bottom,
        },
    }
}

// The flyout and Explorer both take foreground focus. Keep the owner's selected
// rows visually active through focus changes and the handoff to the classic menu.
pub(super) struct ItemMenuHighlight<'a> {
    owner: &'a super::window::MenuOwner,
    previous: HWND,
}

impl<'a> ItemMenuHighlight<'a> {
    pub(super) fn begin(owner: &'a super::window::MenuOwner) -> Self {
        Self { owner, previous: ITEM_MENU_OWNER.replace(owner.hwnd()) }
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

// Explorer's modal call can suspend animation ticks. Paint the final hover and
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

/// Direct right-click and "Show more options" share Explorer's verb set and fallback.
/// Only the local fallback can request the panel's inline rename editor.
pub(super) fn show_classic_items_menu(
    owner: HWND,
    anchor: Anchor,
    items: &[ShellIdentity],
) -> bool {
    let point = anchor_point(anchor);
    super::window::common::invalidate(owner);
    with_settled_item_highlights(|| unsafe {
        windows_sys::Win32::Graphics::Gdi::UpdateWindow(owner);
    });
    super::menu::clear_file_menu_busy_cursor();
    let result = session::run_classic(
        owner,
        point,
        items,
        crate::i18n::text("ui-open-file-location"),
    );
    // Detaching the temporary owner can restore the worker's old wait cursor.
    super::menu::clear_file_menu_busy_cursor();
    match result {
        Ok(rename) => rename,
        Err(error) => {
            crate::error_report::error_in(0, "shell.menu.classic", &error);
            false
        }
    }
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

/// The pane owns the flyout even when its commands live in a menu host.
pub(super) fn show_modern_items_menu(
    owner: HWND,
    anchor: Anchor,
    identities: &[ShellIdentity],
    theme: PanelTheme,
    backdrop: FlyoutMaterial,
    allow_rename: bool,
    prepared: Option<press::Prepared>,
) -> Result<ModernOutcome, String> {
    if identities.is_empty() {
        return Ok(ModernOutcome::Finished {
            rename: false,
            deleted: false,
        });
    }
    let options = menu_options(allow_rename);
    super::menu::clear_file_menu_busy_cursor();
    let result = session::run(owner, anchor_point(anchor), identities, options, prepared, |view| {
        super::menu::show_win11_menu(
            owner, anchor, theme, backdrop, view.actions, view.rows, Some(view.more),
        )
    })?;

    Ok(match result {
        ModernMenuAction::ShowMoreOptions => ModernOutcome::ShowMoreOptions,
        ModernMenuAction::Rename => ModernOutcome::Finished {
            rename: true,
            deleted: false,
        },
        ModernMenuAction::Deleted => ModernOutcome::Finished {
            rename: false,
            deleted: true,
        },
        ModernMenuAction::Invoked | ModernMenuAction::None => ModernOutcome::Finished {
            rename: false,
            deleted: false,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn file_favorite_shell_verbs_use_the_same_star_as_command_store() {
        let reference = Some("Windows.PinToHomeFile");
        for verb in ["PinToHomeFile", "UnpinFromHomeFile"] {
            assert_eq!(verb_svg_icon(Some(verb)), verb_svg_icon(reference));
            assert_eq!(verb_fallback_glyph(Some(verb)), verb_fallback_glyph(reference));
        }
        assert_ne!(verb_svg_icon(Some("pintohome")), verb_svg_icon(reference));
    }

    #[test]
    fn menu_highlight_only_tracks_the_current_owner_and_releases_on_return() {
        let _sta = crate::pane::test_support::apartment();
        let first = windows_window::Window::new("Menu owner").create().unwrap();
        let second = windows_window::Window::new("Other pane").create().unwrap();
        let first = super::super::window::MenuOwner::capture(first.hwnd().cast());
        let second = super::super::window::MenuOwner::capture(second.hwnd().cast());
        {
            let _menu = ItemMenuHighlight::begin(&first);
            assert!(owns_item_menu(first.hwnd()));
            assert!(!owns_item_menu(second.hwnd()));
            {
                let _nested = ItemMenuHighlight::begin(&second);
                assert!(!owns_item_menu(first.hwnd()));
                assert!(owns_item_menu(second.hwnd()));
            }
            assert!(owns_item_menu(first.hwnd()));
        }
        assert!(!owns_item_menu(first.hwnd()));
        assert!(!owns_item_menu(second.hwnd()));
    }

    #[test]
    fn queued_menu_waits_for_active_callback_and_replaces_older_pending_click() {
        let phase = Rc::new(Cell::new(0));
        let observed = phase.clone();

        dispatch(move || {
            dispatch(|| panic!("the latest right-click should replace this request"));
            let next = observed.clone();
            dispatch(move || {
                assert_eq!(next.get(), 1, "the first pane must finish its menu first");
                next.set(2);
            });
            assert_eq!(observed.get(), 0);
            observed.set(1);
        });

        assert_eq!(phase.get(), 2);
        assert!(!MENUS.with(|menus| menus.borrow().running));
    }

    #[test]
    fn shell_sta_returns_commands_to_the_owner_and_exits_on_build_failure() {
        let _sta = crate::pane::test_support::apartment();
        let owner = windows_window::Window::new("Menu session test")
            .on_message(|_, msg, _, _| {
                (msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_DESTROY).then_some(0)
            }).create().unwrap();
        let hwnd = owner.hwnd().cast();
        let here = std::thread::current().id();
        let options = menu_options(true);
        assert!(session::run(hwnd, POINT::default(), &[], options, None, |_| panic!("empty selection")).is_err());
        let item = ShellIdentity::FileSystem {
            path: std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
            volume_id: None,
            file_id: None,
        };
        for expected in [ModernMenuAction::Rename, ModernMenuAction::ShowMoreOptions, ModernMenuAction::None] {
            let result = session::run(hwnd, POINT::default(), std::slice::from_ref(&item), options, None, |view| {
                assert_eq!(std::thread::current().id(), here);
                match expected {
                    ModernMenuAction::Rename => view.actions.unwrap().buttons.into_iter()
                        .find(|b| b.enabled && b.shortcut == "F2").unwrap().id,
                    ModernMenuAction::ShowMoreOptions => view.more,
                    _ => 0,
                }
            });
            assert_eq!(result.unwrap(), expected);
        }
    }

    #[test]
    fn modern_menu_conversion_preserves_action_bar_bitmaps_and_bold_default() {
        let _sta = crate::pane::test_support::apartment();
        let dir = std::env::temp_dir().join(format!("luciddesk-ui-modern-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("test.txt");
        std::fs::write(&file, "test").unwrap();

        let id = ShellIdentity::FileSystem {
            path: file.clone(),
            volume_id: None,
            file_id: None,
        };
        let mut modern = ModernContextMenu::build(
            &[id],
            ModernMenuOptions {
                cut_label: "Cut",
                copy_label: "Copy",
                rename_label: "Rename",
                share_label: "Share",
                delete_label: "Delete",
                open_location_label: "Open file location",
                copy_as_path_label: "Copy as path",
                show_more_options_label: "Show more options",
                allow_rename: true,
                include_open_location: true,
                include_copy_as_path: true,
            },
        )
        .unwrap();

        let bar = build_action_bar(modern.quick_actions().to_vec()).unwrap();
        let entries: Vec<Entry> = modern.take_items().into_iter().map(convert_item).collect();
        assert!(modern.items().is_empty());
        assert_eq!(bar.buttons.len(), 5);
        for action in modern.quick_actions().iter().filter(|a| a.enabled) {
            let expected = match action.kind {
                QuickActionKind::Cut => Some(luciddesk_shell::FileCommand::Cut),
                QuickActionKind::Copy => Some(luciddesk_shell::FileCommand::Copy),
                _ => None,
            };
            assert_eq!(modern.clipboard_command(action.id), expected);
        }
        assert!(bar.buttons.iter().all(|b| !b.icon.is_empty()));

        assert!(entries.iter().any(|e| e.trailing == "Enter" && !e.bold));
        assert_eq!(entries.last().unwrap().id, modern.show_more_options_id() as i32);
        assert_eq!(entries.last().unwrap().trailing, "");

        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }
}
