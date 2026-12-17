//! Bounded live output logs for package operations.

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::services::library::require_public_key;

const MAX_TAIL_BYTES: u64 = 64 * 1024;

#[must_use]
pub fn logs_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("operation-logs")
}

fn valid(key: &str) -> bool {
    require_public_key(key).is_ok()
}

#[must_use]
pub fn log_path(data_dir: &Path, operation_key: &str) -> Option<PathBuf> {
    valid(operation_key).then(|| logs_dir(data_dir).join(format!("{operation_key}.log")))
}

#[must_use]
pub fn marker_path(data_dir: &Path, operation_key: &str) -> Option<PathBuf> {
    valid(operation_key).then(|| logs_dir(data_dir).join(format!("{operation_key}.auth")))
}

pub fn prepare(data_dir: &Path, operation_key: &str) -> std::io::Result<PathBuf> {
    let Some(path) = log_path(data_dir, operation_key) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the operation key is invalid",
        ));
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)?;
    Ok(path)
}

fn append_to_path(path: &Path, line: &str) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).mode(0o600).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

pub fn append_line(data_dir: &Path, operation_key: &str, line: &str) {
    if let Some(path) = log_path(data_dir, operation_key) {
        append_to_path(&path, line);
    }
}

/// Append a status line to one resolved operation log path.
pub fn append_path(path: &Path, line: &str) {
    append_to_path(path, line);
}

#[must_use]
pub fn read_tail(data_dir: &Path, operation_key: &str) -> String {
    let Some(path) = log_path(data_dir, operation_key) else {
        return String::new();
    };
    let Ok(mut file) = fs::File::open(&path) else {
        return String::new();
    };
    let Ok(metadata) = file.metadata() else {
        return String::new();
    };
    let start = metadata.len().saturating_sub(MAX_TAIL_BYTES);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    sanitize(&String::from_utf8_lossy(&bytes))
}

fn sanitize(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\u{1b}' => {
                if chars.peek() == Some(&'[') {
                    chars.next();
                    for next in chars.by_ref() {
                        if next.is_ascii_alphabetic() || next == '~' {
                            break;
                        }
                    }
                }
            }
            '\r' => output.push('\n'),
            '\n' | '\t' => output.push(ch),
            ch if ch.is_control() => {}
            ch => output.push(ch),
        }
    }
    output
}

/// Keep a bounded number of operation logs on startup.
pub fn prune(data_dir: &Path, keep: usize) {
    let dir = logs_dir(data_dir);
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("log") {
                return None;
            }
            let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
            Some((modified, path))
        })
        .collect();
    files.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    for (_, path) in files.into_iter().skip(keep) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_is_bounded_and_strips_terminal_control_codes() {
        let temp = tempfile::tempdir().unwrap();
        let key = "a".repeat(32);
        let path = prepare(temp.path(), &key).unwrap();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        write!(file, "\x1b[1mReading\x1b[0m\r\nDone\n").unwrap();
        assert_eq!(read_tail(temp.path(), &key), "Reading\n\nDone\n");
    }
}
