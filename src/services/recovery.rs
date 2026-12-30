//! Verified snapshot restore and post-restore ownership reconciliation.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use crate::services::library::{
    DesktopPaths, LibraryError, acquire_storage_lock, ensure_private_dir, generate_key, read_receipt_in, sha256_file,
    sha256_hex, verify_schema_compatibility,
};

const SUMMARY_LIMIT: u64 = 16 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupSummary {
    pub schema: i64,
    pub created_at: u64,
    pub integrity: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstallationReview {
    pub installation_key: String,
    pub state: String,
    pub status: String,
    pub problem_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub backup_name: String,
    pub backup: BackupSummary,
    pub displaced_path: Option<PathBuf>,
    pub restored_installations: Vec<InstallationReview>,
    pub untracked_copies: Vec<String>,
    pub unresolved_operations: Vec<String>,
}

/// Validate a backup directory's metadata, checksum, SQLite integrity and schema compatibility.
pub fn verify_backup(backup_dir: &Path) -> Result<BackupSummary, LibraryError> {
    if !backup_dir.is_dir() || backup_dir.is_symlink() {
        return Err(LibraryError::InvalidBackup(
            "the backup directory is missing".to_owned(),
        ));
    }
    let summary_path = backup_dir.join("summary.json");
    let metadata = fs::symlink_metadata(&summary_path)
        .map_err(|_| LibraryError::InvalidBackup("the backup summary is missing".to_owned()))?;
    if metadata.file_type().is_symlink() || metadata.len() > SUMMARY_LIMIT {
        return Err(LibraryError::InvalidBackup("the backup summary is unsafe".to_owned()));
    }
    let summary: BackupSummary = serde_json::from_slice(&fs::read(&summary_path)?)
        .map_err(|error| LibraryError::InvalidBackup(format!("the backup summary is invalid: {error}")))?;
    if summary.integrity != "ok" {
        return Err(LibraryError::InvalidBackup(
            "the recorded integrity check failed".to_owned(),
        ));
    }
    let database = backup_dir.join("database.sqlite");
    let db_metadata = fs::symlink_metadata(&database)
        .map_err(|_| LibraryError::InvalidBackup("the backup database is missing".to_owned()))?;
    if db_metadata.file_type().is_symlink() || !db_metadata.file_type().is_file() {
        return Err(LibraryError::InvalidBackup("the backup database is unsafe".to_owned()));
    }
    if db_metadata.len() != summary.bytes {
        return Err(LibraryError::InvalidBackup(
            "the backup size does not match its summary".to_owned(),
        ));
    }
    if sha256_file(&database)? != summary.sha256 {
        return Err(LibraryError::InvalidBackup(
            "the backup checksum does not match".to_owned(),
        ));
    }
    let connection = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| LibraryError::InvalidBackup(error.to_string()))?;
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| LibraryError::InvalidBackup(error.to_string()))?;
    if integrity != "ok" {
        return Err(LibraryError::InvalidBackup(format!(
            "the backup failed its integrity check: {integrity}"
        )));
    }
    let schema: i64 = connection
        .query_row("SELECT count(*) FROM migrations", [], |row| row.get(0))
        .map_err(|error| LibraryError::InvalidBackup(error.to_string()))?;
    if schema != summary.schema {
        return Err(LibraryError::InvalidBackup(
            "the backup schema count does not match its summary".to_owned(),
        ));
    }
    verify_migration_names(&connection)?;
    Ok(summary)
}

fn verify_migration_names(connection: &Connection) -> Result<(), LibraryError> {
    let mut statement = connection
        .prepare("SELECT migration FROM migrations ORDER BY migration")
        .map_err(|error| LibraryError::InvalidBackup(error.to_string()))?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|error| LibraryError::InvalidBackup(error.to_string()))?;
    let names: Vec<String> = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| LibraryError::InvalidBackup(error.to_string()))?;
    if names.len() > crate::services::library::KNOWN_MIGRATIONS.len() {
        return Err(LibraryError::NewerSchema);
    }
    Ok(())
}

fn select_backup(backups: &Path, requested: Option<&str>) -> Result<(String, PathBuf), LibraryError> {
    if let Some(name) = requested {
        if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) || name.starts_with('.') {
            return Err(LibraryError::InvalidBackup("the backup name is invalid".to_owned()));
        }
        return Ok((name.to_owned(), backups.join(name)));
    }
    let mut candidates: Vec<(u64, String, PathBuf)> = Vec::new();
    let entries = fs::read_dir(backups).map_err(|_| LibraryError::NoBackup)?;
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("schema-") || name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if verify_backup(&path).is_err() {
            continue;
        }
        let summary: BackupSummary =
            serde_json::from_slice(&fs::read(path.join("summary.json"))?).unwrap_or(BackupSummary {
                schema: 0,
                created_at: 0,
                integrity: String::new(),
                bytes: 0,
                sha256: String::new(),
            });
        candidates.push((summary.created_at, name, path));
    }
    candidates.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| right.1.cmp(&left.1)));
    candidates
        .into_iter()
        .next()
        .map(|(_, name, path)| (name, path))
        .ok_or(LibraryError::NoBackup)
}

/// Restore the latest (or named) verified backup with writers stopped and reconcile manifests.
pub fn restore_backup(
    data_dir: &Path,
    applications: &Path,
    backup_name: Option<&str>,
) -> Result<RestoreReport, LibraryError> {
    let paths = DesktopPaths::from_data_dir(data_dir);
    ensure_private_dir(&paths.data_dir)?;
    ensure_private_dir(&paths.locks)?;
    ensure_private_dir(&paths.backups)?;
    ensure_private_dir(&paths.apps)?;
    let _lock = acquire_storage_lock(&paths)?;
    let (name, backup_path) = select_backup(&paths.backups, backup_name)?;
    let summary = verify_backup(&backup_path)?;

    let stage = paths.data_dir.join(format!(".restore-{}", generate_key()));
    ensure_private_dir(&stage)?;
    let staged = stage.join("database.sqlite");
    let copy_result = (|| -> Result<(), LibraryError> {
        let bytes = fs::read(backup_path.join("database.sqlite"))?;
        let mut file = private_file(&staged)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        if sha256_hex(&bytes) != summary.sha256 {
            return Err(LibraryError::InvalidBackup(
                "the staged restore checksum does not match".to_owned(),
            ));
        }
        let connection = Connection::open_with_flags(&staged, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|error| LibraryError::InvalidBackup(error.to_string()))?;
        let integrity: String = connection
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .map_err(|error| LibraryError::InvalidBackup(error.to_string()))?;
        if integrity != "ok" {
            return Err(LibraryError::InvalidBackup(
                "the staged restore failed its integrity check".to_owned(),
            ));
        }
        Ok(())
    })();
    if let Err(error) = copy_result {
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }

    let displaced_path = if paths.database.exists() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let displaced = paths
            .backups
            .join(format!("displaced-{stamp}-{}", &generate_key()[..8]));
        ensure_private_dir(&displaced)?;
        for (suffix, target_name) in [
            ("", "database.sqlite"),
            ("-wal", "database.sqlite-wal"),
            ("-shm", "database.sqlite-shm"),
        ] {
            let source = PathBuf::from(format!("{}{suffix}", paths.database.display()));
            if source.exists()
                && let Err(error) = fs::rename(&source, displaced.join(target_name))
            {
                let _ = fs::remove_dir_all(&stage);
                return Err(LibraryError::Io(error));
            }
        }
        File::open(&displaced)?.sync_all()?;
        Some(displaced)
    } else {
        None
    };

    if let Err(error) = fs::rename(&staged, &paths.database) {
        let _ = fs::remove_dir_all(&stage);
        return Err(LibraryError::Io(error));
    }
    File::open(&paths.data_dir)?.sync_all()?;
    let _ = fs::remove_dir_all(&stage);
    verify_schema_compatibility(&paths)?;
    reconcile_after_restore(&paths, applications, name, summary, displaced_path)
}

fn reconcile_after_restore(
    paths: &DesktopPaths,
    applications: &Path,
    backup_name: String,
    backup: BackupSummary,
    displaced_path: Option<PathBuf>,
) -> Result<RestoreReport, LibraryError> {
    let connection = Connection::open(&paths.database).map_err(|error| LibraryError::Backup(error.to_string()))?;
    let mut statement = connection
        .prepare("SELECT public_key, state, receipt_digest FROM installations ORDER BY public_key")
        .map_err(|error| LibraryError::Backup(error.to_string()))?;
    let rows: Vec<(String, String, Option<String>)> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(|error| LibraryError::Backup(error.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| LibraryError::Backup(error.to_string()))?;
    drop(statement);

    let mut restored_installations = Vec::new();
    let mut tracked_keys = std::collections::BTreeSet::new();
    for (key, state, receipt_digest) in &rows {
        tracked_keys.insert(key.clone());
        if !matches!(state.as_str(), "installed" | "pending" | "updating") {
            restored_installations.push(InstallationReview {
                installation_key: key.clone(),
                state: state.clone(),
                status: if state == "removed" {
                    "removed_preserved".to_owned()
                } else {
                    "unchanged".to_owned()
                },
                problem_code: None,
            });
            continue;
        }
        let app_dir = paths.app_dir(key);
        let mut problem = None;
        let mut status = "matched".to_owned();
        if !app_dir.is_dir() || app_dir.is_symlink() {
            problem = Some("reconcile_missing_copy".to_owned());
            status = "missing_copy".to_owned();
        } else {
            match read_receipt_in(&app_dir) {
                Ok((bytes, receipt)) => {
                    let manifest_digest = sha256_hex(&bytes);
                    if receipt_digest.as_deref() != Some(manifest_digest.as_str())
                        || Some(receipt.installation_key.as_str()) != Some(key.as_str())
                        || crate::services::library::receipt_digest(&receipt).ok().as_deref()
                            != Some(manifest_digest.as_str())
                    {
                        problem = Some("reconcile_changed_copy".to_owned());
                        status = "changed_copy".to_owned();
                    } else {
                        let missing_export = receipt
                            .exports
                            .iter()
                            .any(|export| !applications.join(&export.name).exists());
                        if missing_export {
                            problem = Some("reconcile_missing_export".to_owned());
                            status = "missing_export".to_owned();
                        }
                    }
                }
                Err(_) => {
                    problem = Some("reconcile_changed_copy".to_owned());
                    status = "changed_copy".to_owned();
                }
            }
        }
        if let Some(code) = &problem {
            connection
                .execute(
                    "UPDATE installations SET state = 'needs_repair', problem_code = ?1, \
                     revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE public_key = ?2",
                    rusqlite::params![code, key],
                )
                .map_err(|error| LibraryError::Backup(error.to_string()))?;
        }
        restored_installations.push(InstallationReview {
            installation_key: key.clone(),
            state: if problem.is_some() {
                "needs_repair".to_owned()
            } else {
                state.clone()
            },
            status,
            problem_code: problem,
        });
    }

    let mut untracked_copies = Vec::new();
    if let Ok(entries) = fs::read_dir(&paths.apps) {
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !entry.path().is_dir() {
                continue;
            }
            if !tracked_keys.contains(&name) {
                untracked_copies.push(name);
            }
        }
    }
    untracked_copies.sort();

    let mut unresolved_operations = Vec::new();
    if let Ok(mut ops) = connection.prepare(
        "SELECT public_key FROM operations WHERE state NOT IN ('succeeded','cancelled','failed') ORDER BY public_key",
    ) && let Ok(rows) = ops.query_map([], |row| row.get::<_, String>(0))
    {
        unresolved_operations.extend(rows.filter_map(Result::ok));
    }
    Ok(RestoreReport {
        backup_name,
        backup,
        displaced_path,
        restored_installations,
        untracked_copies,
        unresolved_operations,
    })
}

fn private_file(path: &Path) -> Result<File, LibraryError> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}
