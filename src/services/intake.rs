use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::services::library::generate_key;
use crate::services::packages::{appimage, archive};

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
    Pacman,
    Aur,
    Apk,
    Xbps,
    Slackware,
    FormatMismatch,
    Ambiguous,
    Unreadable,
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
            Self::Pacman => "pacman",
            Self::Aur => "aur",
            Self::Apk => "apk",
            Self::Xbps => "xbps",
            Self::Slackware => "slackware",
            Self::FormatMismatch => "format_mismatch",
            Self::Ambiguous => "ambiguous",
            Self::Unreadable => "unreadable",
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
    fingerprints: Vec<String>,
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

pub struct IntakeRegistry {
    batches: Mutex<VecDeque<Batch>>,
    sources: Mutex<Vec<(String, Vec<String>)>>,
    intake_lock: tokio::sync::Mutex<()>,
}

impl Default for IntakeRegistry {
    fn default() -> Self {
        Self {
            batches: Mutex::new(VecDeque::new()),
            sources: Mutex::new(Vec::new()),
            intake_lock: tokio::sync::Mutex::new(()),
        }
    }
}

impl IntakeRegistry {
    pub fn insert(&self, batch: Batch) {
        let key = batch.key.clone();
        let fingerprints = batch.fingerprints.clone();
        let mut evicted = Vec::new();
        {
            let mut batches = self.batches.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            batches.push_back(batch);
            while batches.len() > MAX_BATCHES {
                if let Some(old) = batches.pop_front() {
                    evicted.push(old);
                }
            }
        }
        for old in &evicted {
            let mut sources = self.sources.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            sources.retain(|(known, _)| known != &old.key);
        }
        {
            let mut sources = self.sources.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            sources.push((key, fingerprints));
        }
        for old in &evicted {
            remove_staged(old);
        }
    }

    fn reusable(&self, fingerprints: &[String]) -> Option<BatchView> {
        let key = {
            let sources = self.sources.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            sources
                .iter()
                .rev()
                .find(|(_, known)| known == fingerprints)
                .map(|(key, _)| key.clone())?
        };
        self.find(&key)
    }

    #[must_use]
    pub fn find(&self, key: &str) -> Option<BatchView> {
        let batches = self.batches.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        batches.iter().find(|batch| batch.key == key).map(Batch::view)
    }

    #[must_use]
    pub fn staged_file(&self, key: &str, intake_key: &str) -> Option<PathBuf> {
        let batches = self.batches.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let batch = batches.iter().find(|batch| batch.key == key)?;
        batch
            .items
            .iter()
            .any(|item| item.intake_key == intake_key)
            .then(|| batch.root.join("staging").join(intake_key).join("input"))
    }
}

/// Copy selected files into private staging, hash them, and classify their first bytes.
pub async fn accept_paths(
    registry: &IntakeRegistry,
    data_dir: &Path,
    paths: Vec<PathBuf>,
) -> Result<BatchView, IntakeError> {
    accept_paths_inner(registry, data_dir, paths, false).await
}

/// Reuse an existing preview when the same source files are dropped/selected again.
pub async fn accept_or_reuse(
    registry: &IntakeRegistry,
    data_dir: &Path,
    paths: Vec<PathBuf>,
) -> Result<BatchView, IntakeError> {
    accept_paths_inner(registry, data_dir, paths, true).await
}

async fn accept_paths_inner(
    registry: &IntakeRegistry,
    data_dir: &Path,
    paths: Vec<PathBuf>,
    reuse: bool,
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
    let fingerprints: Vec<String> = paths.iter().map(|path| source_fingerprint(path)).collect();
    let _guard = if reuse {
        Some(registry.intake_lock.lock().await)
    } else {
        None
    };
    if reuse && let Some(view) = registry.reusable(&fingerprints) {
        return Ok(view);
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
        fingerprints,
    };
    let view = batch.view();
    registry.insert(batch);
    Ok(view)
}

fn source_fingerprint(path: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    match fs::symlink_metadata(path) {
        Ok(metadata) => format!(
            "{}|{}|{}|{}|{}|{}",
            canonical.display(),
            metadata.dev(),
            metadata.ino(),
            metadata.len(),
            metadata.mtime(),
            metadata.mtime_nsec()
        ),
        Err(_) => canonical.display().to_string(),
    }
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

    let family = refine_tar(classify(&target, &safe_name), &target, &safe_name);
    let known = family != Family::Unknown;
    let (provider_available, reason_code, message) = if family == Family::AppImage {
        match appimage::inspect(&target) {
            Ok(info) => (
                true,
                None,
                format!(
                    "AppImage ({}) is ready to install. Nothing has run yet.",
                    info.kind.as_str()
                ),
            ),
            Err(error) => (false, Some(error.code), error.message),
        }
    } else if family == Family::Rpm {
        match crate::services::packages::dnf::inspect(&target) {
            Ok(package) => {
                let target_id = crate::services::packages::dnf::target_id();
                let entry = package.entry_command.is_some()
                    || package
                        .files
                        .iter()
                        .any(|path| path == &format!("/usr/bin/{}", package.name));
                if package.is_source() {
                    (
                        false,
                        Some("source_rpm"),
                        "A source RPM cannot be installed as a binary package.".to_owned(),
                    )
                } else if !package.compatible_with(&crate::services::packages::guest::fedora_profile().guest_arch) {
                    (
                        false,
                        Some("incompatible_arch"),
                        format!(
                            "{} {} is built for {}, not the {target_id} target.",
                            package.name,
                            package.full_version(),
                            package.arch
                        ),
                    )
                } else if !entry {
                    (
                        false,
                        Some("no_entrypoint"),
                        "The RPM has no desktop entry or package executable.".to_owned(),
                    )
                } else {
                    (
                        true,
                        None,
                        format!(
                            "Fedora {} {} ({}) is ready to review for {target_id}. Nothing has run yet.",
                            package.name,
                            package.full_version(),
                            package.arch
                        ),
                    )
                }
            }
            Err(error) => (false, Some(error.code), error.message),
        }
    } else if family == Family::Deb {
        match crate::services::packages::apt::inspect_with_sha256(&target, Some(&digest)) {
            Ok(package) => {
                let targets: Vec<String> = crate::services::packages::apt::profiles()
                    .into_iter()
                    .filter(|profile| package.architecture == "all" || package.architecture == profile.guest_arch)
                    .map(crate::services::packages::apt::target_id_for)
                    .collect();
                if targets.is_empty() {
                    (
                        false,
                        Some("incompatible_arch"),
                        format!(
                            "{} {} is built for {}, which no pinned Debian or Ubuntu target supports.",
                            package.package, package.version, package.architecture
                        ),
                    )
                } else if targets.len() > 1 {
                    (
                        true,
                        None,
                        format!(
                            "{} {} ({}) is ready to review for {} or {}. Choose a target in review; nothing has run yet.",
                            package.package, package.version, package.architecture, targets[0], targets[1]
                        ),
                    )
                } else {
                    (
                        true,
                        None,
                        format!(
                            "{} {} ({}) is ready to review for {}. Nothing has run yet.",
                            package.package, package.version, package.architecture, targets[0]
                        ),
                    )
                }
            }
            Err(error) => (false, Some(error.code), error.message),
        }
    } else if family == Family::Apk {
        match crate::services::packages::apk::inspect(&target) {
            Ok(package) => {
                let target_id = crate::services::packages::apk::target_id();
                let entry = package.entry_command.is_some()
                    || package
                        .files
                        .iter()
                        .any(|path| path == &format!("/usr/bin/{}", package.name));
                if !package.compatible_with(&crate::services::packages::guest::alpine_profile().guest_arch) {
                    (
                        false,
                        Some("incompatible_arch"),
                        format!(
                            "{} {} is built for {}, not the {target_id} target.",
                            package.name, package.version, package.arch
                        ),
                    )
                } else if !entry {
                    (
                        false,
                        Some("no_entrypoint"),
                        "The Alpine package has no desktop entry or package executable.".to_owned(),
                    )
                } else {
                    (
                        true,
                        None,
                        format!(
                            "Alpine {} {} ({}) is ready to review for {target_id}. Nothing has run yet.",
                            package.name, package.version, package.arch
                        ),
                    )
                }
            }
            Err(error) => (false, Some(error.code), error.message),
        }
    } else if family == Family::Pacman {
        match crate::services::packages::pacman::inspect(&target) {
            Ok(package) => {
                let target_id = crate::services::packages::pacman::target_id();
                let entry = package.entry_command.is_some()
                    || package
                        .files
                        .iter()
                        .any(|path| path == &format!("/usr/bin/{}", package.name));
                if !package.compatible_with(&crate::services::packages::guest::arch_profile().guest_arch) {
                    (
                        false,
                        Some("incompatible_arch"),
                        format!(
                            "{} {} is built for {}, not the {target_id} target.",
                            package.name,
                            package.full_version(),
                            package.arch
                        ),
                    )
                } else if !entry {
                    (
                        false,
                        Some("no_entrypoint"),
                        "The Arch package has no desktop entry or package executable.".to_owned(),
                    )
                } else {
                    (
                        true,
                        None,
                        format!(
                            "Arch {} {} ({}) is ready to review for {target_id}. Nothing has run yet.",
                            package.name,
                            package.full_version(),
                            package.arch
                        ),
                    )
                }
            }
            Err(error) => (false, Some(error.code), error.message),
        }
    } else if family == Family::Aur {
        let inspected = fs::metadata(&target)
            .ok()
            .filter(|metadata| metadata.len() <= 8 * 1024 * 1024)
            .and_then(|_| fs::read(&target).ok())
            .ok_or_else(|| crate::services::packages::aur::AurError {
                code: "invalid_snapshot",
                message: "the AUR snapshot is too large".to_owned(),
            })
            .and_then(|bytes| crate::services::packages::aur::inspect_snapshot(&bytes, None));
        match inspected {
            Ok(recipe) => (
                true,
                None,
                format!(
                    "AUR recipe {} ({}) with outputs {} is ready for manual review. Nothing has run yet.",
                    recipe.pkgbase,
                    recipe.version,
                    recipe.outputs.join(", ")
                ),
            ),
            Err(error) => (false, Some(error.code), error.message),
        }
    } else if family == Family::Xbps {
        match crate::services::packages::xbps::inspect(&target) {
            Ok(package) => {
                let target_id = crate::services::packages::xbps::target_id();
                let entry = package.entry_command.is_some()
                    || package
                        .files
                        .iter()
                        .any(|path| path == &format!("/usr/bin/{}", package.name));
                if !package.compatible_with(&crate::services::packages::guest::void_profile().guest_arch) {
                    (
                        false,
                        Some("incompatible_arch"),
                        format!(
                            "{} {} is built for {}, not the {target_id} glibc target.",
                            package.name, package.version, package.arch
                        ),
                    )
                } else if !entry {
                    (
                        false,
                        Some("no_entrypoint"),
                        "The Void package has no desktop entry or package executable.".to_owned(),
                    )
                } else {
                    (
                        true,
                        None,
                        format!(
                            "Void {} {} ({}) is ready to review for {target_id}. Nothing has run yet.",
                            package.name, package.version, package.arch
                        ),
                    )
                }
            }
            Err(error) => (false, Some(error.code), error.message),
        }
    } else if family == Family::Slackware {
        match crate::services::packages::slackware::inspect_named(&target, &safe_name) {
            Ok(package) => {
                let target_id = crate::services::packages::slackware::target_id();
                let entry = package.entry_command.is_some()
                    || package
                        .files
                        .iter()
                        .any(|path| path == &format!("/usr/bin/{}", package.name));
                if !package.compatible_with(&crate::services::packages::guest::slackware_profile().guest_arch) {
                    (
                        false,
                        Some("incompatible_arch"),
                        format!(
                            "{} {}-{}-{} is built for {}, not the {target_id} target.",
                            package.name, package.version, package.arch, package.build, package.arch
                        ),
                    )
                } else if !entry {
                    (
                        false,
                        Some("no_entrypoint"),
                        "The Slackware package has no desktop entry or package executable.".to_owned(),
                    )
                } else {
                    (
                        true,
                        None,
                        format!(
                            "Slackware {} {}-{}-{} is ready to review for {target_id}. Nothing has run yet.",
                            package.name, package.version, package.arch, package.build
                        ),
                    )
                }
            }
            Err(error) => (false, Some(error.code), error.message),
        }
    } else if family == Family::FormatMismatch {
        (
            false,
            Some("format_mismatch"),
            "The archive compression does not match its .tgz/.txz name.".to_owned(),
        )
    } else if family == Family::Ambiguous {
        (
            false,
            Some("ambiguous_archive"),
            "This archive has conflicting or incomplete package metadata.".to_owned(),
        )
    } else if family == Family::Unreadable {
        (
            false,
            Some("unreadable"),
            "The archive could not be scanned safely.".to_owned(),
        )
    } else if family == Family::Flatpak {
        #[cfg(feature = "flatpak")]
        {
            match crate::services::packages::flatpak::inspect_bundle(&target) {
                Ok(bundle) => (
                    true,
                    None,
                    format!("Flatpak bundle for {} is ready to review.", bundle.reference),
                ),
                Err(error) => (false, Some(error.code), error.message),
            }
        }
        #[cfg(not(feature = "flatpak"))]
        {
            (
                false,
                Some("provider_unavailable"),
                "Flatpak support is not included in this build.".to_owned(),
            )
        }
    } else if family == Family::FlatpakRef || family == Family::FlatpakRepo {
        #[cfg(feature = "flatpak")]
        {
            let parsed = if family == Family::FlatpakRef {
                crate::services::packages::flatpak::parse_flatpakref(&fs::read(&target).unwrap_or_default())
                    .map(|parsed| format!("Flatpak reference for {} is ready for remote review.", parsed.name))
            } else {
                crate::services::packages::flatpak::parse_flatpakrepo(&fs::read(&target).unwrap_or_default())
                    .map(|parsed| format!("Flatpak repository {} is ready for source review.", parsed.url))
            };
            match parsed {
                Ok(message) => (true, None, message),
                Err(error) => (false, Some(error.code), error.message),
            }
        }
        #[cfg(not(feature = "flatpak"))]
        {
            (
                false,
                Some("provider_unavailable"),
                "Flatpak support is not included in this build.".to_owned(),
            )
        }
    } else if family == Family::Tar {
        match archive::inspect(&target) {
            Ok(preview) if preview.entry.is_some() || !preview.choices.is_empty() => (
                true,
                None,
                if preview.choices.is_empty() {
                    format!(
                        "{} archive with {} entries is ready to install.",
                        preview.compression.as_str(),
                        preview.inventory.paths.len()
                    )
                } else {
                    "Archive extracted in preview; choose one executable before installing.".to_owned()
                },
            ),
            Ok(_) => (
                false,
                Some("no_entrypoint"),
                "The archive has no compatible executable entry.".to_owned(),
            ),
            Err(error) => (false, Some(error.code), error.message),
        }
    } else if known {
        (
            false,
            Some("provider_unavailable"),
            format!(
                "{} file recognized. Installation support is not available yet.",
                family.as_str()
            ),
        )
    } else {
        (
            false,
            Some("unsupported"),
            "This file type is not supported yet.".to_owned(),
        )
    };
    Preview {
        intake_key,
        safe_name,
        family: family.as_str(),
        size_bytes: metadata.len(),
        sha256: digest,
        provider_available,
        reason_code,
        message,
    }
}

pub(crate) fn refine_tar(family: Family, path: &Path, name: &str) -> Family {
    if family != Family::Tar {
        return family;
    }
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".apk") {
        return Family::Apk;
    }
    if lower.ends_with(".xbps") {
        return Family::Xbps;
    }
    let Ok(compression) = archive::detect(path) else {
        return Family::Unreadable;
    };
    if lower.ends_with(".tgz") && compression != archive::Compression::Gzip {
        return Family::FormatMismatch;
    }
    if lower.ends_with(".txz") && compression != archive::Compression::Xz {
        return Family::FormatMismatch;
    }
    match archive::markers(path, name) {
        Ok(archive::TarMarkers::Pacman) => Family::Pacman,
        Ok(archive::TarMarkers::Aur) => Family::Aur,
        Ok(archive::TarMarkers::Xbps) => Family::Xbps,
        Ok(archive::TarMarkers::Slackware) => Family::Slackware,
        Ok(archive::TarMarkers::Incomplete | archive::TarMarkers::Ambiguous) => Family::Ambiguous,
        Ok(archive::TarMarkers::Generic) => Family::Tar,
        Err(_) => Family::Unreadable,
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
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        output.write_all(&buffer[..read])?;
    }
    output.flush()?;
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
    if lower == "pkgbuild" || lower == ".srcinfo" {
        return Family::Aur;
    }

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
    if lower.ends_with(".apk") {
        return Family::Apk;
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
