use super::*;
use crate::check_backup_space;

// A spill threshold for private copies only. Larger databases use a temporary
// directory and SQLite's page cache instead of allocating the whole file.
const MEMORY_COPY_BYTES: u64 = 8 * 1024 * 1024;

/// A point-in-time view of the database and TOML ready for a backup worker.
pub struct BackupCapture {
    source: CaptureSource,
    config: Option<String>,
}

enum CaptureSource {
    Copied(Box<WorkspaceStore>),
    WalReader(Connection),
}

impl BackupCapture {
    /// Materialize the private copy, releasing any pinned WAL read transaction.
    /// # Errors
    /// Reports failures copying the database or embedding the configuration.
    pub fn finish(self) -> Result<WorkspaceStore, StoreError> {
        let snapshot = match self.source {
            CaptureSource::Copied(store) => *store,
            CaptureSource::WalReader(reader) => WorkspaceStore::isolated_copy(&reader, SchemaCheck::Version)?,
        };
        if let Some(config) = self.config {
            snapshot.connection.execute(
                "INSERT OR REPLACE INTO metadata VALUES ('backup_config',?1)", [config],
            )?;
        }
        Ok(snapshot)
    }
}

fn database_bytes(db: &Connection) -> Result<u64, StoreError> {
    let pages: u64 = db.pragma_query_value(None, "page_count", |row| row.get(0))?;
    let size: u64 = db.pragma_query_value(None, "page_size", |row| row.get(0))?;
    Ok(pages.saturating_mul(size))
}

fn check_integrity(db: &Connection) -> Result<(), StoreError> {
    let integrity: String = db.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" {
        return Err(StoreError::InvalidData(integrity));
    }
    Ok(())
}

/// State of the live data when a restore reports an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreStatus {
    NotCommitted,
    RolledBack,
    Committed,
    Unknown,
}

fn has_backup_wal(path: &Path) -> Result<bool, StoreError> {
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    Path::new(&wal).try_exists().map_err(|e| StoreError::InvalidData(e.to_string()))
}

fn copy_database(source: &Connection, target: &mut Connection) -> Result<(), StoreError> {
    use rusqlite::backup::StepResult;
    let backup = rusqlite::backup::Backup::new(source, target)?;
    loop {
        match backup.step(128)? {
            StepResult::Done => return Ok(()),
            StepResult::More => {}
            _ => return Err(StoreError::InvalidData("database is busy".into())),
        }
    }
}

fn copy_restored_database(source: &Connection, target: &mut Connection) -> Result<(), StoreError> {
    let journal: String = target.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    if !journal.eq_ignore_ascii_case("wal") {
        return copy_database(source, target);
    }
    let source_size: i64 = source.pragma_query_value(None, "page_size", |row| row.get(0))?;
    let target_size: i64 = target.pragma_query_value(None, "page_size", |row| row.get(0))?;
    if source_size == target_size {
        return copy_database(source, target);
    }

    // Resize a private copy before writing to a WAL database with a different page size.
    let directory = target
        .path()
        .and_then(|path| Path::new(path).parent())
        .ok_or_else(|| StoreError::InvalidData("workspace database directory unavailable".into()))?;
    check_backup_space(directory, database_bytes(source)?)?;
    let staging = tempfile::NamedTempFile::new_in(directory)
        .map_err(|e| StoreError::InvalidData(e.to_string()))?;
    let mut resized = Connection::open(staging.path())?;
    copy_database(source, &mut resized)?;
    resized.pragma_update(None, "journal_mode", "DELETE")?;
    resized.pragma_update(None, "temp_store", "FILE")?;
    resized.pragma_update(None, "page_size", target_size)?;
    resized.execute_batch("VACUUM")?;
    copy_database(&resized, target)
}

#[cfg(test)]
pub(super) fn unique_backup_path(path: &Path, label: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    path.with_extension(format!("{label}-{stamp}.db"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_backup_content_is_order_independent_typed_and_binary_safe() {
        let store = WorkspaceStore::open_in_memory().unwrap();
        store.connection.execute_batch("CREATE TABLE memory_payload (value); INSERT INTO memory_payload VALUES (1), ('1'), (NULL), (1.5);").unwrap();
        let first = store.backup_content().unwrap();
        let reference = store.backup_snapshot().unwrap();
        store.connection.execute_batch("DELETE FROM memory_payload; INSERT INTO memory_payload VALUES (1.5), (NULL), ('1'), (1);").unwrap();
        assert_eq!(first, store.backup_content().unwrap());
        assert!(store.same_backup_content(&reference).unwrap());
        store.connection.execute_batch("DELETE FROM memory_payload WHERE typeof(value)='text'; INSERT INTO memory_payload VALUES (x'31');").unwrap();
        assert_ne!(first, store.backup_content().unwrap());
        assert!(!store.same_backup_content(&reference).unwrap());
        store.connection.execute_batch("DELETE FROM memory_payload;").unwrap();
        let baseline = store.backup_content().unwrap().len();
        let blob = vec![255u8; 1024 * 1024];
        store.connection.execute("INSERT INTO memory_payload VALUES (?1)", [&blob]).unwrap();
        let bytes = store.backup_content().unwrap();
        assert!(bytes.len() - baseline < blob.len() + 64, "binary content must not expand into debug strings");
        store.save_preference("backup_manifest_version", "test").unwrap();
        assert_eq!(bytes, store.backup_content().unwrap());
    }

    fn temp(label: &str) -> PathBuf {
        unique_backup_path(&std::env::temp_dir().join("luciddesk-recovery"), label)
    }

    #[test]
    fn legacy_overrides_use_the_embedded_defaults_for_preview_export_and_restore() {
        use luciddesk_core::PaneOptions;
        let dir = tempfile::tempdir().unwrap();
        let mut store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
        let mut workspace = Workspace::new();
        let custom = PanelId::new(1);
        let inherited = PanelId::new(2);
        for id in [custom, inherited] {
            workspace.add_panel(Panel::new(id, "Legacy", RectDip::default())).unwrap();
        }
        workspace.set_pane_options(PaneOptions { grid_scale: 150.0, ..PaneOptions::DEFAULT });
        store.save_workspace(&workspace).unwrap();
        store.save_preference("panel_options:1", r#"{"grid_scale":100.0}"#).unwrap();
        store.save_preference("panel_options:2", r#"{"grid_scale":150.0}"#).unwrap();
        let path = dir.path().join("legacy.db");
        store.export_managed_backup(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        store.save_pane_options(PaneOptions::DEFAULT).unwrap();
        let check = |workspace: &Workspace| {
            assert_eq!(workspace.pane_options().grid_scale, 150.0);
            assert_eq!(workspace.panel_options(custom).grid_scale, 100.0);
            assert_eq!(workspace.panel(inherited).unwrap().pane_options(), None);
        };
        let (validated, preview) = WorkspaceStore::validate_backup(&path).unwrap();
        check(&preview);
        let copy = dir.path().join("copy.db");
        validated.export_backup(&copy).unwrap();
        check(&WorkspaceStore::validate_backup(&copy).unwrap().1);
        store.restore_backup(&path).unwrap();
        check(&store.load_workspace().unwrap());
        assert_eq!(store.preference("backup_manifest_history").unwrap(), None);
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn large_snapshots_spill_to_disk_and_round_trip_without_truncation() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
        let path = dir.path().join("export.db");
        std::fs::write(&path, b"previous").unwrap();
        store.connection.execute_batch(
            "WITH RECURSIVE ids(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM ids WHERE n<65)
             INSERT INTO metadata SELECT 'large_'||n,hex(zeroblob(524288)) FROM ids;"
        ).unwrap();
        store.save_preference("search_enabled", "0").unwrap();
        let capture = store.capture_backup().unwrap();
        assert!(matches!(capture.source, CaptureSource::WalReader(_)));
        store.save_preference("search_enabled", "1").unwrap();
        store.save_preference("large_65", "changed").unwrap();
        let snapshot = std::thread::spawn(move || capture.finish()).join().unwrap().unwrap();
        let scratch = snapshot.snapshot_directory.as_ref().unwrap().path().to_owned();
        snapshot.export_backup_replace(&path).unwrap();
        assert!(path.metadata().unwrap().len() > 64 * 1024 * 1024);
        assert_eq!(WorkspaceStore::inspect_backup(&path).unwrap(), 0);
        store.restore_backup(&path).unwrap();
        assert_eq!(store.preference("search_enabled").unwrap().as_deref(), Some("0"));
        assert_eq!(store.preference("large_65").unwrap().unwrap(), "0".repeat(1024 * 1024));
        drop(snapshot);
        assert!(!scratch.exists());
    }

    #[test]
    fn exports_reject_a_destination_with_an_existing_wal() {
        let dir = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::open_in_memory().unwrap();
        let path = dir.path().join("copy.db");
        std::fs::write(dir.path().join("copy.db-wal"), b"wal").unwrap();
        assert!(store.export_backup(&path).is_err());
        assert!(!path.exists());
        std::fs::write(&path, b"original").unwrap();
        assert!(store.export_backup_replace(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
    }

    #[test]
    fn backup_restores_layout_preferences_and_monitor_profiles() {
        let path = temp("roundtrip");
        let mut store = WorkspaceStore::open_in_memory().unwrap();
        let mut workspace = Workspace::new();
        let id = PanelId::new(42);
        let rect = RectDip::new(-800.0, 50.0, 480.0, 320.0);
        workspace.add_panel(Panel::new(id, "项目", rect)).unwrap();
        store.save_workspace(&workspace).unwrap();
        store.save_preference("search_enabled", "0").unwrap();
        store
            .save_monitor_layout("two displays", &[(id, rect)])
            .unwrap();
        store.export_backup(&path).unwrap();
        assert!(store.export_backup(&path).is_err());
        store.save_workspace(&Workspace::new()).unwrap();
        store.save_preference("search_enabled", "1").unwrap();
        store.restore_backup(&path).unwrap();
        assert_eq!(store.load_workspace().unwrap(), workspace);
        assert_eq!(
            store.preference("search_enabled").unwrap().as_deref(),
            Some("0")
        );
        assert_eq!(
            store.monitor_layout("two displays").unwrap(),
            vec![(id, rect)]
        );
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn restore_marks_cleanup_failure_after_commit_and_invalidates_old_context() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
        let backup = dir.path().join("restore.db");
        let missing = dir.path().join("missing.db");
        assert_eq!(store.restore_backup_tracked(&missing).unwrap_err().0, RestoreStatus::NotCommitted);
        store.save_preference("cli_enabled", "false").unwrap();
        store.export_backup(&backup).unwrap();
        Connection::open(&backup).unwrap().execute_batch(
            "CREATE TRIGGER fail_cleanup BEFORE DELETE ON metadata
             WHEN OLD.key='pending_config' BEGIN SELECT RAISE(ABORT,'injected cleanup failure'); END;"
        ).unwrap();
        store.save_preference("cli_enabled", "true").unwrap();
        let before = store.change_count();
        let (status, error) = store.restore_backup_tracked(&backup).unwrap_err();
        assert_eq!(status, RestoreStatus::Committed, "{error}");
        assert!(error.to_string().contains("injected cleanup failure"));
        assert_eq!(store.preference("cli_enabled").unwrap().as_deref(), Some("false"));
        assert!(store.change_count() > before);
        let patch = [("cli.enabled".into(), SettingValue::Boolean(true))].into_iter().collect();
        assert!(store.save_settings(&patch).is_err());
        assert!(store.save_preference("cli_enabled", "true").is_err());
        assert!(store.save_workspace(&store.load_workspace().unwrap()).is_err());
        assert_eq!(store.preference("cli_enabled").unwrap().as_deref(), Some("false"));

        store.connection.execute_batch("DROP TRIGGER fail_cleanup").unwrap();
        store.save_preference("cli_enabled", "true").unwrap();
        assert!(store.preference("pending_config").unwrap().is_none());
        drop(store);
        let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
        assert_eq!(reopened.preference("cli_enabled").unwrap().as_deref(), Some("true"));
    }

    #[test]
    fn invalid_restore_does_not_change_live_configuration_or_source() {
        let path = temp("invalid");
        std::fs::write(&path, b"not a SQLite database").unwrap();
        let mut store = WorkspaceStore::open_in_memory().unwrap();
        store.save_preference("sentinel", "keep").unwrap();
        assert!(store.restore_backup(&path).is_err());
        assert_eq!(
            store.preference("sentinel").unwrap().as_deref(),
            Some("keep")
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"not a SQLite database");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn invalid_display_profile_is_rejected_before_restore() {
        let path = temp("bad-profile");
        let mut live = WorkspaceStore::open_in_memory().unwrap();
        live.save_preference("sentinel", "keep").unwrap();
        {
            let source = WorkspaceStore::open_database(&path).unwrap();
            source
                .connection
                .execute_batch("PRAGMA foreign_keys=OFF; PRAGMA ignore_check_constraints=ON;")
                .unwrap();
            source
                .connection
                .execute(
                    "INSERT INTO monitor_layouts VALUES ('bad',1,0,0,-100,100)",
                    [],
                )
                .unwrap();
        }
        assert!(live.restore_backup(&path).is_err());
        assert_eq!(
            live.preference("sentinel").unwrap().as_deref(),
            Some("keep")
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn file_store_exports_wal_changes_and_restores_a_standalone_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.db");
        let backup = dir.path().join("backup.db");
        let mut store = WorkspaceStore::open(&path).unwrap();
        let database = &store.connection;
        let journal: String = database
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        let synchronous: i64 = database
            .pragma_query_value(None, "synchronous", |row| row.get(0))
            .unwrap();
        assert_eq!(journal, "wal");
        assert_eq!(synchronous, 1); // NORMAL

        store.save_preference("sentinel", "from WAL").unwrap();
        assert!(path.with_extension("db-wal").exists());
        store.export_backup(&backup).unwrap();
        {
            let exported =
                Connection::open_with_flags(&backup, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .unwrap();
            let journal: String = exported
                .pragma_query_value(None, "journal_mode", |row| row.get(0))
                .unwrap();
            assert_eq!(journal, "delete");
        }
        assert!(!backup.with_extension("db-wal").exists());
        assert!(!backup.with_extension("db-shm").exists());
        assert_eq!(
            WorkspaceStore::read_backup(&backup)
                .unwrap()
                .preference("sentinel")
                .unwrap()
                .as_deref(),
            Some("from WAL"),
        );

        let exported = Connection::open(&backup).unwrap();
        let original_size: i64 = database
            .pragma_query_value(None, "page_size", |row| row.get(0))
            .unwrap();
        let different_size = if original_size == 8192 { 4096 } else { 8192 };
        exported
            .pragma_update(None, "page_size", different_size)
            .unwrap();
        exported.execute_batch("VACUUM").unwrap();
        let backup_size: i64 = exported
            .pragma_query_value(None, "page_size", |row| row.get(0))
            .unwrap();
        assert_eq!(backup_size, different_size);
        drop(exported);

        store.save_preference("sentinel", "modified").unwrap();
        store.restore_backup(&backup).unwrap();
        assert_eq!(
            store.preference("sentinel").unwrap().as_deref(),
            Some("from WAL"),
        );
        let journal: String = store
            .connection
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(journal, "wal");
        let synchronous: i64 = store
            .connection
            .pragma_query_value(None, "synchronous", |row| row.get(0))
            .unwrap();
        assert_eq!(synchronous, 1);
    }

    #[test]
    fn current_version_marker_does_not_bypass_backup_validation() {
        let dir = tempfile::tempdir().unwrap();
        let backup = dir.path().join("backup.db");
        {
            let db = WorkspaceStore::open_database(&backup).unwrap();
            db.connection
                .execute_batch(
                    "DROP INDEX monitor_layouts_panel;
                     CREATE INDEX monitor_layouts_panel ON monitor_layouts(topology);",
                )
                .unwrap();
        }
        let mut live = WorkspaceStore::open_in_memory().unwrap();
        assert!(WorkspaceStore::read_backup(&backup).is_err());
        assert!(live.restore_backup(&backup).is_err());
    }

    #[test]
    fn missing_embedded_config_is_reported_consistently_in_preview_and_restore() {
        let dir = tempfile::tempdir().unwrap();
        let backup = dir.path().join("without-config.db");
        WorkspaceStore::open_in_memory().unwrap().export_backup(&backup).unwrap();
        let mut live = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
        live.save_preference("sentinel", "keep").unwrap();
        assert!(matches!(WorkspaceStore::inspect_backup(&backup), Err(StoreError::MissingBackupConfig)));
        assert!(matches!(live.restore_backup(&backup), Err(StoreError::MissingBackupConfig)));
        assert_eq!(live.preference("sentinel").unwrap().as_deref(), Some("keep"));
    }

    #[test]
    fn backups_without_workspace_tables_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let mut live = WorkspaceStore::open_in_memory().unwrap();
        live.save_preference("sentinel", "keep").unwrap();
        for version in [0, schema::VERSION] {
            let backup = dir.path().join(format!("empty-{version}.db"));
            {
                let db = Connection::open(&backup).unwrap();
                db.pragma_update(None, "user_version", version).unwrap();
            }
            let before = std::fs::read(&backup).unwrap();
            assert!(matches!(
                WorkspaceStore::read_backup(&backup),
                Err(StoreError::InvalidData(_)),
            ));
            assert!(matches!(
                live.restore_backup(&backup),
                Err(StoreError::InvalidData(_)),
            ));
            assert_eq!(std::fs::read(&backup).unwrap(), before);
            assert_eq!(live.preference("sentinel").unwrap().as_deref(), Some("keep"));
        }
    }

}

impl WorkspaceStore {
    fn isolated_copy(source: &Connection, check: SchemaCheck) -> Result<Self, StoreError> {
        let bytes = database_bytes(source)?;
        let directory = if bytes > MEMORY_COPY_BYTES {
            let directory = tempfile::tempdir().map_err(|e| StoreError::InvalidData(e.to_string()))?;
            check_backup_space(directory.path(), bytes)?;
            Some(directory)
        } else {
            None
        };
        let mut connection = match &directory {
            Some(dir) => Connection::open(dir.path().join("snapshot.db"))?,
            None => Connection::open_in_memory()?,
        };
        copy_database(source, &mut connection)?;
        if directory.is_some() {
            connection.pragma_update(None, "journal_mode", "DELETE")?;
            connection.pragma_update(None, "temp_store", "FILE")?;
        }
        let mut store = Self::from_connection(connection, check)?;
        store.snapshot_directory = directory;
        Ok(store)
    }

    pub fn read_backup(path: &Path) -> Result<Self, StoreError> {
        let source = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Self::isolated_copy(&source, SchemaCheck::Full)
    }
    pub fn backup_file_content(path: &Path) -> Result<Vec<u8>, StoreError> {
        Self::read_backup(path)?.backup_content()
    }

    /// Only snapshots published under their original managed name are eligible
    /// for retention. Do not migrate or copy databases during a history scan.
    /// # Errors
    /// Returns an error if the path or manifest cannot be read. Callers must
    /// preserve the file when ownership cannot be established.
    pub fn is_managed_backup(path: &Path) -> Result<bool, StoreError> {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return Ok(false);
        };
        if has_backup_wal(path)? {
            return Ok(false);
        }
        let source = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        source.busy_timeout(std::time::Duration::ZERO)?;
        Ok(source.query_row(
            "SELECT EXISTS(SELECT 1 FROM metadata WHERE key='backup_manifest_history' AND value=?1)",
            [name],
            |row| row.get(0),
        )?)
    }
    /// Pin large WAL databases during capture so the worker can copy pages
    /// without blocking the UI or including changes made after this call.
    /// # Errors
    /// Reports configuration conflicts, read failures or snapshot errors.
    pub fn capture_backup(&self) -> Result<BackupCapture, StoreError> {
        let config = if let Some(config) = &self.config {
            let config = config.borrow();
            config.check_disk()?;
            Some(config.source.clone())
        } else {
            None
        };
        let source = if self.connection.is_autocommit()
            && let Some(path) = self.connection.path().filter(|p| !p.is_empty())
            && database_bytes(&self.connection)? > MEMORY_COPY_BYTES
            && self.connection.pragma_query_value(None, "journal_mode", |r| r.get::<_, String>(0))?
                .eq_ignore_ascii_case("wal")
        {
            let reader = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            // BEGIN alone is deferred. The first read fixes the WAL snapshot.
            reader.execute_batch("BEGIN; SELECT count(*) FROM sqlite_schema;")?;
            CaptureSource::WalReader(reader)
        } else {
            CaptureSource::Copied(Box::new(Self::isolated_copy(&self.connection, SchemaCheck::Version)?))
        };
        Ok(BackupCapture { source, config })
    }

    /// Captures a consistent, independent snapshot synchronously.
    /// # Errors
    /// Reports failures capturing or copying the workspace.
    pub fn backup_snapshot(&self) -> Result<Self, StoreError> {
        self.capture_backup()?.finish()
    }

    fn backup_tables(&self) -> Result<Vec<String>, StoreError> {
        let mut tables = self.connection.prepare(
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name"
        )?;
        Ok(tables.query_map([], |row| row.get(0))?.collect::<Result<_, _>>()?)
    }

    fn ordered_rows(&self, table: &str) -> Result<rusqlite::Statement<'_>, StoreError> {
        let quoted = table.replace('"', "\"\"");
        let filter = if table == "metadata" { " WHERE key NOT GLOB 'backup_manifest_*'" } else { "" };
        let mut info = self.connection.prepare(
            "SELECT name,pk FROM pragma_table_info(?1) ORDER BY pk,cid"
        )?;
        let columns = info.query_map([table], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        // The workspace tables have unique keys. For unkeyed extension tables
        // sort by the values and their types, allowing SQLite to spill to disk.
        let keyed = columns.iter().any(|(_, pk)| *pk > 0);
        let ordering = columns.iter().filter(|(_, pk)| !keyed || *pk > 0).map(|(column, _)| {
            let column = format!("\"{}\"", column.replace('"', "\"\""));
            if keyed { column } else { format!("{column} COLLATE BINARY, typeof({column})") }
        }).collect::<Vec<_>>().join(",");
        Ok(self.connection.prepare(&format!("SELECT * FROM \"{quoted}\"{filter} ORDER BY {ordering}"))?)
    }

    /// Compare validated snapshots one row at a time without building two full
    /// serialized copies of their contents in memory.
    /// # Errors
    /// Reports failures reading either database.
    pub fn same_backup_content(&self, other: &Self) -> Result<bool, StoreError> {
        use rusqlite::types::ValueRef;
        let tables = self.backup_tables()?;
        if tables != other.backup_tables()? {
            return Ok(false);
        }
        for table in tables {
            let mut left = self.ordered_rows(&table)?;
            let mut right = other.ordered_rows(&table)?;
            if left.column_names().ne(right.column_names()) {
                return Ok(false);
            }
            let count = left.column_count();
            let mut a = left.query([])?;
            let mut b = right.query([])?;
            loop {
                match (a.next()?, b.next()?) {
                    (None, None) => break,
                    (Some(x), Some(y)) => {
                        for i in 0..count {
                            let equal = match (x.get_ref(i)?, y.get_ref(i)?) {
                                (ValueRef::Real(x), ValueRef::Real(y)) => x.to_bits() == y.to_bits(),
                                (x, y) => x == y,
                            };
                            if !equal { return Ok(false); }
                        }
                    }
                    _ => return Ok(false),
                }
            }
        }
        Ok(true)
    }

    /// Compares logical rows rather than database pages or write counters.
    pub fn backup_content(&self) -> Result<Vec<u8>, StoreError> {
        use rusqlite::types::ValueRef;

        fn field(output: &mut Vec<u8>, value: &[u8]) {
            output.extend_from_slice(&(value.len() as u64).to_le_bytes());
            output.extend_from_slice(value);
        }

        let mut result = Vec::new();
        for table in self.backup_tables()? {
            let quoted = table.replace('"', "\"\"");
            let mut statement = self.connection.prepare(&format!("SELECT * FROM \"{quoted}\""))?;
            let columns = statement.column_count();
            let mut records = Vec::new();
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                if table == "metadata" && row.get::<_, String>(0)?.starts_with("backup_manifest_") {
                    continue;
                }
                let mut record = Vec::new();
                for column in 0..columns {
                    match row.get_ref(column)? {
                        ValueRef::Null => record.push(0),
                        ValueRef::Integer(value) => {
                            record.push(1);
                            record.extend_from_slice(&value.to_le_bytes());
                        }
                        ValueRef::Real(value) => {
                            record.push(2);
                            record.extend_from_slice(&value.to_bits().to_le_bytes());
                        }
                        ValueRef::Text(value) => { record.push(3); field(&mut record, value); }
                        ValueRef::Blob(value) => { record.push(4); field(&mut record, value); }
                    }
                }
                records.push(record);
            }
            records.sort_unstable();
            field(&mut result, table.as_bytes());
            result.extend_from_slice(&(columns as u64).to_le_bytes());
            result.extend_from_slice(&(records.len() as u64).to_le_bytes());
            for record in records { field(&mut result, &record); }
        }
        Ok(result)
    }

    /// Validates a portable backup without modifying the live store.
    pub fn inspect_backup(path: &Path) -> Result<usize, StoreError> {
        let (_, workspace) = Self::validate_backup(path)?;
        Ok(workspace.panels().len())
    }

    /// Validates a portable backup and returns its isolated store and workspace for preview.
    pub fn validate_backup(path: &Path) -> Result<(Self, Workspace), StoreError> {
        let (validated, workspace, _) = Self::validated_snapshot(path)?;
        Ok((validated, workspace))
    }

    /// Read the effective preferences from the embedded configuration used by
    /// restore. Database metadata alone does not contain file-backed settings.
    /// # Errors
    /// Returns a validation error for an invalid backup database or configuration.
    pub fn inspect_backup_with_preferences(
        path: &Path,
    ) -> Result<(usize, std::collections::BTreeMap<String, String>), StoreError> {
        let (_, workspace, config) = Self::validated_snapshot(path)?;
        Ok((workspace.panels().len(), config.values))
    }

    fn validated_snapshot(path: &Path) -> Result<(Self, Workspace, config::ConfigFile), StoreError> {
        let (validated, workspace, config) = Self::validate_backup_database(path)?;
        Ok((validated, workspace, config.ok_or(StoreError::MissingBackupConfig)?))
    }

    /// Atomically replaces an explicitly approved export destination.
    /// # Errors
    /// Fails before replacement if staging, the size check or publication fails.
    pub fn export_backup_replace(&self, path: &Path) -> Result<(), StoreError> {
        self.publish_backup(path, true, None)
    }
    /// Successful changes through the store API, excluding rolled-back writes.
    #[must_use]
    pub fn change_count(&self) -> u64 {
        self.committed_changes.get()
    }
    pub(super) fn raw_change_count(&self) -> u64 {
        self.connection.total_changes() + self.config.as_ref().map_or(0, |c| c.borrow().changes)
    }
    /// Creates a consistent standalone database snapshot, including preferences.
    /// # Errors
    /// Rejects existing destinations and reports SQLite or path errors.
    pub fn export_backup(&self, path: &Path) -> Result<(), StoreError> {
        self.publish_backup(path, false, None)
    }

    /// Publish an automatic or pre-restore snapshot eligible for retention.
    /// # Errors
    /// Rejects an invalid history name and reports the same failures as
    /// [`Self::export_backup`].
    pub fn export_managed_backup(&self, path: &Path) -> Result<(), StoreError> {
        let name = path.file_name().and_then(|name| name.to_str())
            .ok_or_else(|| StoreError::InvalidData("invalid history filename".into()))?;
        self.publish_backup(path, false, Some(name))
    }

    fn publish_backup(&self, path: &Path, replace: bool, history: Option<&str>) -> Result<(), StoreError> {
        if !replace && path.exists() {
            return Err(StoreError::InvalidData(
                "backup destination already exists".into(),
            ));
        }
        let parent = path.parent().ok_or_else(|| StoreError::InvalidData("invalid destination".into()))?;
        let parent = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
        check_backup_space(parent, database_bytes(&self.connection)?)?;
        let staging = tempfile::NamedTempFile::new_in(parent)
            .map_err(|e| StoreError::InvalidData(e.to_string()))?;
        {
            let mut snapshot = Connection::open(staging.path())?;
            copy_database(&self.connection, &mut snapshot)?;
            // Backup copies the source's WAL header. The published file must stand alone.
            snapshot.pragma_update(None, "journal_mode", "DELETE")?;
            // An explicit export of an older history entry is a user-owned copy.
            if let Some(name) = history {
                snapshot.execute("INSERT OR REPLACE INTO metadata VALUES ('backup_manifest_history',?1)", [name])?;
            } else {
                snapshot.execute("DELETE FROM metadata WHERE key='backup_manifest_history'", [])?;
            }
            if let Some(config) = &self.config {
                let config = config.borrow();
                config.check_disk()?;
                snapshot.execute(
                    "INSERT OR REPLACE INTO metadata VALUES ('backup_config',?1)",
                    [&config.source],
                )?;
            }
            check_integrity(&snapshot)?;
        }
        staging.as_file().sync_all().map_err(|e| StoreError::InvalidData(e.to_string()))?;
        if has_backup_wal(path)? {
            return Err(StoreError::InvalidData("backup destination has a WAL file".into()));
        }
        if replace { staging.persist(path) } else { staging.persist_noclobber(path) }
            .map_err(|e| StoreError::InvalidData(e.to_string()))?;
        Ok(())
    }

    fn validate_backup_database(
        path: &Path,
    ) -> Result<(Self, Workspace, Option<config::ConfigFile>), StoreError> {
        if has_backup_wal(path)? {
            return Err(StoreError::InvalidData("backup is not a standalone database".into()));
        }
        let source = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        check_integrity(&source)?;
        let mut validated = Self::isolated_copy(&source, SchemaCheck::Full)?;
        // Legacy overrides are pruned by load_workspace against the effective
        // global defaults. Use only the embedded document, never a sidecar.
        validated.config = validated.preference("backup_config")?
            .map(|source| config::ConfigFile::parse(path.with_extension("toml"), source))
            .transpose()?
            .map(std::cell::RefCell::new);
        let workspace = validated.load_workspace()?;
        // The isolated store must remain exportable without touching disk TOML.
        let config = validated.config.take().map(std::cell::RefCell::into_inner);
        for table in ["panel_folder_settings", "monitor_layouts"] {
            let cascades: i64 = validated.connection.query_row(
                "SELECT count(*) FROM pragma_foreign_key_list(?1) WHERE \"table\"='panels' AND on_delete='CASCADE'",
                [table], |r| r.get(0))?;
            if cascades != 1 {
                return Err(StoreError::InvalidData(
                    "backup has an incompatible table schema".into(),
                ));
            }
        }
        let topologies: Vec<String> = validated
            .connection
            .prepare("SELECT DISTINCT topology FROM monitor_layouts")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        for topology in topologies {
            validated.monitor_layout(&topology)?;
        }
        let violations: i64 = validated.connection.query_row(
            "SELECT count(*) FROM pragma_foreign_key_check",
            [],
            |r| r.get(0),
        )?;
        if violations != 0 {
            return Err(StoreError::InvalidData("invalid backup references".into()));
        }
        Ok((validated, workspace, config))
    }

    /// Validates a backup in isolation before replacing the live database atomically.
    /// # Errors
    /// Use `restore_backup_tracked` to distinguish errors after replacement.
    pub fn restore_backup(&mut self, path: &Path) -> Result<(), StoreError> {
        self.restore_backup_tracked(path).map_err(|(_, error)| error)
    }

    /// Restore and report the actual commit boundary, including cleanup errors.
    /// # Errors
    /// Returns the state of the live data together with the storage failure.
    pub fn restore_backup_tracked(&mut self, path: &Path) -> Result<(), (RestoreStatus, StoreError)> {
        let mut status = RestoreStatus::NotCommitted;
        let result = self.restore_inner(path, &mut status);
        if matches!(status, RestoreStatus::Committed | RestoreStatus::Unknown) {
            self.committed_changes.set(self.committed_changes.get() + 1);
            self.emit_change();
        }
        result.map_err(|error| (status, error))
    }

    fn restore_inner(&mut self, path: &Path, status: &mut RestoreStatus) -> Result<(), StoreError> {
        let (validated, _, embedded) = Self::validate_backup_database(path)?;
        let restored_config = if let Some(config) = &self.config {
            let config = config.borrow();
            config.check_disk()?;
            let mut restored = embedded.ok_or(StoreError::MissingBackupConfig)?;
            restored.path.clone_from(&config.path);
            Some(restored)
        } else {
            None
        };
        let rollback = Self::isolated_copy(&self.connection, SchemaCheck::Version)?;
        // The pending document is committed with the DB and replayed after an interrupted restore.
        if let Some(config) = &restored_config {
            validated.connection.execute(
                "INSERT OR REPLACE INTO metadata VALUES ('pending_config',?1)",
                [&config.source],
            )?;
        }
        validated
            .connection
            .execute("DELETE FROM metadata WHERE key='backup_config' OR key GLOB 'backup_manifest_*'", [])?;
        if let Some(directory) = self.connection.path().and_then(|path| Path::new(path).parent()) {
            check_backup_space(directory, database_bytes(&validated.connection)?)?;
        }
        // Keep the recovery marker durable before replacing the separate TOML file.
        let restore_synchronous = if restored_config.is_some() {
            let synchronous: i64 = self
                .connection
                .pragma_query_value(None, "synchronous", |row| row.get(0))?;
            if synchronous < 2 {
                self.connection.pragma_update(None, "synchronous", "FULL")?;
                Some(synchronous)
            } else {
                None
            }
        } else {
            None
        };
        let restored = (|| {
            copy_restored_database(&validated.connection, &mut self.connection)?;
            if let Some(mut config) = restored_config {
                if let Err(error) = config::atomic_write(&config.path, &config.source) {
                    *status = RestoreStatus::Unknown;
                    copy_database(&rollback.connection, &mut self.connection)?;
                    *status = RestoreStatus::RolledBack;
                    return Err(error);
                }
                config.changes = self.config.as_ref().unwrap().borrow().changes + 1;
                config.pending_cleanup = true;
                *self.config.as_ref().unwrap().borrow_mut() = config;
            }
            // Both live resources have been replaced. Cleanup cannot undo that.
            *status = RestoreStatus::Committed;
            self.finish_config_restore()
        })();
        let reset_synchronous = restore_synchronous.map_or(Ok(()), |synchronous| {
            self.connection.pragma_update(None, "synchronous", synchronous)
        });
        restored?;
        reset_synchronous?;
        Ok(())
    }

}
