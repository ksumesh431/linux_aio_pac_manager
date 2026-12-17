use app::services::library::DATABASE_FILE;
use app::services::support;
use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;
use rusqlite::Connection;
use tempfile::tempdir;

#[laravel::test]
fn diagnostics_are_aggregate_and_redacted(_app: Application) {
    let temporary = tempdir().unwrap();
    let database = temporary.path().join(DATABASE_FILE);
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE migrations (id INTEGER PRIMARY KEY);
             INSERT INTO migrations DEFAULT VALUES;
             CREATE TABLE installations (
                 id INTEGER PRIMARY KEY, public_key TEXT, provider TEXT, state TEXT, display_name TEXT
             );
             INSERT INTO installations (public_key, provider, state, display_name)
                 VALUES ('0123456789abcdef0123456789abcdef', 'tar', 'installed', 'SECRET-APP-NAME');
             CREATE TABLE operations (
                 id INTEGER PRIMARY KEY, kind TEXT, state TEXT, phase TEXT, error_code TEXT,
                 updated_at TEXT, display_label TEXT, intent_json TEXT
             );
             INSERT INTO operations (kind, state, phase, error_code, updated_at, display_label, intent_json)
                 VALUES ('install', 'failed', NULL, 'input_changed', '2026-12-15 10:00:00',
                         'SECRET-LABEL', '{\"artifact_path\":\"/home/secret/file?q=secret\"}');",
        )
        .unwrap();
    drop(connection);

    let summary = support::diagnostics(temporary.path());
    let text = serde_json::to_string(&summary).unwrap();

    assert!(!text.contains("SECRET"), "{text}");
    assert!(!text.contains("/home/"), "{text}");
    assert!(!text.contains("?q="), "{text}");
    assert!(!text.contains("display_label"), "{text}");
    assert_eq!(summary["database"]["appliedMigrations"], 1);
    assert_eq!(summary["database"]["knownMigrations"], 10);
    assert_eq!(
        summary["installations"]["anonymizedKeys"][0].as_str().unwrap().len(),
        12
    );
    assert_eq!(summary["installations"]["byProvider"][0]["provider"], "tar");
    assert_eq!(summary["operations"][0]["errorCode"], "input_changed");
    assert_eq!(summary["failures"][0]["code"], "input_changed");
    assert!(summary["storage"]["apps"]["files"].as_u64().is_some());
}

#[laravel::test]
fn log_trim_keeps_five_files_and_caps_each_file() {
    let temporary = tempdir().unwrap();
    for index in 0..7 {
        let size = if index == 6 { 3 * 1024 * 1024 } else { 1024 };
        std::fs::write(temporary.path().join(format!("laravel-{index}.log")), vec![b'x'; size]).unwrap();
    }
    std::fs::write(temporary.path().join("notes.txt"), b"keep").unwrap();

    support::trim_logs(temporary.path(), 5, 2 * 1024 * 1024);

    let logs: Vec<_> = std::fs::read_dir(temporary.path())
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().extension().and_then(|extension| extension.to_str()) == Some("log"))
        .collect();
    assert_eq!(logs.len(), 5);
    for entry in logs {
        assert!(entry.metadata().unwrap().len() <= 2 * 1024 * 1024);
    }
    assert!(temporary.path().join("notes.txt").is_file());
}

#[laravel::test]
async fn diagnostics_route_is_desktop_only_and_redacted(app: Application) -> laravel::Result<()> {
    let temporary = tempdir().unwrap();
    let fake = TauriFake::new().with_data_dir(temporary.path().join("data"));
    let _tauri = app.swap(fake.handle());

    let response = app.get("/diagnostics").await;
    response.assert_ok();
    assert!(
        response
            .header("content-type")
            .is_some_and(|value| value.contains("text/plain")),
        "{:?}",
        response.header("content-type")
    );
    let text = response.text();
    assert!(text.contains("\"schema\": 1"), "{text}");
    assert!(text.contains("\"knownMigrations\": 10"), "{text}");
    assert!(!text.contains("/home/"), "{text}");
    Ok(())
}
