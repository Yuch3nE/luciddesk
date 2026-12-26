//! Common right-click routing for panes and search results. Non-default Shell
//! handlers live in the menu host. The pane owns the Windows 11 flyout.
use super::menu::{ActionBar, ActionButton, Anchor, BitmapIcon, Entry, FlyoutMaterial};
use luciddesk_core::{PanelTheme, ShellIdentity};
use luciddesk_shell::{
    ItemMenuAction, ModernContextMenu, ModernMenuItem, ModernMenuOptions, QuickActionKind,
};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    sync::{Arc, Once},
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

pub(super) fn use_compact() -> bool {
    super::interface_flags::COMPACT_MENU.get()
}

/// The host may have expired when the user switches menu mode. Its worker
/// already coalesces startup calls. Only in-process metadata is once per run.
pub(super) fn prewarm_if_enabled() {
    static COMPACT: Once = Once::new();
    session::prewarm_host();
    if !use_compact() {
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
    if !super::window::defer_action(move || dispatch(action)) {
        super::window::error("Could not schedule the context menu");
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
) -> session::MenuKind<'static> {
    let batch = luciddesk_shell::selection_spans_folders(items);
    if use_compact() && !extended && !batch {
        session::MenuKind::Compact(menu_options(allow_rename))
    } else {
        classic_kind(allow_rename, extended, batch)
    }
}

fn classic_kind(allow_rename: bool, extended: bool, batch: bool) -> session::MenuKind<'static> {
    session::MenuKind::Classic(luciddesk_shell::ClassicMenuOptions {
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
        let kind = item_kind(self.items, self.allow_rename, self.extended);
        let mut action = self.open(kind, prepared, &current);
        if action == ItemMenuAction::ShowMoreOptions && current() {
            // The flyout has closed. Sample Shift again for the new gesture.
            action = self.open(
                classic_kind(self.allow_rename, extended_requested(), false),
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

    fn show_compact(&self, view: session::MenuView) -> i32 {
        super::menu::show_win11_menu(
            self.owner.hwnd(),
            self.anchor,
            self.theme,
            self.backdrop,
            view.actions,
            view.rows,
            Some(view.more),
        )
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
