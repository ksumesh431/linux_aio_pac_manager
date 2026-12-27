//! Bounded, read-only tar archive inspection and extraction.
//!
//! Nothing here invokes a system tar binary or an archive-supplied installer.
//! Names are normalized once and the same normalization is used for extraction.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tar::EntryType;

pub const MAX_ENTRIES: usize = 100_000;
pub const MAX_DEPTH: usize = 32;
pub const MAX_COMPONENT: usize = 255;
pub const MAX_PATH: usize = 1024;
pub const MAX_EXPANDED: u64 = 8 * 1024 * 1024 * 1024;
pub const MAX_RATIO: u64 = 100;
const DESKTOP_LIMIT: usize = 64 * 1024;
const ICON_LIMIT: usize = 1024 * 1024;
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    Tar,
    Gzip,
    Xz,
    Zstd,
    Bzip2,
}

impl Compression {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tar => "tar",
            Self::Gzip => "tar.gzip",
            Self::Xz => "tar.xz",
            Self::Zstd => "tar.zstd",
            Self::Bzip2 => "tar.bzip2",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveError {
    pub code: &'static str,
    pub message: String,
}

impl ArchiveError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    File,
    Dir,
}

impl EntryKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Dir => "dir",
        }
    }
}

/// How a file the user accepted differs from the one that was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SinceInstall {
    Added,
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryEntry {
    pub path: String,
    pub kind: EntryKind,
    pub mode: u32,
    pub bytes: u64,
    #[serde(default)]
    pub sha256: Option<String>,
    // Left out when empty, so existing inventories keep their digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since_install: Option<SinceInstall>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    pub version: u32,
    pub paths: Vec<InventoryEntry>,
}

impl Inventory {
    #[must_use]
    pub fn new(mut paths: Vec<InventoryEntry>) -> Self {
        paths.sort_by(|left, right| left.path.cmp(&right.path));
        Self { version: 1, paths }
    }

    pub fn to_json(&self) -> Result<Vec<u8>, ArchiveError> {
        serde_json::to_vec(self)
            .map_err(|error| ArchiveError::new("invalid_inventory", format!("cannot encode inventory: {error}")))
    }

    #[must_use]
    pub fn digest(&self) -> String {
        let json = serde_json::to_vec(self).unwrap_or_default();
        hex(&Sha256::digest(json))
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, ArchiveError> {
        let inventory: Self = serde_json::from_slice(bytes)
            .map_err(|error| ArchiveError::new("invalid_inventory", format!("cannot read inventory: {error}")))?;
        if inventory.version != 1 {
            return Err(ArchiveError::new("invalid_inventory", "unsupported inventory version"));
        }
        Ok(inventory)
    }
}

#[derive(Debug, Clone)]
pub struct ArchiveEntry {
    pub path: String,
    pub kind: EntryKind,
    pub mode: u32,
    pub bytes: u64,
    pub sha256: Option<String>,
    pub executable: bool,
    pub is_elf: bool,
}

#[derive(Debug, Clone)]
pub struct ArchiveMetadata {
    pub name: Option<String>,
    pub native_id: Option<String>,
    pub version: Option<String>,
    pub icon: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct ArchivePreview {
    pub compression: Compression,
    pub wrapper: Option<String>,
    pub entries: Vec<ArchiveEntry>,
    pub inventory: Inventory,
    pub total_bytes: u64,
    pub entry: Option<String>,
    pub choices: Vec<String>,
    pub metadata: ArchiveMetadata,
}

#[derive(Debug, Clone, Copy)]
pub struct ArchiveLimits {
    pub max_entries: usize,
    pub max_depth: usize,
    pub max_component: usize,
    pub max_path: usize,
    pub max_expanded: u64,
    pub max_ratio: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entries: MAX_ENTRIES,
            max_depth: MAX_DEPTH,
            max_component: MAX_COMPONENT,
            max_path: MAX_PATH,
            max_expanded: MAX_EXPANDED,
            max_ratio: MAX_RATIO,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TarMarkers {
    Generic,
    Pacman,
    Aur,
    Xbps,
    Slackware,
    Incomplete,
    Ambiguous,
}

/// Identify the compression from content, never the extension alone.
pub fn detect(path: &Path) -> Result<Compression, ArchiveError> {
    let mut file = File::open(path).map_err(io_error)?;
    let mut header = [0_u8; 512];
    let read = file.read(&mut header).map_err(io_error)?;
    let bytes = &header[..read];
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return Ok(Compression::Gzip);
    }
    if bytes.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
        return Ok(Compression::Xz);
    }
    if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        return Ok(Compression::Zstd);
    }
    if bytes.starts_with(b"BZh") {
        return Ok(Compression::Bzip2);
    }
    if bytes.len() > 262 && &bytes[257..262] == b"ustar" {
        return Ok(Compression::Tar);
    }
    Err(ArchiveError::new(
        "unsupported_compression",
        "the archive is not plain tar, gzip, xz, zstd or bzip2",
    ))
}

/// Find packaging markers without extracting anything. The scan is bounded but
/// complete for the allowed entry count; first-match decisions are not allowed.
pub fn markers(path: &Path, filename: &str) -> Result<TarMarkers, ArchiveError> {
    let compression = detect(path)?;
    let reader = decoder(path, compression)?;
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(archive_io_error)?;
    let mut aur_pkgbuild = 0_usize;
    let mut aur_srcinfo = 0_usize;
    let mut pacman = 0_usize;
    let mut files_plist = 0_usize;
    let mut props_plist = 0_usize;
    let mut slackware_desc = 0_usize;
    let mut slack_hook = 0_usize;
    let mut system_prefix = false;
    let mut nested = false;
    let mut desc_prefix: Option<String> = None;
    for (index, entry) in entries.enumerate() {
        if index >= MAX_ENTRIES {
            return Err(ArchiveError::new(
                "too_many_entries",
                "the archive has too many entries",
            ));
        }
        let mut entry = entry.map_err(archive_io_error)?;
        if !matches!(entry.header().entry_type(), EntryType::Regular | EntryType::Directory) {
            continue;
        }
        let Some(path) = entry_path(&entry)? else {
            continue;
        };
        let name = path.rsplit('/').next().unwrap_or(&path);
        let is_file = entry.header().entry_type() == EntryType::Regular;
        match name {
            ".SRCINFO" => aur_srcinfo += 1,
            "PKGBUILD" => aur_pkgbuild += 1,
            ".PKGINFO" => pacman += 1,
            "files.plist" => {
                files_plist += 1;
                if path != "files.plist" {
                    nested = true;
                }
            }
            "props.plist" => {
                props_plist += 1;
                if path != "props.plist" {
                    nested = true;
                }
            }
            "slack-desc" if is_file => {
                if path != "install/slack-desc" {
                    nested = true;
                }
                slackware_desc += 1;
                if desc_prefix.is_none() {
                    let mut body = Vec::new();
                    entry
                        .by_ref()
                        .take(8 * 1024)
                        .read_to_end(&mut body)
                        .map_err(archive_io_error)?;
                    desc_prefix = String::from_utf8_lossy(&body)
                        .lines()
                        .find_map(|line| line.split_once(':').map(|(name, _)| name.trim().to_owned()));
                }
            }
            "doinst.sh" | "douninst.sh" if path.starts_with("install/") => slack_hook += 1,
            _ => {}
        }
        if path.starts_with("usr/")
            || path.starts_with("opt/")
            || path.starts_with("etc/")
            || path.starts_with("bin/")
            || path.starts_with("sbin/")
            || path.starts_with("lib/")
            || path.starts_with("lib64/")
            || path.starts_with("var/")
        {
            system_prefix = true;
        }
    }

    let package_name = slackware_name(filename);
    let xbps = files_plist > 0 || props_plist > 0;
    let xbps_complete = files_plist == 1 && props_plist == 1 && !nested;
    let slackware = slackware_desc > 0;
    let slackware_complete = slackware
        && slackware_desc == 1
        && !nested
        && system_prefix
        && package_name
            .as_deref()
            .is_some_and(|name| desc_prefix.as_deref() == Some(name));
    let incomplete = xbps && !xbps_complete
        || (slackware && !slackware_complete)
        || (slack_hook > 0 && !slackware)
        || aur_pkgbuild > 1
        || aur_srcinfo > 1
        || pacman > 1
        || nested
        || (package_name.is_some() && system_prefix && !slackware);
    let aur = aur_pkgbuild + aur_srcinfo;
    let families = [aur > 0, pacman > 0, xbps_complete, slackware_complete]
        .into_iter()
        .filter(|flag| *flag)
        .count();
    Ok(if incomplete || families > 1 {
        TarMarkers::Incomplete
    } else if pacman > 0 {
        TarMarkers::Pacman
    } else if aur > 0 {
        TarMarkers::Aur
    } else if xbps_complete {
        TarMarkers::Xbps
    } else if slackware_complete {
        TarMarkers::Slackware
    } else {
        TarMarkers::Generic
    })
}

fn slackware_name(filename: &str) -> Option<String> {
    let lower = filename.to_ascii_lowercase();
    let stem = [
        ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tgz", ".txz", ".tar", ".xbps", ".apk",
    ]
    .iter()
    .find_map(|suffix| lower.strip_suffix(suffix))
    .unwrap_or(&lower);
    let parts: Vec<&str> = stem.rsplitn(4, '-').collect();
    if parts.len() != 4 {
        return None;
    }
    let build = parts[0];
    let arch = parts[1];
    let version = parts[2];
    let name = parts[3];
    if name.is_empty()
        || version.is_empty()
        || !version.starts_with(|character: char| character.is_ascii_digit())
        || !build.chars().all(|character| character.is_ascii_digit())
        || !(arch.contains("x86_64")
            || arch.contains("i386")
            || arch.contains("i486")
            || arch.contains("i586")
            || arch.contains("i686")
            || arch.contains("aarch64")
            || arch.contains("arm")
            || arch == "noarch")
    {
        return None;
    }
    Some(name.to_owned())
}

/// Inspect an archive and collect its bounded inventory and entry candidates.
pub fn inspect(path: &Path) -> Result<ArchivePreview, ArchiveError> {
    inspect_with(path, ArchiveLimits::default())
}

pub fn inspect_with(path: &Path, limits: ArchiveLimits) -> Result<ArchivePreview, ArchiveError> {
    let compression = detect(path)?;
    let compressed_bytes = fs::metadata(path).map_err(io_error)?.len();
    let reader = decoder(path, compression)?;
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(archive_io_error)?;

    let mut raw: Vec<ArchiveEntry> = Vec::new();
    let mut total_bytes = 0_u64;
    let mut metadata_files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut icon_files: Vec<(String, Vec<u8>)> = Vec::new();

    for entry in entries {
        let mut entry = entry.map_err(archive_io_error)?;
        let entry_type = entry.header().entry_type();
        let raw_path = entry_path(&entry)?;
        let Some(raw_path) = raw_path else {
            continue;
        };
        let kind = match entry_type {
            EntryType::Directory => EntryKind::Dir,
            EntryType::Regular => EntryKind::File,
            _ => {
                return Err(ArchiveError::new(
                    "unsafe_entry",
                    format!("the archive contains an unsupported entry type at {raw_path}"),
                ));
            }
        };
        let mode = entry.header().mode().map_err(archive_io_error)?;
        // Special mode bits are ignored: inventory modes below are always
        // normalized to 0700/0500/0600 and never preserve setuid/setgid/sticky.
        if raw.len() >= limits.max_entries {
            return Err(ArchiveError::new(
                "too_many_entries",
                "the archive has too many entries",
            ));
        }
        let name = raw_path.rsplit('/').next().unwrap_or(&raw_path).to_owned();
        let capture = if name.ends_with(".desktop") {
            Some(DESKTOP_LIMIT)
        } else if name == ".DirIcon" || name.ends_with(".png") {
            Some(ICON_LIMIT)
        } else {
            None
        };
        let bytes = if kind == EntryKind::File {
            read_file(&mut entry, &mut total_bytes, compressed_bytes, &limits, capture)?
        } else {
            None
        };
        let (sha256, executable, is_elf) = match bytes.as_ref() {
            Some(bytes) => (Some(bytes.sha256.clone()), mode & 0o111 != 0, bytes.is_elf),
            None => (None, false, false),
        };
        if kind == EntryKind::File
            && let Some(body) = bytes.as_ref().and_then(|bytes| bytes.captured.clone())
        {
            if name.ends_with(".desktop") {
                metadata_files.push((raw_path.clone(), body));
            } else {
                icon_files.push((raw_path.clone(), body));
            }
        }
        raw.push(ArchiveEntry {
            path: raw_path,
            kind,
            mode,
            bytes: bytes.map_or(0, |bytes| bytes.bytes),
            sha256,
            executable,
            is_elf,
        });
    }

    let wrapper = common_wrapper(&raw);
    let mut final_entries = Vec::with_capacity(raw.len());
    for entry in &raw {
        let Some(path) = strip_wrapper(&entry.path, wrapper.as_deref()) else {
            continue;
        };
        if path.is_empty() {
            continue;
        }
        let mode = match entry.kind {
            EntryKind::Dir => 0o700,
            EntryKind::File if entry.executable && entry.is_elf => 0o500,
            EntryKind::File => 0o600,
        };
        final_entries.push(ArchiveEntry {
            path,
            kind: entry.kind,
            mode,
            bytes: entry.bytes,
            sha256: entry.sha256.clone(),
            executable: entry.executable && entry.is_elf,
            is_elf: entry.is_elf,
        });
    }
    add_parent_dirs(&mut final_entries);
    validate_tree(&final_entries, &limits)?;
    final_entries.sort_by(|left, right| left.path.cmp(&right.path));

    let inventory = Inventory::new(
        final_entries
            .iter()
            .map(|entry| InventoryEntry {
                path: entry.path.clone(),
                kind: entry.kind,
                mode: entry.mode,
                bytes: entry.bytes,
                sha256: entry.sha256.clone(),
                since_install: None,
            })
            .collect(),
    );
    let metadata = archive_metadata(wrapper.as_deref(), &metadata_files, &icon_files);
    let (entry, choices) = choose_entry(&final_entries, &metadata_files, wrapper.as_deref());
    if choices.len() > 64 {
        return Err(ArchiveError::new(
            "too_many_entrypoints",
            "the archive has too many plausible executable entries",
        ));
    }

    Ok(ArchivePreview {
        compression,
        wrapper,
        entries: final_entries,
        inventory,
        total_bytes,
        entry,
        choices,
        metadata,
    })
}

struct FileBytes {
    bytes: u64,
    sha256: String,
    is_elf: bool,
    captured: Option<Vec<u8>>,
}

fn read_file(
    entry: &mut tar::Entry<'_, Box<dyn Read>>,
    total: &mut u64,
    compressed_bytes: u64,
    limits: &ArchiveLimits,
    capture_limit: Option<usize>,
) -> Result<Option<FileBytes>, ArchiveError> {
    let mut hasher = Sha256::new();
    let mut captured = capture_limit.map(|_| Vec::new());
    let mut count = 0_u64;
    let mut first = [0_u8; 64];
    let mut first_len = 0_usize;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = entry.read(&mut buffer).map_err(archive_io_error)?;
        if read == 0 {
            break;
        }
        if first_len < first.len() {
            let copy = (first.len() - first_len).min(read);
            first[first_len..first_len + copy].copy_from_slice(&buffer[..copy]);
            first_len += copy;
        }
        hasher.update(&buffer[..read]);
        if let (Some(captured), Some(limit)) = (captured.as_mut(), capture_limit)
            && captured.len() + read <= limit
        {
            captured.extend_from_slice(&buffer[..read]);
        } else if capture_limit.is_some() {
            captured = None;
        }
        count = count
            .checked_add(read as u64)
            .ok_or_else(|| ArchiveError::new("too_large", "the archive expands too far"))?;
        *total = total
            .checked_add(read as u64)
            .ok_or_else(|| ArchiveError::new("too_large", "the archive expands too far"))?;
        if *total > limits.max_expanded {
            return Err(ArchiveError::new(
                "too_large",
                "the archive expands past the size limit",
            ));
        }
        if compressed_bytes > 0 && *total > compressed_bytes.saturating_mul(limits.max_ratio) {
            return Err(ArchiveError::new(
                "expansion_limit",
                "the archive expands past the allowed ratio",
            ));
        }
    }
    let is_elf = first_len >= 20
        && first[0..4] == [0x7f, b'E', b'L', b'F']
        && first[4] == 2
        && first[5] == 1
        && u16::from_le_bytes([first[18], first[19]]) == host_machine();
    Ok(Some(FileBytes {
        bytes: count,
        sha256: hex(&hasher.finalize()),
        is_elf,
        captured,
    }))
}

fn host_machine() -> u16 {
    match std::env::consts::ARCH {
        "x86_64" => 62,
        "aarch64" => 183,
        "x86" => 3,
        "arm" => 40,
        _ => 0,
    }
}

fn common_wrapper(entries: &[ArchiveEntry]) -> Option<String> {
    let mut wrapper: Option<&str> = None;
    let mut nested = false;
    for entry in entries {
        if let Some((first, _)) = entry.path.split_once('/') {
            nested = true;
            match wrapper {
                None => wrapper = Some(first),
                Some(current) if current == first => {}
                Some(_) => return None,
            }
        } else if entry.kind == EntryKind::File {
            return None;
        }
    }
    if !nested {
        return None;
    }
    let wrapper = wrapper?;
    if matches!(
        wrapper,
        "bin" | "sbin" | "usr" | "lib" | "lib32" | "lib64" | "share" | "etc" | "opt"
    ) {
        return None;
    }
    for entry in entries {
        if entry.path != wrapper && !entry.path.starts_with(&format!("{wrapper}/")) {
            return None;
        }
    }
    Some(wrapper.to_owned())
}

fn strip_wrapper(path: &str, wrapper: Option<&str>) -> Option<String> {
    match wrapper {
        Some(wrapper) => {
            if path == wrapper {
                Some(String::new())
            } else {
                path.strip_prefix(wrapper)
                    .and_then(|rest| rest.strip_prefix('/'))
                    .map(str::to_owned)
            }
        }
        None => Some(path.to_owned()),
    }
}

fn add_parent_dirs(entries: &mut Vec<ArchiveEntry>) {
    let mut dirs = std::collections::BTreeSet::new();
    for entry in entries.iter() {
        let mut parts: Vec<&str> = entry.path.split('/').collect();
        parts.pop();
        let mut prefix = String::new();
        for part in parts {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            dirs.insert(prefix.clone());
        }
    }
    for dir in dirs {
        if !entries
            .iter()
            .any(|entry| entry.path == dir && entry.kind == EntryKind::Dir)
        {
            entries.push(ArchiveEntry {
                path: dir,
                kind: EntryKind::Dir,
                mode: 0o700,
                bytes: 0,
                sha256: None,
                executable: false,
                is_elf: false,
            });
        }
    }
}

fn validate_tree(entries: &[ArchiveEntry], limits: &ArchiveLimits) -> Result<(), ArchiveError> {
    let mut seen = BTreeMap::new();
    for entry in entries {
        if seen.insert(entry.path.clone(), entry.kind).is_some() {
            return Err(ArchiveError::new(
                "duplicate_path",
                format!("the archive contains {} more than once", entry.path),
            ));
        }
        validate_relative(&entry.path, limits)?;
    }
    for path in seen.keys() {
        let parts: Vec<&str> = path.split('/').collect();
        for index in 1..parts.len() {
            let prefix = parts[..index].join("/");
            if seen.get(&prefix) == Some(&EntryKind::File) {
                return Err(ArchiveError::new(
                    "path_collision",
                    format!("{prefix} is both a file and a directory"),
                ));
            }
        }
    }
    Ok(())
}

fn validate_relative(path: &str, limits: &ArchiveLimits) -> Result<(), ArchiveError> {
    if path.is_empty() || path.len() > limits.max_path || path.starts_with('/') || path.contains('\\') {
        return Err(ArchiveError::new(
            "unsafe_path",
            "an archive path is absolute or too long",
        ));
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() > limits.max_depth {
        return Err(ArchiveError::new("too_deep", "an archive path is too deep"));
    }
    for part in parts {
        if part.is_empty() || part == "." || part == ".." {
            return Err(ArchiveError::new("unsafe_path", "an archive path escapes its root"));
        }
        if part.len() > limits.max_component || part.chars().any(char::is_control) {
            return Err(ArchiveError::new("unsafe_path", "an archive path component is unsafe"));
        }
    }
    Ok(())
}

fn is_runtime_helper(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name.ends_with(".so")
        || name.contains(".so.")
        || matches!(
            name.as_str(),
            "chrome-sandbox" | "chrome_crashpad_handler" | "updater_bootstrap"
        )
}

fn choose_entry(
    entries: &[ArchiveEntry],
    metadata_files: &[(String, Vec<u8>)],
    wrapper: Option<&str>,
) -> (Option<String>, Vec<String>) {
    let candidates: Vec<&ArchiveEntry> = entries
        .iter()
        .filter(|entry| {
            entry.kind == EntryKind::File && entry.executable && entry.is_elf && !is_runtime_helper(&entry.path)
        })
        .collect();
    if candidates.is_empty() {
        return (None, Vec::new());
    }
    if let Some(app_run) = candidates.iter().find(|entry| entry.path == "AppRun") {
        return (Some(app_run.path.clone()), Vec::new());
    }
    for (desktop_path, body) in metadata_files {
        let Some(desktop_path) = strip_wrapper(desktop_path, wrapper) else {
            continue;
        };
        let Some(exec) = desktop_exec(body) else {
            continue;
        };
        if exec.starts_with('/') || exec.split_whitespace().count() != 1 {
            continue;
        }
        let exec = exec.strip_prefix("./").unwrap_or(&exec).to_owned();
        let directory = desktop_path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
        let resolved = if directory.is_empty() {
            exec
        } else {
            format!("{directory}/{exec}")
        };
        if let Some(candidate) = candidates.iter().find(|entry| entry.path == resolved) {
            return (Some(candidate.path.clone()), Vec::new());
        }
    }
    let top_level: Vec<&ArchiveEntry> = candidates
        .iter()
        .copied()
        .filter(|entry| !entry.path.contains('/'))
        .collect();
    if top_level.len() == 1 {
        return (Some(top_level[0].path.clone()), Vec::new());
    }
    let bin: Vec<&ArchiveEntry> = candidates
        .iter()
        .copied()
        .filter(|entry| entry.path.starts_with("bin/") && entry.path[4..].find('/').is_none())
        .collect();
    if bin.len() == 1 {
        return (Some(bin[0].path.clone()), Vec::new());
    }
    let choices = candidates.iter().map(|entry| entry.path.clone()).collect();
    (None, choices)
}

fn archive_metadata(
    wrapper: Option<&str>,
    metadata_files: &[(String, Vec<u8>)],
    icon_files: &[(String, Vec<u8>)],
) -> ArchiveMetadata {
    let mut metadata = ArchiveMetadata {
        name: None,
        native_id: None,
        version: None,
        icon: None,
    };
    let mut icon_name = None;
    for (path, body) in metadata_files {
        let Some(path) = strip_wrapper(path, wrapper) else {
            continue;
        };
        if !path.ends_with(".desktop") {
            continue;
        }
        let parsed = parse_desktop(body);
        if metadata.name.is_none() {
            metadata.name = parsed.0;
            metadata.native_id = parsed.1;
            metadata.version = parsed.2;
            icon_name = parsed.3;
        }
        if metadata.name.is_some() {
            break;
        }
    }
    let wanted_icon = icon_name.as_deref().map(|icon| format!("{icon}.png"));
    for (path, body) in icon_files {
        let Some(path) = strip_wrapper(path, wrapper) else {
            continue;
        };
        let name = path.rsplit('/').next().unwrap_or(&path);
        let matches = name == ".DirIcon"
            || wanted_icon
                .as_deref()
                .is_some_and(|wanted| name.eq_ignore_ascii_case(wanted))
            || (icon_name.is_none() && path.ends_with(".png"));
        if matches && body.starts_with(&PNG_SIGNATURE) {
            metadata.icon = Some(body.clone());
            break;
        }
    }
    metadata
}

fn parse_desktop(bytes: &[u8]) -> (Option<String>, Option<String>, Option<String>, Option<String>) {
    let text = String::from_utf8_lossy(bytes);
    let mut name = None;
    let mut native_id = None;
    let mut version = None;
    let mut icon = None;
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "Name" if name.is_none() => name = sanitize(value, 120),
            "X-AppImage-ID" if native_id.is_none() => native_id = sanitize(value, 200),
            "X-AppImage-Version" if version.is_none() => version = sanitize(value, 64),
            "Icon" if icon.is_none() => icon = sanitize(value, 120),
            _ => {}
        }
    }
    (name, native_id, version, icon)
}

fn desktop_exec(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(value) = line.strip_prefix("Exec=") {
            let value = value.trim();
            if value.is_empty() || value.contains('%') || value.contains('"') || value.contains('\\') {
                return None;
            }
            return value.split_whitespace().next().map(str::to_owned);
        }
    }
    None
}

fn sanitize(value: &str, limit: usize) -> Option<String> {
    let cleaned: String = value
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(limit)
        .collect();
    if cleaned.is_empty() { None } else { Some(cleaned) }
}

/// Extract exactly the inspected inventory into a fresh private root.
pub fn extract(
    archive_path: &Path,
    destination: &Path,
    wrapper: Option<&str>,
    inventory: &Inventory,
    limits: ArchiveLimits,
) -> Result<(), ArchiveError> {
    fs::create_dir_all(destination).map_err(io_error)?;
    let expected: BTreeMap<&str, &InventoryEntry> = inventory
        .paths
        .iter()
        .map(|entry| (entry.path.as_str(), entry))
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    let compression = detect(archive_path)?;
    let reader = decoder(archive_path, compression)?;
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(archive_io_error)?;
    let mut total = 0_u64;
    let compressed_bytes = fs::metadata(archive_path).map_err(io_error)?.len();

    for entry in entries {
        let mut entry = entry.map_err(archive_io_error)?;
        let raw_path = entry_path(&entry)?;
        let Some(raw_path) = raw_path else {
            continue;
        };
        let Some(path) = strip_wrapper(&raw_path, wrapper) else {
            return Err(ArchiveError::new("archive_changed", "the archive layout changed"));
        };
        if path.is_empty() {
            continue;
        }
        validate_relative(&path, &limits)?;
        let expected_entry = expected
            .get(path.as_str())
            .ok_or_else(|| ArchiveError::new("archive_changed", "the archive has a new entry"))?;
        if !seen.insert(path.clone()) {
            return Err(ArchiveError::new("archive_changed", "the archive repeats an entry"));
        }
        let kind = match entry.header().entry_type() {
            EntryType::Directory => EntryKind::Dir,
            EntryType::Regular => EntryKind::File,
            _ => return Err(ArchiveError::new("archive_changed", "the archive entry type changed")),
        };
        if kind != expected_entry.kind {
            return Err(ArchiveError::new("archive_changed", "the archive entry kind changed"));
        }
        let target = destination.join(&path);
        match kind {
            EntryKind::Dir => {
                fs::create_dir_all(&target).map_err(io_error)?;
            }
            EntryKind::File => {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(io_error)?;
                }
                let mut options = OpenOptions::new();
                options.write(true).create_new(true).mode(0o600);
                let mut output = options.open(&target).map_err(io_error)?;
                let mut hasher = Sha256::new();
                let mut count = 0_u64;
                let mut buffer = [0_u8; 64 * 1024];
                loop {
                    let read = entry.read(&mut buffer).map_err(archive_io_error)?;
                    if read == 0 {
                        break;
                    }
                    output.write_all(&buffer[..read]).map_err(io_error)?;
                    hasher.update(&buffer[..read]);
                    count += read as u64;
                    total += read as u64;
                    if total > limits.max_expanded
                        || (compressed_bytes > 0 && total > compressed_bytes.saturating_mul(limits.max_ratio))
                    {
                        return Err(ArchiveError::new("too_large", "the archive expands past its limit"));
                    }
                }
                output.sync_all().map_err(io_error)?;
                if count != expected_entry.bytes
                    || hex(&hasher.finalize()) != expected_entry.sha256.clone().unwrap_or_default()
                {
                    return Err(ArchiveError::new(
                        "archive_changed",
                        "the archive bytes differ from the inspected inventory",
                    ));
                }
                fs::set_permissions(&target, fs::Permissions::from_mode(expected_entry.mode)).map_err(io_error)?;
            }
        }
    }
    for entry in &inventory.paths {
        if entry.kind == EntryKind::Dir {
            let path = destination.join(&entry.path);
            fs::set_permissions(&path, fs::Permissions::from_mode(entry.mode)).map_err(io_error)?;
            continue;
        }
        if !seen.contains(&entry.path) {
            return Err(ArchiveError::new(
                "archive_changed",
                "the archive ended before the inspected inventory",
            ));
        }
    }
    Ok(())
}

fn entry_path<R: Read>(entry: &tar::Entry<'_, R>) -> Result<Option<String>, ArchiveError> {
    let bytes = entry.path_bytes();
    if bytes.is_empty() {
        return Ok(None);
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| ArchiveError::new("invalid_path", "the archive path is not valid UTF-8"))?;
    let mut text = text.replace('\\', "/");
    while let Some(stripped) = text.strip_prefix("./") {
        text = stripped.to_owned();
    }
    let text = text.trim_end_matches('/');
    if text.is_empty() || text == "." {
        return Ok(None);
    }
    Ok(Some(text.to_owned()))
}

fn decoder(path: &Path, compression: Compression) -> Result<Box<dyn Read>, ArchiveError> {
    let file = File::open(path).map_err(io_error)?;
    match compression {
        Compression::Tar => Ok(Box::new(file)),
        Compression::Gzip => Ok(Box::new(GzDecoder::new(file))),
        Compression::Xz => Ok(Box::new(xz2::read::XzDecoder::new(file))),
        Compression::Zstd => zstd::stream::read::Decoder::new(file)
            .map(|decoder| Box::new(decoder) as Box<dyn Read>)
            .map_err(io_error),
        Compression::Bzip2 => Ok(Box::new(bzip2::read::BzDecoder::new(file))),
    }
}

fn io_error(error: io::Error) -> ArchiveError {
    ArchiveError::new("unreadable", format!("cannot read the archive: {error}"))
}

fn archive_io_error(error: io::Error) -> ArchiveError {
    ArchiveError::new(
        "invalid_archive",
        format!("the archive is truncated or invalid: {error}"),
    )
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}
