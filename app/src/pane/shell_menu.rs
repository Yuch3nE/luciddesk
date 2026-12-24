//! In-process Windows 11-style Fluent 2 Shell context menu powered by public Shell APIs.
use super::menu::{ActionBar, ActionButton, Anchor, BitmapIcon, Entry, FlyoutMaterial};
use luciddesk_core::{PanelTheme, ShellIdentity};
use luciddesk_shell::{
    ModernContextMenu, ModernMenuAction, ModernMenuItem, ModernMenuOptions, QuickActionKind,
};
use std::{borrow::Cow, cell::RefCell, sync::Arc};
use windows_sys::Win32::Foundation::{HWND, POINT};

type MenuAction = Box<dyn FnOnce()>;

#[derive(Default)]
struct MenuQueue {
    running: bool,
    pending: Option<MenuAction>,
}

thread_local! {
    static MENUS: RefCell<MenuQueue> = RefCell::new(MenuQueue::default());
}

pub(super) fn use_compact() -> bool {
    super::interface_flags::COMPACT_MENU.get()
}

pub(super) fn reset_timeout() {}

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

fn convert_item(item: &ModernMenuItem) -> Entry {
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
                icon.as_ref().map(|bmp| BitmapIcon {
                    width: bmp.width,
                    height: bmp.height,
                    bgra: Arc::from(bmp.bgra.as_slice()),
                })
            };
            let glyph = if bitmap.is_some() {
                ""
            } else if *checked {
                "\u{e73e}"
            } else {
                verb_fallback_glyph(canonical_verb.as_deref())
            };
            let mut row = super::menu::entry(
                *id as i32,
                Cow::Owned(label.clone()),
                glyph,
                Cow::Owned(trailing.clone()),
            );
            row.enabled = *enabled;
            row.svg_icon = svg_icon;
            row.bitmap = bitmap;
            row.bold = *is_default;
            row.children = children.iter().map(convert_item).collect();
            row
        }
    }
}

fn build_action_bar(menu: &ModernContextMenu) -> Option<ActionBar> {
    let buttons: Vec<ActionButton> = menu
        .quick_actions()
        .iter()
        .map(|action| ActionButton {
            id: action.id as i32,
            enabled: action.enabled,
            icon: quick_action_glyph(action.kind),
            svg_icon: Some(quick_action_svg(action.kind)),
            label: Cow::Owned(action.label.clone()),
            shortcut: action.shortcut,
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

/// Builds and shows the 100% in-process Win11-style Fluent 2 context menu for `identities`.
pub(super) fn show_modern_items_menu(
    owner: HWND,
    anchor: Anchor,
    identities: &[ShellIdentity],
    theme: PanelTheme,
    backdrop: FlyoutMaterial,
    allow_rename: bool,
) -> Result<ModernOutcome, String> {
    if identities.is_empty() {
        return Ok(ModernOutcome::Finished {
            rename: false,
            deleted: false,
        });
    }
    let options = ModernMenuOptions {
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
    };
    let modern = ModernContextMenu::build(identities, options).map_err(|e| e.to_string())?;
    let action_bar = build_action_bar(&modern);
    let entries: Vec<Entry> = modern.items().iter().map(convert_item).collect();
    let show_more_id = modern.show_more_options_id() as i32;

    let chosen = super::menu::show_win11_menu(
        owner,
        anchor,
        theme,
        backdrop,
        action_bar,
        entries,
        Some(show_more_id),
    );
    if chosen <= 0 {
        return Ok(ModernOutcome::Finished {
            rename: false,
            deleted: false,
        });
    }
    let pt = anchor_point(anchor);
    let result = modern
        .invoke(
            windows::Win32::Foundation::HWND(owner),
            chosen as u32,
            Some(windows::Win32::Foundation::POINT { x: pt.x, y: pt.y }),
        )
        .map_err(|e| e.to_string())?;
    drop(modern);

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
        let modern = ModernContextMenu::build(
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

        let bar = build_action_bar(&modern).unwrap();
        assert_eq!(bar.buttons.len(), 5);
        assert!(bar.buttons.iter().all(|b| !b.icon.is_empty()));

        let entries: Vec<Entry> = modern.items().iter().map(convert_item).collect();
        assert!(entries.iter().any(|e| e.trailing == "Enter" && !e.bold));
        assert_eq!(entries.last().unwrap().id, modern.show_more_options_id() as i32);
        assert_eq!(entries.last().unwrap().trailing, "");

        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }
}
