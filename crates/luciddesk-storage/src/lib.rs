//! SQLite workspace persistence and TOML application preferences.
//!
//! Open a [`WorkspaceStore`] to load and save domain values from `luciddesk-core`.
//! Failures are reported through [`StoreError`].
mod error;
pub mod history;
mod space;
mod store;

pub use error::StoreError;
pub use space::check_backup_space;
pub use store::{BackupCapture, FolderDefaults, FolderPreferences, RestoreStatus, SettingValue, WorkspaceStore};
