use super::*;

/// State of the live data when a restore reports an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreStatus {
    NotCommitted,
    RolledBack,
    Committed,
    Unknown,
}

fn copy_database(source: &Connection, target: &mut Connection) -> Result<(), StoreError> {
    let backup = rusqlite::backup::Backup::new(source, target)?;
    if backup.step(-1)? != rusqlite::backup::StepResult::Done {
        return Err(StoreError::InvalidData("database is busy".into()));
    }
    Ok(())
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

    // VACUUM cannot resize an in-memory database. Stage beside the live database
    // so the snapshot and its journal stay in the workspace directory.
    let directory = target
        .path()
        .and_then(|path| Path::new(path).parent())
        .ok_or_else(|| StoreError::InvalidData("workspace database directory unavailable".into()))?;
    let staging = tempfile::NamedTempFile::new_in(directory)
        .map_err(|e| StoreError::InvalidData(e.to_string()))?;
    let mut resized = Connection::open(staging.path())?;
    copy_database(source, &mut resized)?;
    resized.pragma_update(None, "journal_mode", "DELETE")?;
    resized.pragma_update(None, "temp_store", "MEMORY")?;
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
        store.connection.execute_batch("DELETE FROM memory_payload; INSERT INTO memory_payload VALUES (1.5), (NULL), ('1'), (1);").unwrap();
        assert_eq!(first, store.backup_content().unwrap());
        store.connection.execute_batch("DELETE FROM memory_payload WHERE typeof(value)='text'; INSERT INTO memory_payload VALUES (x'31');").unwrap();
        assert_ne!(first, store.backup_content().unwrap());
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
    pub fn read_backup(path: &Path) -> Result<Self, StoreError> {
        let source = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut connection = Connection::open_in_memory()?;
        copy_database(&source, &mut connection)?;
        Self::from_connection(connection, SchemaCheck::Full)
    }
    pub fn backup_file_content(path: &Path) -> Result<Vec<u8>, StoreError> {
        Self::read_backup(path)?.backup_content()
    }
    /// Captures a consistent, independent snapshot for background file operations.
    pub fn backup_snapshot(&self) -> Result<Self, StoreError> {
        let mut connection = Connection::open_in_memory()?;
        copy_database(&self.connection, &mut connection)?;
        if let Some(config) = &self.config {
            let config = config.borrow();
            config.check_disk()?;
            connection.execute(
                "INSERT OR REPLACE INTO metadata VALUES ('backup_config',?1)",
                [&config.source],
            )?;
        }
        Self::from_connection(connection, SchemaCheck::Version)
    }

    /// Compares logical rows rather than database pages or write counters.
    pub fn backup_content(&self) -> Result<Vec<u8>, StoreError> {
        use rusqlite::types::ValueRef;

        fn field(output: &mut Vec<u8>, value: &[u8]) {
            output.extend_from_slice(&(value.len() as u64).to_le_bytes());
            output.extend_from_slice(value);
        }

        let tables: Vec<String> = self.connection.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?
            .query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        let mut result = Vec::new();
        for table in tables {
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
        let (validated, workspace) = Self::validate_backup_database(path)?;
        let config = config::ConfigFile::parse(path.with_extension("toml"), validated.backup_config()?)?;
        Ok((validated, workspace, config))
    }

    /// Atomically replaces an explicitly approved export destination.
    pub fn export_backup_replace(&self, path: &Path) -> Result<(), StoreError> {
        let directory = tempfile::tempdir_in(
            path.parent()
                .ok_or_else(|| StoreError::InvalidData("invalid destination".into()))?,
        )
        .map_err(|e| StoreError::InvalidData(e.to_string()))?;
        let staged = directory.path().join("snapshot.db");
        self.export_backup(&staged)?;
        let mut output = tempfile::NamedTempFile::new_in(path.parent().unwrap())
            .map_err(|e| StoreError::InvalidData(e.to_string()))?;
        let mut input =
            std::fs::File::open(staged).map_err(|e| StoreError::InvalidData(e.to_string()))?;
        std::io::copy(&mut input, &mut output)
            .map_err(|e| StoreError::InvalidData(e.to_string()))?;
        output
            .as_file()
            .sync_all()
            .map_err(|e| StoreError::InvalidData(e.to_string()))?;
        output
            .persist(path)
            .map_err(|e| StoreError::InvalidData(e.to_string()))?;
        Ok(())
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
        if path.exists() {
            return Err(StoreError::InvalidData(
                "backup destination already exists".into(),
            ));
        }
        let staging = tempfile::NamedTempFile::new_in(path.parent().unwrap())
            .map_err(|e| StoreError::InvalidData(e.to_string()))?;
        self.connection
            .backup(rusqlite::MAIN_DB, staging.path(), None::<fn(rusqlite::backup::Progress)>)?;
        {
            let snapshot = Connection::open(staging.path())?;
            // Backup copies the source's WAL header. The published file must stand alone.
            snapshot.pragma_update(None, "journal_mode", "DELETE")?;
            if let Some(config) = &self.config {
                let config = config.borrow();
                config.check_disk()?;
                snapshot.execute(
                    "INSERT OR REPLACE INTO metadata VALUES ('backup_config',?1)",
                    [&config.source],
                )?;
            }
        }
        staging.as_file().sync_all().map_err(|e| StoreError::InvalidData(e.to_string()))?;
        staging
            .persist_noclobber(path)
            .map_err(|e| StoreError::InvalidData(e.to_string()))?;
        Ok(())
    }

    fn backup_config(&self) -> Result<String, StoreError> {
        self.preference("backup_config")?.ok_or(StoreError::MissingBackupConfig)
    }

    fn validate_backup_database(path: &Path) -> Result<(Self, Workspace), StoreError> {
        let source = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let integrity: String = source.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if integrity != "ok" {
            return Err(StoreError::InvalidData(integrity));
        }
        let mut copy = Connection::open_in_memory()?;
        {
            let backup = rusqlite::backup::Backup::new(&source, &mut copy)?;
            if backup.step(-1)? != rusqlite::backup::StepResult::Done {
                return Err(StoreError::InvalidData("backup is busy".into()));
            }
        }
        let validated = Self::from_connection(copy, SchemaCheck::Full)?;
        let workspace = validated.load_workspace()?;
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
        Ok((validated, workspace))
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
        let (validated, _) = Self::validate_backup_database(path)?;
        let restored_config = if let Some(config) = &self.config {
            let config = config.borrow();
            config.check_disk()?;
            Some(config::ConfigFile::parse(config.path.clone(), validated.backup_config()?)?)
        } else {
            None
        };
        let mut rollback = Connection::open_in_memory()?;
        copy_database(&self.connection, &mut rollback)?;
        // The pending document is committed with the DB and replayed after an interrupted restore.
        if let Some(config) = &restored_config {
            validated.connection.execute(
                "INSERT OR REPLACE INTO metadata VALUES ('pending_config',?1)",
                [&config.source],
            )?;
        }
        validated
            .connection
            .execute("DELETE FROM metadata WHERE key='backup_config'", [])?;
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
                    copy_database(&rollback, &mut self.connection)?;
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
