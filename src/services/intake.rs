use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::services::library::generate_key;

const MAX_FILES: usize = 8;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_BATCHES: usize = 16;
const READ_LIMIT: usize = 4 * 1024;
const MAX_BATCH_BYTES: u64 = 8 * 1024 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum IntakeError {
    #[error("choose between 1 and 8 files")]
    Count,
    #[error("intake storage failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("the intake task failed: {0}")]
    Join(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    AppImage,
    Deb,
    Rpm,
    Flatpak,
    FlatpakRef,
    FlatpakRepo,
    Tar,
    Unknown,
}

impl Family {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AppImage => "appimage",
            Self::Deb => "deb",
            Self::Rpm => "rpm",
            Self::Flatpak => "flatpak",
            Self::FlatpakRef => "flatpakref",
            Self::FlatpakRepo => "flatpakrepo",
            Self::Tar => "tar",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub intake_key: String,
    pub safe_name: String,
    pub family: &'static str,
    pub size_bytes: u64,
    pub sha256: String,
    pub provider_available: bool,
    pub reason_code: Option<&'static str>,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct Batch {
    pub key: String,
    items: Vec<Preview>,
    root: PathBuf,
}

impl Batch {
    #[must_use]
    pub fn view(&self) -> BatchView {
        BatchView {
            key: self.key.clone(),
            items: self.items.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchView {
    pub key: String,
    pub items: Vec<Preview>,
}

#[derive(Default)]
pub struct IntakeRegistry {
    batches: Mutex<VecDeque<Batch>>,
}

impl IntakeRegistry {
    pub fn insert(&self, batch: Batch) {
        let mut batches = self.batches.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        batches.push_back(batch);
        while batches.len() > MAX_BATCHES {
            if let Some(old) = batches.pop_front() {
                remove_staged(&old);
            }
        }
    }

    #[must_use]
    pub fn find(&self, key: &str) -> Option<BatchView> {
        let batches = self.batches.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        batches.iter().find(|batch| batch.key == key).map(Batch::view)
    }
}

/// Copy selected files into private staging, hash them, and classify their first bytes.
pub async fn accept_paths(
    registry: &IntakeRegistry,
    data_dir: &Path,
    paths: Vec<PathBuf>,
) -> Result<BatchView, IntakeError> {
    if paths.is_empty() || paths.len() > MAX_FILES {
        return Err(IntakeError::Count);
    }
    let total: u64 = paths
        .iter()
        .filter_map(|path| fs::metadata(path).ok())
        .map(|metadata| metadata.len())
        .sum();
    if total > MAX_BATCH_BYTES {
        return Err(IntakeError::Count);
    }

    let root = data_dir.to_path_buf();
    fs::create_dir_all(root.join("staging"))?;
    let copy_root = root.clone();
    let items = tokio::task::spawn_blocking(move || {
        paths
            .into_iter()
            .map(|path| stage_one(&copy_root, &path))
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|error| IntakeError::Join(error.to_string()))?;

    let batch = Batch {
        key: generate_key(),
        items,
        root,
    };
    let view = batch.view();
    registry.insert(batch);
    Ok(view)
}

fn stage_one(root: &Path, path: &Path) -> Preview {
    let intake_key = generate_key();
    let safe_name = safe_name(path);
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() && !metadata.file_type().is_symlink() => metadata,
        _ => {
            return Preview {
                intake_key,
                safe_name,
                family: Family::Unknown.as_str(),
                size_bytes: 0,
                sha256: String::new(),
                provider_available: false,
                reason_code: Some("not_a_file"),
                message: "Only regular files can be inspected.".to_owned(),
            };
        }
    };
    if metadata.len() > MAX_FILE_BYTES {
        return Preview {
            intake_key,
            safe_name,
            family: Family::Unknown.as_str(),
            size_bytes: metadata.len(),
            sha256: String::new(),
            provider_available: false,
            reason_code: Some("too_large"),
            message: "This file is larger than the 4 GiB preview limit.".to_owned(),
        };
    }

    let directory = root.join("staging").join(&intake_key);
    if let Err(error) = fs::create_dir_all(&directory) {
        return failed(
            intake_key,
            safe_name,
            metadata.len(),
            "storage_error",
            error.to_string(),
        );
    }
    let part = directory.join("input.part");
    let target = directory.join("input");
    let digest = match copy_and_hash(path, &part) {
        Ok(digest) => digest,
        Err(error) => {
            let _ = fs::remove_dir_all(&directory);
            return failed(intake_key, safe_name, metadata.len(), "unreadable", error.to_string());
        }
    };
    if let Err(error) = fs::rename(&part, &target) {
        let _ = fs::remove_dir_all(&directory);
        return failed(
            intake_key,
            safe_name,
            metadata.len(),
            "storage_error",
            error.to_string(),
        );
    }

    let family = classify(&target, &safe_name);
    let known = family != Family::Unknown;
    Preview {
        intake_key,
        safe_name,
        family: family.as_str(),
        size_bytes: metadata.len(),
        sha256: digest,
        provider_available: false,
        reason_code: Some(if known { "provider_unavailable" } else { "unsupported" }),
        message: if known {
            format!(
                "{} file recognized. Installation support is not available yet.",
                family.as_str()
            )
        } else {
            "This file type is not supported yet.".to_owned()
        },
    }
}

fn failed(intake_key: String, safe_name: String, size_bytes: u64, reason: &'static str, _detail: String) -> Preview {
    Preview {
        intake_key,
        safe_name,
        family: Family::Unknown.as_str(),
        size_bytes,
        sha256: String::new(),
        provider_available: false,
        reason_code: Some(reason),
        message: "The file could not be copied into private staging.".to_owned(),
    }
}

fn copy_and_hash(source: &Path, target: &Path) -> std::io::Result<String> {
    let mut input = File::open(source)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut output = options.open(target)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        output.write_all(&buffer[..read])?;
    }
    output.sync_all()?;
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn classify(path: &Path, name: &str) -> Family {
    let mut header = [0_u8; READ_LIMIT];
    let read = File::open(path)
        .and_then(|mut file| file.read(&mut header))
        .unwrap_or(0);
    let bytes = &header[..read];
    let lower = name.to_ascii_lowercase();

    if bytes.len() >= 11
        && bytes.starts_with(&[0x7f, b'E', b'L', b'F'])
        && bytes[8..10] == [0x41, 0x49]
        && (bytes[10] == 0x01 || bytes[10] == 0x02)
    {
        return Family::AppImage;
    }
    if bytes.starts_with(b"!<arch>\n") && lower.ends_with(".deb") {
        return Family::Deb;
    }
    if bytes.starts_with(&[0xed, 0xab, 0xee, 0xdb]) {
        return Family::Rpm;
    }
    if lower.ends_with(".flatpak") {
        return Family::Flatpak;
    }
    if lower.ends_with(".flatpakref") || bytes.starts_with(b"[Flatpak Ref]") {
        return Family::FlatpakRef;
    }
    if lower.ends_with(".flatpakrepo") || bytes.starts_with(b"[Flatpak Repo]") {
        return Family::FlatpakRepo;
    }
    if bytes.starts_with(&[0x1f, 0x8b])
        || bytes.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00])
        || bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd])
        || bytes.starts_with(b"BZh")
        || (bytes.len() > 262 && &bytes[257..262] == b"ustar")
    {
        return Family::Tar;
    }
    Family::Unknown
}

fn safe_name(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("selected file");
    let cleaned: String = name
        .chars()
        .filter(|character| !character.is_control())
        .take(160)
        .collect();
    if cleaned.is_empty() {
        "selected file".to_owned()
    } else {
        cleaned
    }
}

fn remove_staged(batch: &Batch) {
    for item in &batch.items {
        let _ = fs::remove_dir_all(batch.root.join("staging").join(&item.intake_key));
    }
}
