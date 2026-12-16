//! Arch package inspection and pacman source/transaction grammar.
//!
//! The package reader is bounded and never extracts a package. Signature
//! verification is a native pacman or gpgv operation, not a claim made by the
//! metadata parser. Arch repositories are rolling, so a reviewed transaction is
//! bound to both the exact package set and the signed sync-database digest.

use std::collections::BTreeMap;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};

use crate::services::library::sha256_hex;
use crate::services::packages::archive::{self, Compression};
use crate::services::runner::{self, CommandSpec, Program, RunnerAction};

pub const KIND_PACMAN: &str = "pacman";
pub const PROFILE_ARCH: &str = "arch";
pub const TRUST_LOCAL: &str = "local_origin";
pub const TRUST_CUSTOM_SIGNED: &str = "custom_signed_repository";
pub const TRUST_OFFICIAL: &str = "official_repository";
pub const TRUST_AUR: &str = "aur_built";
pub const METADATA_SIGNED: &str = "signed_database";
pub const METADATA_TRANSPORT: &str = "metadata_transport_only";
pub const METADATA_LOCAL: &str = "local_origin";

const MAX_PACKAGE_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_PKGINFO_BYTES: u64 = 1024 * 1024;
const MAX_DATABASE_BYTES: usize = 128 * 1024 * 1024;
const MAX_DATABASE_ENTRY_BYTES: u64 = 1024 * 1024;
const MAX_FILES: usize = 500_000;
const MAX_DESKTOP_BYTES: u64 = 256 * 1024;
const KEY_ARMOR_BEGIN: &str = "-----BEGIN PGP PUBLIC KEY BLOCK-----";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacmanError {
    pub code: &'static str,
    pub message: String,
}

impl PacmanError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchPackage {
    pub name: String,
    pub epoch: Option<u64>,
    pub version: String,
    pub release: String,
    pub arch: String,
    pub description: String,
    pub packager: String,
    pub installed_size: u64,
    pub compressed_size: u64,
    pub depends: Vec<String>,
    pub optdepends: Vec<String>,
    pub conflicts: Vec<String>,
    pub replaces: Vec<String>,
    pub provides: Vec<String>,
    pub files: Vec<String>,
    pub desktop_entry: Option<String>,
    pub display_name: Option<String>,
    pub entry_command: Option<Vec<String>>,
    pub signature_present: bool,
    pub sha256: String,
    pub trust: String,
}

impl ArchPackage {
    #[must_use]
    pub fn full_version(&self) -> String {
        match self.epoch {
            Some(epoch) => format!("{epoch}:{}-{}", self.version, self.release),
            None => format!("{}-{}", self.version, self.release),
        }
    }

    #[must_use]
    pub fn package_name(&self) -> String {
        format!("{}-{}", self.name, self.full_version())
    }

    #[must_use]
    pub fn compatible_with(&self, guest_arch: &str) -> bool {
        self.arch == guest_arch || self.arch == "any"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchOffer {
    pub name: String,
    pub epoch: Option<u64>,
    pub version: String,
    pub release: String,
    pub arch: String,
    pub repo_id: String,
    pub filename: String,
    pub sha256: String,
    pub size: u64,
    pub installed_size: u64,
    pub description: String,
    pub depends: Vec<String>,
    pub conflicts: Vec<String>,
    pub replaces: Vec<String>,
    pub provides: Vec<String>,
}

impl ArchOffer {
    #[must_use]
    pub fn full_version(&self) -> String {
        match self.epoch {
            Some(epoch) => format!("{epoch}:{}-{}", self.version, self.release),
            None => format!("{}-{}", self.version, self.release),
        }
    }

    #[must_use]
    pub fn target_name(&self) -> String {
        format!("{}-{}", self.name, self.full_version())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PacmanTarget {
    pub name: String,
    pub version: String,
    pub filename: String,
    pub repo: String,
}

impl PacmanTarget {
    #[must_use]
    pub fn identity(&self) -> String {
        format!("{}-{}", self.name, self.version)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PacmanPlan {
    pub install: Vec<PacmanTarget>,
    pub other: Vec<String>,
    pub snapshot_digest: String,
}

impl PacmanPlan {
    #[must_use]
    pub fn approved(&self, approved: &[PacmanTarget]) -> bool {
        self.other.is_empty()
            && self.install.len() == approved.len()
            && approved.iter().all(|target| {
                self.install
                    .iter()
                    .any(|item| item.name == target.name && item.version == target.version)
            })
    }
}

#[derive(Debug, Clone)]
pub struct ArchSnapshot {
    pub offers: Vec<ArchOffer>,
    pub digest: String,
    pub snapshot: String,
    pub fingerprint: String,
}

/// A profile-scoped Arch pacman source definition.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PacmanSource {
    pub kind: String,
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub verification: PacmanVerification,
    pub options: PacmanOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PacmanVerification {
    pub scheme: String,
    pub key_id: String,
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PacmanOptions {
    pub repo_id: String,
    pub architectures: Vec<String>,
    pub release: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedPacmanSource {
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub repo_id: String,
    pub architectures: Vec<String>,
    pub release: String,
    pub key_id: String,
    pub public_key: String,
    pub fingerprint: String,
    pub endpoint_key: String,
    pub cache_key: String,
    pub config_json: String,
    pub verification_json: String,
    pub pacman_conf: String,
    pub key_path: String,
    pub trust: String,
    pub metadata_trust: String,
    #[serde(default)]
    pub official: bool,
}

pub fn normalize(definition: &PacmanSource) -> Result<NormalizedPacmanSource, PacmanError> {
    if definition.kind != KIND_PACMAN || definition.profile != PROFILE_ARCH {
        return Err(PacmanError::new(
            "unsupported_source",
            "only the pinned Arch pacman profile is supported here",
        ));
    }
    let label = definition.label.trim();
    if label.is_empty() || label.len() > 96 || label.chars().any(char::is_control) {
        return Err(PacmanError::new("invalid_label", "the source label is invalid"));
    }
    let url = url::Url::parse(&definition.base_url)
        .map_err(|_| PacmanError::new("invalid_url", "the repository URL is invalid"))?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(PacmanError::new(
            "invalid_url",
            "the repository URL must be a clean HTTPS URL",
        ));
    }
    let repo_id = definition.options.repo_id.trim();
    if repo_id.is_empty()
        || repo_id.len() > 64
        || !repo_id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(PacmanError::new("invalid_repo", "the pacman repository id is invalid"));
    }
    let release = definition.options.release.trim();
    if release.is_empty() || release.len() > 32 || release.chars().any(char::is_control) {
        return Err(PacmanError::new(
            "invalid_release",
            "the Arch snapshot label is invalid",
        ));
    }
    let mut architectures = definition.options.architectures.clone();
    architectures.sort();
    architectures.dedup();
    if architectures.is_empty() || architectures.len() > 2 || architectures.iter().any(|arch| arch != "x86_64") {
        return Err(PacmanError::new(
            "invalid_architectures",
            "the Arch architecture must be x86_64",
        ));
    }
    let key_id = definition.verification.key_id.trim().to_owned();
    if definition.verification.scheme != "pinned" && definition.verification.scheme != "profile" {
        return Err(PacmanError::new(
            "unsupported_verification",
            "use the Arch profile key or an explicitly pinned key",
        ));
    }
    if key_id.is_empty()
        || key_id.len() > 128
        || !key_id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(PacmanError::new("invalid_key", "the signing key id is invalid"));
    }
    let public_key = definition.verification.public_key.trim();
    if public_key.is_empty() || public_key.len() > 1024 * 1024 || !public_key.contains(KEY_ARMOR_BEGIN) {
        return Err(PacmanError::new(
            "invalid_key",
            "the Arch signing key is missing, unarmored or too large",
        ));
    }
    crate::services::packages::openpgp::dearmor_public_key(public_key)
        .map_err(|message| PacmanError::new("invalid_key", message))?;
    let fingerprint = sha256_hex(public_key.as_bytes());
    let base_url = if definition.base_url.ends_with('/') {
        definition.base_url.clone()
    } else {
        format!("{}/", definition.base_url)
    };
    let arch = architectures[0].clone();
    let endpoint_key =
        sha256_hex(format!("source-v1\0{KIND_PACMAN}\0{PROFILE_ARCH}\0{base_url}\0{repo_id}\0{arch}").as_bytes());
    let cache_key = sha256_hex(format!("pacman-cache-v1\0{PROFILE_ARCH}\0{base_url}\0{repo_id}\0{arch}").as_bytes());
    let pacman_conf = format!(
        "[options]\nArchitecture = {arch}\nSigLevel = Required DatabaseRequired TrustAll\nGPGDir = /home/ubuntu/aio/gnupg\nCacheDir = /home/ubuntu/aio/cache\nLogFile = /home/ubuntu/aio/pacman.log\nHookDir = /home/ubuntu/aio/hooks\n\n[{repo_id}]\nServer = {base_url}{repo_id}/os/{arch}\n"
    );
    let config_json = serde_json::to_string(&serde_json::json!({
        "schema": 1,
        "profile": PROFILE_ARCH,
        "base_url": base_url,
        "options": {
            "repo_id": repo_id,
            "architectures": architectures,
            "release": release,
        }
    }))
    .map_err(|error| PacmanError::new("invalid_definition", error.to_string()))?;
    let verification_json = serde_json::to_string(&serde_json::json!({
        "scheme": definition.verification.scheme,
        "key_id": key_id,
        "public_key": public_key,
        "fingerprint": fingerprint,
    }))
    .map_err(|error| PacmanError::new("invalid_definition", error.to_string()))?;
    let trust = if definition.verification.scheme == "profile" {
        TRUST_OFFICIAL
    } else {
        TRUST_CUSTOM_SIGNED
    };
    Ok(NormalizedPacmanSource {
        profile: PROFILE_ARCH.to_owned(),
        label: label.to_owned(),
        enabled: definition.enabled,
        base_url,
        repo_id: repo_id.to_owned(),
        architectures,
        release: release.to_owned(),
        key_id: key_id.clone(),
        public_key: public_key.to_owned(),
        fingerprint,
        endpoint_key,
        cache_key,
        config_json,
        verification_json,
        pacman_conf,
        key_path: format!("/home/ubuntu/aio/keyrings/{key_id}.asc"),
        trust: trust.to_owned(),
        metadata_trust: METADATA_SIGNED.to_owned(),
        official: false,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchTarget {
    pub id: String,
    pub family: String,
    pub release: String,
    pub guest_arch: String,
    pub profile: String,
    pub profile_digest: String,
    pub base_reference: String,
    pub base_sha256: String,
    pub test_image_reference: String,
    pub test_image_digest: String,
    pub architectures: Vec<String>,
}

impl ArchTarget {
    #[must_use]
    pub fn revision(&self) -> String {
        format!("{}@sha256:{}", self.id, self.profile_digest)
    }
}

#[must_use]
pub fn profile() -> &'static crate::services::packages::guest::GuestProfile {
    crate::services::packages::guest::arch_profile()
}

#[must_use]
pub fn profile_digest() -> String {
    crate::services::packages::guest::profile_digest_for(profile())
}

#[must_use]
pub fn target_id() -> String {
    format!("{}:{}:{}", profile().family, profile().release, profile().guest_arch)
}

#[must_use]
pub fn target_revision() -> String {
    format!("{}@sha256:{}", target_id(), profile_digest())
}

#[must_use]
pub fn target(source: &NormalizedPacmanSource) -> ArchTarget {
    ArchTarget {
        id: target_id(),
        family: profile().family.clone(),
        release: profile().release.clone(),
        guest_arch: profile().guest_arch.clone(),
        profile: profile().id.clone(),
        profile_digest: profile_digest(),
        base_reference: profile().base_reference.clone(),
        base_sha256: profile().base_sha256.clone(),
        test_image_reference: profile().test_image_reference.clone(),
        test_image_digest: profile().verified_test_image_digest.clone(),
        architectures: source.architectures.clone(),
    }
}

/// The unique pacman ownership slot. Arch never allows two versions of the
/// same package name in one database, so the next card (AUR) reuses this slot.
#[must_use]
pub fn ownership_slot(name: &str, arch: &str) -> String {
    format!("pacman\0{name}\0{arch}")
}

#[must_use]
pub fn scratch_dir() -> PathBuf {
    std::env::temp_dir().join(format!("aio-pacman-{}", std::process::id()))
}

pub const GUEST_SCRATCH: &str = "/home/ubuntu/aio";

/// Write a scoped pacman configuration and its pinned key for one guest.
pub fn prepare_scratch(scratch: &Path, source: &NormalizedPacmanSource) -> Result<(), PacmanError> {
    for path in ["keyrings", "gnupg", "cache", "hooks"] {
        std::fs::create_dir_all(scratch.join(path))
            .map_err(|error| PacmanError::new("storage_failed", error.to_string()))?;
    }
    std::fs::write(scratch.join("pacman.conf"), &source.pacman_conf)
        .map_err(|error| PacmanError::new("storage_failed", error.to_string()))?;
    if source.official {
        let strict = source.pacman_conf.replacen(
            "SigLevel = Optional DatabaseOptional",
            "SigLevel = Required DatabaseOptional",
            1,
        );
        std::fs::write(scratch.join("pacman.strict.conf"), strict)
            .map_err(|error| PacmanError::new("storage_failed", error.to_string()))?;
        std::fs::write(scratch.join("pacman.offline.conf"), offline_config())
            .map_err(|error| PacmanError::new("storage_failed", error.to_string()))?;
    }
    std::fs::write(
        scratch.join("keyrings").join(format!("{}.asc", source.key_id)),
        &source.public_key,
    )
    .map_err(|error| PacmanError::new("storage_failed", error.to_string()))?;
    Ok(())
}

fn offline_config() -> &'static str {
    "[options]\nArchitecture = x86_64\nSigLevel = Optional TrustAll\nGPGDir = /home/ubuntu/aio/gnupg\nCacheDir = /home/ubuntu/aio/cache\nLogFile = /home/ubuntu/aio/pacman.log\nHookDir = /home/ubuntu/aio/hooks\n"
}

fn strict_config_path(source: &NormalizedPacmanSource) -> &'static str {
    if source.official {
        "/home/ubuntu/aio/pacman.strict.conf"
    } else {
        "/home/ubuntu/aio/pacman.conf"
    }
}

fn install_config_path(source: Option<&NormalizedPacmanSource>) -> &'static str {
    match source {
        Some(source) if source.official => "/home/ubuntu/aio/pacman.offline.conf",
        _ => "/home/ubuntu/aio/pacman.conf",
    }
}

pub fn prepare_offline_scratch(scratch: &Path) -> Result<(), PacmanError> {
    for path in ["keyrings", "gnupg", "cache", "hooks"] {
        std::fs::create_dir_all(scratch.join(path))
            .map_err(|error| PacmanError::new("storage_failed", error.to_string()))?;
    }
    std::fs::write(scratch.join("pacman.conf"), offline_config())
        .map_err(|error| PacmanError::new("storage_failed", error.to_string()))?;
    Ok(())
}

/// Read and verify a package file without extracting it.
pub fn inspect(path: &Path) -> Result<ArchPackage, PacmanError> {
    let metadata = std::fs::metadata(path).map_err(|_| PacmanError::new("unreadable", "the package is unreadable"))?;
    if !metadata.is_file() || metadata.len() > MAX_PACKAGE_BYTES {
        return Err(PacmanError::new(
            "invalid_size",
            "the package is not a bounded regular file",
        ));
    }
    let compression = archive::detect(path).map_err(|_| {
        PacmanError::new(
            "invalid_package",
            "the package is not a tar archive with a supported compression",
        )
    })?;
    let file = std::fs::File::open(path).map_err(|_| PacmanError::new("unreadable", "the package is unreadable"))?;
    let mut reader: Box<dyn Read> = match compression {
        Compression::Gzip => Box::new(flate2::read::GzDecoder::new(BufReader::new(file))),
        Compression::Xz => Box::new(xz2::read::XzDecoder::new(BufReader::new(file))),
        Compression::Zstd => Box::new(
            zstd::stream::read::Decoder::new(BufReader::new(file))
                .map_err(|_| PacmanError::new("invalid_package", "the zstd package payload is invalid"))?,
        ),
        Compression::Bzip2 => Box::new(bzip2::read::BzDecoder::new(BufReader::new(file))),
        Compression::Tar => Box::new(BufReader::new(file)),
    };
    let mut archive = tar::Archive::new(&mut reader);
    let mut pkginfo: Option<String> = None;
    let mut pkginfo_count = 0_usize;
    let mut aur_recipe = false;
    let mut files = Vec::new();
    let mut desktop: Option<(String, String)> = None;
    let entries = archive
        .entries()
        .map_err(|_| PacmanError::new("invalid_package", "the Arch package archive is incomplete or corrupt"))?;
    for (index, entry) in entries.enumerate() {
        if index >= MAX_FILES {
            return Err(PacmanError::new(
                "invalid_package",
                "the Arch package has too many entries",
            ));
        }
        let mut entry = entry
            .map_err(|_| PacmanError::new("invalid_package", "the Arch package archive is incomplete or corrupt"))?;
        let path = entry
            .path()
            .map_err(|_| PacmanError::new("invalid_package", "an Arch package path is invalid"))?
            .to_string_lossy()
            .into_owned();
        let normalized = normalize_entry_path(&path);
        if normalized == ".PKGINFO" {
            if pkginfo_count > 0 {
                return Err(PacmanError::new(
                    "inconsistent_pkginfo",
                    "the Arch package contains more than one .PKGINFO",
                ));
            }
            pkginfo_count += 1;
            let text = read_bounded(&mut entry, MAX_PKGINFO_BYTES)?;
            pkginfo = Some(
                String::from_utf8(text)
                    .map_err(|_| PacmanError::new("invalid_pkginfo", "the .PKGINFO is not UTF-8"))?,
            );
            continue;
        }
        if normalized.ends_with("/.PKGINFO") {
            return Err(PacmanError::new(
                "inconsistent_pkginfo",
                "the .PKGINFO is nested instead of being at the package root",
            ));
        }
        if normalized == "PKGBUILD" || normalized == ".SRCINFO" || normalized.ends_with("/PKGBUILD") {
            aur_recipe = true;
        }
        if is_root_metadata(&normalized) || normalized.ends_with('/') {
            continue;
        }
        if entry.header().entry_type().is_dir() {
            continue;
        }
        if desktop.is_none() && normalized.starts_with("usr/share/applications/") && normalized.ends_with(".desktop") {
            let text = read_bounded(&mut entry, MAX_DESKTOP_BYTES)?;
            let text = String::from_utf8_lossy(&text).into_owned();
            desktop = Some((format!("/{normalized}"), text));
        }
        files.push(if normalized.starts_with('/') {
            normalized
        } else {
            format!("/{normalized}")
        });
    }
    let Some(pkginfo) = pkginfo else {
        if aur_recipe {
            return Err(PacmanError::new(
                "aur_recipe",
                "this is an AUR recipe, not an Arch binary package",
            ));
        }
        return Err(PacmanError::new(
            "invalid_package",
            "the Arch package has no .PKGINFO metadata",
        ));
    };
    let fields = parse_pkginfo(&pkginfo)?;
    let name = required_field(&fields, "pkgname", "invalid_name")?;
    if !valid_name(&name) {
        return Err(PacmanError::new("invalid_name", "the Arch package name is invalid"));
    }
    let full = required_field(&fields, "pkgver", "invalid_version")?;
    let (epoch, version, release) = parse_full_version(&full)?;
    let arch = required_field(&fields, "arch", "invalid_arch")?;
    if !valid_arch(&arch) {
        return Err(PacmanError::new(
            "invalid_arch",
            "the Arch package architecture is invalid",
        ));
    }
    if let Some((filename, expected)) = filename_identity(path.file_name().and_then(std::ffi::OsStr::to_str))
        && (expected.0 != name || expected.1 != full || expected.2 != arch)
    {
        return Err(PacmanError::new(
            "pkginfo_mismatch",
            format!("the package filename {filename} does not match its .PKGINFO identity"),
        ));
    }
    let description = fields
        .get("pkgdesc")
        .and_then(|values| values.first())
        .cloned()
        .unwrap_or_default();
    let packager = fields
        .get("packager")
        .and_then(|values| values.first())
        .cloned()
        .unwrap_or_default();
    let installed_size = fields
        .get("size")
        .and_then(|values| values.first())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    let depends = fields.get("depend").cloned().unwrap_or_default();
    let optdepends = fields.get("optdepend").cloned().unwrap_or_default();
    let conflicts = fields.get("conflict").cloned().unwrap_or_default();
    let replaces = fields.get("replaces").cloned().unwrap_or_default();
    let provides = fields.get("provides").cloned().unwrap_or_default();
    let (desktop_entry, display_name, entry_command) = match desktop {
        Some((entry, text)) => {
            let command = crate::services::packages::dnf::parse_desktop_entry(&text);
            let display = text
                .lines()
                .find_map(|line| line.strip_prefix("Name="))
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            (command.as_ref().map(|_| entry), display, command)
        }
        None => {
            let executable = format!("/usr/bin/{name}");
            (
                None,
                Some(name.clone()),
                files.iter().any(|file| file == &executable).then(|| vec![executable]),
            )
        }
    };
    let signature_present = PathBuf::from(format!("{}.sig", path.display())).is_file();
    let sha256 = crate::services::library::sha256_file(path)
        .map_err(|error| PacmanError::new("unreadable", error.to_string()))?;
    Ok(ArchPackage {
        name,
        epoch,
        version,
        release,
        arch,
        description,
        packager,
        installed_size,
        compressed_size: metadata.len(),
        depends,
        optdepends,
        conflicts,
        replaces,
        provides,
        files,
        desktop_entry,
        display_name,
        entry_command,
        signature_present,
        sha256,
        trust: TRUST_LOCAL.to_owned(),
    })
}

fn read_bounded(reader: &mut impl Read, limit: u64) -> Result<Vec<u8>, PacmanError> {
    let mut bytes = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| PacmanError::new("invalid_package", "the Arch package entry is unreadable"))?;
    if bytes.len() as u64 > limit {
        return Err(PacmanError::new(
            "invalid_package",
            "the Arch package metadata entry is too large",
        ));
    }
    Ok(bytes)
}

fn normalize_entry_path(path: &str) -> String {
    path.trim_start_matches("./").trim_start_matches('/').to_owned()
}

fn is_root_metadata(path: &str) -> bool {
    matches!(path, ".BUILDINFO" | ".MTREE" | ".INSTALL" | ".CHANGELOG" | ".PKGINFO")
}

fn parse_pkginfo(text: &str) -> Result<BTreeMap<String, Vec<String>>, PacmanError> {
    let mut fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(PacmanError::new(
                "invalid_pkginfo",
                "an Arch .PKGINFO line is malformed",
            ));
        };
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() || value.chars().any(char::is_control) {
            return Err(PacmanError::new("invalid_pkginfo", "an Arch .PKGINFO value is invalid"));
        }
        fields.entry(key.to_owned()).or_default().push(value.to_owned());
    }
    Ok(fields)
}

fn required_field(
    fields: &BTreeMap<String, Vec<String>>,
    key: &str,
    code: &'static str,
) -> Result<String, PacmanError> {
    fields
        .get(key)
        .and_then(|values| values.first())
        .filter(|value| !value.is_empty())
        .cloned()
        .ok_or_else(|| PacmanError::new(code, format!("the Arch package {key} is missing")))
}

/// Parse `[epoch:]pkgver-pkgrel` and normalize an explicit zero epoch to absent.
pub fn parse_full_version(full: &str) -> Result<(Option<u64>, String, String), PacmanError> {
    if full.is_empty() || full.len() > 128 || full.chars().any(char::is_control) || full.contains(char::is_whitespace) {
        return Err(PacmanError::new(
            "invalid_version",
            "the Arch package version is invalid",
        ));
    }
    let (epoch, rest) = match full.split_once(':') {
        Some((epoch, rest)) => {
            if epoch.is_empty() || !epoch.chars().all(|ch| ch.is_ascii_digit()) {
                return Err(PacmanError::new("invalid_version", "the Arch package epoch is invalid"));
            }
            let epoch = epoch
                .parse::<u64>()
                .map_err(|_| PacmanError::new("invalid_version", "the Arch package epoch is invalid"))?;
            ((epoch != 0).then_some(epoch), rest)
        }
        None => (None, full),
    };
    let Some((version, release)) = rest.rsplit_once('-') else {
        return Err(PacmanError::new(
            "invalid_version",
            "the Arch package version is missing its pkgrel",
        ));
    };
    if version.is_empty()
        || release.is_empty()
        || version.contains('-')
        || !release.chars().next().is_some_and(|ch| ch.is_ascii_digit())
        || version.chars().any(|ch| matches!(ch, '/' | '\\'))
    {
        return Err(PacmanError::new(
            "invalid_version",
            "the Arch package version is invalid",
        ));
    }
    Ok((epoch, version.to_owned(), release.to_owned()))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '@' | '_' | '+' | '-' | '.'))
        && name.chars().next().is_some_and(|ch| ch.is_ascii_alphanumeric())
}

fn valid_arch(arch: &str) -> bool {
    !arch.is_empty()
        && arch.len() <= 32
        && arch
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

fn filename_identity(filename: Option<&str>) -> Option<(String, (String, String, String))> {
    let filename = filename?;
    let stem = [
        ".pkg.tar.zst",
        ".pkg.tar.xz",
        ".pkg.tar.gz",
        ".pkg.tar.bz2",
        ".pkg.tar.lz4",
        ".pkg.tar.lzo",
        ".pkg.tar.Z",
        ".pkg.tar",
    ]
    .iter()
    .find_map(|suffix| filename.strip_suffix(suffix))?;
    let parts: Vec<&str> = stem.rsplitn(4, '-').collect();
    if parts.len() != 4 {
        return None;
    }
    let arch = parts[0].to_owned();
    let release = parts[1].to_owned();
    let version = parts[2].to_owned();
    let name = parts[3].to_owned();
    if !valid_name(&name) || !valid_arch(&arch) {
        return None;
    }
    Some((filename.to_owned(), (name, format!("{version}-{release}"), arch)))
}

fn decompress(bytes: &[u8], limit: usize) -> Result<Vec<u8>, PacmanError> {
    if bytes.len() > limit {
        return Err(PacmanError::new("invalid_database", "the sync database is too large"));
    }
    let reader: Box<dyn Read> = if bytes.starts_with(&[0x1f, 0x8b]) {
        Box::new(flate2::read::GzDecoder::new(bytes))
    } else if bytes.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
        Box::new(xz2::read::XzDecoder::new(bytes))
    } else if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Box::new(
            zstd::stream::read::Decoder::new(bytes)
                .map_err(|_| PacmanError::new("invalid_database", "the zstd sync database is invalid"))?,
        )
    } else if bytes.starts_with(b"BZh") {
        Box::new(bzip2::read::BzDecoder::new(bytes))
    } else {
        Box::new(Cursor::new(bytes))
    };
    let mut decoded = Vec::new();
    reader
        .take(limit as u64)
        .read_to_end(&mut decoded)
        .map_err(|_| PacmanError::new("invalid_database", "the sync database is incomplete or corrupt"))?;
    Ok(decoded)
}

fn parse_database(bytes: &[u8], source: &NormalizedPacmanSource) -> Result<Vec<ArchOffer>, PacmanError> {
    let decoded = decompress(bytes, MAX_DATABASE_BYTES)?;
    let mut archive = tar::Archive::new(Cursor::new(decoded));
    let mut offers = Vec::new();
    let entries = archive
        .entries()
        .map_err(|_| PacmanError::new("invalid_database", "the sync database is incomplete or corrupt"))?;
    for (index, entry) in entries.enumerate() {
        if index >= MAX_FILES {
            return Err(PacmanError::new(
                "invalid_database",
                "the sync database has too many entries",
            ));
        }
        let mut entry =
            entry.map_err(|_| PacmanError::new("invalid_database", "the sync database is incomplete or corrupt"))?;
        let path = entry
            .path()
            .map_err(|_| PacmanError::new("invalid_database", "a sync database path is invalid"))?
            .to_string_lossy()
            .into_owned();
        if path != normalize_entry_path(&path) || !path.ends_with("/desc") {
            continue;
        }
        let text = read_bounded(&mut entry, MAX_DATABASE_ENTRY_BYTES)?;
        let text = String::from_utf8(text)
            .map_err(|_| PacmanError::new("invalid_database", "a sync database desc is not UTF-8"))?;
        let fields = parse_desc(&text)?;
        let offer = offer_from_desc(&fields, source)?;
        if offers.iter().any(|existing: &ArchOffer| existing.name == offer.name) {
            return Err(PacmanError::new(
                "invalid_database",
                "the sync database publishes two versions of one package",
            ));
        }
        offers.push(offer);
    }
    if offers.is_empty() {
        return Err(PacmanError::new(
            "empty_repository",
            "the Arch repository publishes no packages",
        ));
    }
    offers.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(offers)
}

fn parse_desc(text: &str) -> Result<BTreeMap<String, Vec<String>>, PacmanError> {
    let mut fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            current = None;
            continue;
        }
        if let Some(key) = line.strip_prefix('%').and_then(|line| line.strip_suffix('%')) {
            if key.is_empty() {
                return Err(PacmanError::new("invalid_database", "a sync database field is empty"));
            }
            current = Some(key.to_owned());
            fields.entry(key.to_owned()).or_default();
        } else if let Some(key) = current.as_ref() {
            fields.entry(key.clone()).or_default().push(line.to_owned());
        } else {
            return Err(PacmanError::new(
                "invalid_database",
                "a sync database value has no field",
            ));
        }
    }
    Ok(fields)
}

fn offer_from_desc(
    fields: &BTreeMap<String, Vec<String>>,
    source: &NormalizedPacmanSource,
) -> Result<ArchOffer, PacmanError> {
    let name = required_field(fields, "NAME", "invalid_database")?;
    if !valid_name(&name) {
        return Err(PacmanError::new(
            "invalid_database",
            "a sync database package name is invalid",
        ));
    }
    let full = required_field(fields, "VERSION", "invalid_database")?;
    let (epoch, version, release) = parse_full_version(&full)?;
    let arch = required_field(fields, "ARCH", "invalid_database")?;
    if !valid_arch(&arch) {
        return Err(PacmanError::new(
            "invalid_database",
            "a sync database package architecture is invalid",
        ));
    }
    if arch != "any" && !source.architectures.iter().any(|known| known == &arch) {
        return Err(PacmanError::new(
            "wrong_scope",
            "the Arch repository publishes packages for a foreign architecture",
        ));
    }
    let filename = required_field(fields, "FILENAME", "invalid_database")?;
    if filename.is_empty()
        || filename.len() > 256
        || filename.contains('/')
        || filename.contains("..")
        || filename.chars().any(char::is_control)
    {
        return Err(PacmanError::new(
            "invalid_database",
            "a sync database package filename is unsafe",
        ));
    }
    if let Some((_, expected)) = filename_identity(Some(&filename))
        && (expected.0 != name || expected.1 != full || expected.2 != arch)
    {
        return Err(PacmanError::new(
            "invalid_database",
            "a sync database filename does not match its package identity",
        ));
    }
    let sha256 = required_field(fields, "SHA256SUM", "invalid_database")?;
    if sha256.len() != 64 || !sha256.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(PacmanError::new(
            "invalid_database",
            "a sync database package checksum is invalid",
        ));
    }
    let size = required_field(fields, "CSIZE", "invalid_database")?
        .parse::<u64>()
        .map_err(|_| PacmanError::new("invalid_database", "a sync database package size is invalid"))?;
    let installed_size = fields
        .get("ISIZE")
        .and_then(|values| values.first())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    Ok(ArchOffer {
        name,
        epoch,
        version,
        release,
        arch,
        repo_id: source.repo_id.clone(),
        filename,
        sha256,
        size,
        installed_size,
        description: fields
            .get("DESC")
            .and_then(|values| values.first())
            .cloned()
            .unwrap_or_default(),
        depends: fields.get("DEPENDS").cloned().unwrap_or_default(),
        conflicts: fields.get("CONFLICTS").cloned().unwrap_or_default(),
        replaces: fields.get("REPLACES").cloned().unwrap_or_default(),
        provides: fields.get("PROVIDES").cloned().unwrap_or_default(),
    })
}

async fn fetch_bytes(url: &str, limit: usize, code: &'static str) -> Result<Vec<u8>, PacmanError> {
    let response = laravel::http::client::get(url)
        .timeout(60.seconds())
        .await
        .map_err(|error| PacmanError::new(code, format!("{url} could not be fetched: {error}")))?;
    if !response.successful() {
        return Err(PacmanError::new(
            code,
            format!("{url} returned HTTP {}", response.status()),
        ));
    }
    let bytes = response.bytes();
    if bytes.len() > limit {
        return Err(PacmanError::new(code, "the fetched Arch metadata is too large"));
    }
    Ok(bytes.to_vec())
}

/// Verify one detached OpenPGP signature with gpgv and a pinned public key.
pub async fn verify_detached(
    public_key: &str,
    signature: &[u8],
    data: &[u8],
    scratch: &Path,
    trusted: Option<&[String]>,
) -> Result<String, PacmanError> {
    let key = crate::services::packages::openpgp::dearmor_public_key(public_key)
        .map_err(|message| PacmanError::new("invalid_key", message))?;
    std::fs::create_dir_all(scratch).map_err(|error| PacmanError::new("storage_failed", error.to_string()))?;
    let keyring = scratch.join("arch-keyring.gpg");
    let signature_path = scratch.join("signature.sig");
    let data_path = scratch.join("signed-data");
    std::fs::write(&keyring, key).map_err(|error| PacmanError::new("storage_failed", error.to_string()))?;
    std::fs::write(&signature_path, signature)
        .map_err(|error| PacmanError::new("storage_failed", error.to_string()))?;
    std::fs::write(&data_path, data).map_err(|error| PacmanError::new("storage_failed", error.to_string()))?;
    let mut spec = CommandSpec::new(RunnerAction::Inspect, Program::Gpgv)
        .args([
            "--keyring".to_owned(),
            keyring.display().to_string(),
            "--status-fd".to_owned(),
            "1".to_owned(),
            signature_path.display().to_string(),
            data_path.display().to_string(),
        ])
        .timeout(Duration::from_secs(30));
    spec = spec.env(
        "PATH",
        std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
    );
    let output = runner::run(&spec)
        .await
        .map_err(|_| PacmanError::new("signature_invalid", "the signature tool could not run"))?;
    let _ = std::fs::remove_file(&signature_path);
    let _ = std::fs::remove_file(&data_path);
    if output.code != Some(0) {
        return Err(PacmanError::new(
            "signature_invalid",
            "the Arch package or repository signature is not valid",
        ));
    }
    let fingerprint = output
        .stdout
        .lines()
        .find_map(|line| {
            line.strip_prefix("[GNUPG:] VALIDSIG ")
                .and_then(|rest| rest.split_whitespace().next())
        })
        .ok_or_else(|| PacmanError::new("signature_invalid", "the signature has no valid fingerprint"))?;
    if let Some(trusted) = trusted
        && !trusted.iter().any(|known| known.eq_ignore_ascii_case(fingerprint))
    {
        return Err(PacmanError::new(
            "untrusted_key",
            "the repository is signed by a key outside the pinned Arch profile",
        ));
    }
    Ok(fingerprint.to_owned())
}

/// Fetch and verify one signed sync database.
pub async fn fetch_snapshot(source: &NormalizedPacmanSource) -> Result<ArchSnapshot, PacmanError> {
    let arch = &source.architectures[0];
    let database_url = format!(
        "{}{}/os/{}/{}.db",
        source.base_url, source.repo_id, arch, source.repo_id
    );
    let signature_url = format!("{database_url}.sig");
    let database = fetch_bytes(&database_url, MAX_DATABASE_BYTES, "database_fetch_failed").await?;
    let signature = fetch_bytes(&signature_url, 64 * 1024, "signature_missing").await?;
    let trusted = (source.trust == TRUST_OFFICIAL).then_some(profile().native_key_fingerprints.as_slice());
    let fingerprint = verify_detached(
        &source.public_key,
        &signature,
        &database,
        &scratch_dir().join(format!(
            "verify-{}",
            &sha256_hex(&database[..database.len().min(1024)])[..16]
        )),
        trusted,
    )
    .await?;
    let offers = parse_database(&database, source)?;
    let digest = sha256_hex(&database);
    Ok(ArchSnapshot {
        offers,
        snapshot: digest[..16].to_owned(),
        digest,
        fingerprint,
    })
}

pub async fn sync_offers(
    source: &NormalizedPacmanSource,
    _operation_key: &str,
    _installation_key: &str,
) -> Result<Vec<ArchOffer>, PacmanError> {
    Ok(fetch_snapshot(source).await?.offers)
}

pub async fn verify_source(source: &NormalizedPacmanSource) -> Result<(), PacmanError> {
    let snapshot = fetch_snapshot(source).await?;
    if snapshot.offers.is_empty() {
        return Err(PacmanError::new(
            "empty_repository",
            "the pinned Arch repository publishes no packages",
        ));
    }
    Ok(())
}

pub struct PacmanResolveRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub source: Option<&'a NormalizedPacmanSource>,
    pub offers: &'a [ArchOffer],
    pub expected_snapshot: Option<&'a str>,
    pub package: &'a str,
    pub version: &'a str,
    pub local_path: Option<&'a str>,
    pub local_conflicts: &'a [String],
    pub local_replaces: &'a [String],
}

/// Resolve the exact native pacman transaction. The snapshot digest is checked
/// before and after resolution; a changed rolling snapshot is never patched in.
pub async fn resolve_transaction(request: &PacmanResolveRequest<'_>) -> Result<PacmanPlan, PacmanError> {
    let host_network = request.source.is_some();
    let container = crate::services::packages::guest::create_installer_with(
        request.profile,
        request.image_id,
        request.operation_key,
        request.installation_key,
        request.mounts,
        host_network,
    )
    .await
    .map_err(|error| PacmanError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| PacmanError::new(error.code, error.message))?;
        let mut resolved_snapshot = request.expected_snapshot.map(str::to_owned);
        if let Some(source) = request.source {
            init_keyring(&container, source).await?;
            refresh_database(&container, source).await?;
            let digest = database_digest(&container, source).await?;
            if let Some(expected) = request.expected_snapshot
                && expected != digest
            {
                return Err(PacmanError::new(
                    "stale_snapshot",
                    "the rolling Arch repository changed; refresh the catalog and replan",
                ));
            }
            resolved_snapshot = Some(digest);
            if !request.offers.is_empty() {
                let installed = installed_packages(&container).await?;
                check_base_coherence(&installed, request.offers)?;
            }
        }
        let mut args = vec!["/usr/bin/pacman".to_owned()];
        if let Some(source) = request.source
            && request.local_path.is_none()
        {
            args.extend([
                "-S".to_owned(),
                "--print".to_owned(),
                "--print-format".to_owned(),
                "%n|%v|%f|%r".to_owned(),
                "--config".to_owned(),
                "/home/ubuntu/aio/pacman.conf".to_owned(),
                format!("{}/{}", source.repo_id, request.package),
            ]);
        } else {
            args.extend([
                "-U".to_owned(),
                "--print".to_owned(),
                "--print-format".to_owned(),
                "%n|%v|%f|%r".to_owned(),
                "--config".to_owned(),
                "/home/ubuntu/aio/pacman.conf".to_owned(),
                request
                    .local_path
                    .map(str::to_owned)
                    .unwrap_or_else(|| "/home/ubuntu/aio/payload.pkg.tar.zst".to_owned()),
            ]);
        }
        let output =
            crate::services::packages::guest::exec_container(&container, with_locale(args), Duration::from_secs(300))
                .await
                .map_err(|error| PacmanError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(PacmanError::new(
                "resolve_failed",
                format!("pacman rejected the request: {}", tail(&output.stderr)),
            ));
        }
        let mut plan = parse_print(&output.stdout)?;
        let target = plan
            .install
            .iter()
            .find(|target| target.name == request.package)
            .ok_or_else(|| PacmanError::new("resolve_mismatch", "pacman did not select the reviewed package"))?;
        if target.version != request.version {
            return Err(PacmanError::new(
                "resolve_mismatch",
                "the resolved Arch package version does not match the review",
            ));
        }
        let installed = installed_packages(&container).await?;
        if request.local_path.is_some() {
            check_local_conflicts(
                &installed,
                request.package,
                request.local_conflicts,
                request.local_replaces,
            )?;
        } else {
            check_conflicts(&installed, &plan.install, request.offers)?;
        }
        plan.snapshot_digest = resolved_snapshot.unwrap_or_default();
        Ok(plan)
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

fn parse_print(stdout: &str) -> Result<PacmanPlan, PacmanError> {
    let mut plan = PacmanPlan::default();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() != 4 {
            return Err(PacmanError::new(
                "invalid_transaction",
                "pacman returned an unknown transaction row",
            ));
        }
        let name = parts[0];
        let version = parts[1];
        let filename = parts[2];
        let repo = parts[3];
        if !valid_name(name)
            || parse_full_version(version).is_err()
            || filename.is_empty()
            || (!filename.starts_with('/') && filename.contains('/'))
            || filename.contains("..")
            || filename.chars().any(char::is_control)
        {
            return Err(PacmanError::new(
                "invalid_transaction",
                "pacman returned an invalid transaction row",
            ));
        }
        if repo.is_empty() && filename.is_empty() {
            plan.other.push(line.to_owned());
            continue;
        }
        plan.install.push(PacmanTarget {
            name: name.to_owned(),
            version: version.to_owned(),
            filename: filename.to_owned(),
            repo: repo.to_owned(),
        });
    }
    if plan.install.is_empty() {
        return Err(PacmanError::new(
            "invalid_transaction",
            "pacman returned no install targets",
        ));
    }
    plan.install.sort_by(|left, right| left.name.cmp(&right.name));
    plan.install
        .dedup_by(|left, right| left.name == right.name && left.version == right.version);
    Ok(plan)
}

async fn init_keyring(container: &str, source: &NormalizedPacmanSource) -> Result<(), PacmanError> {
    if source.official {
        for (name, expected) in crate::services::packages::official::ARCH_KEYRING_FILES {
            let output = crate::services::packages::guest::exec_container(
                container,
                vec![
                    "/usr/bin/sha256sum".to_owned(),
                    format!("/usr/share/pacman/keyrings/{name}"),
                ],
                Duration::from_secs(30),
            )
            .await
            .map_err(|error| PacmanError::new(error.code, error.message))?;
            let digest = output.stdout.split_whitespace().next().unwrap_or_default();
            if output.code != Some(0) || !digest.eq_ignore_ascii_case(expected) {
                return Err(PacmanError::new(
                    "invalid_key",
                    "the Arch keyring in the guest does not match the pinned distribution keyring",
                ));
            }
        }
        for args in [
            vec![
                "/usr/bin/pacman-key".to_owned(),
                "--gpgdir".to_owned(),
                "/home/ubuntu/aio/gnupg".to_owned(),
                "--init".to_owned(),
            ],
            vec![
                "/usr/bin/pacman-key".to_owned(),
                "--gpgdir".to_owned(),
                "/home/ubuntu/aio/gnupg".to_owned(),
                "--populate".to_owned(),
                "archlinux".to_owned(),
            ],
        ] {
            let output = crate::services::packages::guest::exec_container(container, args, Duration::from_secs(120))
                .await
                .map_err(|error| PacmanError::new(error.code, error.message))?;
            if output.code != Some(0) {
                return Err(PacmanError::new(
                    "invalid_key",
                    "the pinned Arch keyring could not be imported",
                ));
            }
        }
        return Ok(());
    }
    for args in [
        vec![
            "/usr/bin/pacman-key".to_owned(),
            "--gpgdir".to_owned(),
            "/home/ubuntu/aio/gnupg".to_owned(),
            "--init".to_owned(),
        ],
        vec![
            "/usr/bin/pacman-key".to_owned(),
            "--gpgdir".to_owned(),
            "/home/ubuntu/aio/gnupg".to_owned(),
            "--add".to_owned(),
            format!("/home/ubuntu/aio/keyrings/{}.asc", source.key_id),
        ],
    ] {
        let output = crate::services::packages::guest::exec_container(container, args, Duration::from_secs(60))
            .await
            .map_err(|error| PacmanError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(PacmanError::new(
                "invalid_key",
                "the pinned Arch signing key could not be imported",
            ));
        }
    }
    Ok(())
}

async fn refresh_database(container: &str, source: &NormalizedPacmanSource) -> Result<(), PacmanError> {
    let args = vec![
        "/usr/bin/pacman".to_owned(),
        "-Sy".to_owned(),
        "--noconfirm".to_owned(),
        "--config".to_owned(),
        strict_config_path(source).to_owned(),
    ];
    let output =
        crate::services::packages::guest::exec_container(container, with_locale(args), Duration::from_secs(300))
            .await
            .map_err(|error| PacmanError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(PacmanError::new(
            "database_invalid",
            format!("the signed Arch sync database was rejected: {}", tail(&output.stderr)),
        ));
    }
    Ok(())
}

async fn database_digest(container: &str, source: &NormalizedPacmanSource) -> Result<String, PacmanError> {
    let args = if source.official {
        vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "cat /var/lib/pacman/sync/core.db /var/lib/pacman/sync/extra.db | /usr/bin/sha256sum".to_owned(),
        ]
    } else {
        vec![
            "/usr/bin/sha256sum".to_owned(),
            format!("/var/lib/pacman/sync/{}.db", source.repo_id),
        ]
    };
    let output = crate::services::packages::guest::exec_container(container, args, Duration::from_secs(30))
        .await
        .map_err(|error| PacmanError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(PacmanError::new(
            "database_invalid",
            "the downloaded Arch sync database is missing",
        ));
    }
    output
        .stdout
        .split_whitespace()
        .next()
        .filter(|digest| digest.len() == 64 && digest.chars().all(|ch| ch.is_ascii_hexdigit()))
        .map(str::to_owned)
        .ok_or_else(|| PacmanError::new("database_invalid", "the Arch sync database digest is invalid"))
}

async fn installed_packages(container: &str) -> Result<std::collections::BTreeMap<String, String>, PacmanError> {
    let output = crate::services::packages::guest::exec_container(
        container,
        vec![
            "/usr/bin/pacman".to_owned(),
            "-Q".to_owned(),
            "--config".to_owned(),
            "/home/ubuntu/aio/pacman.conf".to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| PacmanError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(PacmanError::new(
            "base_unavailable",
            "the installed Arch package database could not be read",
        ));
    }
    Ok(output
        .stdout
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((parts.next()?.to_owned(), parts.next()?.to_owned()))
        })
        .collect())
}

/// Reject a partial upgrade: if any installed package is also published by the
/// repository at another version, the pinned base is older than the snapshot.
fn check_base_coherence(
    installed: &std::collections::BTreeMap<String, String>,
    offers: &[ArchOffer],
) -> Result<(), PacmanError> {
    for (name, version) in installed {
        let Some(offer) = offers.iter().find(|offer| offer.name == *name) else {
            continue;
        };
        if offer.full_version() != *version {
            return Err(PacmanError::new(
                "profile_refresh_required",
                format!(
                    "the Arch repository has {name} {} but the pinned base has {version}; refresh the Arch profile and replan instead of a partial upgrade",
                    offer.full_version()
                ),
            ));
        }
    }
    Ok(())
}

/// `pacman --print` omits conflict/removal actions, so compare the signed
/// metadata with the installed database before a review can be approved.
fn check_conflicts(
    installed: &std::collections::BTreeMap<String, String>,
    targets: &[PacmanTarget],
    offers: &[ArchOffer],
) -> Result<(), PacmanError> {
    for target in targets {
        let Some(offer) = offers.iter().find(|offer| offer.name == target.name) else {
            continue;
        };
        for conflict in &offer.conflicts {
            let name = dependency_name(conflict);
            if installed.contains_key(name) && name != target.name {
                return Err(PacmanError::new(
                    "dependency_conflict",
                    format!(
                        "{target} conflicts with the installed package {name}",
                        target = target.identity()
                    ),
                ));
            }
        }
        for replaced in &offer.replaces {
            let name = dependency_name(replaced);
            if installed.contains_key(name) && name != target.name {
                return Err(PacmanError::new(
                    "unapproved_replacement",
                    format!(
                        "{target} would replace the installed package {name}",
                        target = target.identity()
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn check_local_conflicts(
    installed: &std::collections::BTreeMap<String, String>,
    package: &str,
    conflicts: &[String],
    replaces: &[String],
) -> Result<(), PacmanError> {
    for conflict in conflicts {
        let name = dependency_name(conflict);
        if installed.contains_key(name) && name != package {
            return Err(PacmanError::new(
                "dependency_conflict",
                format!("{package} conflicts with the installed package {name}"),
            ));
        }
    }
    for replaced in replaces {
        let name = dependency_name(replaced);
        if installed.contains_key(name) && name != package {
            return Err(PacmanError::new(
                "unapproved_replacement",
                format!("{package} would replace the installed package {name}"),
            ));
        }
    }
    Ok(())
}

fn dependency_name(value: &str) -> &str {
    value
        .find(['<', '>', '='])
        .map(|index| &value[..index])
        .unwrap_or(value)
        .trim()
}

pub struct PacmanApplyRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub source: Option<&'a NormalizedPacmanSource>,
    pub local_path: Option<&'a str>,
    pub targets: &'a [PacmanTarget],
    pub expected_snapshot: Option<&'a str>,
}

/// Apply an exact approved pacman transaction from reviewed package bytes and
/// publish the derived image. The sync database is rechecked first.
pub async fn install_transaction(
    request: &PacmanApplyRequest<'_>,
) -> Result<crate::services::packages::guest::GuestImage, PacmanError> {
    let host_network = request.source.is_some();
    let container = crate::services::packages::guest::create_installer_with(
        request.profile,
        request.image_id,
        request.operation_key,
        request.installation_key,
        request.mounts,
        host_network,
    )
    .await
    .map_err(|error| PacmanError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| PacmanError::new(error.code, error.message))?;
        if let Some(source) = request.source {
            init_keyring(&container, source).await?;
            refresh_database(&container, source).await?;
            let digest = database_digest(&container, source).await?;
            if let Some(expected) = request.expected_snapshot
                && expected != digest
            {
                return Err(PacmanError::new(
                    "stale_snapshot",
                    "the rolling Arch repository changed before apply; replan",
                ));
            }
        }
        let files = if let Some(source) = request.source {
            let sync: Vec<&PacmanTarget> = request
                .targets
                .iter()
                .filter(|target| target.repo != "local" && !target.filename.starts_with('/'))
                .collect();
            let mut files = Vec::new();
            if !sync.is_empty() {
                let mut args = vec![
                    "/usr/bin/pacman".to_owned(),
                    "-Sw".to_owned(),
                    "--noconfirm".to_owned(),
                    "--config".to_owned(),
                    strict_config_path(source).to_owned(),
                    "--cachedir".to_owned(),
                    "/home/ubuntu/aio/cache".to_owned(),
                ];
                for target in &sync {
                    let repo = if target.repo.is_empty() {
                        source.repo_id.as_str()
                    } else {
                        target.repo.as_str()
                    };
                    args.push(format!("{}/{}={}", repo, target.name, target.version));
                }
                let output = crate::services::packages::guest::exec_container(
                    &container,
                    with_locale(args),
                    Duration::from_secs(600),
                )
                .await
                .map_err(|error| PacmanError::new(error.code, error.message))?;
                if output.code != Some(0) {
                    return Err(PacmanError::new(
                        "download_failed",
                        format!(
                            "the exact Arch packages could not be downloaded: {}",
                            tail(&output.stderr)
                        ),
                    ));
                }
                for target in &sync {
                    let path = format!("/home/ubuntu/aio/cache/{}", target.filename);
                    verify_package_signature(&container, &path, strict_config_path(source)).await?;
                    files.push(path);
                }
            }
            if let Some(local) = request.local_path {
                files.push(local.to_owned());
            }
            files
        } else {
            vec![
                request
                    .local_path
                    .unwrap_or("/home/ubuntu/aio/payload.pkg.tar.zst")
                    .to_owned(),
            ]
        };
        let mut args = vec![
            "/usr/bin/pacman".to_owned(),
            "-U".to_owned(),
            "--noconfirm".to_owned(),
            "--config".to_owned(),
            install_config_path(request.source).to_owned(),
        ];
        args.extend(files);
        let output =
            crate::services::packages::guest::exec_container(&container, with_locale(args), Duration::from_secs(600))
                .await
                .map_err(|error| PacmanError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(PacmanError::new(
                "install_failed",
                format!("the approved pacman transaction failed: {}", tail(&output.stderr)),
            ));
        }
        let _ = crate::services::packages::guest::exec_container(
            &container,
            vec![
                "/bin/sh".to_owned(),
                "-c".to_owned(),
                "rm -rf /var/lib/pacman/sync/* /home/ubuntu/aio/cache/* /home/ubuntu/aio/pacman.log".to_owned(),
            ],
            Duration::from_secs(30),
        )
        .await;
        crate::services::packages::guest::commit_image_for(
            request.profile,
            &container,
            request.operation_key,
            request.installation_key,
            1,
        )
        .await
        .map_err(|error| PacmanError::new(error.code, error.message))
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

async fn verify_package_signature(container: &str, path: &str, config: &str) -> Result<(), PacmanError> {
    let output = crate::services::packages::guest::exec_container(
        container,
        vec![
            "/usr/bin/pacman".to_owned(),
            "-Qip".to_owned(),
            "--config".to_owned(),
            config.to_owned(),
            path.to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| PacmanError::new(error.code, error.message))?;
    let signatures = output
        .stdout
        .lines()
        .find(|line| line.trim_start().starts_with("Signatures"))
        .map(|line| line.split_once(':').map(|(_, value)| value.trim()).unwrap_or_default())
        .unwrap_or_default();
    if output.code != Some(0) || !signatures.to_ascii_lowercase().starts_with("valid") {
        return Err(PacmanError::new(
            "signature_invalid",
            "an Arch package is not signed by the pinned key",
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledArchObservation {
    pub name: String,
    pub epoch: Option<u64>,
    pub version: String,
    pub release: String,
    pub arch: String,
    pub files: Vec<String>,
    pub desktop_entry: Option<String>,
    pub entry_command: Option<Vec<String>>,
    pub executable_owner: Option<String>,
}

/// Read the installed pacman database and package-owned files from a fresh image.
pub async fn observe_image(image_id: &str, name: &str) -> Result<InstalledArchObservation, PacmanError> {
    if !valid_name(name) {
        return Err(PacmanError::new("invalid_package", "the package name is invalid"));
    }
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec!["/usr/bin/pacman".to_owned(), "-Q".to_owned(), name.to_owned()],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| PacmanError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(PacmanError::new(
            "not_installed",
            "the package is not installed in the guest",
        ));
    }
    let line = output.stdout.trim();
    let (_, full) = line
        .split_once(' ')
        .ok_or_else(|| PacmanError::new("not_installed", "the installed Arch identity is incomplete"))?;
    let (epoch, version, release) = parse_full_version(full)?;
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec!["/usr/bin/pacman".to_owned(), "-Qi".to_owned(), name.to_owned()],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| PacmanError::new(error.code, error.message))?;
    let arch = output
        .stdout
        .lines()
        .find_map(|line| {
            line.split_once(':')
                .filter(|(key, _)| key.trim() == "Architecture")
                .map(|(_, value)| value.trim())
        })
        .filter(|value| !value.is_empty())
        .ok_or_else(|| PacmanError::new("not_installed", "the installed Arch architecture is missing"))?;
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec!["/usr/bin/pacman".to_owned(), "-Ql".to_owned(), name.to_owned()],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| PacmanError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(PacmanError::new(
            "files_failed",
            "the package file list could not be read",
        ));
    }
    let files: Vec<String> = output
        .stdout
        .lines()
        .filter_map(|line| line.split_once(' ').map(|(_, path)| path.trim()))
        .filter(|path| !path.is_empty() && !path.ends_with('/'))
        .map(str::to_owned)
        .collect();
    let desktop = files
        .iter()
        .find(|path| path.starts_with("/usr/share/applications/") && path.ends_with(".desktop"))
        .cloned();
    let mut desktop_entry = None;
    let mut entry_command = None;
    let mut executable_owner = None;
    if let Some(path) = &desktop {
        let output = crate::services::packages::guest::run_once(
            image_id,
            vec!["/usr/bin/cat".to_owned(), path.clone()],
            Duration::from_secs(30),
        )
        .await
        .map_err(|error| PacmanError::new(error.code, error.message))?;
        if output.code == Some(0) {
            desktop_entry = Some(path.clone());
            entry_command = crate::services::packages::dnf::parse_desktop_entry(&output.stdout);
        }
    }
    if let Some(command) = entry_command.as_ref().filter(|command| !command.is_empty()) {
        let executable = if command[0].starts_with('/') {
            Some(command[0].clone())
        } else {
            files
                .iter()
                .find(|path| path.ends_with(&format!("/{}", command[0])))
                .cloned()
        };
        if let Some(executable) = executable {
            let output = crate::services::packages::guest::run_once(
                image_id,
                vec!["/usr/bin/pacman".to_owned(), "-Qo".to_owned(), executable],
                Duration::from_secs(30),
            )
            .await
            .map_err(|error| PacmanError::new(error.code, error.message))?;
            if output.code == Some(0) {
                executable_owner = output
                    .stdout
                    .trim()
                    .split_once(" is owned by ")
                    .map(|(_, owner)| owner.to_owned());
            }
        }
    }
    Ok(InstalledArchObservation {
        name: name.to_owned(),
        epoch,
        version,
        release,
        arch: arch.to_owned(),
        files,
        desktop_entry,
        entry_command,
        executable_owner,
    })
}

fn with_locale(argv: Vec<String>) -> Vec<String> {
    let mut args = vec!["/usr/bin/env".to_owned(), "LC_ALL=C".to_owned(), "LANG=C".to_owned()];
    args.extend(argv);
    args
}

fn tail(text: &str) -> String {
    let trimmed = text.trim();
    let start = trimmed.len().saturating_sub(240);
    trimmed[start..].replace(char::is_control, " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_preserve_epoch_and_normalize_zero() {
        assert_eq!(
            parse_full_version("1:1.2.3-1").unwrap(),
            (Some(1), "1.2.3".to_owned(), "1".to_owned())
        );
        assert_eq!(
            parse_full_version("0:1.2.3-1").unwrap(),
            (None, "1.2.3".to_owned(), "1".to_owned())
        );
        assert_eq!(
            parse_full_version("1.2.3-1").unwrap(),
            (None, "1.2.3".to_owned(), "1".to_owned())
        );
        assert!(parse_full_version("1.2.3").is_err());
        assert!(parse_full_version("1:1.2.3").is_err());
    }

    #[test]
    fn arches_and_names_are_typed() {
        let package = ArchPackage {
            name: "desk-clock".to_owned(),
            epoch: Some(1),
            version: "1.2.3".to_owned(),
            release: "1".to_owned(),
            arch: "x86_64".to_owned(),
            description: String::new(),
            packager: String::new(),
            installed_size: 0,
            compressed_size: 0,
            depends: Vec::new(),
            optdepends: Vec::new(),
            conflicts: Vec::new(),
            replaces: Vec::new(),
            provides: Vec::new(),
            files: vec!["/usr/bin/desk-clock".to_owned()],
            desktop_entry: None,
            display_name: None,
            entry_command: None,
            signature_present: true,
            sha256: "0".repeat(64),
            trust: TRUST_LOCAL.to_owned(),
        };
        assert_eq!(package.full_version(), "1:1.2.3-1");
        assert!(package.compatible_with("x86_64"));
        let mut any = package;
        any.arch = "any".to_owned();
        assert!(any.compatible_with("x86_64"));
    }

    #[test]
    fn filenames_are_checked_only_when_they_look_like_arch_packages() {
        assert_eq!(
            filename_identity(Some("desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst")),
            Some((
                "desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst".to_owned(),
                ("desk-clock".to_owned(), "1:1.2.3-1".to_owned(), "x86_64".to_owned())
            ))
        );
        assert_eq!(filename_identity(Some("input")), None);
    }

    #[test]
    fn the_shared_arch_ownership_slot_is_name_and_arch_only() {
        assert_eq!(ownership_slot("desk-clock", "x86_64"), "pacman\0desk-clock\0x86_64");
    }

    #[test]
    fn print_rows_are_exact_targets() {
        let plan = parse_print("desk-clock|1:1.2.3-1|desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst|fixture\n").unwrap();
        assert_eq!(plan.install.len(), 1);
        assert_eq!(plan.install[0].name, "desk-clock");
        assert_eq!(plan.install[0].version, "1:1.2.3-1");
        assert!(parse_print("bad|row\n").is_err());
    }
}
