//! Per-STA startup and discovery shared by both item menus. Only metadata and
//! stateless handlers survive a request. Never cache a selection or its verbs.
use super::{
    ModernContextMenu, ModernMenuOptions, ModernMenuSession, ShellMenu,
    extensions::{CommandStore, initialized_share_command, subcommands, visible_command_state},
    packages::{discover_packaged_groups, prewarm_classic_folder_handlers},
    shell_items,
};
use crate::{
    ClassicMenuOptions, ItemMenuAction, ShellApartment, ShellIdentity,
    native_menu::{classic, site::PendingShareTargets},
};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, HWND, POINT, S_FALSE, S_OK},
        UI::Shell::{CMF_DEFAULTONLY, CMF_VERBSONLY, IObjectWithSelection, IShellItemArray},
    },
    core::{Interface, Result},
};

/// The isolated host owns one session for the lifetime of its STA. Creating
/// it claims catalog discovery, even when the first request is a classic menu.
pub struct MenuHost {
    windows11: bool,
    session: Option<ModernMenuSession>,
}

impl MenuHost {
    #[must_use]
    pub fn new(windows11: bool) -> Self {
        Self {
            windows11,
            session: None,
        }
    }

    pub fn warm_compact(&mut self) {
        self.session.get_or_insert_with(warm_compact);
    }

    pub fn warm_catalog(&mut self) {
        self.session.get_or_insert_with(|| {
            let mut session = ModernMenuSession::default();
            let _ = prime_share(&mut session.store);
            session
        });
    }

    /// # Errors
    /// Returns a Shell error if the sample menu cannot be queried.
    pub fn warm_classic(&mut self) -> Result<()> {
        self.warm_catalog();
        classic::prewarm()
    }

    /// # Errors
    /// Returns a Shell error for invalid selections or failed context menus.
    pub fn build_compact(
        &mut self,
        selected: &[ShellIdentity],
        options: ModernMenuOptions<'_>,
    ) -> Result<ModernContextMenu> {
        let session = self.session.get_or_insert_with(|| {
            if !self.windows11 {
                return warm_compact();
            }
            let mut session = ModernMenuSession {
                pending_share: start_share_discovery(),
                ..Default::default()
            };
            if session.pending_share.is_none() {
                let _ = prime_share(&mut session.store);
            }
            session
        });
        session.build(selected, options)
    }

    /// # Errors
    /// Returns menu construction, readiness callback, or command invocation errors.
    pub fn show_classic(
        &mut self,
        owner: HWND,
        selected: &[ShellIdentity],
        options: ClassicMenuOptions<'_>,
        ready: impl FnOnce(HWND) -> Result<Option<POINT>>,
    ) -> Result<ItemMenuAction> {
        // Cross-folder commands are pane-owned and need no Shell providers.
        let catalog = if self.windows11 && options.batch.is_none() {
            selected
                .first()
                .and_then(ShellIdentity::file_system_path)
                .and_then(|path| self.prepare_classic(path))
        } else {
            None
        };
        classic::show(owner, selected, options, catalog, ready)
    }

    fn prepare_classic(&mut self, path: &std::path::Path) -> Option<PendingShareTargets> {
        let cold = self.session.is_none();
        let session = self.session.get_or_insert_with(ModernMenuSession::default);
        if session.claim_folder_factories(|| path.is_dir()) {
            prewarm_classic_folder_handlers();
            if cold {
                return start_folder_catalog(&mut session.store);
            }
        } else if cold {
            // File menus enumerate share targets themselves. Overlap the first
            // discovery with binding the real item, without joining the worker.
            let _ = spawn_share_worker(|| {
                let _ = prime_share(&mut CommandStore::default());
            });
        }
        session.pending_share.take()
    }
}

fn warm_compact() -> ModernMenuSession {
    let mut session = ModernMenuSession {
        store: warm_metadata(),
        ..Default::default()
    };
    let _ = prime_share(&mut session.store);
    session
}

impl ModernContextMenu {
    /// Prime metadata on the pane's idle STA. Only immutable registrations
    /// are passed to the first menu worker, never the live COM objects.
    ///
    /// # Errors
    /// Returns a Shell error if the executable cannot be bound or queried.
    pub fn prewarm() -> Result<()> {
        let mut store = warm_metadata();
        let items = prime_share(&mut store)?;
        store.offer();
        ShellMenu::query(&items, CMF_DEFAULTONLY | CMF_VERBSONLY).map(drop)
    }
}

fn warm_metadata() -> CommandStore {
    let mut store = CommandStore::default();
    for name in [
        "Windows.ModernShare",
        "Windows.ModernShareFlyout",
        "Windows.SendToMyPhone",
        "Windows.PinToHomeFile",
        "Windows.CompressTo",
    ] {
        let _ = store.handler(name);
    }
    discover_packaged_groups();
    store
}

/// Start Windows' packaged verb cache without binding a sample file.
/// A provider that requires a selection still gets the host executable.
fn start_folder_catalog(store: &mut CommandStore) -> Option<PendingShareTargets> {
    let command = initialized_share_command(store, "Windows.ModernShareFlyout")?;
    let Some(targets) = subcommands(&command) else {
        let _ = prime_share(store);
        return None;
    };
    // A second entry means the flyout already has more than "More options".
    if unsafe { targets.Skip(2) } == S_OK {
        return None;
    }
    let pending = start_share_discovery();
    if pending.is_none() {
        drop(subcommands(&command));
    }
    pending
}

// A discovery STA never receives the user selection or a live COM interface.
fn spawn_share_worker(work: impl FnOnce() + Send + 'static) -> Option<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("menu-share-catalog".into())
        .spawn(move || {
            if let Ok(_sta) = ShellApartment::initialize_sta() {
                work();
            }
        })
        .ok()
}

fn start_share_discovery() -> Option<PendingShareTargets> {
    let job = spawn_share_worker(|| {
        let mut store = CommandStore::default();
        let Some(command) = initialized_share_command(&mut store, "Windows.ModernShareFlyout")
        else {
            return;
        };
        // Enumeration may initially have just one placeholder. Bound the
        // attempts even when no share targets are installed.
        for _ in 0..4 {
            let Some(targets) = subcommands(&command) else {
                let _ = prime_share(&mut store);
                break;
            };
            if unsafe { targets.Skip(2) } != S_FALSE {
                break;
            }
        }
    })?;
    Some(PendingShareTargets::new(job))
}

fn prime_share(store: &mut CommandStore) -> Result<IShellItemArray> {
    let path =
        std::env::current_exe().map_err(|_| windows::core::Error::from_hresult(E_INVALIDARG))?;
    let items = shell_items(&[ShellIdentity::FileSystem {
        path,
        volume_id: None,
        file_id: None,
    }])?;
    // On a cold process Windows initializes its share targets on the first
    // enumeration, not on GetState. Do not cache a target or invoke it.
    let share = initialized_share_command(store, "Windows.ModernShareFlyout");
    if let Some(command) = share {
        if let Ok(with_selection) = command.cast::<IObjectWithSelection>() {
            let _ = unsafe { with_selection.SetSelection(&items) };
        }
        if visible_command_state(&command, &items).is_some() {
            drop(subcommands(&command));
        }
    }
    Ok(items)
}
