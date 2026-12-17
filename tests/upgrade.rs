use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use app::services::library::{
    DesktopPaths, KNOWN_MIGRATIONS, LibraryError, Locator, Receipt, ReceiptIdentity, ReceiptOrigin, prepare,
    read_receipt_in, receipt_bytes, sha256_file, sha256_hex, verify_schema_compatibility,
};
use app::services::recovery::{restore_backup, verify_backup};
use laravel::testing::prelude::*;
use rusqlite::Connection;
use tempfile::tempdir;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/upgrade");

fn load_fixture(database: &Path, name: &str) {
    let sql = fs::read_to_string(format!("{FIXTURES}/{name}")).unwrap();
    let connection = Connection::open(database).unwrap();
    connection.execute_batch(&sql).unwrap();
}

fn configure_database(database: &Path) -> laravel::Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("DATABASE_URL", format!("sqlite://{}?mode=rwc", database.display()))
        .create()
}

fn valid_receipt(key: &str, provider: &str) -> Receipt {
    Receipt {
        receipt_version: 1,
        installation_key: key.to_owned(),
        operation_key: format!("{key}{key}").chars().take(32).collect::<String>(),
        generation: 1,
        provider: provider.to_owned(),
        profile: "portable".to_owned(),
        identity: ReceiptIdentity {
            native_id: format!("org.example.{provider}"),
            version: "1.0.0".to_owned(),
            arch: "x86_64".to_owned(),
            channel: "stable".to_owned(),
        },
        origin: ReceiptOrigin {
            kind: "source".to_owned(),
            label: "Fixture".to_owned(),
            source_key: None,
        },
        artifact_pin: sha256_hex(provider.as_bytes()),
        inventory_digest: None,
        locator: Locator::Portable {
            entry: "payload/AppRun".to_owned(),
            working_dir: None,
        },
        exports: Vec::new(),
    }
}

#[test]
fn fixture_migrations_match_the_compiled_schema() {
    let migrations: Vec<String> = fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/database/migrations"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path().file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(migrations.len(), KNOWN_MIGRATIONS.len());
    for known in KNOWN_MIGRATIONS {
        assert!(migrations.iter().any(|name| name == known), "missing {known}");
    }
}

#[laravel::test]
async fn starter_database_migrates_forward_with_a_verified_backup(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let database = data.join("aio-pac-manager.sqlite");
    load_fixture(&database, "starter.sql");

    let guard = prepare(&data).unwrap();
    let backup = fs::read_dir(&guard.paths.backups)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(verify_backup(&backup).unwrap().schema, 3);
    drop(guard);

    let app = configure_database(&database);
    app.command("migrate --force").await.assert_successful();

    let connection = Connection::open(&database).unwrap();
    let migration_count: i64 = connection
        .query_row("SELECT count(*) FROM migrations", [], |row| row.get(0))
        .unwrap();
    assert_eq!(migration_count as usize, KNOWN_MIGRATIONS.len());
    let email: String = connection
        .query_row(
            "SELECT email FROM users WHERE email = 'starter@example.invalid'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(email, "starter@example.invalid");
    let cache: String = connection
        .query_row("SELECT value FROM cache WHERE key = 'starter-cache'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(cache, "\"kept\"");
    let has_installations: String = connection
        .query_row(
            "SELECT name FROM sqlite_master WHERE type='table' AND name='installations'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(has_installations, "installations");
    drop(connection);

    let paths = DesktopPaths::from_data_dir(&data);
    verify_schema_compatibility(&paths).unwrap();
    let reopened = prepare(&data).unwrap();
    assert_eq!(verify_backup(&backup).unwrap().schema, 3);
    drop(reopened);
    Ok(())
}

#[laravel::test]
async fn prior_candidate_fixture_preserves_receipts_sources_copies_and_operations(
    _app: Application,
) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let database = data.join("aio-pac-manager.sqlite");
    load_fixture(&database, "prior-0.1.0.sql");
    fs::create_dir_all(data.join("user-data")).unwrap();
    fs::write(data.join("user-data/document.txt"), b"preserved").unwrap();

    let baseline_receipts = {
        let connection = Connection::open(&database).unwrap();
        connection
            .prepare("SELECT public_key, receipt_digest FROM installations ORDER BY public_key")
            .unwrap()
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let guard = prepare(&data).unwrap();
    let backup_path = fs::read_dir(&guard.paths.backups)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(verify_backup(&backup_path).unwrap().schema, 9);
    drop(guard);

    let app = configure_database(&database);
    app.command("migrate --force").await.assert_successful();

    let connection = Connection::open(&database).unwrap();
    for table in ["users", "sources", "installations", "operations"] {
        let count: i64 = connection
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0))
            .unwrap();
        assert!(count > 0, "{table} fixture rows were lost");
    }
    let installations: i64 = connection
        .query_row("SELECT count(*) FROM installations", [], |row| row.get(0))
        .unwrap();
    assert_eq!(installations, 10);
    let migration_count: i64 = connection
        .query_row("SELECT count(*) FROM migrations", [], |row| row.get(0))
        .unwrap();
    assert_eq!(migration_count as usize, KNOWN_MIGRATIONS.len());
    let bindings: i64 = connection
        .query_row(
            "SELECT count(*) FROM installations WHERE update_binding_json IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(bindings, 0);
    let updates: i64 = connection
        .query_row("SELECT count(*) FROM installation_updates", [], |row| row.get(0))
        .unwrap();
    assert_eq!(updates, 0);
    let sources: i64 = connection
        .query_row("SELECT count(*) FROM sources WHERE retired_at IS NOT NULL", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(sources, 1);
    let active_sources: i64 = connection
        .query_row("SELECT count(*) FROM sources WHERE retired_at IS NULL", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(active_sources, 1);
    let unresolved: i64 = connection
        .query_row(
            "SELECT count(*) FROM operations WHERE state = 'awaiting_review'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(unresolved, 1);
    let after: Vec<(String, Option<String>)> = connection
        .prepare("SELECT public_key, receipt_digest FROM installations ORDER BY public_key")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(after, baseline_receipts);
    drop(connection);
    assert_eq!(fs::read(data.join("user-data/document.txt")).unwrap(), b"preserved");

    let backup_db = backup_path.join("database.sqlite");
    let backup_count: i64 = Connection::open(&backup_db)
        .unwrap()
        .query_row("SELECT count(*) FROM installations", [], |row| row.get(0))
        .unwrap();
    assert_eq!(backup_count, 10);
    Ok(())
}

#[test]
fn newer_schema_is_refused_without_mutating_the_database() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let database = data.join("aio-pac-manager.sqlite");
    load_fixture(&database, "prior-0.1.0.sql");
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "INSERT INTO migrations (migration, batch) VALUES ('2027_01_01_future_feature', 2);
             INSERT INTO migrations (migration, batch) VALUES ('2027_01_02_another_future_feature', 2);",
        )
        .unwrap();
    drop(connection);
    let before = sha256_file(&database).unwrap();

    let error = prepare(&data).unwrap_err();
    assert!(matches!(error, LibraryError::NewerSchema), "{error}");
    assert_eq!(sha256_file(&database).unwrap(), before);
    let entries = fs::read_dir(data.join("backups")).unwrap().count();
    assert_eq!(entries, 0);

    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "DELETE FROM migrations WHERE migration IN ('2027_01_01_future_feature', '2027_01_02_another_future_feature');",
        )
        .unwrap();
    drop(connection);
    drop(prepare(&data).unwrap());
}

#[test]
fn corrupted_database_and_unavailable_backup_disk_leave_no_partial_records() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let database = data.join("aio-pac-manager.sqlite");
    load_fixture(&database, "starter.sql");
    let before = sha256_file(&database).unwrap();
    let backups = data.join("backups");
    fs::create_dir_all(&backups).unwrap();
    fs::set_permissions(&backups, fs::Permissions::from_mode(0o555)).unwrap();
    let error = prepare(&data).unwrap_err();
    fs::set_permissions(&backups, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        matches!(error, LibraryError::Io(_) | LibraryError::Backup(_)),
        "{error}"
    );
    assert_eq!(sha256_file(&database).unwrap(), before);
    assert_eq!(fs::read_dir(&backups).unwrap().count(), 0);

    // A leftover partial backup from an interrupted run is removed, then a real one is written.
    fs::create_dir(backups.join("schema-3-interrupted")).unwrap();
    fs::write(backups.join("schema-3-interrupted/database.sqlite"), b"partial").unwrap();
    let guard = prepare(&data).unwrap();
    assert!(!backups.join("schema-3-interrupted").exists());
    assert_eq!(fs::read_dir(&guard.paths.backups).unwrap().count(), 1);
    drop(guard);

    // A corrupted database is rejected and leaves no partial backup directory behind.
    fs::write(&database, b"not a sqlite database").unwrap();
    let error = prepare(&data).unwrap_err();
    assert!(matches!(error, LibraryError::Backup(_)), "{error}");
    let schema_dirs = fs::read_dir(&backups)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("schema-"))
        .count();
    // The one earlier valid backup is retained; no new partial backup was added.
    assert_eq!(schema_dirs, 1);
}

#[laravel::test]
async fn failed_migration_transaction_rolls_back_all_schema_changes(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let database = data.join("aio-pac-manager.sqlite");
    load_fixture(&database, "prior-0.1.0.sql");
    {
        let connection = Connection::open(&database).unwrap();
        connection
            .execute_batch(
                "DELETE FROM migrations WHERE migration = '2026_12_12_050000_add_catalog_group_columns';
                 ALTER TABLE offers DROP COLUMN group_name;
                 ALTER TABLE offers DROP COLUMN group_summary;
                 ALTER TABLE offers DROP COLUMN canonical_id;
                 ALTER TABLE offers DROP COLUMN edition;
                 ALTER TABLE offers DROP COLUMN release_line;
                 ALTER TABLE offers DROP COLUMN auto_allowed;
                 ALTER TABLE offers DROP COLUMN group_registry_version;
                 ALTER TABLE catalog_state DROP COLUMN identity_version;
                 ALTER TABLE offers ADD COLUMN group_registry_version INTEGER NOT NULL DEFAULT 0;",
            )
            .unwrap();
    }
    drop(prepare(&data).unwrap());

    let app = configure_database(&database);
    let result = app.command("migrate --force").await;
    result.assert_failed();
    assert!(
        result.error_output().contains("050000_add_catalog_group_columns")
            || result.output().contains("050000_add_catalog_group_columns")
            || result.error_output().contains("duplicate column"),
        "unexpected migration failure: {} {}",
        result.output(),
        result.error_output()
    );

    let connection = Connection::open(&database).unwrap();
    let columns: Vec<String> = connection
        .prepare("SELECT name FROM pragma_table_info('offers')")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(!columns.contains(&"group_name".to_owned()), "partial column survived");
    assert!(
        columns.contains(&"group_registry_version".to_owned()),
        "the pre-existing column was lost"
    );
    let catalog_columns: Vec<String> = connection
        .prepare("SELECT name FROM pragma_table_info('catalog_state')")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(!catalog_columns.contains(&"identity_version".to_owned()));
    let recorded: i64 = connection
        .query_row(
            "SELECT count(*) FROM migrations WHERE migration = '2026_12_12_050000_add_catalog_group_columns'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(recorded, 0);
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    Ok(())
}

#[test]
fn verified_restore_replaces_database_and_reconciles_external_state() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&applications).unwrap();
    let database = data.join("aio-pac-manager.sqlite");
    load_fixture(&database, "prior-0.1.0.sql");

    let keys: Vec<(String, String)> = Connection::open(&database)
        .unwrap()
        .prepare("SELECT public_key, provider FROM installations WHERE state = 'installed' ORDER BY public_key")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let paths = DesktopPaths::from_data_dir(&data);
    for (key, provider) in &keys {
        let receipt = valid_receipt(key, provider);
        let bytes = receipt_bytes(&receipt).unwrap();
        let digest = sha256_hex(&bytes);
        let app_dir = paths.app_dir(key);
        fs::create_dir_all(&app_dir).unwrap();
        fs::write(app_dir.join("manifest.json"), &bytes).unwrap();
        let connection = Connection::open(&database).unwrap();
        connection
            .execute(
                "UPDATE installations SET receipt_json = ?1, receipt_digest = ?2 WHERE public_key = ?3",
                rusqlite::params![String::from_utf8(bytes).unwrap(), digest, key],
            )
            .unwrap();
    }
    fs::create_dir_all(data.join("user-data")).unwrap();
    fs::write(data.join("user-data/document.txt"), b"preserved").unwrap();
    let origin_operation_key = format!("{:032x}", 0x4000);

    drop(prepare(&data).unwrap());

    // Post-backup external state: a new copy plus missing and changed copies.
    let post_key = "f".repeat(32);
    let post_receipt = valid_receipt(&post_key, "tar");
    let post_bytes = receipt_bytes(&post_receipt).unwrap();
    fs::create_dir_all(paths.app_dir(&post_key)).unwrap();
    fs::write(paths.app_dir(&post_key).join("manifest.json"), &post_bytes).unwrap();
    {
        let connection = Connection::open(&database).unwrap();
        connection
            .execute(
                "INSERT INTO installations (public_key, ownership_key, app_key, provider, profile, native_id, version, arch, channel, display_name, state, revision, origin_json, artifact_pin, created_by_operation_key, receipt_json, receipt_digest, installed_at, created_at, updated_at) VALUES (?1, ?2, ?3, 'tar', 'portable', 'org.example.Post', '1.0.0', 'x86_64', 'stable', 'Post Backup', 'installed', 1, '{}', ?4, ?5, ?6, ?7, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
                rusqlite::params![
                    post_key,
                    "tar\0post\0x86_64".to_owned(),
                    "a".repeat(32),
                    sha256_hex(b"post"),
                    format!("{:032x}", 0x5000),
                    String::from_utf8(post_bytes).unwrap(),
                    sha256_hex(receipt_bytes(&post_receipt).unwrap())
                ],
            )
            .unwrap();
    }
    let missing_key = keys[0].0.clone();
    let changed_key = keys[1].0.clone();
    fs::remove_dir_all(paths.app_dir(&missing_key)).unwrap();
    fs::write(paths.app_dir(&changed_key).join("manifest.json"), b"{}").unwrap();

    let report = restore_backup(&data, &applications, None).unwrap();
    assert_eq!(report.backup.schema, 9);
    assert!(report.backup_name.starts_with("schema-"));
    let displaced = report.displaced_path.expect("previous database was retained");
    let displaced_count: i64 = Connection::open(displaced.join("database.sqlite"))
        .unwrap()
        .query_row("SELECT count(*) FROM installations", [], |row| row.get(0))
        .unwrap();
    assert_eq!(displaced_count, 10 + 1);

    let connection = Connection::open(&database).unwrap();
    let post_after: i64 = connection
        .query_row(
            "SELECT count(*) FROM installations WHERE public_key = ?1",
            [&post_key],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(post_after, 0, "the restored database came from the verified backup");
    let (state, code): (String, Option<String>) = connection
        .query_row(
            "SELECT state, problem_code FROM installations WHERE public_key = ?1",
            [&missing_key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(state, "needs_repair");
    assert_eq!(code.as_deref(), Some("reconcile_missing_copy"));
    let (state, code): (String, Option<String>) = connection
        .query_row(
            "SELECT state, problem_code FROM installations WHERE public_key = ?1",
            [&changed_key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(state, "needs_repair");
    assert_eq!(code.as_deref(), Some("reconcile_changed_copy"));
    assert!(
        report
            .restored_installations
            .iter()
            .any(|item| item.installation_key == missing_key && item.status == "missing_copy")
    );
    assert!(
        report
            .restored_installations
            .iter()
            .any(|item| item.installation_key == changed_key && item.status == "changed_copy")
    );
    assert!(report.untracked_copies.contains(&post_key));
    assert!(report.unresolved_operations.contains(&origin_operation_key));
    assert_eq!(fs::read(data.join("user-data/document.txt")).unwrap(), b"preserved");
    assert!(paths.app_dir(&post_key).join("manifest.json").is_file());
    let (_, matched_receipt) = read_receipt_in(&paths.app_dir(&keys[2].0)).unwrap();
    assert_eq!(matched_receipt.provider, keys[2].1);

    // The restored database opens cleanly with the supported build.
    verify_schema_compatibility(&DesktopPaths::from_data_dir(&data)).unwrap();
    drop(prepare(&data).unwrap());
}

#[test]
fn restore_requires_writers_stopped_and_refuses_tampered_backups() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    fs::create_dir_all(&data).unwrap();
    load_fixture(&data.join("aio-pac-manager.sqlite"), "starter.sql");
    let guard = prepare(&data).unwrap();
    let error = restore_backup(&data, &applications, None).unwrap_err();
    assert!(matches!(error, LibraryError::AlreadyOpen), "{error}");
    drop(guard);

    let backup = fs::read_dir(data.join("backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let backup_db = backup.join("database.sqlite");
    let mut bytes = fs::read(&backup_db).unwrap();
    bytes[0] ^= 0xff;
    fs::write(&backup_db, bytes).unwrap();
    let before = sha256_file(&data.join("aio-pac-manager.sqlite")).unwrap();
    let error = restore_backup(
        &data,
        &applications,
        Some(&backup.file_name().unwrap().to_string_lossy()),
    )
    .unwrap_err();
    assert!(matches!(error, LibraryError::InvalidBackup(_)), "{error}");
    assert_eq!(sha256_file(&data.join("aio-pac-manager.sqlite")).unwrap(), before);
}
