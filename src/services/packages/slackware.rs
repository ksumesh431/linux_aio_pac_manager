//! Slackware package inspection and pkgtools source/transaction grammar.
//!
//! A Slackware package is a gzip `.tgz` or xz `.txz` tar with a reserved
//! `install/slack-desc`, optional `install/doinst.sh`/`douninst.sh`, and a
//! system payload. Repository trust is the signed release tree; a local file
//! remains `local_origin`. pkgtools has no dependency solver.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};

use crate::services::library::sha256_hex;
use crate::services::packages::archive::Compression;
use crate::services::runner::{self, CommandSpec, Program, RunnerAction};

pub const KIND_SLACKWARE: &str = "slackware";
pub const PROFILE_SLACKWARE: &str = "slackware";
pub const TRUST_LOCAL: &str = "local_origin";
pub const TRUST_SIGNED_TREE: &str = "signed_release_tree";
pub const METADATA_SIGNED_CHECKSUMS: &str = "signed_checksums";
pub const SLACKWARE_RELEASE: &str = "slackware64-15.0";
pub const PROFILE_KEY_ID: &str = "slackware-release";

const MAX_PACKAGE_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_SCRIPT_BYTES: u64 = 1024 * 1024;
const MAX_DESKTOP_BYTES: u64 = 256 * 1024;
const MAX_FILES: usize = 500_000;
const MAX_CHECKSUMS_BYTES: usize = 32 * 1024 * 1024;
const MAX_PACKAGES_BYTES: usize = 32 * 1024 * 1024;
const PEM_BEGIN: &str = "-----BEGIN PGP PUBLIC KEY BLOCK-----";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlackwareError {
    pub code: &'static str,
    pub message: String,
}

impl SlackwareError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SlackScript {
    pub name: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SlackPackage {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub build: String,
    pub release: String,
    pub description: String,
    pub package_name: String,
    pub installed_size: u64,
    pub compressed_size: u64,
    pub requires: Vec<String>,
    pub scripts: Vec<SlackScript>,
    pub files: Vec<String>,
    pub interpreter: Option<String>,
    pub desktop_entry: Option<String>,
    pub display_name: Option<String>,
    pub entry_command: Option<Vec<String>>,
    pub sha256: String,
    pub trust: String,
}

impl SlackPackage {
    #[must_use]
    pub fn tuple(&self) -> String {
        format!("{}-{}-{}-{}", self.name, self.version, self.arch, self.build)
    }

    #[must_use]
    pub fn full_version(&self) -> String {
        self.version.clone()
    }

    #[must_use]
    pub fn compatible_with(&self, guest_arch: &str) -> bool {
        self.arch == guest_arch || self.arch == "noarch"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SlackOffer {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub build: String,
    pub release: String,
    pub filename: String,
    pub location: String,
    pub md5: String,
    pub size: u64,
    pub description: String,
}

impl SlackOffer {
    #[must_use]
    pub fn tuple(&self) -> String {
        format!("{}-{}-{}-{}", self.name, self.version, self.arch, self.build)
    }

    #[must_use]
    pub fn full_version(&self) -> String {
        self.version.clone()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SlackTarget {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub build: String,
    pub filename: String,
}

impl SlackTarget {
    #[must_use]
    pub fn tuple(&self) -> String {
        format!("{}-{}-{}-{}", self.name, self.version, self.arch, self.build)
    }
}

#[derive(Debug, Clone)]
pub struct SlackSnapshot {
    pub offers: Vec<SlackOffer>,
    pub digest: String,
    pub snapshot: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SlackwareSource {
    pub kind: String,
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub verification: SlackVerification,
    pub options: SlackOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SlackVerification {
    pub scheme: String,
    pub key_id: String,
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SlackOptions {
    pub release: String,
    pub architectures: Vec<String>,
    pub checksums: String,
    pub packages: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedSlackwareSource {
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub release: String,
    pub architectures: Vec<String>,
    pub key_id: String,
    pub public_key: String,
    pub fingerprint: String,
    pub endpoint_key: String,
    pub cache_key: String,
    pub config_json: String,
    pub verification_json: String,
    pub checksums: String,
    pub packages: String,
    pub key_path: String,
    pub trust: String,
    pub metadata_trust: String,
}

pub fn normalize(definition: &SlackwareSource) -> Result<NormalizedSlackwareSource, SlackwareError> {
    if definition.kind != KIND_SLACKWARE || definition.profile != PROFILE_SLACKWARE {
        return Err(SlackwareError::new(
            "unsupported_source",
            "only the pinned Slackware pkgtools profile is supported here",
        ));
    }
    let label = definition.label.trim();
    if label.is_empty() || label.len() > 96 || label.chars().any(char::is_control) {
        return Err(SlackwareError::new("invalid_label", "the source label is invalid"));
    }
    let url = url::Url::parse(&definition.base_url)
        .map_err(|_| SlackwareError::new("invalid_url", "the repository URL is invalid"))?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(SlackwareError::new(
            "invalid_url",
            "the repository URL must be a clean HTTPS URL",
        ));
    }
    let release = definition.options.release.trim();
    if release != SLACKWARE_RELEASE {
        return Err(SlackwareError::new(
            "invalid_release",
            format!("only the pinned Slackware release {SLACKWARE_RELEASE} is supported"),
        ));
    }
    let mut architectures = definition.options.architectures.clone();
    architectures.sort();
    architectures.dedup();
    if architectures.is_empty() || architectures.len() > 2 || architectures.iter().any(|arch| arch != "x86_64") {
        return Err(SlackwareError::new(
            "invalid_architectures",
            "the Slackware architecture must be x86_64",
        ));
    }
    let checksums = definition.options.checksums.trim().to_owned();
    let packages = definition.options.packages.trim().to_owned();
    for pin in [&checksums, &packages] {
        if pin.len() != 64 || !pin.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(SlackwareError::new(
                "invalid_pin",
                "each Slackware release pin must be 64 hexadecimal characters",
            ));
        }
    }
    let key_id = definition.verification.key_id.trim().to_owned();
    if definition.verification.scheme != "pinned" && definition.verification.scheme != "profile" {
        return Err(SlackwareError::new(
            "unsupported_verification",
            "use the Slackware profile key or an explicitly pinned key",
        ));
    }
    if key_id.is_empty()
        || key_id.len() > 128
        || !key_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(SlackwareError::new("invalid_key", "the signing key id is invalid"));
    }
    let public_key = definition.verification.public_key.trim();
    if public_key.is_empty() || public_key.len() > 1024 * 1024 || !public_key.contains(PEM_BEGIN) {
        return Err(SlackwareError::new(
            "invalid_key",
            "the Slackware release key is missing, unarmored or too large",
        ));
    }
    let fingerprint = sha256_hex(public_key.as_bytes());
    if definition.verification.scheme == "profile" && key_id != PROFILE_KEY_ID {
        return Err(SlackwareError::new(
            "untrusted_key",
            "the profile scheme requires the pinned Slackware release key id",
        ));
    }
    let base_url = if definition.base_url.ends_with('/') {
        definition.base_url.clone()
    } else {
        format!("{}/", definition.base_url)
    };
    let endpoint_key =
        sha256_hex(format!("source-v1\0{KIND_SLACKWARE}\0{PROFILE_SLACKWARE}\0{base_url}\0{release}").as_bytes());
    let cache_key = sha256_hex(format!("slackware-cache-v1\0{PROFILE_SLACKWARE}\0{base_url}\0{release}").as_bytes());
    let config_json = serde_json::to_string(&serde_json::json!({
        "schema": 1,
        "profile": PROFILE_SLACKWARE,
        "base_url": base_url,
        "options": {
            "release": release,
            "architectures": architectures,
            "checksums": checksums,
            "packages": packages,
            "repodata": checksums,
            "index_path": packages,
        }
    }))
    .map_err(|error| SlackwareError::new("invalid_definition", error.to_string()))?;
    let verification_json = serde_json::to_string(&serde_json::json!({
        "scheme": definition.verification.scheme,
        "key_id": key_id,
        "public_key": public_key,
        "fingerprint": fingerprint,
    }))
    .map_err(|error| SlackwareError::new("invalid_definition", error.to_string()))?;
    Ok(NormalizedSlackwareSource {
        profile: PROFILE_SLACKWARE.to_owned(),
        label: label.to_owned(),
        enabled: definition.enabled,
        base_url,
        release: release.to_owned(),
        architectures,
        key_id: key_id.clone(),
        public_key: public_key.to_owned(),
        fingerprint,
        endpoint_key,
        cache_key,
        config_json,
        verification_json,
        checksums,
        packages,
        key_path: "/home/ubuntu/aio/slackware-key.asc".to_owned(),
        trust: TRUST_SIGNED_TREE.to_owned(),
        metadata_trust: METADATA_SIGNED_CHECKSUMS.to_owned(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SlackwareTarget {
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

impl SlackwareTarget {
    #[must_use]
    pub fn revision(&self) -> String {
        format!("{}@sha256:{}", self.id, self.profile_digest)
    }
}

#[must_use]
pub fn profile() -> &'static crate::services::packages::guest::GuestProfile {
    crate::services::packages::guest::slackware_profile()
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
pub fn target(source: &NormalizedSlackwareSource) -> SlackwareTarget {
    SlackwareTarget {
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

#[must_use]
pub fn ownership_slot(name: &str, arch: &str) -> String {
    format!("slackware\0{name}\0{arch}")
}

#[must_use]
pub fn scratch_dir() -> PathBuf {
    std::env::temp_dir().join(format!("aio-slackware-{}", std::process::id()))
}

pub const GUEST_SCRATCH: &str = "/home/ubuntu/aio";

pub fn prepare_scratch(scratch: &Path, source: &NormalizedSlackwareSource) -> Result<(), SlackwareError> {
    std::fs::create_dir_all(scratch).map_err(|error| SlackwareError::new("storage_failed", error.to_string()))?;
    std::fs::write(scratch.join("slackware-key.asc"), &source.public_key)
        .map_err(|error| SlackwareError::new("storage_failed", error.to_string()))?;
    Ok(())
}

pub fn prepare_offline_scratch(scratch: &Path) -> Result<(), SlackwareError> {
    std::fs::create_dir_all(scratch).map_err(|error| SlackwareError::new("storage_failed", error.to_string()))
}

/// Read a package and its reserved metadata without executing any script.
pub fn inspect(path: &Path) -> Result<SlackPackage, SlackwareError> {
    let filename = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_default()
        .to_owned();
    inspect_named(path, &filename)
}

/// Read a staged package while preserving its original validated basename.
pub fn inspect_named(path: &Path, filename: &str) -> Result<SlackPackage, SlackwareError> {
    let metadata =
        std::fs::metadata(path).map_err(|_| SlackwareError::new("unreadable", "the package is unreadable"))?;
    if !metadata.is_file() || metadata.len() > MAX_PACKAGE_BYTES {
        return Err(SlackwareError::new(
            "invalid_size",
            "the package is not a bounded regular file",
        ));
    }
    let compression = crate::services::packages::archive::detect(path)
        .map_err(|_| SlackwareError::new("invalid_package", "the package is not a readable Slackware archive"))?;
    match compression {
        Compression::Gzip | Compression::Xz => {}
        _ => {
            return Err(SlackwareError::new(
                "invalid_compression",
                "Slackware packages must be gzip .tgz or xz .txz",
            ));
        }
    }
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".tgz") && compression != Compression::Gzip
        || lower.ends_with(".txz") && compression != Compression::Xz
    {
        return Err(SlackwareError::new(
            "format_mismatch",
            "the Slackware compression does not match its suffix",
        ));
    }
    let (name, version, arch, build) = slackware_tuple(filename)
        .ok_or_else(|| SlackwareError::new("invalid_name", "the Slackware package basename is invalid"))?;
    let file = std::fs::File::open(path).map_err(|_| SlackwareError::new("unreadable", "the package is unreadable"))?;
    let mut reader: Box<dyn Read> = match compression {
        Compression::Gzip => Box::new(flate2::read::GzDecoder::new(std::io::BufReader::new(file))),
        Compression::Xz => Box::new(xz2::read::XzDecoder::new(std::io::BufReader::new(file))),
        _ => unreachable!(),
    };
    let mut archive = tar::Archive::new(&mut reader);
    let mut desc: Option<String> = None;
    let mut requires = Vec::new();
    let mut scripts = Vec::new();
    let mut files = Vec::new();
    let mut payload_bytes = 0_u64;
    let mut desktop: Option<(String, String)> = None;
    let mut executable: Option<Vec<u8>> = None;
    let mut seen = BTreeSet::new();
    for (index, entry) in archive
        .entries()
        .map_err(|_| SlackwareError::new("invalid_package", "the Slackware archive is corrupt"))?
        .enumerate()
    {
        if index >= MAX_FILES {
            return Err(SlackwareError::new(
                "invalid_package",
                "the Slackware package has too many entries",
            ));
        }
        let mut entry =
            entry.map_err(|_| SlackwareError::new("invalid_package", "the Slackware archive is corrupt"))?;
        let raw = entry
            .path()
            .map_err(|_| SlackwareError::new("invalid_package", "a Slackware path is invalid"))?
            .to_string_lossy()
            .into_owned();
        let normalized = raw.trim_start_matches("./").trim_start_matches('/').to_owned();
        if normalized.is_empty() {
            continue;
        }
        if normalized.contains("..") || normalized.chars().any(char::is_control) {
            return Err(SlackwareError::new("invalid_package", "a Slackware path is unsafe"));
        }
        if entry.header().entry_type().is_dir() {
            continue;
        }
        if normalized == "install/slack-desc" {
            if desc.is_some() {
                return Err(SlackwareError::new(
                    "invalid_package",
                    "the Slackware package has more than one slack-desc",
                ));
            }
            desc = Some(read_utf8(&mut entry, MAX_SCRIPT_BYTES)?);
            continue;
        }
        if normalized == "install/slack-required" {
            let text = read_utf8(&mut entry, MAX_SCRIPT_BYTES)?;
            for line in text.lines() {
                let line = line.trim();
                if !line.is_empty() && !line.starts_with('#') && valid_requirement(line) {
                    requires.push(line.to_owned());
                }
            }
            continue;
        }
        if normalized == "install/doinst.sh" || normalized == "install/douninst.sh" {
            let bytes = read_bytes(&mut entry, MAX_SCRIPT_BYTES)?;
            scripts.push(SlackScript {
                name: normalized.clone(),
                sha256: sha256_hex(&bytes),
            });
            continue;
        }
        if normalized.starts_with("install/") {
            continue;
        }
        if !entry.header().entry_type().is_file() && !entry.header().entry_type().is_symlink() {
            return Err(SlackwareError::new(
                "invalid_package",
                "the Slackware package contains a special file",
            ));
        }
        if !seen.insert(normalized.clone()) {
            return Err(SlackwareError::new(
                "invalid_package",
                "the Slackware package repeats a path",
            ));
        }
        if files.len() >= MAX_FILES {
            return Err(SlackwareError::new(
                "invalid_package",
                "the Slackware package has too many files",
            ));
        }
        if desktop.is_none()
            && normalized.starts_with("usr/share/applications/")
            && normalized.ends_with(".desktop")
            && entry.header().entry_type().is_file()
        {
            desktop = Some((format!("/{normalized}"), read_utf8(&mut entry, MAX_DESKTOP_BYTES)?));
        } else if executable.is_none()
            && entry.header().entry_type().is_file()
            && normalized == format!("usr/bin/{name}")
            && entry.size() <= 16 * 1024 * 1024
        {
            executable = Some(read_bytes(&mut entry, 16 * 1024 * 1024)?);
        }
        payload_bytes = payload_bytes.saturating_add(entry.size());
        files.push(format!("/{normalized}"));
    }
    let desc = desc
        .ok_or_else(|| SlackwareError::new("missing_description", "the Slackware package has no install/slack-desc"))?;
    if !desc
        .lines()
        .filter_map(|line| line.split_once(':').map(|(name, _)| name.trim()))
        .any(|prefix| prefix == name)
    {
        return Err(SlackwareError::new(
            "description_mismatch",
            "install/slack-desc does not name this package",
        ));
    }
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
            let path = format!("/usr/bin/{name}");
            (
                None,
                Some(name.clone()),
                files.iter().any(|file| file == &path).then(|| vec![path]),
            )
        }
    };
    let interpreter = executable.as_deref().and_then(elf_interpreter);
    let sha256 =
        sha256_hex(&std::fs::read(path).map_err(|_| SlackwareError::new("unreadable", "the package is unreadable"))?);
    let package_name = format!("{name}-{version}-{arch}-{build}");
    Ok(SlackPackage {
        description: desc.lines().next().map(str::trim).unwrap_or_default().to_owned(),
        name,
        version,
        arch,
        build,
        release: SLACKWARE_RELEASE.to_owned(),
        package_name,
        installed_size: payload_bytes,
        compressed_size: metadata.len(),
        requires,
        scripts,
        files,
        interpreter,
        desktop_entry,
        display_name,
        entry_command,
        sha256,
        trust: TRUST_LOCAL.to_owned(),
    })
}

fn read_bytes(entry: &mut impl Read, limit: u64) -> Result<Vec<u8>, SlackwareError> {
    let mut bytes = Vec::new();
    entry
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SlackwareError::new("invalid_package", "a Slackware entry is unreadable"))?;
    if bytes.len() as u64 > limit {
        return Err(SlackwareError::new("invalid_size", "a Slackware entry is too large"));
    }
    Ok(bytes)
}

fn read_utf8(entry: &mut impl Read, limit: u64) -> Result<String, SlackwareError> {
    String::from_utf8(read_bytes(entry, limit)?)
        .map_err(|_| SlackwareError::new("invalid_package", "a Slackware text entry is not UTF-8"))
}

/// Parse the PT_INTERP path from a bounded ELF image without running it.
fn elf_interpreter(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 64 || &bytes[..4] != b"\x7fELF" || bytes[4] != 2 {
        return None;
    }
    let phoff = u64::from_le_bytes(bytes[32..40].try_into().ok()?) as usize;
    let phentsize = u16::from_le_bytes(bytes[54..56].try_into().ok()?) as usize;
    let phnum = u16::from_le_bytes(bytes[56..58].try_into().ok()?) as usize;
    if phentsize < 56 || phoff.checked_add(phentsize.checked_mul(phnum)?)? > bytes.len() {
        return None;
    }
    for index in 0..phnum {
        let start = phoff + index * phentsize;
        let kind = u32::from_le_bytes(bytes[start..start + 4].try_into().ok()?);
        if kind != 3 {
            continue;
        }
        let offset = u64::from_le_bytes(bytes[start + 8..start + 16].try_into().ok()?) as usize;
        let size = u64::from_le_bytes(bytes[start + 32..start + 40].try_into().ok()?) as usize;
        let end = offset.checked_add(size)?.min(bytes.len());
        let text = std::str::from_utf8(&bytes[offset..end]).ok()?.trim_end_matches('\0');
        if text.starts_with('/') {
            return Some(text.to_owned());
        }
    }
    None
}

#[must_use]
pub fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 128
        && version.starts_with(|ch: char| ch.is_ascii_digit())
        && version
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '~' | '-'))
}

#[must_use]
pub fn valid_build(build: &str) -> bool {
    !build.is_empty()
        && build.len() <= 64
        && build
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '+' | '~' | '-'))
}

#[must_use]
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 160
        && !name.contains(' ')
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '+'))
}

fn valid_requirement(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 160
        && !name.contains(' ')
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '+'))
}

fn slackware_tuple(filename: &str) -> Option<(String, String, String, String)> {
    let lower = filename.to_ascii_lowercase();
    let stem = lower.strip_suffix(".tgz").or_else(|| lower.strip_suffix(".txz"))?;
    let parts: Vec<&str> = stem.rsplitn(4, '-').collect();
    if parts.len() != 4 {
        return None;
    }
    let build = parts[0].to_owned();
    let arch = parts[1].to_owned();
    let version = parts[2].to_owned();
    let name = parts[3].to_owned();
    if !valid_name(&name) || !valid_version(&version) || !valid_build(&build) {
        return None;
    }
    if !matches!(
        arch.as_str(),
        "x86_64" | "noarch" | "i386" | "i486" | "i586" | "i686" | "aarch64"
    ) {
        return None;
    }
    Some((name, version, arch, build))
}

#[must_use]
pub fn md5_hex(bytes: &[u8]) -> String {
    use md5::{Digest as _, Md5};
    Md5::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
}

async fn fetch_bytes(url: &str, limit: usize, code: &'static str) -> Result<Vec<u8>, SlackwareError> {
    let response = laravel::http::client::get(url)
        .timeout(90.seconds())
        .await
        .map_err(|error| SlackwareError::new(code, format!("{url} could not be fetched: {error}")))?;
    if !response.successful() {
        return Err(SlackwareError::new(
            code,
            format!("{url} returned HTTP {}", response.status()),
        ));
    }
    let bytes = response.bytes();
    if bytes.len() > limit {
        return Err(SlackwareError::new(code, "the fetched Slackware metadata is too large"));
    }
    Ok(bytes.to_vec())
}

async fn verify_detached(
    public_key: &str,
    signature: &[u8],
    data: &[u8],
    expected_key: Option<&str>,
) -> Result<String, SlackwareError> {
    let key = crate::services::packages::openpgp::dearmor_public_key(public_key)
        .map_err(|message| SlackwareError::new("invalid_key", message))?;
    let scratch = scratch_dir().join(format!("verify-{}", &sha256_hex(&data[..data.len().min(1024)])[..16]));
    std::fs::create_dir_all(&scratch).map_err(|error| SlackwareError::new("storage_failed", error.to_string()))?;
    let keyring = scratch.join("slackware-keyring.gpg");
    let signature_path = scratch.join("signature.asc");
    let data_path = scratch.join("signed-data");
    std::fs::write(&keyring, key).map_err(|error| SlackwareError::new("storage_failed", error.to_string()))?;
    std::fs::write(&signature_path, signature)
        .map_err(|error| SlackwareError::new("storage_failed", error.to_string()))?;
    std::fs::write(&data_path, data).map_err(|error| SlackwareError::new("storage_failed", error.to_string()))?;
    let spec = CommandSpec::new(RunnerAction::Inspect, Program::Gpgv)
        .args([
            "--keyring".to_owned(),
            keyring.display().to_string(),
            "--status-fd".to_owned(),
            "1".to_owned(),
            signature_path.display().to_string(),
            data_path.display().to_string(),
        ])
        .timeout(Duration::from_secs(30))
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
        );
    let output = runner::run(&spec)
        .await
        .map_err(|_| SlackwareError::new("signature_invalid", "the signature tool could not run"))?;
    let _ = std::fs::remove_file(&signature_path);
    let _ = std::fs::remove_file(&data_path);
    if output.code != Some(0) {
        return Err(SlackwareError::new(
            "signature_invalid",
            "the Slackware release tree or package signature is not valid",
        ));
    }
    let fingerprint = output
        .stdout
        .lines()
        .find_map(|line| {
            line.strip_prefix("[GNUPG:] VALIDSIG ")
                .and_then(|rest| rest.split_whitespace().next())
        })
        .ok_or_else(|| SlackwareError::new("signature_invalid", "the signature has no fingerprint"))?;
    if let Some(expected) = expected_key
        && !expected.eq_ignore_ascii_case(fingerprint)
    {
        return Err(SlackwareError::new(
            "untrusted_key",
            "the Slackware tree is signed by a different release key",
        ));
    }
    Ok(fingerprint.to_owned())
}

/// Fetch and verify the signed release tree.
pub async fn fetch_snapshot(source: &NormalizedSlackwareSource) -> Result<SlackSnapshot, SlackwareError> {
    let root = format!("{}{}/", source.base_url, source.release);
    let checksums = fetch_bytes(
        &format!("{root}CHECKSUMS.md5"),
        MAX_CHECKSUMS_BYTES,
        "checksums_fetch_failed",
    )
    .await?;
    let signature = fetch_bytes(&format!("{root}CHECKSUMS.md5.asc"), 256 * 1024, "signature_missing").await?;
    let packages = fetch_bytes(
        &format!("{root}PACKAGES.TXT"),
        MAX_PACKAGES_BYTES,
        "packages_fetch_failed",
    )
    .await?;
    let checksums_digest = sha256_hex(&checksums);
    let packages_digest = sha256_hex(&packages);
    if checksums_digest != source.checksums || packages_digest != source.packages {
        return Err(SlackwareError::new(
            "stale_release",
            "the Slackware release tree does not match the reviewed SHA-256 pins",
        ));
    }
    let fingerprint = verify_detached(&source.public_key, &signature, &checksums, None).await?;
    let md5s = parse_checksums(&checksums)?;
    let offers = parse_packages(&packages, &md5s, source)?;
    Ok(SlackSnapshot {
        offers,
        snapshot: format!("{}:{}", &checksums_digest[..8], &packages_digest[..8]),
        digest: checksums_digest,
        fingerprint,
    })
}

pub fn parse_repodata(
    checksums: &[u8],
    packages: &[u8],
    source: &NormalizedSlackwareSource,
) -> Result<Vec<SlackOffer>, SlackwareError> {
    if sha256_hex(checksums) != source.checksums || sha256_hex(packages) != source.packages {
        return Err(SlackwareError::new(
            "stale_release",
            "the Slackware release tree does not match the reviewed SHA-256 pins",
        ));
    }
    parse_packages(packages, &parse_checksums(checksums)?, source)
}

fn parse_checksums(bytes: &[u8]) -> Result<BTreeMap<String, String>, SlackwareError> {
    let text = String::from_utf8_lossy(bytes);
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let Some((md5, path)) = line.split_once("  ") else {
            continue;
        };
        let path = path.trim_start_matches("./").to_owned();
        if md5.len() == 32 && md5.chars().all(|ch| ch.is_ascii_hexdigit()) && !path.is_empty() {
            map.insert(path, md5.to_ascii_lowercase());
        }
    }
    Ok(map)
}

fn parse_packages(
    bytes: &[u8],
    md5s: &BTreeMap<String, String>,
    source: &NormalizedSlackwareSource,
) -> Result<Vec<SlackOffer>, SlackwareError> {
    let text = String::from_utf8_lossy(bytes);
    let mut offers = Vec::new();
    let mut fields: BTreeMap<&str, String> = BTreeMap::new();
    for line in text.lines().chain(std::iter::once("")) {
        if line.trim().is_empty() {
            if fields.is_empty() {
                continue;
            }
            let name_field = fields.remove("PACKAGE NAME").unwrap_or_default();
            let location = fields.remove("PACKAGE LOCATION").unwrap_or_default();
            let compressed = fields.remove("PACKAGE SIZE (compressed)").unwrap_or_default();
            fields.clear();
            let Some((name, version, arch, build)) = slackware_tuple(&name_field) else {
                return Err(SlackwareError::new(
                    "invalid_index",
                    "a Slackware package name is malformed",
                ));
            };
            let path = format!(
                "{}/{}",
                location.trim_start_matches("./").trim_end_matches('/'),
                name_field
            );
            let Some(md5) = md5s.get(&path) else {
                return Err(SlackwareError::new(
                    "invalid_index",
                    "a Slackware package has no signed checksum entry",
                ));
            };
            offers.push(SlackOffer {
                name,
                version,
                arch,
                build,
                release: source.release.clone(),
                filename: name_field,
                location,
                md5: md5.clone(),
                size: parse_slack_size(&compressed),
                description: fields.get("PACKAGE DESCRIPTION").cloned().unwrap_or_default(),
            });
            continue;
        }
        if let Some((key, value)) = line.split_once(':')
            && matches!(
                key.trim(),
                "PACKAGE NAME" | "PACKAGE LOCATION" | "PACKAGE SIZE (compressed)" | "PACKAGE DESCRIPTION"
            )
        {
            fields.insert(key.trim(), value.trim().to_owned());
        }
    }
    Ok(offers)
}

fn parse_slack_size(value: &str) -> u64 {
    value
        .split_whitespace()
        .next()
        .and_then(|number| number.parse::<u64>().ok())
        .unwrap_or(0)
        * 1024
}

pub async fn verify_source(source: &NormalizedSlackwareSource) -> Result<(), SlackwareError> {
    let snapshot = fetch_snapshot(source).await?;
    if snapshot.offers.is_empty() {
        return Err(SlackwareError::new(
            "empty_repository",
            "the pinned Slackware release tree publishes no packages",
        ));
    }
    Ok(())
}

pub async fn verify_package_signature(
    public_key: &str,
    signature: &[u8],
    package: &[u8],
) -> Result<(), SlackwareError> {
    verify_detached(public_key, signature, package, None).await.map(|_| ())
}

/// Check that a package's declared prerequisites and ELF interpreter exist in
/// the pinned base image without executing any payload.
pub async fn check_base_requirements(image_id: &str, package: &SlackPackage) -> Result<(), SlackwareError> {
    let names = package.requires.clone();
    if names.is_empty() {
        return check_interpreter(image_id, package).await;
    }
    let script = format!(
        "for name in {}; do if ! ls /var/lib/pkgtools/packages/$name-* /var/log/packages/$name-* >/dev/null 2>&1; then echo \"missing:$name\"; fi; done",
        names.iter().map(|name| shell_quote(name)).collect::<Vec<_>>().join(" ")
    );
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec!["/bin/sh".to_owned(), "-c".to_owned(), script],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| SlackwareError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(SlackwareError::new(
            "base_inventory_failed",
            "the Slackware base package inventory could not be read",
        ));
    }
    if let Some(missing) = output.stdout.lines().find_map(|line| line.strip_prefix("missing:")) {
        return Err(SlackwareError::new(
            "dependency_conflict",
            format!("the pinned Slackware base does not provide {missing}"),
        ));
    }
    check_interpreter(image_id, package).await?;
    Ok(())
}

async fn check_interpreter(image_id: &str, package: &SlackPackage) -> Result<(), SlackwareError> {
    if let Some(interpreter) = &package.interpreter {
        let output = crate::services::packages::guest::run_once(
            image_id,
            vec![
                "/bin/sh".to_owned(),
                "-c".to_owned(),
                format!("test -x {}", shell_quote(interpreter)),
            ],
            Duration::from_secs(30),
        )
        .await
        .map_err(|error| SlackwareError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(SlackwareError::new(
                "dependency_conflict",
                format!("the package ELF interpreter {interpreter} is absent from the base"),
            ));
        }
    }
    Ok(())
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub async fn check_base_files(image_id: &str, package: &SlackPackage) -> Result<(), SlackwareError> {
    let paths = package
        .files
        .iter()
        .map(|path| shell_quote(path))
        .collect::<Vec<_>>()
        .join(" ");
    let script = format!(
        "for path in {paths}; do if [ -e \"$path\" ] && [ ! -d \"$path\" ]; then echo \"collision:$path\"; fi; done"
    );
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec!["/bin/sh".to_owned(), "-c".to_owned(), script],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| SlackwareError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(SlackwareError::new(
            "base_inventory_failed",
            "the Slackware base file inventory could not be checked",
        ));
    }
    if let Some(path) = output.stdout.lines().find_map(|line| line.strip_prefix("collision:")) {
        return Err(SlackwareError::new(
            "dependency_conflict",
            format!("the package would overwrite the base file {path}"),
        ));
    }
    Ok(())
}

pub struct SlackApplyRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub basename: &'a str,
}

pub async fn install_package(
    request: &SlackApplyRequest<'_>,
) -> Result<crate::services::packages::guest::GuestImage, SlackwareError> {
    let container = crate::services::packages::guest::create_installer_with(
        request.profile,
        request.image_id,
        request.operation_key,
        request.installation_key,
        request.mounts,
        false,
    )
    .await
    .map_err(|error| SlackwareError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| SlackwareError::new(error.code, error.message))?;
        let output = crate::services::packages::guest::exec_container(
            &container,
            vec![
                "/sbin/installpkg".to_owned(),
                format!("/home/ubuntu/aio/{}", request.basename),
            ],
            Duration::from_secs(600),
        )
        .await
        .map_err(|error| SlackwareError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(SlackwareError::new(
                "install_failed",
                format!("installpkg rejected the package: {}", tail(&output.stderr)),
            ));
        }
        crate::services::packages::guest::commit_image_for(
            request.profile,
            &container,
            request.operation_key,
            request.installation_key,
            1,
        )
        .await
        .map_err(|error| SlackwareError::new(error.code, error.message))
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledSlackObservation {
    pub package: String,
    pub files: Vec<String>,
    pub desktop_entry: Option<String>,
    pub entry_command: Option<Vec<String>>,
    pub executable_owner: Option<String>,
}

pub async fn observe_image(
    image_id: &str,
    name: &str,
    version: &str,
    arch: &str,
    build: &str,
    expected_files: &[String],
) -> Result<InstalledSlackObservation, SlackwareError> {
    let tuple = format!("{name}-{version}-{arch}-{build}");
    let script = format!(
        "for dir in /var/lib/pkgtools/packages /var/log/packages; do if [ -f \"$dir/{tuple}\" ]; then echo \"$dir/{tuple}\"; exit 0; fi; done; exit 1"
    );
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec!["/bin/sh".to_owned(), "-c".to_owned(), script],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| SlackwareError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(SlackwareError::new(
            "not_installed",
            "the Slackware package log is missing",
        ));
    }
    let log = output.stdout.trim().to_owned();
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec!["/bin/cat".to_owned(), log.clone()],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| SlackwareError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(SlackwareError::new(
            "not_installed",
            "the Slackware package log is unreadable",
        ));
    }
    let files: Vec<String> = output
        .stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && *line != "./" && !line.starts_with("install/"))
        .map(|line| format!("/{}", line.trim_start_matches("./").trim_start_matches('/')))
        .collect();
    for expected in expected_files {
        if !files.iter().any(|file| file == expected) {
            return Err(SlackwareError::new(
                "identity_changed",
                format!("the installed package log does not own {expected}"),
            ));
        }
    }
    let desktop = files
        .iter()
        .find(|path| path.starts_with("/usr/share/applications/") && path.ends_with(".desktop"))
        .cloned();
    let mut desktop_entry = None;
    let mut entry_command = None;
    let mut executable_owner = None;
    if let Some(path) = desktop {
        let output = crate::services::packages::guest::run_once(
            image_id,
            vec!["/bin/cat".to_owned(), path.clone()],
            Duration::from_secs(30),
        )
        .await
        .map_err(|error| SlackwareError::new(error.code, error.message))?;
        if output.code == Some(0) {
            desktop_entry = Some(path);
            entry_command = crate::services::packages::dnf::parse_desktop_entry(&output.stdout);
        }
    }
    if let Some(command) = entry_command.as_ref().filter(|command| !command.is_empty())
        && files.iter().any(|file| file.ends_with(&format!("/{}", command[0])))
    {
        executable_owner = Some(tuple.clone());
    }
    Ok(InstalledSlackObservation {
        package: tuple,
        files,
        desktop_entry,
        entry_command,
        executable_owner,
    })
}

fn tail(text: &str) -> String {
    text.lines()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuples_split_the_last_three_hyphens() {
        assert_eq!(
            slackware_tuple("desk-clock-1.2-x86_64-2.txz"),
            Some((
                "desk-clock".to_owned(),
                "1.2".to_owned(),
                "x86_64".to_owned(),
                "2".to_owned()
            ))
        );
        assert_eq!(
            slackware_tuple("foo-bar-2.0.1-noarch-1_slack15.0.tgz"),
            Some((
                "foo-bar".to_owned(),
                "2.0.1".to_owned(),
                "noarch".to_owned(),
                "1_slack15.0".to_owned()
            ))
        );
        assert_eq!(slackware_tuple("clock.tgz"), None);
    }

    #[test]
    fn names_and_builds_are_bounded() {
        assert!(valid_name("desk-clock"));
        assert!(valid_build("1_slack15.0"));
        assert!(!valid_version("x1"));
    }
}
