//! Void XBPS package inspection and repository/transaction grammar.
//!
//! An XBPS package is a zstd-compressed tar with bounded `props.plist` and
//! `files.plist` metadata. Repository metadata (`<arch>-repodata`) is a
//! zstd-compressed tar with `index.plist` and `index-meta.plist` carrying the
//! signing public key. The profile pins the repodata SHA-256 and the key; every
//! remote package additionally requires its native `.sig2` RSA signature.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use laravel::time::ToSpan;
use md5::{Digest as _, Md5};
use plist::Value;
use serde::{Deserialize, Serialize};

use crate::services::library::sha256_hex;
use crate::services::runner::{self, CommandSpec, Program, RunnerAction};

pub const KIND_XBPS: &str = "xbps";
pub const PROFILE_VOID: &str = "void";
pub const TRUST_LOCAL: &str = "local_origin";
pub const TRUST_SIGNED_REPOSITORY: &str = "signed_repository";
pub const METADATA_PINNED: &str = "pinned_repodata";
pub const VOID_RELEASE: &str = "current";
pub const PROFILE_KEY_ID: &str = "void-linux";

const MAX_PACKAGE_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_METADATA_BYTES: u64 = 8 * 1024 * 1024;
const MAX_REPODATA_BYTES: usize = 128 * 1024 * 1024;
const MAX_INDEX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_FILES: usize = 500_000;
const PEM_BEGIN: &str = "-----BEGIN PUBLIC KEY-----";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XbpsError {
    pub code: &'static str,
    pub message: String,
}

impl XbpsError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct XbpsPackage {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub description: String,
    pub maintainer: String,
    pub installed_size: u64,
    pub compressed_size: u64,
    pub depends: Vec<String>,
    pub conflicts: Vec<String>,
    pub replaces: Vec<String>,
    pub provides: Vec<String>,
    pub shlib_requires: Vec<String>,
    pub scripts: Vec<String>,
    pub files: Vec<String>,
    pub desktop_entry: Option<String>,
    pub display_name: Option<String>,
    pub entry_command: Option<Vec<String>>,
    pub signature_present: bool,
    pub sha256: String,
    pub trust: String,
}

impl XbpsPackage {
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
pub struct XbpsOffer {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub release: String,
    pub filename: String,
    pub sha256: String,
    pub size: u64,
    pub installed_size: u64,
    pub description: String,
    pub depends: Vec<String>,
    pub conflicts: Vec<String>,
    pub replaces: Vec<String>,
    pub provides: Vec<String>,
    pub shlib_requires: Vec<String>,
}

impl XbpsOffer {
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
pub struct XbpsPlan {
    pub install: Vec<XbpsTarget>,
    pub other: Vec<String>,
    pub snapshot_digest: String,
}

impl XbpsPlan {
    #[must_use]
    pub fn approved(&self, approved: &[XbpsTarget]) -> bool {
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
pub struct XbpsTarget {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub filename: String,
}

impl XbpsTarget {
    #[must_use]
    pub fn identity(&self) -> String {
        format!("{}-{}", self.name, self.version)
    }
}

#[derive(Debug, Clone)]
pub struct XbpsSnapshot {
    pub offers: Vec<XbpsOffer>,
    pub digest: String,
    pub snapshot: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct XbpsSource {
    pub kind: String,
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub verification: XbpsVerification,
    pub options: XbpsOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct XbpsVerification {
    pub scheme: String,
    pub key_id: String,
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct XbpsOptions {
    pub release: String,
    pub architectures: Vec<String>,
    pub repodata: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedXbpsSource {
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
    pub repodata: String,
    pub key_path: String,
    pub trust: String,
    pub metadata_trust: String,
}

pub fn normalize(definition: &XbpsSource) -> Result<NormalizedXbpsSource, XbpsError> {
    if definition.kind != KIND_XBPS || definition.profile != PROFILE_VOID {
        return Err(XbpsError::new(
            "unsupported_source",
            "only the pinned Void XBPS profile is supported here",
        ));
    }
    let label = definition.label.trim();
    if label.is_empty() || label.len() > 96 || label.chars().any(char::is_control) {
        return Err(XbpsError::new("invalid_label", "the source label is invalid"));
    }
    let url = url::Url::parse(&definition.base_url)
        .map_err(|_| XbpsError::new("invalid_url", "the repository URL is invalid"))?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(XbpsError::new(
            "invalid_url",
            "the repository URL must be a clean HTTPS URL",
        ));
    }
    let release = definition.options.release.trim();
    if release.is_empty()
        || release.len() > 32
        || !release
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(XbpsError::new("invalid_release", "the Void release label is invalid"));
    }
    let mut architectures = definition.options.architectures.clone();
    architectures.sort();
    architectures.dedup();
    if architectures.is_empty() || architectures.len() > 2 || architectures.iter().any(|arch| arch != "x86_64") {
        return Err(XbpsError::new(
            "invalid_architectures",
            "the Void glibc architecture must be x86_64",
        ));
    }
    let repodata = definition.options.repodata.trim().to_owned();
    if repodata.len() != 64 || !repodata.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(XbpsError::new(
            "invalid_repodata",
            "the repodata SHA-256 pin must be 64 hexadecimal characters",
        ));
    }
    let key_id = definition.verification.key_id.trim().to_owned();
    if definition.verification.scheme != "pinned" && definition.verification.scheme != "profile" {
        return Err(XbpsError::new(
            "unsupported_verification",
            "use the Void profile key or an explicitly pinned key",
        ));
    }
    if key_id.is_empty()
        || key_id.len() > 128
        || !key_id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(XbpsError::new("invalid_key", "the signing key id is invalid"));
    }
    let public_key = definition.verification.public_key.trim();
    if public_key.is_empty() || public_key.len() > 1024 * 1024 || !public_key.contains(PEM_BEGIN) {
        return Err(XbpsError::new(
            "invalid_key",
            "the Void signing key is missing, unarmored or too large",
        ));
    }
    let fingerprint = sha256_hex(public_key.as_bytes());
    let key_fingerprint = openssh_fingerprint(public_key)?;
    if definition.verification.scheme == "profile" {
        let profile = crate::services::packages::guest::void_profile();
        if key_id != PROFILE_KEY_ID {
            return Err(XbpsError::new(
                "untrusted_key",
                "the profile scheme requires the pinned Void key id",
            ));
        }
        if profile.native_package_snapshot.as_deref() != Some(format!("sha256:{repodata}").as_str()) {
            return Err(XbpsError::new(
                "stale_repodata",
                "the profile scheme requires the pinned Void repodata snapshot",
            ));
        }
    }
    let base_url = if definition.base_url.ends_with('/') {
        definition.base_url.clone()
    } else {
        format!("{}/", definition.base_url)
    };
    let arch = &architectures[0];
    let endpoint_key =
        sha256_hex(format!("source-v1\0{KIND_XBPS}\0{PROFILE_VOID}\0{base_url}\0{release}\0{arch}").as_bytes());
    let cache_key = sha256_hex(format!("xbps-cache-v1\0{PROFILE_VOID}\0{base_url}\0{release}\0{arch}").as_bytes());
    let config_json = serde_json::to_string(&serde_json::json!({
        "schema": 1,
        "profile": PROFILE_VOID,
        "base_url": base_url,
        "options": {
            "release": release,
            "architectures": architectures,
            "repodata": repodata,
        }
    }))
    .map_err(|error| XbpsError::new("invalid_definition", error.to_string()))?;
    let verification_json = serde_json::to_string(&serde_json::json!({
        "scheme": definition.verification.scheme,
        "key_id": key_id,
        "public_key": public_key,
        "fingerprint": fingerprint,
    }))
    .map_err(|error| XbpsError::new("invalid_definition", error.to_string()))?;
    Ok(NormalizedXbpsSource {
        profile: PROFILE_VOID.to_owned(),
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
        repodata,
        key_path: format!("/var/db/xbps/keys/{key_fingerprint}.plist"),
        trust: TRUST_SIGNED_REPOSITORY.to_owned(),
        metadata_trust: METADATA_PINNED.to_owned(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VoidTarget {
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

impl VoidTarget {
    #[must_use]
    pub fn revision(&self) -> String {
        format!("{}@sha256:{}", self.id, self.profile_digest)
    }
}

#[must_use]
pub fn profile() -> &'static crate::services::packages::guest::GuestProfile {
    crate::services::packages::guest::void_profile()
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
pub fn target(source: &NormalizedXbpsSource) -> VoidTarget {
    VoidTarget {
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
    format!("xbps\0{name}\0{arch}")
}

#[must_use]
pub fn scratch_dir() -> PathBuf {
    std::env::temp_dir().join(format!("aio-xbps-{}", std::process::id()))
}

pub const GUEST_SCRATCH: &str = "/home/ubuntu/aio";

pub fn prepare_scratch(scratch: &Path, source: &NormalizedXbpsSource) -> Result<(), XbpsError> {
    for path in ["keys", "repo", "cache"] {
        std::fs::create_dir_all(scratch.join(path))
            .map_err(|error| XbpsError::new("storage_failed", error.to_string()))?;
    }
    let key_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n<key>public-key</key>\n<data>{}</data>\n<key>public-key-size</key>\n<integer>4096</integer>\n<key>signature-by</key>\n<string>Void source</string>\n</dict>\n</plist>\n",
        STANDARD.encode(source.public_key.as_bytes())
    );
    let key_name = source.key_path.rsplit('/').next().unwrap_or(source.key_id.as_str());
    std::fs::write(scratch.join("keys").join(key_name), key_xml)
        .map_err(|error| XbpsError::new("storage_failed", error.to_string()))?;
    std::fs::write(
        scratch.join("repositories"),
        format!("repository={}{}\n", source.base_url, source.release),
    )
    .map_err(|error| XbpsError::new("storage_failed", error.to_string()))?;
    Ok(())
}

pub fn prepare_offline_scratch(scratch: &Path) -> Result<(), XbpsError> {
    for path in ["keys", "repo", "cache"] {
        std::fs::create_dir_all(scratch.join(path))
            .map_err(|error| XbpsError::new("storage_failed", error.to_string()))?;
    }
    std::fs::write(scratch.join("repositories"), "")
        .map_err(|error| XbpsError::new("storage_failed", error.to_string()))?;
    Ok(())
}

/// Read and verify a package file without extracting it on the host.
pub fn inspect(path: &Path) -> Result<XbpsPackage, XbpsError> {
    let metadata = std::fs::metadata(path).map_err(|_| XbpsError::new("unreadable", "the package is unreadable"))?;
    if !metadata.is_file() || metadata.len() > MAX_PACKAGE_BYTES {
        return Err(XbpsError::new(
            "invalid_size",
            "the package is not a bounded regular file",
        ));
    }
    let bytes = std::fs::read(path).map_err(|_| XbpsError::new("unreadable", "the package is unreadable"))?;
    if !bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        return Err(XbpsError::new(
            "invalid_package",
            "the XBPS package is not zstd-compressed",
        ));
    }
    let entries = read_package_members(&bytes)?;
    let props = entries
        .get("props.plist")
        .ok_or_else(|| XbpsError::new("invalid_package", "the XBPS package has no props.plist"))?;
    let files = entries
        .get("files.plist")
        .ok_or_else(|| XbpsError::new("invalid_package", "the XBPS package has no files.plist"))?;
    let props = parse_plist(props, "props.plist")?;
    let props = props
        .as_dictionary()
        .ok_or_else(|| XbpsError::new("invalid_package", "props.plist is not a dictionary"))?;
    let name = string_field(props, "pkgname", "invalid_name")?;
    if !valid_name(&name) {
        return Err(XbpsError::new("invalid_name", "the XBPS package name is invalid"));
    }
    let version = string_field(props, "version", "invalid_version")?;
    if !valid_version(&version) {
        return Err(XbpsError::new("invalid_version", "the XBPS package version is invalid"));
    }
    let full = string_field(props, "pkgver", "invalid_version")?;
    if full != format!("{name}-{version}") {
        return Err(XbpsError::new(
            "pkginfo_mismatch",
            "the XBPS pkgver does not match its pkgname/version fields",
        ));
    }
    let arch = string_field(props, "architecture", "invalid_arch")?;
    if !valid_arch(&arch) {
        return Err(XbpsError::new(
            "invalid_arch",
            "the XBPS package architecture is invalid",
        ));
    }
    if let Some((filename, expected)) = filename_identity(path.file_name().and_then(std::ffi::OsStr::to_str))
        && (expected.0 != name || expected.1 != version || expected.2 != arch)
    {
        return Err(XbpsError::new(
            "pkginfo_mismatch",
            format!("the package filename {filename} does not match its props.plist identity"),
        ));
    }
    let installed_size = props
        .get("installed_size")
        .and_then(Value::as_unsigned_integer)
        .unwrap_or(0);
    let depends = string_array(props.get("run_depends"));
    let conflicts = string_array(props.get("conflicts"));
    let replaces = string_array(props.get("replaces"));
    let provides = string_array(props.get("provides"));
    let shlib_requires = string_array(props.get("shlib-requires"));
    let scripts: Vec<String> = entries
        .keys()
        .filter(|name| matches!(name.as_str(), "INSTALL" | "REMOVE" | "INSTALL.msg" | "REMOVE.msg"))
        .cloned()
        .collect();
    let file_list = parse_file_list(files.as_slice())?;
    let desktop = file_list
        .iter()
        .find(|path| path.starts_with("/usr/share/applications/") && path.ends_with(".desktop"))
        .cloned();
    let (desktop_entry, display_name, entry_command) = match desktop {
        Some(entry) => {
            let content = entries
                .get(entry.trim_start_matches('/'))
                .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
                .unwrap_or_default();
            let command = crate::services::packages::dnf::parse_desktop_entry(&content);
            let display = content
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
                file_list
                    .iter()
                    .any(|file| file == &executable)
                    .then(|| vec![executable]),
            )
        }
    };
    let signature_present = PathBuf::from(format!("{}.sig2", path.display())).is_file();
    let sha256 = sha256_hex(&bytes);
    Ok(XbpsPackage {
        name,
        version,
        arch,
        description: props
            .get("short_desc")
            .and_then(Value::as_string)
            .unwrap_or_default()
            .to_owned(),
        maintainer: props
            .get("maintainer")
            .and_then(Value::as_string)
            .unwrap_or_default()
            .to_owned(),
        installed_size,
        compressed_size: metadata.len(),
        depends,
        conflicts,
        replaces,
        provides,
        shlib_requires,
        scripts,
        files: file_list,
        desktop_entry,
        display_name,
        entry_command,
        signature_present,
        sha256,
        trust: TRUST_LOCAL.to_owned(),
    })
}

fn read_package_members(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, XbpsError> {
    let decoder = zstd::stream::read::Decoder::new(Cursor::new(bytes))
        .map_err(|_| XbpsError::new("invalid_package", "the XBPS zstd stream is invalid"))?;
    let mut archive = tar::Archive::new(decoder);
    let mut entries = BTreeMap::new();
    for (index, entry) in archive
        .entries()
        .map_err(|_| XbpsError::new("invalid_package", "the XBPS tar stream is corrupt"))?
        .enumerate()
    {
        if index >= MAX_FILES {
            return Err(XbpsError::new("invalid_package", "the XBPS package has too many files"));
        }
        let entry = entry.map_err(|_| XbpsError::new("invalid_package", "the XBPS tar stream is corrupt"))?;
        let path = entry
            .path()
            .map_err(|_| XbpsError::new("invalid_package", "an XBPS path is invalid"))?
            .to_string_lossy()
            .trim_start_matches("./")
            .to_owned();
        if path.starts_with('/') || path.contains("..") || path.chars().any(char::is_control) {
            return Err(XbpsError::new("invalid_package", "an XBPS path is absolute or unsafe"));
        }
        if path.is_empty() || entry.header().entry_type().is_dir() {
            continue;
        }
        if !entry.header().entry_type().is_file() && !entry.header().entry_type().is_symlink() {
            return Err(XbpsError::new(
                "invalid_package",
                "the XBPS package contains a special file",
            ));
        }
        let size = entry.size();
        let keep = path == "props.plist"
            || path == "files.plist"
            || matches!(path.as_str(), "INSTALL" | "REMOVE" | "INSTALL.msg" | "REMOVE.msg")
            || path.starts_with("usr/share/applications/");
        if !keep {
            continue;
        }
        if size > MAX_METADATA_BYTES {
            return Err(XbpsError::new("invalid_size", "an XBPS metadata member is too large"));
        }
        let mut data = Vec::new();
        entry
            .take(MAX_METADATA_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(|_| XbpsError::new("invalid_package", "an XBPS member is unreadable"))?;
        if data.len() as u64 > MAX_METADATA_BYTES {
            return Err(XbpsError::new("invalid_size", "an XBPS metadata member is too large"));
        }
        entries.insert(path, data);
    }
    Ok(entries)
}

fn parse_plist(bytes: &[u8], label: &str) -> Result<Value, XbpsError> {
    Value::from_reader(Cursor::new(bytes))
        .map_err(|_| XbpsError::new("invalid_package", format!("{label} is not a valid plist")))
}

fn string_field(dict: &plist::Dictionary, key: &str, code: &'static str) -> Result<String, XbpsError> {
    dict.get(key)
        .and_then(Value::as_string)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| XbpsError::new(code, format!("the XBPS package has no {key}")))
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_string).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn parse_file_list(bytes: &[u8]) -> Result<Vec<String>, XbpsError> {
    let value = parse_plist(bytes, "files.plist")?;
    let dict = value
        .as_dictionary()
        .ok_or_else(|| XbpsError::new("invalid_package", "files.plist is not a dictionary"))?;
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    for key in ["files", "conf_files", "links", "directories"] {
        let Some(entries) = dict.get(key).and_then(Value::as_array) else {
            continue;
        };
        for entry in entries {
            let Some(entry) = entry.as_dictionary() else {
                return Err(XbpsError::new(
                    "invalid_package",
                    "a files.plist entry is not a dictionary",
                ));
            };
            let Some(path) = entry.get("file").and_then(Value::as_string) else {
                return Err(XbpsError::new("invalid_package", "a files.plist entry has no file"));
            };
            if !path.starts_with('/') || path.contains("..") || path.chars().any(char::is_control) {
                return Err(XbpsError::new("invalid_package", "a files.plist path is unsafe"));
            }
            if seen.insert(path.to_owned()) {
                files.push(path.to_owned());
            }
            if files.len() >= MAX_FILES {
                return Err(XbpsError::new("invalid_package", "the XBPS package has too many files"));
            }
        }
    }
    Ok(files)
}

#[must_use]
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.contains(' ')
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '+'))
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
        "noarch" | "x86_64" | "x86_64-musl" | "i686" | "aarch64" | "armv7l" | "armv6l"
    )
}

fn filename_identity(filename: Option<&str>) -> Option<(String, (String, String, String))> {
    let filename = filename?;
    let stem = filename.strip_suffix(".xbps")?;
    let (stem, arch) = stem.rsplit_once('.')?;
    let (name, version) = stem.rsplit_once('-')?;
    if name.is_empty() || version.is_empty() || arch.is_empty() {
        return None;
    }
    Some((
        filename.to_owned(),
        (name.to_owned(), version.to_owned(), arch.to_owned()),
    ))
}

fn repodata_url(source: &NormalizedXbpsSource) -> String {
    format!(
        "{}{}/{}-repodata",
        source.base_url, source.release, source.architectures[0]
    )
}

async fn fetch_bytes(url: &str, limit: usize, code: &'static str) -> Result<Vec<u8>, XbpsError> {
    let response = laravel::http::client::get(url)
        .timeout(60.seconds())
        .await
        .map_err(|error| XbpsError::new(code, format!("{url} could not be fetched: {error}")))?;
    if !response.successful() {
        return Err(XbpsError::new(
            code,
            format!("{url} returned HTTP {}", response.status()),
        ));
    }
    let bytes = response.bytes();
    if bytes.len() > limit {
        return Err(XbpsError::new(code, "the fetched Void metadata is too large"));
    }
    Ok(bytes.to_vec())
}

pub async fn verify_signature(public_key: &str, signature: &[u8], data: &[u8]) -> Result<(), XbpsError> {
    let scratch = scratch_dir().join(format!("verify-{}", &sha256_hex(&data[..data.len().min(1024)])[..16]));
    std::fs::create_dir_all(&scratch).map_err(|error| XbpsError::new("storage_failed", error.to_string()))?;
    let key_path = scratch.join("key.pem");
    let signature_path = scratch.join("signature.bin");
    let data_path = scratch.join("signed-data");
    std::fs::write(&key_path, public_key).map_err(|error| XbpsError::new("storage_failed", error.to_string()))?;
    std::fs::write(&signature_path, signature).map_err(|error| XbpsError::new("storage_failed", error.to_string()))?;
    std::fs::write(&data_path, data).map_err(|error| XbpsError::new("storage_failed", error.to_string()))?;
    let spec = CommandSpec::new(RunnerAction::Inspect, Program::Openssl)
        .args([
            "dgst".to_owned(),
            "-sha256".to_owned(),
            "-verify".to_owned(),
            key_path.display().to_string(),
            "-signature".to_owned(),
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
        .map_err(|_| XbpsError::new("signature_invalid", "the signature tool could not run"))?;
    let _ = std::fs::remove_file(&signature_path);
    let _ = std::fs::remove_file(&data_path);
    if output.code != Some(0) {
        return Err(XbpsError::new(
            "signature_invalid",
            "the XBPS package or repodata signature is not valid",
        ));
    }
    Ok(())
}

/// Verify the detached `.sig2` package signature.
pub async fn verify_package_signature(public_key: &str, package: &[u8], signature: &[u8]) -> Result<(), XbpsError> {
    if signature.len() > 16 * 1024 {
        return Err(XbpsError::new("signature_invalid", "the XBPS signature is too large"));
    }
    verify_signature(public_key, signature, package).await
}

/// OpenSSH MD5 fingerprint used as the XBPS key filename.
pub fn openssh_fingerprint(public_key: &str) -> Result<String, XbpsError> {
    let der = pem_der(public_key)?;
    let (sequence, _) = der_value(&der, 0x30)?;
    let (rsa, _) = if sequence.first() == Some(&0x30) {
        let (_, after_algorithm) = der_value(sequence, 0x30)?;
        let (bits, _) = der_value(after_algorithm, 0x03)?;
        let bits = bits
            .strip_prefix(&[0])
            .ok_or_else(|| XbpsError::new("invalid_key", "the public key bit string is invalid"))?;
        der_value(bits, 0x30)?
    } else {
        der_value(&der, 0x30)?
    };
    let (modulus, rest) = der_value(rsa, 0x02)?;
    let (exponent, _) = der_value(rest, 0x02)?;
    let mut blob = ssh_string(b"ssh-rsa");
    blob.extend(ssh_mpint(exponent));
    blob.extend(ssh_mpint(modulus));
    let digest = Md5::digest(&blob);
    Ok(digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(":"))
}

fn pem_der(public_key: &str) -> Result<Vec<u8>, XbpsError> {
    let body: String = public_key
        .lines()
        .filter(|line| !line.trim_start().starts_with("-----"))
        .collect::<String>();
    STANDARD
        .decode(body)
        .map_err(|_| XbpsError::new("invalid_key", "the public key is not valid PEM"))
}

fn der_value(bytes: &[u8], tag: u8) -> Result<(&[u8], &[u8]), XbpsError> {
    if bytes.first() != Some(&tag) || bytes.len() < 2 {
        return Err(XbpsError::new("invalid_key", "the public key DER is invalid"));
    }
    let first = bytes[1];
    let (length, header) = if first & 0x80 == 0 {
        (first as usize, 2)
    } else {
        let count = (first & 0x7f) as usize;
        if count == 0 || count > 4 || bytes.len() < 2 + count {
            return Err(XbpsError::new("invalid_key", "the public key DER length is invalid"));
        }
        let mut length = 0_usize;
        for byte in &bytes[2..2 + count] {
            length = (length << 8) | *byte as usize;
        }
        (length, 2 + count)
    };
    let end = header
        .checked_add(length)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| XbpsError::new("invalid_key", "the public key DER is truncated"))?;
    Ok((&bytes[header..end], &bytes[end..]))
}

fn ssh_string(bytes: &[u8]) -> Vec<u8> {
    let mut value = (bytes.len() as u32).to_be_bytes().to_vec();
    value.extend_from_slice(bytes);
    value
}

fn ssh_mpint(bytes: &[u8]) -> Vec<u8> {
    let mut start = 0;
    while start < bytes.len() && bytes[start] == 0 {
        start += 1;
    }
    let value = &bytes[start..];
    if value.first().is_some_and(|byte| byte & 0x80 != 0) {
        let mut prefixed = vec![0];
        prefixed.extend_from_slice(value);
        ssh_string(&prefixed)
    } else {
        ssh_string(value)
    }
}

pub fn inspect_repodata(bytes: &[u8], source: &NormalizedXbpsSource) -> Result<Vec<XbpsOffer>, XbpsError> {
    let digest = sha256_hex(bytes);
    if digest != source.repodata {
        return Err(XbpsError::new(
            "stale_repodata",
            "the Void repodata does not match the reviewed SHA-256 pin",
        ));
    }
    let (index, meta) = read_repodata(bytes)?;
    let meta = meta
        .as_dictionary()
        .ok_or_else(|| XbpsError::new("invalid_repodata", "index-meta.plist is not a dictionary"))?;
    let advertised = meta
        .get("public-key")
        .and_then(Value::as_data)
        .map(|data| String::from_utf8_lossy(data).into_owned())
        .ok_or_else(|| XbpsError::new("invalid_repodata", "the repodata advertises no public key"))?;
    if sha256_hex(advertised.trim().as_bytes()) != sha256_hex(source.public_key.trim().as_bytes())
        || openssh_fingerprint(advertised.trim())? != openssh_fingerprint(source.public_key.trim())?
    {
        return Err(XbpsError::new(
            "untrusted_key",
            "the repodata advertises a different signing key",
        ));
    }
    parse_index(&index, source)
}

pub async fn fetch_snapshot(source: &NormalizedXbpsSource) -> Result<XbpsSnapshot, XbpsError> {
    let url = repodata_url(source);
    let bytes = fetch_bytes(&url, MAX_REPODATA_BYTES, "repodata_fetch_failed").await?;
    let digest = sha256_hex(&bytes);
    let offers = inspect_repodata(&bytes, source)?;
    Ok(XbpsSnapshot {
        offers,
        snapshot: digest[..16].to_owned(),
        digest,
        fingerprint: source.key_id.clone(),
    })
}

fn read_repodata(bytes: &[u8]) -> Result<(Value, Value), XbpsError> {
    if !bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        return Err(XbpsError::new(
            "invalid_repodata",
            "the repodata is not zstd-compressed",
        ));
    }
    let decoder = zstd::stream::read::Decoder::new(Cursor::new(bytes))
        .map_err(|_| XbpsError::new("invalid_repodata", "the repodata zstd stream is invalid"))?;
    let mut archive = tar::Archive::new(decoder);
    let mut index = None;
    let mut meta = None;
    for entry in archive
        .entries()
        .map_err(|_| XbpsError::new("invalid_repodata", "the repodata tar is corrupt"))?
    {
        let entry = entry.map_err(|_| XbpsError::new("invalid_repodata", "the repodata tar is corrupt"))?;
        let path = entry
            .path()
            .map_err(|_| XbpsError::new("invalid_repodata", "a repodata path is invalid"))?
            .to_string_lossy()
            .trim_start_matches("./")
            .to_owned();
        if path != "index.plist" && path != "index-meta.plist" {
            continue;
        }
        if entry.size() > MAX_INDEX_BYTES {
            return Err(XbpsError::new("invalid_repodata", "a repodata member is too large"));
        }
        let mut data = Vec::new();
        entry
            .take(MAX_INDEX_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(|_| XbpsError::new("invalid_repodata", "a repodata member is unreadable"))?;
        if path == "index.plist" {
            index = Some(parse_plist(&data, "index.plist")?);
        } else {
            meta = Some(parse_plist(&data, "index-meta.plist")?);
        }
    }
    let index = index.ok_or_else(|| XbpsError::new("invalid_repodata", "repodata has no index.plist"))?;
    let meta = meta.ok_or_else(|| XbpsError::new("invalid_repodata", "repodata has no index-meta.plist"))?;
    Ok((index, meta))
}

fn parse_index(index: &Value, source: &NormalizedXbpsSource) -> Result<Vec<XbpsOffer>, XbpsError> {
    let dict = index
        .as_dictionary()
        .ok_or_else(|| XbpsError::new("invalid_repodata", "index.plist is not a dictionary"))?;
    let mut offers = Vec::new();
    for (key, value) in dict {
        let entry = value
            .as_dictionary()
            .ok_or_else(|| XbpsError::new("invalid_repodata", "an index entry is not a dictionary"))?;
        let full = entry
            .get("pkgver")
            .and_then(Value::as_string)
            .ok_or_else(|| XbpsError::new("invalid_repodata", "an index entry has no pkgver"))?;
        let (name, version) =
            split_pkgver(full).ok_or_else(|| XbpsError::new("invalid_repodata", "an index pkgver is malformed"))?;
        if name != *key {
            return Err(XbpsError::new(
                "invalid_repodata",
                "an index key does not match its pkgver",
            ));
        }
        let arch = entry
            .get("architecture")
            .and_then(Value::as_string)
            .ok_or_else(|| XbpsError::new("invalid_repodata", "an index entry has no architecture"))?;
        if !valid_arch(arch) {
            return Err(XbpsError::new("invalid_repodata", "an index architecture is invalid"));
        }
        let sha256 = entry
            .get("filename-sha256")
            .and_then(Value::as_string)
            .filter(|value| value.len() == 64 && value.chars().all(|ch| ch.is_ascii_hexdigit()))
            .ok_or_else(|| XbpsError::new("invalid_repodata", "an index entry has no package SHA-256"))?;
        offers.push(XbpsOffer {
            name: name.to_owned(),
            version: version.to_owned(),
            arch: arch.to_owned(),
            release: source.release.clone(),
            filename: format!("{full}.{arch}.xbps"),
            sha256: sha256.to_owned(),
            size: entry
                .get("filename-size")
                .and_then(Value::as_unsigned_integer)
                .unwrap_or(0),
            installed_size: entry
                .get("installed_size")
                .and_then(Value::as_unsigned_integer)
                .unwrap_or(0),
            description: entry
                .get("short_desc")
                .and_then(Value::as_string)
                .unwrap_or_default()
                .to_owned(),
            depends: string_array(entry.get("run_depends")),
            conflicts: string_array(entry.get("conflicts")),
            replaces: string_array(entry.get("replaces")),
            provides: string_array(entry.get("provides")),
            shlib_requires: string_array(entry.get("shlib-requires")),
        });
        if offers.len() > MAX_FILES {
            return Err(XbpsError::new(
                "invalid_repodata",
                "the Void index has too many packages",
            ));
        }
    }
    Ok(offers)
}

fn split_pkgver(full: &str) -> Option<(&str, &str)> {
    let (name, version) = full.rsplit_once('-')?;
    if !valid_name(name) || !valid_version(version) {
        return None;
    }
    Some((name, version))
}

pub async fn sync_offers(
    source: &NormalizedXbpsSource,
    _operation_key: &str,
    _installation_key: &str,
) -> Result<Vec<XbpsOffer>, XbpsError> {
    Ok(fetch_snapshot(source).await?.offers)
}

pub async fn verify_source(source: &NormalizedXbpsSource) -> Result<(), XbpsError> {
    let snapshot = fetch_snapshot(source).await?;
    if snapshot.offers.is_empty() {
        return Err(XbpsError::new(
            "empty_repository",
            "the pinned Void repository publishes no packages",
        ));
    }
    Ok(())
}

pub struct XbpsResolveRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub source: Option<&'a NormalizedXbpsSource>,
    pub expected_snapshot: Option<&'a str>,
    pub package: &'a str,
    pub version: &'a str,
    pub local_path: Option<&'a str>,
    pub local_conflicts: &'a [String],
}

pub async fn resolve_transaction(request: &XbpsResolveRequest<'_>) -> Result<XbpsPlan, XbpsError> {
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
    .map_err(|error| XbpsError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| XbpsError::new(error.code, error.message))?;
        if let Some(source) = request.source {
            configure_source(&container, source).await?;
            sync_repository(&container).await?;
            verify_repodata_digest(&container, request.expected_snapshot).await?;
        } else {
            stage_local(&container, request.local_path).await?;
        }
        let target = format!("{}-{}", request.package, request.version);
        let mut args = vec!["/usr/bin/xbps-install".to_owned(), "-n".to_owned(), "-S".to_owned()];
        if request.source.is_none() {
            args.push("-R".to_owned());
            args.push("/home/ubuntu/aio/repo".to_owned());
        }
        args.push(target);
        let output =
            crate::services::packages::guest::exec_container(&container, with_locale(args), Duration::from_secs(300))
                .await
                .map_err(|error| XbpsError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(XbpsError::new(
                "resolve_failed",
                format!("the XBPS resolver rejected the transaction: {}", tail(&output.stderr)),
            ));
        }
        let (install, other) = parse_simulation(&output.stdout)?;
        if request.source.is_none() {
            for conflict in request.local_conflicts {
                if install.iter().any(|target| target.name == *conflict) {
                    return Err(XbpsError::new(
                        "dependency_conflict",
                        format!("the local package conflicts with the installed {conflict}"),
                    ));
                }
            }
        }
        Ok(XbpsPlan {
            install,
            other,
            snapshot_digest: request.expected_snapshot.unwrap_or_default().to_owned(),
        })
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

fn parse_simulation(stdout: &str) -> Result<(Vec<XbpsTarget>, Vec<String>), XbpsError> {
    let mut install = Vec::new();
    let mut other = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 6 {
            continue;
        }
        let full = fields[0];
        let action = fields[1];
        let arch = fields[2];
        let Some((name, version)) = split_pkgver(full) else {
            return Err(XbpsError::new(
                "resolve_failed",
                "an XBPS transaction line is malformed",
            ));
        };
        match action {
            "install" => install.push(XbpsTarget {
                name: name.to_owned(),
                version: version.to_owned(),
                arch: arch.to_owned(),
                filename: format!("{full}.{arch}.xbps"),
            }),
            "update" | "remove" | "reinstall" | "downgrade" => other.push(line.to_owned()),
            _ => {}
        }
    }
    if install.is_empty() {
        return Err(XbpsError::new(
            "resolve_failed",
            "the XBPS resolver produced no install actions",
        ));
    }
    Ok((install, other))
}

pub struct XbpsApplyRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub source: Option<&'a NormalizedXbpsSource>,
    pub local_path: Option<&'a str>,
    pub targets: &'a [XbpsTarget],
    pub expected_snapshot: Option<&'a str>,
}

/// Apply an exact approved XBPS transaction and publish the derived image.
pub async fn install_transaction(
    request: &XbpsApplyRequest<'_>,
) -> Result<crate::services::packages::guest::GuestImage, XbpsError> {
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
    .map_err(|error| XbpsError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| XbpsError::new(error.code, error.message))?;
        if let Some(source) = request.source {
            configure_source(&container, source).await?;
            sync_repository(&container).await?;
            verify_repodata_digest(&container, request.expected_snapshot).await?;
        } else {
            stage_local(&container, request.local_path).await?;
        }
        let mut args = vec!["/usr/bin/xbps-install".to_owned(), "-y".to_owned()];
        if request.source.is_none() {
            args.push("-R".to_owned());
            args.push("/home/ubuntu/aio/repo".to_owned());
        }
        for target in request.targets {
            args.push(format!("{}-{}", target.name, target.version));
        }
        let output =
            crate::services::packages::guest::exec_container(&container, with_locale(args), Duration::from_secs(900))
                .await
                .map_err(|error| XbpsError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(XbpsError::new(
                "install_failed",
                format!("the approved XBPS transaction failed: {}", tail(&output.stderr)),
            ));
        }
        let target = request
            .targets
            .first()
            .ok_or_else(|| XbpsError::new("invalid_plan", "the approved XBPS transaction is empty"))?;
        let observed = installed_version(&container, &target.name).await?;
        if observed != target.version {
            return Err(XbpsError::new(
                "identity_changed",
                "the installed Void package version changed",
            ));
        }
        let _ = crate::services::packages::guest::exec_container(
            &container,
            vec![
                "/bin/sh".to_owned(),
                "-c".to_owned(),
                "rm -rf /var/cache/xbps/* /home/ubuntu/aio/cache/* /home/ubuntu/aio/repo/*".to_owned(),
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
        .map_err(|error| XbpsError::new(error.code, error.message))
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

async fn configure_source(container: &str, source: &NormalizedXbpsSource) -> Result<(), XbpsError> {
    let output = crate::services::packages::guest::exec_container(
        container,
        vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "mkdir -p /var/db/xbps/keys /etc/xbps.d && cp /home/ubuntu/aio/keys/* /var/db/xbps/keys/ && cp /home/ubuntu/aio/repositories /etc/xbps.d/00-aio.conf".to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| XbpsError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(XbpsError::new(
            "source_config_failed",
            "the Void source configuration could not be installed in the guest",
        ));
    }
    let _ = source;
    Ok(())
}

async fn stage_local(container: &str, local_path: Option<&str>) -> Result<(), XbpsError> {
    let path = local_path.unwrap_or("/home/ubuntu/aio/payload.xbps");
    let output = crate::services::packages::guest::exec_container(
        container,
        vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            format!(
                "mkdir -p /home/ubuntu/aio/repo && cp '{path}' /home/ubuntu/aio/repo/ && xbps-rindex -a /home/ubuntu/aio/repo/*.xbps"
            ),
        ],
        Duration::from_secs(120),
    )
    .await
    .map_err(|error| XbpsError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(XbpsError::new(
            "index_failed",
            "the local XBPS package could not be indexed",
        ));
    }
    Ok(())
}

async fn sync_repository(container: &str) -> Result<(), XbpsError> {
    let output = crate::services::packages::guest::exec_container(
        container,
        with_locale(vec!["/usr/bin/xbps-install".to_owned(), "-S".to_owned()]),
        Duration::from_secs(180),
    )
    .await
    .map_err(|error| XbpsError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(XbpsError::new(
            "repodata_fetch_failed",
            format!("the Void repodata could not be fetched: {}", tail(&output.stderr)),
        ));
    }
    Ok(())
}

async fn verify_repodata_digest(container: &str, expected: Option<&str>) -> Result<(), XbpsError> {
    let Some(expected) = expected else {
        return Ok(());
    };
    let output = crate::services::packages::guest::exec_container(
        container,
        vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "sha256sum /var/db/xbps/*/*repodata 2>/dev/null".to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| XbpsError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(XbpsError::new(
            "stale_repodata",
            "the guest Void repodata digest could not be read",
        ));
    }
    if !output
        .stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .any(|digest| digest == expected)
    {
        return Err(XbpsError::new(
            "stale_repodata",
            "the guest Void repodata does not match the reviewed snapshot",
        ));
    }
    Ok(())
}

async fn installed_version(container: &str, name: &str) -> Result<String, XbpsError> {
    let output = crate::services::packages::guest::exec_container(
        container,
        vec![
            "/usr/bin/xbps-query".to_owned(),
            "-p".to_owned(),
            "pkgver".to_owned(),
            name.to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| XbpsError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(XbpsError::new(
            "not_installed",
            "the package is not installed in the guest",
        ));
    }
    let full = output.stdout.trim();
    split_pkgver(full)
        .map(|(_, version)| version.to_owned())
        .ok_or_else(|| XbpsError::new("not_installed", "the installed Void identity is invalid"))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledXbpsObservation {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub files: Vec<String>,
    pub desktop_entry: Option<String>,
    pub entry_command: Option<Vec<String>>,
    pub executable_owner: Option<String>,
}

pub async fn observe_image(image_id: &str, name: &str) -> Result<InstalledXbpsObservation, XbpsError> {
    if !valid_name(name) {
        return Err(XbpsError::new("invalid_package", "the package name is invalid"));
    }
    let version = run_query(image_id, &["-p", "pkgver", name]).await?;
    let (_, version) = split_pkgver(version.trim())
        .ok_or_else(|| XbpsError::new("not_installed", "the installed Void identity is invalid"))?;
    let arch = run_query(image_id, &["-p", "architecture", name]).await?;
    let files = run_query(image_id, &["-f", name]).await?;
    let files: Vec<String> = files
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('/') && !line.ends_with('/'))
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
        let content = crate::services::packages::guest::run_once(
            image_id,
            vec!["/bin/cat".to_owned(), path.clone()],
            Duration::from_secs(30),
        )
        .await
        .map(|output| output.stdout)
        .unwrap_or_default();
        desktop_entry = Some(path.clone());
        entry_command = crate::services::packages::dnf::parse_desktop_entry(&content);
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
        if let Some(executable) = executable
            && let Ok(owner) = run_query(image_id, &["-o", &executable]).await
        {
            executable_owner = owner
                .lines()
                .find_map(|line| line.split_once(": ").map(|(owner, _)| owner.to_owned()));
        }
    }
    Ok(InstalledXbpsObservation {
        name: name.to_owned(),
        version: version.to_owned(),
        arch: arch.trim().to_owned(),
        files,
        desktop_entry,
        entry_command,
        executable_owner,
    })
}

async fn run_query(image_id: &str, args: &[&str]) -> Result<String, XbpsError> {
    let mut command = vec!["/usr/bin/xbps-query".to_owned()];
    command.extend(args.iter().map(|arg| (*arg).to_owned()));
    let output = crate::services::packages::guest::run_once(image_id, command, Duration::from_secs(30))
        .await
        .map_err(|error| XbpsError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(XbpsError::new(
            "not_installed",
            "the installed Void package could not be queried",
        ));
    }
    Ok(output.stdout)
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
    fn package_and_version_names_are_bounded() {
        assert!(valid_name("desk-clock"));
        assert!(valid_name("libfoo++"));
        assert!(!valid_name("Upper/Case"));
        assert!(valid_version("1.2_3"));
        assert!(!valid_version("1.2 3"));
        assert!(valid_arch("noarch"));
        assert!(!valid_arch("amd64"));
    }

    #[test]
    fn pkgver_splits_the_name_and_revision() {
        assert_eq!(split_pkgver("desk-clock-1.2_3"), Some(("desk-clock", "1.2_3")));
        assert_eq!(split_pkgver("base-files-0.146_1"), Some(("base-files", "0.146_1")));
        assert_eq!(split_pkgver("bad"), None);
    }
}
