//! User-initiated, redacted support summary.
//!
//! The summary is intentionally aggregate-only: it never contains paths, URLs,
//! display labels, search text, cookies, credentials or raw process output.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

use crate::services::library::{DATABASE_FILE, KNOWN_MIGRATIONS, sha256_hex};

const OPERATION_LIMIT: i64 = 10;
const FAILURE_LIMIT: i64 = 10;
const ID_LIMIT: i64 = 20;
const SCAN_LIMIT: usize = 20_000;

#[must_use]
pub fn diagnostics(data_dir: &Path) -> Value {
    let database = data_dir.join(DATABASE_FILE);
    let connection = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY).ok();
    let applied = connection
        .as_ref()
        .and_then(|connection| count(connection, "SELECT count(*) FROM migrations"))
        .unwrap_or(0);

    json!({
        "schema": 1,
        "app": {
            "version": env!("CARGO_PKG_VERSION"),
            "debug": cfg!(debug_assertions),
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
        },
        "capabilities": {
            "flatpak": cfg!(feature = "flatpak"),
            "podman": in_path("podman"),
            "sessionType": std::env::var("XDG_SESSION_TYPE").ok(),
            "desktop": std::env::var("XDG_CURRENT_DESKTOP").ok(),
            "display": display(),
        },
        "database": {
            "present": database.is_file(),
            "bytes": std::fs::metadata(&database).map(|metadata| metadata.len()).unwrap_or(0),
            "appliedMigrations": applied,
            "knownMigrations": KNOWN_MIGRATIONS.len(),
        },
        "installations": installations(connection.as_ref()),
        "operations": operations(connection.as_ref()),
        "failures": failures(connection.as_ref()),
        "storage": {
            "apps": directory_stats(&data_dir.join("apps")),
            "staging": directory_stats(&data_dir.join("staging")),
            "backups": directory_stats(&data_dir.join("backups")),
            "retired": directory_stats(&data_dir.join("retired")),
        },
    })
}

/// Keep only the newest `keep` log files and cap each at `limit` bytes.
///
/// Daily files are written by the framework; trimming happens once at startup
/// before the logger opens its file, so a desktop launch never grows logs
/// without bound.
pub fn trim_logs(directory: &Path, keep: usize, limit: u64) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("log") {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        files.push((metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH), path));
    }
    files.sort_by_key(|left| std::cmp::Reverse(left.0));
    for (_, path) in files.iter().skip(keep) {
        let _ = std::fs::remove_file(path);
    }
    for (_, path) in files.iter().take(keep) {
        let Ok(metadata) = std::fs::metadata(path) else {
            continue;
        };
        if metadata.len() <= limit {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let start = bytes.len().saturating_sub(limit as usize);
        let _ = std::fs::write(path, &bytes[start..]);
    }
}

fn display() -> &'static str {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        "wayland"
    } else if std::env::var_os("DISPLAY").is_some() {
        "x11"
    } else {
        "none"
    }
}

fn in_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|directory| directory.join(program).is_file()))
}

fn installations(connection: Option<&Connection>) -> Value {
    let mut providers = Vec::new();
    let mut ids = Vec::new();
    if let Some(connection) = connection {
        if let Ok(mut statement) = connection.prepare(
            "SELECT provider, state, count(*) FROM installations GROUP BY provider, state ORDER BY provider, state",
        ) {
            let rows = statement.query_map([], |row| {
                Ok(json!({
                    "provider": row.get::<_, String>(0)?,
                    "state": row.get::<_, String>(1)?,
                    "count": row.get::<_, i64>(2)?,
                }))
            });
            if let Ok(rows) = rows {
                providers.extend(rows.flatten());
            }
        }
        if let Ok(mut statement) = connection.prepare("SELECT public_key FROM installations ORDER BY id DESC LIMIT ?1")
        {
            let rows = statement.query_map([ID_LIMIT], |row| row.get::<_, String>(0));
            if let Ok(rows) = rows {
                ids.extend(rows.flatten().map(|key| anonymized(&key)));
            }
        }
    }
    json!({ "byProvider": providers, "anonymizedKeys": ids })
}

fn operations(connection: Option<&Connection>) -> Vec<Value> {
    let Some(connection) = connection else {
        return Vec::new();
    };
    let Ok(mut statement) = connection.prepare(
        "SELECT kind, state, phase, error_code, CAST((julianday('now') - julianday(updated_at)) * 86400 AS INTEGER) FROM operations ORDER BY id DESC LIMIT ?1",
    ) else {
        return Vec::new();
    };
    let rows = statement.query_map([OPERATION_LIMIT], |row| {
        Ok(json!({
            "kind": row.get::<_, String>(0)?,
            "state": row.get::<_, String>(1)?,
            "phase": row.get::<_, Option<String>>(2)?,
            "errorCode": row.get::<_, Option<String>>(3)?,
            "ageSeconds": row.get::<_, Option<i64>>(4)?.unwrap_or(0),
        }))
    });
    rows.map(|rows| rows.flatten().collect()).unwrap_or_default()
}

fn failures(connection: Option<&Connection>) -> Vec<Value> {
    let Some(connection) = connection else {
        return Vec::new();
    };
    let Ok(mut statement) = connection.prepare(
        "SELECT error_code, count(*) FROM operations WHERE error_code IS NOT NULL GROUP BY error_code ORDER BY count(*) DESC LIMIT ?1",
    ) else {
        return Vec::new();
    };
    let rows = statement.query_map([FAILURE_LIMIT], |row| {
        Ok(json!({
            "code": row.get::<_, String>(0)?,
            "count": row.get::<_, i64>(1)?,
        }))
    });
    rows.map(|rows| rows.flatten().collect()).unwrap_or_default()
}

fn count(connection: &Connection, sql: &str) -> Option<i64> {
    connection.query_row(sql, [], |row| row.get(0)).ok()
}

fn anonymized(key: &str) -> String {
    sha256_hex(key)[..12].to_owned()
}

fn directory_stats(path: &Path) -> Value {
    let mut files = 0_u64;
    let mut bytes = 0_u64;
    let mut entries = 0_usize;
    let mut pending = vec![path.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(items) = std::fs::read_dir(&directory) else {
            continue;
        };
        for item in items.flatten() {
            entries += 1;
            if entries > SCAN_LIMIT {
                break;
            }
            let Ok(kind) = item.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(item.path());
            } else if kind.is_file() {
                files += 1;
                bytes += item.metadata().map(|metadata| metadata.len()).unwrap_or(0);
            }
        }
        if entries > SCAN_LIMIT {
            break;
        }
    }
    json!({ "files": files, "bytes": bytes, "truncated": entries > SCAN_LIMIT })
}
