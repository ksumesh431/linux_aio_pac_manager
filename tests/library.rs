use std::ffi::OsStr;
use std::fs;

use app::services::library::{
    DATABASE_FILE, LibraryError, Locator, Receipt, ReceiptExport, ReceiptIdentity, ReceiptOrigin, generate_key,
    parse_receipt, prepare, read_receipt, receipt_digest, resolve_data_dir, sha256_hex, write_receipt,
};
use rusqlite::Connection;
use tempfile::tempdir;

#[test]
fn the_data_directory_follows_xdg_rules() {
    let resolved = resolve_data_dir(Some(OsStr::new("/tmp/xdg")), Some(OsStr::new("/home/user"))).unwrap();
    assert_eq!(resolved, std::path::Path::new("/tmp/xdg/com.kp.aiopacmanager"));

    let fallback = resolve_data_dir(Some(OsStr::new("relative")), Some(OsStr::new("/home/user"))).unwrap();
    assert_eq!(
        fallback,
        std::path::Path::new("/home/user/.local/share/com.kp.aiopacmanager")
    );

    assert!(matches!(
        resolve_data_dir(None, Some(OsStr::new("relative"))),
        Err(LibraryError::InvalidPath)
    ));
    assert!(matches!(resolve_data_dir(None, None), Err(LibraryError::InvalidPath)));
}

#[test]
fn only_one_desktop_window_can_hold_the_library() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");

    let first = prepare(&data).unwrap();
    assert!(data.join("locks/ui").is_file());
    assert!(matches!(prepare(&data), Err(LibraryError::AlreadyOpen)));

    drop(first);
    let third = prepare(&data).expect("the lock is released with its guard");
    drop(third);
}

#[test]
fn prepare_backs_up_the_database_before_migration() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();

    let database = data.join(DATABASE_FILE);
    let source = Connection::open(&database).unwrap();
    source
        .execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE migrations (migration TEXT NOT NULL);
             INSERT INTO migrations VALUES ('0001_01_01_000000_create_users_table');
             CREATE TABLE sample (value TEXT NOT NULL);
             INSERT INTO sample VALUES ('kept');",
        )
        .unwrap();

    let guard = prepare(&data).unwrap();
    let backup_dir = fs::read_dir(&guard.paths.backups)
        .unwrap()
        .next()
        .expect("a backup directory")
        .unwrap()
        .path();
    let summary = backup_dir.join("summary.json");
    assert!(summary.is_file());

    let backup = Connection::open(backup_dir.join("database.sqlite")).unwrap();
    let integrity: String = backup
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    let value: String = backup
        .query_row("SELECT value FROM sample", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    assert_eq!(value, "kept");
}

#[test]
fn old_verified_backups_are_rotated() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let database = data.join(DATABASE_FILE);
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch("CREATE TABLE migrations (migration TEXT NOT NULL); INSERT INTO migrations VALUES ('0001');")
        .unwrap();
    drop(connection);

    for _ in 0..3 {
        let guard = prepare(&data).unwrap();
        drop(guard);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    let backups = fs::read_dir(data.join("backups"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("schema-"))
        .count();
    assert_eq!(backups, 2);
}

#[test]
fn a_file_in_place_of_the_backup_directory_is_rejected() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("backups"), b"not a directory").unwrap();

    assert!(prepare(&data).is_err());
}

#[test]
fn flatpak_and_guest_receipt_shapes_are_supported() {
    let mut flatpak = fixture_receipt();
    flatpak.provider = "flatpak".to_owned();
    flatpak.profile = "flatpak-user".to_owned();
    flatpak.locator = Locator::Flatpak {
        scope: "user".to_owned(),
        reference: "app/org.example.Clock/x86_64/stable".to_owned(),
        origin: "fixture".to_owned(),
        commit: "a".repeat(64),
    };
    assert!(receipt_digest(&flatpak).is_ok());

    let mut guest = fixture_receipt();
    guest.provider = "apt".to_owned();
    guest.profile = "debian".to_owned();
    guest.locator = Locator::Guest {
        image_id: format!("sha256:{}", "b".repeat(64)),
        profile_digest: "c".repeat(64),
        package_identity: "clock=1.2.0:amd64".to_owned(),
        entry_id: generate_key(),
        executable: vec!["/usr/bin/clock".to_owned()],
        recipe_digest: None,
    };
    assert!(receipt_digest(&guest).is_ok());

    let mut wrong_scope = flatpak;
    wrong_scope.locator = Locator::Flatpak {
        scope: "system".to_owned(),
        reference: "app/org.example.Clock/x86_64/stable".to_owned(),
        origin: "fixture".to_owned(),
        commit: "a".repeat(64),
    };
    assert!(receipt_digest(&wrong_scope).is_err());
}

#[test]
fn a_symlinked_storage_directory_is_rejected() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let elsewhere = temp.path().join("elsewhere");
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&elsewhere).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&elsewhere, data.join("locks")).unwrap();

    assert!(matches!(prepare(&data), Err(LibraryError::UnsafePath)));
}

#[test]
fn a_read_only_data_directory_is_rejected() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&data, fs::Permissions::from_mode(0o500)).unwrap();
        let result = prepare(&data);
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(result.is_err());
    }
}

#[test]
fn a_receipt_round_trips_and_never_replaces_an_existing_one() {
    let temp = tempdir().unwrap();
    let apps = temp.path().join("apps");
    fs::create_dir_all(&apps).unwrap();
    let receipt = fixture_receipt();

    let digest = write_receipt(&apps, &receipt).unwrap();
    assert_eq!(digest, receipt_digest(&receipt).unwrap());
    assert_eq!(read_receipt(&apps, &receipt.installation_key).unwrap(), receipt);
    assert!(matches!(
        write_receipt(&apps, &receipt),
        Err(LibraryError::ReceiptExists)
    ));
}

#[test]
fn malformed_receipts_are_rejected() {
    let receipt = fixture_receipt();
    let mut value = serde_json::to_value(&receipt).unwrap();
    value["extra"] = serde_json::json!(true);
    assert!(parse_receipt(&serde_json::to_vec(&value).unwrap()).is_err());

    let mut wrong_version = receipt.clone();
    wrong_version.receipt_version = 2;
    assert!(parse_receipt(&serde_json::to_vec(&wrong_version).unwrap()).is_err());

    let mut traversal = receipt.clone();
    traversal.locator = Locator::Portable {
        entry: "../outside".to_owned(),
        working_dir: None,
    };
    assert!(parse_receipt(&serde_json::to_vec(&traversal).unwrap()).is_err());

    let mut uppercase = receipt;
    uppercase.installation_key = uppercase.installation_key.to_uppercase();
    assert!(parse_receipt(&serde_json::to_vec(&uppercase).unwrap()).is_err());
}

fn fixture_receipt() -> Receipt {
    let key = generate_key();
    Receipt {
        receipt_version: 1,
        installation_key: key.clone(),
        operation_key: generate_key(),
        generation: 1,
        provider: "appimage".to_owned(),
        profile: "portable".to_owned(),
        identity: ReceiptIdentity {
            native_id: "org.example.Clock".to_owned(),
            version: "1.2.0".to_owned(),
            arch: "x86_64".to_owned(),
            channel: "local".to_owned(),
        },
        origin: ReceiptOrigin {
            kind: "file".to_owned(),
            label: "Clock.AppImage".to_owned(),
            source_key: None,
        },
        artifact_pin: sha256_hex(b"clock"),
        inventory_digest: Some(sha256_hex(b"inventory")),
        locator: Locator::Portable {
            entry: "payload/app.AppImage".to_owned(),
            working_dir: None,
        },
        exports: vec![ReceiptExport {
            kind: "desktop".to_owned(),
            name: format!("com.kp.aiopacmanager.i{key}.desktop"),
            digest: sha256_hex(b"desktop"),
        }],
    }
}
