//! Alpine package inspection and apk source/transaction grammar.
//!
//! An Alpine `.apk` is a triplet of concatenated gzip tar streams: a signature
//! tar, a control tar (`.PKGINFO` and install scripts) and one or more data
//! tars. The native signature covers the raw compressed control stream. The
//! repository index (`APKINDEX.tar.gz`) is a signed tar whose signature covers
//! every compressed byte after the signature member. This module reads those
//! structures as bounded data, verifies signatures with the pinned RSA key and
//! never extracts or runs a package on the host.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::services::library::sha256_hex;
use crate::services::runner::{self, CommandSpec, Program, RunnerAction};

pub const KIND_APK: &str = "apk";
pub const PROFILE_ALPINE: &str = "alpine";
pub const TRUST_LOCAL: &str = "local_origin";
pub const TRUST_SIGNED_REPOSITORY: &str = "signed_repository";
pub const METADATA_SIGNED: &str = "signed_index";
pub const ALPINE_BRANCH: &str = "v3.22";
pub const ALPINE_COMPONENTS: [&str; 2] = ["main", "community"];
pub const PROFILE_KEY_ID: &str = "alpine-devel@lists.alpinelinux.org-6165ee59.rsa.pub";
pub const PROFILE_KEY_SHA256: &str = "207e4696d3c05f7cb05966aee557307151f1f00217af4143c1bcaf33b8df733f";

const MAX_PACKAGE_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_METADATA_BYTES: u64 = 4 * 1024 * 1024;
const MAX_INDEX_BYTES: usize = 128 * 1024 * 1024;
const MAX_INDEX_ENTRIES: usize = 500_000;
const MAX_FILES: usize = 500_000;
const MAX_DESKTOP_BYTES: u64 = 256 * 1024;
const MAX_UNPACKED_STREAM: u64 = 16 * 1024 * 1024 * 1024;
const PEN_BEGIN: &str = "-----BEGIN PUBLIC KEY-----";
const RSA_BEGIN: &str = "-----BEGIN RSA PUBLIC KEY-----";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApkError {
    pub code: &'static str,
    pub message: String,
}

impl ApkError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApkPackage {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub description: String,
    pub packager: String,
    pub installed_size: u64,
    pub compressed_size: u64,
    pub depends: Vec<String>,
    pub conflicts: Vec<String>,
    pub replaces: Vec<String>,
    pub provides: Vec<String>,
    pub scripts: Vec<String>,
    pub files: Vec<String>,
    pub desktop_entry: Option<String>,
    pub display_name: Option<String>,
    pub entry_command: Option<Vec<String>>,
    pub signature_present: bool,
    pub signature_key: Option<String>,
    pub checksum: String,
    pub sha256: String,
    pub trust: String,
}

impl ApkPackage {
    #[must_use]
    pub fn full_version(&self) -> String {
        self.version.clone()
    }

    #[must_use]
    pub fn package_name(&self) -> String {
        format!("{}-{}", self.name, self.version)
    }

    #[must_use]
    pub fn compatible_with(&self, guest_arch: &str) -> bool {
        self.arch == guest_arch || self.arch == "noarch"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApkOffer {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub branch: String,
    pub component: String,
    pub filename: String,
    pub checksum: String,
    pub size: u64,
    pub installed_size: u64,
    pub description: String,
    pub depends: Vec<String>,
    pub conflicts: Vec<String>,
    pub provides: Vec<String>,
}

impl ApkOffer {
    #[must_use]
    pub fn full_version(&self) -> String {
        self.version.clone()
    }

    #[must_use]
    pub fn target_name(&self) -> String {
        format!("{}-{}", self.name, self.version)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApkPlan {
    pub install: Vec<ApkTarget>,
    pub other: Vec<String>,
    pub snapshot_digest: String,
}

impl ApkPlan {
    #[must_use]
    pub fn approved(&self, approved: &[ApkTarget]) -> bool {
        self.other.is_empty()
            && self.install.len() == approved.len()
            && approved.iter().all(|target| {
                self.install
                    .iter()
                    .any(|item| item.name == target.name && item.version == target.version)
            })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApkTarget {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub filename: String,
}

impl ApkTarget {
    #[must_use]
    pub fn identity(&self) -> String {
        format!("{}-{}", self.name, self.version)
    }
}

#[derive(Debug, Clone)]
pub struct ApkSnapshot {
    pub offers: Vec<ApkOffer>,
    pub digest: String,
    pub snapshot: String,
    pub fingerprint: String,
}

/// A profile-scoped Alpine apk source definition.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ApkSource {
    pub kind: String,
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub verification: ApkVerification,
    pub options: ApkOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ApkVerification {
    pub scheme: String,
    pub key_id: String,
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ApkOptions {
    pub branch: String,
    pub component: String,
    pub architectures: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedApkSource {
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub branch: String,
    pub component: String,
    pub repo_id: String,
    pub architectures: Vec<String>,
    pub key_id: String,
    pub public_key: String,
    pub fingerprint: String,
    pub endpoint_key: String,
    pub cache_key: String,
    pub config_json: String,
    pub verification_json: String,
    pub repositories: String,
    pub key_path: String,
    pub trust: String,
    pub metadata_trust: String,
}

pub fn normalize(definition: &ApkSource) -> Result<NormalizedApkSource, ApkError> {
    if definition.kind != KIND_APK || definition.profile != PROFILE_ALPINE {
        return Err(ApkError::new(
            "unsupported_source",
            "only the pinned Alpine apk profile is supported here",
        ));
    }
    let label = definition.label.trim();
    if label.is_empty() || label.len() > 96 || label.chars().any(char::is_control) {
        return Err(ApkError::new("invalid_label", "the source label is invalid"));
    }
    let url = url::Url::parse(&definition.base_url)
        .map_err(|_| ApkError::new("invalid_url", "the repository URL is invalid"))?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(ApkError::new(
            "invalid_url",
            "the repository URL must be a clean HTTPS URL",
        ));
    }
    let branch = definition.options.branch.trim();
    if branch != ALPINE_BRANCH {
        return Err(ApkError::new(
            "invalid_branch",
            format!("only the pinned Alpine branch {ALPINE_BRANCH} is supported"),
        ));
    }
    let component = definition.options.component.trim();
    if !ALPINE_COMPONENTS.contains(&component) {
        return Err(ApkError::new(
            "invalid_component",
            "the Alpine component must be main or community",
        ));
    }
    let mut architectures = definition.options.architectures.clone();
    architectures.sort();
    architectures.dedup();
    if architectures.is_empty() || architectures.len() > 2 || architectures.iter().any(|arch| arch != "x86_64") {
        return Err(ApkError::new(
            "invalid_architectures",
            "the Alpine architecture must be x86_64",
        ));
    }
    let key_id = definition.verification.key_id.trim().to_owned();
    if definition.verification.scheme != "pinned" && definition.verification.scheme != "profile" {
        return Err(ApkError::new(
            "unsupported_verification",
            "use the Alpine profile key or an explicitly pinned key",
        ));
    }
    if key_id.is_empty()
        || key_id.len() > 256
        || !key_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '@' | '-' | '_' | '.' | '+'))
    {
        return Err(ApkError::new("invalid_key", "the signing key id is invalid"));
    }
    let public_key = definition.verification.public_key.trim();
    if public_key.is_empty()
        || public_key.len() > 1024 * 1024
        || !(public_key.contains(PEN_BEGIN) || public_key.contains(RSA_BEGIN))
    {
        return Err(ApkError::new(
            "invalid_key",
            "the Alpine signing key is missing, unarmored or too large",
        ));
    }
    let fingerprint = sha256_hex(public_key.as_bytes());
    if definition.verification.scheme == "profile" && (key_id != PROFILE_KEY_ID || fingerprint != PROFILE_KEY_SHA256) {
        return Err(ApkError::new(
            "untrusted_key",
            "the profile scheme requires the pinned Alpine 3.22 signing key",
        ));
    }
    let base_url = if definition.base_url.ends_with('/') {
        definition.base_url.clone()
    } else {
        format!("{}/", definition.base_url)
    };
    let arch = architectures[0].clone();
    let endpoint_key = sha256_hex(
        format!("source-v1\0{KIND_APK}\0{PROFILE_ALPINE}\0{base_url}\0{branch}\0{component}\0{arch}").as_bytes(),
    );
    let cache_key =
        sha256_hex(format!("apk-cache-v1\0{PROFILE_ALPINE}\0{base_url}\0{branch}\0{component}\0{arch}").as_bytes());
    let repositories = format!("{base_url}{branch}/{component}\n");
    let config_json = serde_json::to_string(&serde_json::json!({
        "schema": 1,
        "profile": PROFILE_ALPINE,
        "base_url": base_url,
        "options": {
            "branch": branch,
            "component": component,
            "release": branch,
            "repo_id": component,
            "architectures": architectures,
        }
    }))
    .map_err(|error| ApkError::new("invalid_definition", error.to_string()))?;
    let verification_json = serde_json::to_string(&serde_json::json!({
        "scheme": definition.verification.scheme,
        "key_id": key_id,
        "public_key": public_key,
        "fingerprint": fingerprint,
    }))
    .map_err(|error| ApkError::new("invalid_definition", error.to_string()))?;
    let trust = TRUST_SIGNED_REPOSITORY;
    Ok(NormalizedApkSource {
        profile: PROFILE_ALPINE.to_owned(),
        label: label.to_owned(),
        enabled: definition.enabled,
        base_url,
        branch: branch.to_owned(),
        component: component.to_owned(),
        repo_id: component.to_owned(),
        architectures,
        key_id: key_id.clone(),
        public_key: public_key.to_owned(),
        fingerprint,
        endpoint_key,
        cache_key,
        config_json,
        verification_json,
        repositories,
        key_path: format!("/home/ubuntu/aio/keys/{key_id}"),
        trust: trust.to_owned(),
        metadata_trust: METADATA_SIGNED.to_owned(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AlpineTarget {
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

impl AlpineTarget {
    #[must_use]
    pub fn revision(&self) -> String {
        format!("{}@sha256:{}", self.id, self.profile_digest)
    }
}

#[must_use]
pub fn profile() -> &'static crate::services::packages::guest::GuestProfile {
    crate::services::packages::guest::alpine_profile()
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
pub fn target(source: &NormalizedApkSource) -> AlpineTarget {
    AlpineTarget {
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

/// Alpine never allows two versions of the same package name in one database.
#[must_use]
pub fn ownership_slot(name: &str, arch: &str) -> String {
    format!("apk\0{name}\0{arch}")
}

#[must_use]
pub fn scratch_dir() -> PathBuf {
    std::env::temp_dir().join(format!("aio-apk-{}", std::process::id()))
}

pub const GUEST_SCRATCH: &str = "/home/ubuntu/aio";

/// Write the scoped repository list and pinned key for one guest.
pub fn prepare_scratch(scratch: &Path, source: &NormalizedApkSource) -> Result<(), ApkError> {
    for path in ["keys", "cache"] {
        std::fs::create_dir_all(scratch.join(path))
            .map_err(|error| ApkError::new("storage_failed", error.to_string()))?;
    }
    std::fs::write(scratch.join("repositories"), &source.repositories)
        .map_err(|error| ApkError::new("storage_failed", error.to_string()))?;
    std::fs::write(scratch.join("keys").join(&source.key_id), &source.public_key)
        .map_err(|error| ApkError::new("storage_failed", error.to_string()))?;
    Ok(())
}

pub fn prepare_offline_scratch(scratch: &Path) -> Result<(), ApkError> {
    for path in ["keys", "cache"] {
        std::fs::create_dir_all(scratch.join(path))
            .map_err(|error| ApkError::new("storage_failed", error.to_string()))?;
    }
    std::fs::write(scratch.join("repositories"), "")
        .map_err(|error| ApkError::new("storage_failed", error.to_string()))?;
    Ok(())
}

/// Read and verify a package file without extracting it on the host.
pub fn inspect(path: &Path) -> Result<ApkPackage, ApkError> {
    let metadata = std::fs::metadata(path).map_err(|_| ApkError::new("unreadable", "the package is unreadable"))?;
    if !metadata.is_file() || metadata.len() > MAX_PACKAGE_BYTES {
        return Err(ApkError::new(
            "invalid_size",
            "the package is not a bounded regular file",
        ));
    }
    let bytes = std::fs::read(path).map_err(|_| ApkError::new("unreadable", "the package is unreadable"))?;
    if bytes.starts_with(b"PK\x03\x04") {
        return Err(ApkError::new(
            "android_archive",
            "this is an Android APK (ZIP), not an Alpine package",
        ));
    }
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Err(ApkError::new(
            "invalid_package",
            "the Alpine package is not a gzip-compressed apk",
        ));
    }
    let members = split_gzip_members(&bytes)?;
    if members.len() < 2 {
        return Err(ApkError::new(
            "invalid_package",
            "the Alpine package has no control stream",
        ));
    }
    let signature = parse_signature_member(&bytes[members[0].0..members[0].1])?;
    let control = &bytes[members[1].0..members[1].1];
    let control_entries = parse_tar(control, MAX_METADATA_BYTES)?;
    let mut pkginfo: Option<String> = None;
    let mut scripts = Vec::new();
    for (name, data) in control_entries {
        if name == ".PKGINFO" {
            if pkginfo.is_some() {
                return Err(ApkError::new(
                    "inconsistent_pkginfo",
                    "the Alpine package contains more than one .PKGINFO",
                ));
            }
            let text = data.ok_or_else(|| ApkError::new("invalid_pkginfo", "the .PKGINFO is not a file"))?;
            pkginfo = Some(
                String::from_utf8(text).map_err(|_| ApkError::new("invalid_pkginfo", "the .PKGINFO is not UTF-8"))?,
            );
            continue;
        }
        if name.starts_with(".pre-") || name.starts_with(".post-") || name == ".trigger" {
            scripts.push(name);
            continue;
        }
        if !name.is_empty() {
            return Err(ApkError::new(
                "invalid_package",
                "the Alpine control stream contains an unexpected member",
            ));
        }
    }
    let Some(pkginfo) = pkginfo else {
        return Err(ApkError::new(
            "invalid_package",
            "the Alpine package has no .PKGINFO metadata",
        ));
    };
    let fields = parse_pkginfo(&pkginfo)?;
    let name = required_field(&fields, "pkgname", "invalid_name")?;
    if !valid_name(&name) {
        return Err(ApkError::new("invalid_name", "the Alpine package name is invalid"));
    }
    let version = required_field(&fields, "pkgver", "invalid_version")?;
    if !valid_version(&version) {
        return Err(ApkError::new(
            "invalid_version",
            "the Alpine package version is invalid",
        ));
    }
    let arch = required_field(&fields, "arch", "invalid_arch")?;
    if !valid_arch(&arch) {
        return Err(ApkError::new(
            "invalid_arch",
            "the Alpine package architecture is invalid",
        ));
    }
    if let Some((filename, (expected_name, expected_version))) =
        filename_identity(path.file_name().and_then(std::ffi::OsStr::to_str))
        && (expected_name != name || expected_version != version)
    {
        return Err(ApkError::new(
            "pkginfo_mismatch",
            format!("the package filename {filename} does not match its .PKGINFO identity"),
        ));
    }
    let mut files = Vec::new();
    let mut desktop: Option<(String, String)> = None;
    let mut seen = BTreeSet::new();
    for (start, end) in members.iter().skip(2) {
        let entries = parse_tar(&bytes[*start..*end], MAX_UNPACKED_STREAM)?;
        for (path, data) in entries {
            if path.is_empty() {
                continue;
            }
            if path == "AndroidManifest.xml" || path.ends_with("/AndroidManifest.xml") {
                return Err(ApkError::new(
                    "android_archive",
                    "this is an Android APK, not an Alpine package",
                ));
            }
            if !seen.insert(path.clone()) {
                return Err(ApkError::new(
                    "invalid_package",
                    "the Alpine package contains a duplicate path",
                ));
            }
            if files.len() >= MAX_FILES {
                return Err(ApkError::new(
                    "invalid_package",
                    "the Alpine package has too many files",
                ));
            }
            let absolute = format!("/{path}");
            if desktop.is_none()
                && path.starts_with("usr/share/applications/")
                && path.ends_with(".desktop")
                && let Some(data) = data
                && data.len() as u64 <= MAX_DESKTOP_BYTES
            {
                desktop = Some((absolute.clone(), String::from_utf8_lossy(&data).into_owned()));
            }
            files.push(absolute);
        }
    }
    if let Some(expected) = fields.get("datahash").and_then(|values| values.first()) {
        let data_start = members
            .get(2)
            .map(|(start, _)| *start)
            .ok_or_else(|| ApkError::new("invalid_package", "the Alpine package has no data stream"))?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes[data_start..]);
        let actual: String = hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        if actual != *expected {
            return Err(ApkError::new(
                "datahash_mismatch",
                "the Alpine package data does not match its signed .PKGINFO",
            ));
        }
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
    let (conflicts, depends): (Vec<String>, Vec<String>) =
        depends.into_iter().partition(|value| value.starts_with('!'));
    let conflicts = conflicts
        .into_iter()
        .map(|value| value.trim_start_matches('!').to_owned())
        .collect();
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
    let sha256 = sha256_hex(&bytes);
    Ok(ApkPackage {
        name,
        version,
        arch,
        description,
        packager,
        installed_size,
        compressed_size: metadata.len(),
        depends,
        conflicts,
        replaces,
        provides,
        scripts,
        files,
        desktop_entry,
        display_name,
        entry_command,
        signature_present: signature.is_some(),
        signature_key: signature.as_ref().map(|signature| signature.key.clone()),
        checksum: checksum_sha1(&bytes[members[1].0..members[1].1]),
        sha256,
        trust: TRUST_LOCAL.to_owned(),
    })
}

/// Verify a package signature with the supplied pinned key.
pub async fn verify_package_with_key(public_key: &str, bytes: &[u8], expected_key: &str) -> Result<String, ApkError> {
    let members = split_gzip_members(bytes)?;
    if members.len() < 2 {
        return Err(ApkError::new(
            "invalid_package",
            "the Alpine package has no signed control stream",
        ));
    }
    let signature = parse_signature_member(&bytes[members[0].0..members[0].1])?
        .ok_or_else(|| ApkError::new("signature_missing", "the Alpine package is not signed"))?;
    if signature.key != expected_key {
        return Err(ApkError::new(
            "untrusted_key",
            "the Alpine package is signed by a different key",
        ));
    }
    verify_signature(
        public_key,
        &signature.bytes,
        &bytes[members[1].0..members[1].1],
        signature.sha256,
    )
    .await?;
    Ok(signature.key)
}

fn split_gzip_members(bytes: &[u8]) -> Result<Vec<(usize, usize)>, ApkError> {
    let mut members = Vec::new();
    let mut offset = 0_usize;
    while offset < bytes.len() {
        if bytes.len() - offset < 18 || bytes[offset] != 0x1f || bytes[offset + 1] != 0x8b {
            return Err(ApkError::new(
                "invalid_package",
                "the Alpine package has an invalid gzip member",
            ));
        }
        let mut decompress = flate2::Decompress::new_gzip(15);
        let mut output = [0_u8; 64 * 1024];
        let mut unpacked = 0_u64;
        loop {
            let before_in = decompress.total_in();
            let before_out = decompress.total_out();
            let status = decompress
                .decompress(
                    &bytes[offset + before_in as usize..],
                    &mut output,
                    flate2::FlushDecompress::None,
                )
                .map_err(|_| ApkError::new("invalid_package", "the Alpine package gzip stream is corrupt"))?;
            unpacked += decompress.total_out() - before_out;
            if unpacked > MAX_UNPACKED_STREAM {
                return Err(ApkError::new(
                    "invalid_size",
                    "the Alpine package expands beyond the bound",
                ));
            }
            match status {
                flate2::Status::StreamEnd => break,
                flate2::Status::Ok if decompress.total_in() == before_in && decompress.total_out() == before_out => {
                    return Err(ApkError::new(
                        "invalid_package",
                        "the Alpine package gzip stream is incomplete",
                    ));
                }
                flate2::Status::Ok => {}
                flate2::Status::BufError => {
                    return Err(ApkError::new(
                        "invalid_package",
                        "the Alpine package gzip stream stalled",
                    ));
                }
            }
        }
        let consumed = decompress.total_in() as usize;
        if consumed == 0 {
            return Err(ApkError::new(
                "invalid_package",
                "the Alpine package gzip member is empty",
            ));
        }
        members.push((offset, offset + consumed));
        offset += consumed;
    }
    if members.is_empty() {
        return Err(ApkError::new("invalid_package", "the Alpine package is empty"));
    }
    Ok(members)
}

struct SignatureMember {
    key: String,
    sha256: bool,
    bytes: Vec<u8>,
}

fn parse_signature_member(bytes: &[u8]) -> Result<Option<SignatureMember>, ApkError> {
    let entries = parse_tar(bytes, MAX_METADATA_BYTES)?;
    let mut found: Option<SignatureMember> = None;
    for (name, data) in entries {
        if name.is_empty() {
            continue;
        }
        let Some(rest) = name
            .strip_prefix(".SIGN.RSA256.")
            .or_else(|| name.strip_prefix(".SIGN.RSA."))
        else {
            return Err(ApkError::new(
                "invalid_package",
                "the Alpine signature member is unknown",
            ));
        };
        if found.is_some() || rest.is_empty() {
            return Err(ApkError::new(
                "invalid_package",
                "the Alpine package has more than one signature",
            ));
        }
        let bytes = data.ok_or_else(|| ApkError::new("invalid_package", "the signature is not a file"))?;
        if bytes.len() > 16 * 1024 {
            return Err(ApkError::new(
                "invalid_package",
                "the Alpine package signature is too large",
            ));
        }
        found = Some(SignatureMember {
            key: rest.to_owned(),
            sha256: name.starts_with(".SIGN.RSA256."),
            bytes,
        });
    }
    Ok(found)
}

type TarEntry = (String, Option<Vec<u8>>);

fn parse_tar(bytes: &[u8], limit: u64) -> Result<Vec<TarEntry>, ApkError> {
    let decoder = flate2::read::GzDecoder::new(Cursor::new(bytes));
    let mut archive = tar::Archive::new(decoder);
    let mut entries = Vec::new();
    for (index, entry) in archive
        .entries()
        .map_err(|_| ApkError::new("invalid_package", "the Alpine tar member is corrupt"))?
        .enumerate()
    {
        if index >= MAX_FILES {
            return Err(ApkError::new(
                "invalid_package",
                "the Alpine tar member has too many entries",
            ));
        }
        let entry = entry.map_err(|_| ApkError::new("invalid_package", "the Alpine tar member is corrupt"))?;
        let path = entry
            .path()
            .map_err(|_| ApkError::new("invalid_package", "an Alpine package path is invalid"))?
            .to_string_lossy()
            .into_owned();
        let normalized = normalize_entry_path(&path)?;
        if normalized.is_empty() {
            continue;
        }
        if entry.header().entry_type().is_dir() {
            continue;
        }
        let kind = entry.header().entry_type();
        if !kind.is_file() && !kind.is_symlink() && !kind.is_hard_link() {
            return Err(ApkError::new(
                "invalid_package",
                "the Alpine package contains a special file",
            ));
        }
        let size = entry.size();
        if size > limit {
            return Err(ApkError::new("invalid_size", "an Alpine package member is too large"));
        }
        let data = if kind.is_file()
            && (normalized == ".PKGINFO"
                || normalized == "APKINDEX"
                || normalized.starts_with(".SIGN.RSA")
                || normalized.starts_with(".pre-")
                || normalized.starts_with(".post-")
                || normalized == ".trigger"
                || normalized.ends_with(".desktop"))
        {
            let mut value = Vec::new();
            entry
                .take(limit + 1)
                .read_to_end(&mut value)
                .map_err(|_| ApkError::new("invalid_package", "an Alpine package member is unreadable"))?;
            if value.len() as u64 > limit {
                return Err(ApkError::new("invalid_size", "an Alpine package member is too large"));
            }
            Some(value)
        } else {
            None
        };
        entries.push((normalized, data));
    }
    Ok(entries)
}

fn normalize_entry_path(path: &str) -> Result<String, ApkError> {
    let trimmed = path.trim_start_matches("./");
    if trimmed.starts_with('/') || trimmed.contains("..") || trimmed.chars().any(char::is_control) {
        return Err(ApkError::new(
            "invalid_package",
            "an Alpine package path is absolute or unsafe",
        ));
    }
    Ok(trimmed.trim_end_matches('/').to_owned())
}

fn parse_pkginfo(text: &str) -> Result<BTreeMap<String, Vec<String>>, ApkError> {
    let mut fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(ApkError::new("invalid_pkginfo", "an Alpine .PKGINFO line is malformed"));
        };
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() || value.chars().any(char::is_control) {
            return Err(ApkError::new("invalid_pkginfo", "an Alpine .PKGINFO value is invalid"));
        }
        fields.entry(key.to_owned()).or_default().push(value.to_owned());
    }
    Ok(fields)
}

fn required_field(fields: &BTreeMap<String, Vec<String>>, key: &str, code: &'static str) -> Result<String, ApkError> {
    fields
        .get(key)
        .and_then(|values| values.first())
        .cloned()
        .ok_or_else(|| ApkError::new(code, format!("the Alpine package has no {key}")))
}

#[must_use]
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.' | '+'))
}

#[must_use]
pub fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 128
        && version
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '~' | '-'))
}

#[must_use]
pub fn valid_arch(arch: &str) -> bool {
    matches!(
        arch,
        "noarch" | "x86_64" | "x86" | "aarch64" | "armv7" | "armhf" | "ppc64le" | "s390x" | "riscv64" | "loongarch64"
    )
}

fn filename_identity(filename: Option<&str>) -> Option<(String, (String, String))> {
    let filename = filename?;
    let stem = filename.strip_suffix(".apk")?;
    let (name_version, revision) = stem.rsplit_once("-r")?;
    let (name, version) = name_version.rsplit_once('-')?;
    if name.is_empty() || version.is_empty() || revision.is_empty() {
        return None;
    }
    Some((filename.to_owned(), (name.to_owned(), format!("{version}-r{revision}"))))
}

#[must_use]
pub fn checksum_sha1(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    format!("Q1{}", STANDARD.encode(hasher.finalize()))
}

#[cfg(test)]
fn checksum_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("Q2{}", STANDARD.encode(hasher.finalize()))
}

/// Compare a staged package with an index `C:` checksum. Alpine signs and
/// indexes the raw compressed control stream, not the whole triplet.
#[must_use]
pub fn checksum_matches(expected: &str, bytes: &[u8]) -> bool {
    let Ok(members) = split_gzip_members(bytes) else {
        return false;
    };
    if members.len() < 2 {
        return false;
    }
    checksum_for_stream(expected, &bytes[members[1].0..members[1].1])
}

fn checksum_for_stream(expected: &str, bytes: &[u8]) -> bool {
    if let Some(value) = expected.strip_prefix("Q1") {
        let mut hasher = Sha1::new();
        hasher.update(bytes);
        STANDARD.encode(hasher.finalize()) == value
    } else if let Some(value) = expected.strip_prefix("Q2") {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        STANDARD.encode(hasher.finalize()) == value
    } else {
        false
    }
}

#[must_use]
pub fn package_checksum(bytes: &[u8]) -> String {
    match split_gzip_members(bytes) {
        Ok(members) if members.len() >= 2 => checksum_sha1(&bytes[members[1].0..members[1].1]),
        _ => String::new(),
    }
}

fn index_url(source: &NormalizedApkSource) -> String {
    format!(
        "{}{}/{}/{}/APKINDEX.tar.gz",
        source.base_url, source.branch, source.component, source.architectures[0]
    )
}

async fn fetch_bytes(url: &str, limit: usize, code: &'static str) -> Result<Vec<u8>, ApkError> {
    let response = laravel::http::client::get(url)
        .timeout(60.seconds())
        .await
        .map_err(|error| ApkError::new(code, format!("{url} could not be fetched: {error}")))?;
    if !response.successful() {
        return Err(ApkError::new(
            code,
            format!("{url} returned HTTP {}", response.status()),
        ));
    }
    let bytes = response.bytes();
    if bytes.len() > limit {
        return Err(ApkError::new(code, "the fetched Alpine metadata is too large"));
    }
    Ok(bytes.to_vec())
}

/// Verify one RSA signature with `openssl`, including the legacy SHA-1 provider
/// used by Alpine's `.SIGN.RSA.*` members.
pub async fn verify_signature(public_key: &str, signature: &[u8], data: &[u8], sha256: bool) -> Result<(), ApkError> {
    let scratch = scratch_dir().join(format!("verify-{}", &sha256_hex(&data[..data.len().min(1024)])[..16]));
    std::fs::create_dir_all(&scratch).map_err(|error| ApkError::new("storage_failed", error.to_string()))?;
    let key_path = scratch.join("key.pem");
    let signature_path = scratch.join("signature.bin");
    let data_path = scratch.join("signed-data");
    std::fs::write(&key_path, public_key).map_err(|error| ApkError::new("storage_failed", error.to_string()))?;
    std::fs::write(&signature_path, signature).map_err(|error| ApkError::new("storage_failed", error.to_string()))?;
    std::fs::write(&data_path, data).map_err(|error| ApkError::new("storage_failed", error.to_string()))?;
    let algorithm = if sha256 { "-sha256" } else { "-sha1" };
    let mut args = vec![
        "dgst".to_owned(),
        algorithm.to_owned(),
        "-verify".to_owned(),
        key_path.display().to_string(),
        "-signature".to_owned(),
        signature_path.display().to_string(),
        data_path.display().to_string(),
    ];
    let mut output = run_openssl(&args).await?;
    if output.code != Some(0) && !sha256 {
        args.splice(
            1..1,
            [
                "-provider".to_owned(),
                "default".to_owned(),
                "-provider".to_owned(),
                "legacy".to_owned(),
            ],
        );
        output = run_openssl(&args).await?;
    }
    let _ = std::fs::remove_file(&signature_path);
    let _ = std::fs::remove_file(&data_path);
    if output.code != Some(0) {
        return Err(ApkError::new(
            "signature_invalid",
            "the Alpine package or index signature is not valid",
        ));
    }
    Ok(())
}

async fn run_openssl(args: &[String]) -> Result<runner::RunnerOutput, ApkError> {
    let spec = CommandSpec::new(RunnerAction::Inspect, Program::Openssl)
        .args(args.iter().cloned())
        .timeout(Duration::from_secs(30))
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
        );
    runner::run(&spec)
        .await
        .map_err(|_| ApkError::new("signature_invalid", "the signature tool could not run"))
}

/// Fetch, verify and parse one signed Alpine index.
pub async fn fetch_snapshot(source: &NormalizedApkSource) -> Result<ApkSnapshot, ApkError> {
    let url = index_url(source);
    let bytes = fetch_bytes(&url, MAX_INDEX_BYTES, "index_fetch_failed").await?;
    verify_index(&bytes, source).await?;
    let offers = parse_index(&bytes, source)?;
    let digest = sha256_hex(&bytes);
    Ok(ApkSnapshot {
        offers,
        snapshot: digest[..16].to_owned(),
        digest,
        fingerprint: source.key_id.clone(),
    })
}

/// Verify one signed Alpine index against the source key.
pub async fn verify_index(bytes: &[u8], source: &NormalizedApkSource) -> Result<(), ApkError> {
    let (signature, signed) = index_signature(bytes, source)?;
    verify_signature(&source.public_key, &signature.bytes, &signed, signature.sha256).await
}

fn index_signature(bytes: &[u8], source: &NormalizedApkSource) -> Result<(SignatureMember, Vec<u8>), ApkError> {
    let members = split_gzip_members(bytes)?;
    if members.len() < 2 {
        return Err(ApkError::new("invalid_index", "the Alpine index has no signed payload"));
    }
    let signature = parse_signature_member(&bytes[members[0].0..members[0].1])?
        .ok_or_else(|| ApkError::new("signature_missing", "the Alpine index is not signed"))?;
    if signature.key != source.key_id {
        return Err(ApkError::new(
            "untrusted_key",
            "the Alpine index is signed by a different key",
        ));
    }
    let start = members[1].0;
    Ok((signature, bytes[start..].to_vec()))
}

pub fn parse_index(bytes: &[u8], source: &NormalizedApkSource) -> Result<Vec<ApkOffer>, ApkError> {
    let members = split_gzip_members(bytes)?;
    let mut index: Option<Vec<u8>> = None;
    for (start, end) in members.iter().skip(1) {
        for (name, data) in parse_tar(&bytes[*start..*end], MAX_INDEX_BYTES as u64)? {
            if name == "APKINDEX" {
                if index.is_some() {
                    return Err(ApkError::new(
                        "invalid_index",
                        "the Alpine index contains more than one APKINDEX",
                    ));
                }
                index = Some(data.ok_or_else(|| ApkError::new("invalid_index", "the APKINDEX is not a file"))?);
            }
        }
    }
    let Some(index) = index else {
        return Err(ApkError::new("invalid_index", "the Alpine index has no APKINDEX"));
    };
    let text =
        String::from_utf8(index).map_err(|_| ApkError::new("invalid_index", "the APKINDEX is not UTF-8 data"))?;
    let mut offers = Vec::new();
    let mut fields: BTreeMap<char, String> = BTreeMap::new();
    for line in text.lines() {
        if line.is_empty() {
            flush_index(&mut fields, &mut offers, source)?;
            if offers.len() > MAX_INDEX_ENTRIES {
                return Err(ApkError::new("invalid_index", "the Alpine index has too many packages"));
            }
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            return Err(ApkError::new("invalid_index", "an APKINDEX line is malformed"));
        };
        let mut chars = key.chars();
        let Some(key) = chars.next().filter(|_| chars.next().is_none()) else {
            return Err(ApkError::new("invalid_index", "an APKINDEX key is malformed"));
        };
        if value.chars().any(char::is_control) {
            return Err(ApkError::new("invalid_index", "an APKINDEX value is invalid"));
        }
        fields.insert(key, value.to_owned());
    }
    flush_index(&mut fields, &mut offers, source)?;
    Ok(offers)
}

fn flush_index(
    fields: &mut BTreeMap<char, String>,
    offers: &mut Vec<ApkOffer>,
    source: &NormalizedApkSource,
) -> Result<(), ApkError> {
    if fields.is_empty() {
        return Ok(());
    }
    let offer = offer_from_index(std::mem::take(fields), source)?;
    offers.push(offer);
    Ok(())
}

fn offer_from_index(fields: BTreeMap<char, String>, source: &NormalizedApkSource) -> Result<ApkOffer, ApkError> {
    let name = fields
        .get(&'P')
        .cloned()
        .ok_or_else(|| ApkError::new("invalid_index", "an APKINDEX entry has no package name"))?;
    if !valid_name(&name) {
        return Err(ApkError::new("invalid_index", "an APKINDEX package name is invalid"));
    }
    let version = fields
        .get(&'V')
        .cloned()
        .ok_or_else(|| ApkError::new("invalid_index", "an APKINDEX entry has no version"))?;
    if !valid_version(&version) {
        return Err(ApkError::new("invalid_index", "an APKINDEX version is invalid"));
    }
    let arch = fields
        .get(&'A')
        .cloned()
        .ok_or_else(|| ApkError::new("invalid_index", "an APKINDEX entry has no architecture"))?;
    if !valid_arch(&arch) {
        return Err(ApkError::new("invalid_index", "an APKINDEX architecture is invalid"));
    }
    let checksum = fields
        .get(&'C')
        .cloned()
        .ok_or_else(|| ApkError::new("invalid_index", "an APKINDEX entry has no checksum"))?;
    if !(checksum.starts_with("Q1") || checksum.starts_with("Q2")) {
        return Err(ApkError::new("invalid_index", "an APKINDEX checksum is not supported"));
    }
    let size = parse_index_size(fields.get(&'S'), "download size")?;
    let installed_size = parse_index_size(fields.get(&'I'), "installed size")?;
    let depends: Vec<String> = fields
        .get(&'D')
        .map(|value| value.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();
    let (conflicts, depends): (Vec<String>, Vec<String>) =
        depends.into_iter().partition(|value| value.starts_with('!'));
    let conflicts = conflicts
        .into_iter()
        .map(|value| value.trim_start_matches('!').to_owned())
        .collect();
    let provides = fields
        .get(&'p')
        .map(|value| value.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();
    Ok(ApkOffer {
        filename: format!("{name}-{version}.apk"),
        name,
        version,
        arch,
        branch: source.branch.clone(),
        component: source.component.clone(),
        checksum,
        size,
        installed_size,
        description: fields.get(&'T').cloned().unwrap_or_default(),
        depends,
        conflicts,
        provides,
    })
}

fn parse_index_size(value: Option<&String>, label: &str) -> Result<u64, ApkError> {
    value
        .map(|value| {
            value
                .parse::<u64>()
                .map_err(|_| ApkError::new("invalid_index", format!("an APKINDEX {label} is not a number")))
        })
        .unwrap_or(Ok(0))
}

pub async fn sync_offers(
    source: &NormalizedApkSource,
    _operation_key: &str,
    _installation_key: &str,
) -> Result<Vec<ApkOffer>, ApkError> {
    Ok(fetch_snapshot(source).await?.offers)
}

pub async fn verify_source(source: &NormalizedApkSource) -> Result<(), ApkError> {
    let snapshot = fetch_snapshot(source).await?;
    if snapshot.offers.is_empty() {
        return Err(ApkError::new(
            "empty_repository",
            "the pinned Alpine repository publishes no packages",
        ));
    }
    Ok(())
}

pub struct ApkResolveRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub source: Option<&'a NormalizedApkSource>,
    pub offers: &'a [ApkOffer],
    pub expected_snapshot: Option<&'a str>,
    pub package: &'a str,
    pub version: &'a str,
    pub local_path: Option<&'a str>,
    pub local_conflicts: &'a [String],
}

pub async fn resolve_transaction(request: &ApkResolveRequest<'_>) -> Result<ApkPlan, ApkError> {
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
    .map_err(|error| ApkError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| ApkError::new(error.code, error.message))?;
        if let Some(source) = request.source {
            configure_source(&container, source).await?;
            refresh_index(&container).await?;
            let digest = index_digest(&container, source).await?;
            if request.expected_snapshot != Some(digest.as_str()) {
                return Err(ApkError::new(
                    "stale_snapshot",
                    "the Alpine index changed before resolution; replan",
                ));
            }
        }
        let target = if let Some(source) = request.source {
            let offer = request
                .offers
                .iter()
                .find(|offer| offer.name == request.package && offer.version == request.version)
                .ok_or_else(|| {
                    ApkError::new(
                        "stale_snapshot",
                        "the reviewed package is no longer in the signed index",
                    )
                })?;
            if offer.component != source.component {
                return Err(ApkError::new(
                    "wrong_target",
                    "the reviewed package belongs to a different component",
                ));
            }
            format!("{}={}", offer.name, offer.version)
        } else {
            request.local_path.unwrap_or("/home/ubuntu/aio/payload.apk").to_owned()
        };
        let mut args = vec![
            "/sbin/apk".to_owned(),
            "add".to_owned(),
            "--simulate".to_owned(),
            "--no-progress".to_owned(),
        ];
        if request.source.is_none() {
            args.push("--allow-untrusted".to_owned());
        }
        args.push(target);
        let output =
            crate::services::packages::guest::exec_container(&container, with_locale(args), Duration::from_secs(300))
                .await
                .map_err(|error| ApkError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(ApkError::new(
                "resolve_failed",
                format!("the Alpine resolver rejected the transaction: {}", tail(&output.stderr)),
            ));
        }
        let (install, other) = parse_apk_simulation(&output.stdout)?;
        if request.source.is_none() {
            for conflict in request.local_conflicts {
                if install.iter().any(|target| target.name == *conflict) {
                    return Err(ApkError::new(
                        "dependency_conflict",
                        format!("the local package conflicts with the installed {conflict}"),
                    ));
                }
            }
        }
        Ok(ApkPlan {
            install,
            other,
            snapshot_digest: request.expected_snapshot.unwrap_or_default().to_owned(),
        })
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

fn parse_apk_simulation(stdout: &str) -> Result<(Vec<ApkTarget>, Vec<String>), ApkError> {
    let mut install = Vec::new();
    let mut other = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(rest) = line.split_once(") ").map(|(_, value)| value) else {
            continue;
        };
        if let Some(value) = rest.strip_prefix("Installing ") {
            let (name, version) = value
                .trim_end_matches(')')
                .split_once(" (")
                .ok_or_else(|| ApkError::new("resolve_failed", "an apk install line is malformed"))?;
            let (name, version) = if let Some((name, version)) = name.rsplit_once('=') {
                (name.to_owned(), version.to_owned())
            } else {
                (name.to_owned(), version.to_owned())
            };
            install.push(ApkTarget {
                filename: format!("{name}-{version}.apk"),
                name,
                version,
                arch: String::new(),
            });
        } else if rest.starts_with("Upgrading ")
            || rest.starts_with("Downgrading ")
            || rest.starts_with("Removing ")
            || rest.starts_with("Purging ")
        {
            other.push(line.to_owned());
        }
    }
    if install.is_empty() {
        return Err(ApkError::new(
            "resolve_failed",
            "the Alpine resolver produced no install actions",
        ));
    }
    Ok((install, other))
}

pub struct ApkApplyRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub source: Option<&'a NormalizedApkSource>,
    pub local_path: Option<&'a str>,
    pub targets: &'a [ApkTarget],
    pub expected_snapshot: Option<&'a str>,
    pub expected_checksum: &'a str,
}

/// Apply an exact approved apk transaction and publish the derived image.
pub async fn install_transaction(
    request: &ApkApplyRequest<'_>,
) -> Result<crate::services::packages::guest::GuestImage, ApkError> {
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
    .map_err(|error| ApkError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| ApkError::new(error.code, error.message))?;
        if let Some(source) = request.source {
            configure_source(&container, source).await?;
            refresh_index(&container).await?;
            let digest = index_digest(&container, source).await?;
            if request.expected_snapshot != Some(digest.as_str()) {
                return Err(ApkError::new(
                    "stale_snapshot",
                    "the Alpine index changed before apply; replan",
                ));
            }
        }
        let mut args = vec![
            "/sbin/apk".to_owned(),
            "add".to_owned(),
            "--no-progress".to_owned(),
            "--no-cache".to_owned(),
        ];
        if request.source.is_none() {
            args.push("--allow-untrusted".to_owned());
            args.push(request.local_path.unwrap_or("/home/ubuntu/aio/payload.apk").to_owned());
        } else {
            for target in request.targets {
                args.push(format!("{}={}", target.name, target.version));
            }
        }
        let output =
            crate::services::packages::guest::exec_container(&container, with_locale(args), Duration::from_secs(900))
                .await
                .map_err(|error| ApkError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(ApkError::new(
                "install_failed",
                format!("the approved apk transaction failed: {}", tail(&output.stderr)),
            ));
        }
        let target = request
            .targets
            .first()
            .ok_or_else(|| ApkError::new("invalid_plan", "the approved apk transaction is empty"))?;
        let observed = verify_installed(&container, &target.name, &target.version).await?;
        if observed != target.version {
            return Err(ApkError::new(
                "identity_changed",
                "the installed Alpine identity is not the reviewed version",
            ));
        }
        let _ = crate::services::packages::guest::exec_container(
            &container,
            vec![
                "/bin/sh".to_owned(),
                "-c".to_owned(),
                "rm -rf /var/cache/apk/* /home/ubuntu/aio/cache/*".to_owned(),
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
        .map_err(|error| ApkError::new(error.code, error.message))
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

async fn configure_source(container: &str, source: &NormalizedApkSource) -> Result<(), ApkError> {
    let output = crate::services::packages::guest::exec_container(
        container,
        vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "mkdir -p /etc/apk/keys && cp /home/ubuntu/aio/repositories /etc/apk/repositories && cp /home/ubuntu/aio/keys/* /etc/apk/keys/ && chmod 0644 /etc/apk/keys/*".to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| ApkError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(ApkError::new(
            "source_config_failed",
            "the Alpine source configuration could not be installed in the guest",
        ));
    }
    let _ = source;
    Ok(())
}

async fn refresh_index(container: &str) -> Result<(), ApkError> {
    let output = crate::services::packages::guest::exec_container(
        container,
        with_locale(vec![
            "/sbin/apk".to_owned(),
            "update".to_owned(),
            "--no-progress".to_owned(),
        ]),
        Duration::from_secs(120),
    )
    .await
    .map_err(|error| ApkError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(ApkError::new(
            "index_fetch_failed",
            format!(
                "the signed Alpine index could not be verified: {}",
                tail(&output.stderr)
            ),
        ));
    }
    Ok(())
}

async fn index_digest(container: &str, source: &NormalizedApkSource) -> Result<String, ApkError> {
    let _ = source;
    let output = crate::services::packages::guest::exec_container(
        container,
        vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "sha256sum /var/cache/apk/APKINDEX.*.tar.gz".to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| ApkError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(ApkError::new(
            "stale_snapshot",
            "the verified Alpine index digest could not be read",
        ));
    }
    output
        .stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .find(|value| value.len() == 64 && value.chars().all(|ch| ch.is_ascii_hexdigit()))
        .map(str::to_owned)
        .ok_or_else(|| ApkError::new("stale_snapshot", "the verified Alpine index digest is missing"))
}

async fn verify_installed(container: &str, name: &str, version: &str) -> Result<String, ApkError> {
    let output = crate::services::packages::guest::exec_container(
        container,
        with_locale(vec![
            "/sbin/apk".to_owned(),
            "list".to_owned(),
            "--installed".to_owned(),
            name.to_owned(),
        ]),
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| ApkError::new(error.code, error.message))?;
    let line = output
        .stdout
        .lines()
        .find(|line| line.starts_with(&format!("{name}-")))
        .ok_or_else(|| ApkError::new("not_installed", "the package is not installed in the guest"))?;
    let expected = format!("{name}-{version}");
    if !line.starts_with(&expected) {
        return Err(ApkError::new(
            "identity_changed",
            "the installed Alpine package version changed",
        ));
    }
    Ok(version.to_owned())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApkObservation {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub files: Vec<String>,
    pub desktop_entry: Option<String>,
    pub entry_command: Option<Vec<String>>,
    pub executable_owner: Option<String>,
}

/// Read the installed apk database and package-owned files from a fresh image.
pub async fn observe_image(image_id: &str, name: &str) -> Result<InstalledApkObservation, ApkError> {
    if !valid_name(name) {
        return Err(ApkError::new("invalid_package", "the package name is invalid"));
    }
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec![
            "/sbin/apk".to_owned(),
            "list".to_owned(),
            "--installed".to_owned(),
            name.to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| ApkError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(ApkError::new(
            "not_installed",
            "the package is not installed in the guest",
        ));
    }
    let line = output
        .stdout
        .lines()
        .find(|line| line.starts_with(&format!("{name}-")))
        .ok_or_else(|| ApkError::new("not_installed", "the installed Alpine identity is incomplete"))?;
    let mut parts = line.split_whitespace();
    let identity = parts
        .next()
        .and_then(|value| value.strip_prefix(&format!("{name}-")))
        .filter(|value| valid_version(value))
        .ok_or_else(|| ApkError::new("not_installed", "the installed Alpine version is invalid"))?;
    let arch = parts
        .next()
        .filter(|value| valid_arch(value))
        .ok_or_else(|| ApkError::new("not_installed", "the installed Alpine architecture is missing"))?;
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec![
            "/sbin/apk".to_owned(),
            "info".to_owned(),
            "-L".to_owned(),
            name.to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| ApkError::new(error.code, error.message))?;
    let files: Vec<String> = output
        .stdout
        .lines()
        .filter(|line| !line.starts_with(&format!("{name}-")) && !line.starts_with("WARNING:"))
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| format!("/{}", line.trim_start_matches('/')))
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
            vec!["/bin/cat".to_owned(), path.clone()],
            Duration::from_secs(30),
        )
        .await
        .map_err(|error| ApkError::new(error.code, error.message))?;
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
                vec!["/sbin/apk".to_owned(), "info".to_owned(), "-W".to_owned(), executable],
                Duration::from_secs(30),
            )
            .await
            .map_err(|error| ApkError::new(error.code, error.message))?;
            if output.code == Some(0) {
                executable_owner = output
                    .stdout
                    .lines()
                    .find_map(|line| line.split_once(" is owned by ").map(|(_, owner)| owner.to_owned()));
            }
        }
    }
    Ok(InstalledApkObservation {
        name: name.to_owned(),
        version: identity.to_owned(),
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
    fn checksum_helpers_match_the_apk_index_form() {
        let bytes = b"fixture";
        assert!(checksum_for_stream(&checksum_sha1(bytes), bytes));
        assert!(checksum_for_stream(&checksum_sha256(bytes), bytes));
        assert!(!checksum_for_stream(&checksum_sha1(bytes), b"changed"));
    }

    #[test]
    fn package_and_version_names_are_bounded() {
        assert!(valid_name("gtk+3.0"));
        assert!(valid_name("py3-pyqt6"));
        assert!(!valid_name("Upper/Case"));
        assert!(valid_version("1.2.3-r0"));
        assert!(!valid_version("1.2 3"));
        assert!(valid_arch("noarch"));
        assert!(!valid_arch("amd64"));
    }
}
