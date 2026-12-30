//! Debian package inspection and APT source grammar.
//!
//! This module only parses data. It never extracts the payload, executes
//! maintainer scripts or trusts the filename.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use url::Url;

use crate::services::runner::{self, CommandSpec, Program, RunnerAction};

use crate::services::library::sha256_hex;

pub const KIND_APT: &str = "apt";
pub const PROFILE_DEBIAN: &str = "debian";
pub const PROFILE_UBUNTU: &str = "ubuntu";
pub const PROFILE_DEBIAN_SUITE: &str = "trixie";
pub const PROFILE_UBUNTU_SUITE: &str = "noble";
pub const BASE_REFERENCE: &str =
    "docker.io/library/debian@sha256:ab3b3c8c5159eebfca4376430132d53c4d425f869c765ecbe47177a030da575d";
pub const SUPPORTED_ARCHES: &[&str] = &["amd64", "all"];
pub const TRUST_LOCAL: &str = "local_origin";
pub const TRUST_SIGNED_SUITE: &str = "signed_suite";

const MAX_CONTROL_BYTES: u64 = 1024 * 1024;
const MAX_PACKAGE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const AR_MAGIC: &[u8] = b"!<arch>\n";
const MAX_RELEASE_BYTES: usize = 16 * 1024 * 1024;
const MAX_INDEX_BYTES: usize = 512 * 1024 * 1024;
const INRELEASE_BEGIN: &str = "-----BEGIN PGP SIGNED MESSAGE-----";
const SIGNATURE_BEGIN: &str = "-----BEGIN PGP SIGNATURE-----";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AptError {
    pub code: &'static str,
    pub message: String,
}

impl AptError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DebPackage {
    pub package: String,
    pub version: String,
    pub architecture: String,
    pub source: Option<String>,
    pub installed_size: Option<u64>,
    pub depends: Vec<String>,
    pub pre_depends: Vec<String>,
    pub control_member: String,
    pub data_member: String,
    pub sha256: String,
    pub size: u64,
    pub trust: String,
}

impl DebPackage {
    #[must_use]
    pub fn epoch(&self) -> Option<u64> {
        self.version.split_once(':').and_then(|(epoch, _)| epoch.parse().ok())
    }

    #[must_use]
    pub fn upstream_version(&self) -> &str {
        self.version
            .split_once(':')
            .map(|(_, version)| version)
            .unwrap_or(&self.version)
    }

    #[must_use]
    pub fn compatible_with(&self, guest_arch: &str) -> bool {
        self.architecture == "all" || self.architecture == guest_arch
    }
}

pub fn inspect(path: &Path) -> Result<DebPackage, AptError> {
    inspect_inner(path, None)
}

/// Inspect a package whose SHA-256 was already computed while staging.
pub fn inspect_with_sha256(path: &Path, sha256: Option<&str>) -> Result<DebPackage, AptError> {
    inspect_inner(path, sha256)
}

fn inspect_inner(path: &Path, known_sha256: Option<&str>) -> Result<DebPackage, AptError> {
    let metadata = std::fs::metadata(path).map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
    if !metadata.is_file() || metadata.len() > MAX_PACKAGE_BYTES {
        return Err(AptError::new(
            "invalid_size",
            "the package is not a bounded regular file",
        ));
    }
    let mut file = std::fs::File::open(path).map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
    let mut magic = [0_u8; 8];
    file.read_exact(&mut magic)
        .map_err(|_| AptError::new("invalid_ar", "the package is not an ar archive"))?;
    if magic != AR_MAGIC {
        return Err(AptError::new("invalid_ar", "the package is not a Debian ar archive"));
    }
    let mut members = BTreeMap::new();
    loop {
        let mut header = [0_u8; 60];
        match file.read_exact(&mut header) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(_) => return Err(AptError::new("invalid_ar", "the ar member header is truncated")),
        }
        if &header[58..60] != b"`\n" {
            return Err(AptError::new("invalid_ar", "the ar member header is invalid"));
        }
        let name = String::from_utf8_lossy(&header[0..16])
            .trim()
            .trim_end_matches('/')
            .to_owned();
        let size = String::from_utf8_lossy(&header[48..58])
            .trim()
            .parse::<u64>()
            .map_err(|_| AptError::new("invalid_ar", "the ar member size is invalid"))?;
        if size > MAX_PACKAGE_BYTES {
            return Err(AptError::new("invalid_size", "an ar member is too large"));
        }
        let offset = file
            .stream_position()
            .map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
        if name == "debian-binary" {
            let mut bytes = vec![0_u8; size as usize];
            file.read_exact(&mut bytes)
                .map_err(|_| AptError::new("invalid_ar", "debian-binary is truncated"))?;
            if bytes != b"2.0\n" {
                return Err(AptError::new("invalid_ar", "the Debian package format is not 2.0"));
            }
        } else {
            members.insert(name, (offset, size));
        }
        file.seek(SeekFrom::Start(offset + size + (size % 2)))
            .map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
    }
    let control = members
        .iter()
        .find(|(name, _)| name.starts_with("control.tar"))
        .map(|(name, (offset, size))| (name.clone(), *offset, *size))
        .ok_or_else(|| AptError::new("missing_control", "the control member is missing"))?;
    let data = members
        .iter()
        .find(|(name, _)| name.starts_with("data.tar"))
        .map(|(name, (offset, size))| (name.clone(), *offset, *size))
        .ok_or_else(|| AptError::new("missing_data", "the data member is missing"))?;
    if control.2 > MAX_CONTROL_BYTES {
        return Err(AptError::new("invalid_size", "the control member is too large"));
    }
    let mut control_bytes = vec![0_u8; control.2 as usize];
    file.seek(SeekFrom::Start(control.1))
        .and_then(|_| file.read_exact(&mut control_bytes))
        .map_err(|_| AptError::new("unreadable", "the control member is unreadable"))?;
    let control_text = decompress_control(&control_bytes)?;
    let fields = parse_control(&control_text)?;
    let package = required(&fields, "Package", "missing_package")?;
    let version = required(&fields, "Version", "missing_version")?;
    let architecture = required(&fields, "Architecture", "missing_architecture")?;
    if !SUPPORTED_ARCHES.contains(&architecture.as_str()) {
        return Err(AptError::new(
            "incompatible_arch",
            "this package architecture is not supported",
        ));
    }
    validate_version(&version)?;
    let depends = split_depends(fields.get("Depends"));
    let pre_depends = split_depends(fields.get("Pre-Depends"));
    let installed_size = fields.get("Installed-Size").and_then(|value| value.parse().ok());
    let sha256 = match known_sha256.filter(|value| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    }) {
        Some(value) => value.to_owned(),
        None => crate::services::library::sha256_file(path)
            .map_err(|_| AptError::new("unreadable", "the package could not be hashed"))?,
    };
    Ok(DebPackage {
        package,
        version,
        architecture,
        source: fields.get("Source").cloned(),
        installed_size,
        depends,
        pre_depends,
        control_member: control.0,
        data_member: data.0,
        sha256,
        size: metadata.len(),
        trust: TRUST_LOCAL.to_owned(),
    })
}

fn required(fields: &BTreeMap<String, String>, key: &str, code: &'static str) -> Result<String, AptError> {
    fields
        .get(key)
        .filter(|value| !value.trim().is_empty())
        .cloned()
        .ok_or_else(|| AptError::new(code, format!("the control field {key} is missing")))
}

fn validate_version(version: &str) -> Result<(), AptError> {
    if version.len() > 256 || version.chars().any(char::is_control) {
        return Err(AptError::new("invalid_version", "the package version is invalid"));
    }
    let mut parts = version.split(':');
    let first = parts.next().unwrap_or_default();
    if let Some(rest) = parts.next()
        && (first.is_empty() || first.parse::<u64>().is_err() || rest.is_empty() || parts.next().is_some())
    {
        return Err(AptError::new("invalid_version", "the package epoch is invalid"));
    }
    Ok(())
}

fn split_depends(value: Option<&String>) -> Vec<String> {
    value
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .take(256)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_control(text: &str) -> Result<BTreeMap<String, String>, AptError> {
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    let mut last: Option<String> = None;
    for line in text.lines().take(4096) {
        if line.trim().is_empty() {
            break;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(key) = &last
                && let Some(value) = fields.get_mut(key)
            {
                value.push('\n');
                value.push_str(line.trim());
            }
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            return Err(AptError::new("invalid_control", "the control field is malformed"));
        };
        let key = key.trim();
        if key.is_empty() || key.len() > 64 {
            return Err(AptError::new("invalid_control", "the control field name is invalid"));
        }
        let value = value.trim().to_owned();
        fields.insert(key.to_owned(), value);
        last = Some(key.to_owned());
    }
    if fields.is_empty() {
        return Err(AptError::new("invalid_control", "the control stanza is empty"));
    }
    Ok(fields)
}

fn decompress_control(bytes: &[u8]) -> Result<String, AptError> {
    let mut output = Vec::new();
    if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(bytes)
            .take(MAX_CONTROL_BYTES)
            .read_to_end(&mut output)
            .map_err(|_| AptError::new("invalid_control", "the gzip control stream is invalid"))?;
    } else if bytes.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
        xz2::read::XzDecoder::new(bytes)
            .take(MAX_CONTROL_BYTES)
            .read_to_end(&mut output)
            .map_err(|_| AptError::new("invalid_control", "the xz control stream is invalid"))?;
    } else if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        zstd::stream::read::Decoder::new(bytes)
            .map_err(|_| AptError::new("invalid_control", "the zstd control stream is invalid"))?
            .take(MAX_CONTROL_BYTES)
            .read_to_end(&mut output)
            .map_err(|_| AptError::new("invalid_control", "the zstd control stream is invalid"))?;
    } else if bytes.starts_with(b"BZh") {
        bzip2::read::BzDecoder::new(bytes)
            .take(MAX_CONTROL_BYTES)
            .read_to_end(&mut output)
            .map_err(|_| AptError::new("invalid_control", "the bzip2 control stream is invalid"))?;
    } else {
        output.extend_from_slice(bytes);
    }
    let mut archive = tar::Archive::new(output.as_slice());
    let entries = archive
        .entries()
        .map_err(|_| AptError::new("invalid_control", "the control tar is invalid"))?;
    for entry in entries.take(256) {
        let entry = entry.map_err(|_| AptError::new("invalid_control", "the control tar entry is invalid"))?;
        let path = entry
            .path()
            .map_err(|_| AptError::new("invalid_control", "the control path is invalid"))?;
        let name = path.to_string_lossy();
        if name == "control" || name.ends_with("/control") {
            let mut text = String::new();
            entry
                .take(MAX_CONTROL_BYTES)
                .read_to_string(&mut text)
                .map_err(|_| AptError::new("invalid_control", "the control file is invalid UTF-8"))?;
            return Ok(text);
        }
    }
    Err(AptError::new("missing_control", "the control file is missing"))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AptOffer {
    pub package: String,
    pub version: String,
    pub architecture: String,
    pub filename: String,
    pub size: u64,
    pub sha256: String,
    pub depends: Vec<String>,
    pub summary: String,
}

/// Parse a verified Packages index. The caller must establish that the index
/// came from the signed suite before treating these rows as authenticated.
pub fn parse_packages(bytes: &[u8]) -> Result<Vec<AptOffer>, AptError> {
    if bytes.len() > 16 * 1024 * 1024 {
        return Err(AptError::new("index_too_large", "the Packages index is too large"));
    }
    let text =
        std::str::from_utf8(bytes).map_err(|_| AptError::new("invalid_index", "the Packages index is not UTF-8"))?;
    let mut offers = Vec::new();
    for stanza in text.split("\n\n").take(100_000) {
        if stanza.trim().is_empty() {
            continue;
        }
        let fields = parse_control(stanza)?;
        let Some(package) = fields.get("Package").filter(|value| !value.is_empty()) else {
            continue;
        };
        let version = required(&fields, "Version", "invalid_index")?;
        let architecture = required(&fields, "Architecture", "invalid_index")?;
        if !SUPPORTED_ARCHES.contains(&architecture.as_str()) {
            continue;
        }
        validate_version(&version)?;
        let filename = required(&fields, "Filename", "invalid_index")?;
        if !filename.starts_with("pool/") || filename.contains("..") || filename.chars().any(char::is_control) {
            return Err(AptError::new("invalid_index", "the package filename is unsafe"));
        }
        let sha256 = required(&fields, "SHA256", "invalid_index")?;
        if sha256.len() != 64 || !sha256.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(AptError::new("invalid_index", "the package digest is invalid"));
        }
        let size = required(&fields, "Size", "invalid_index")?
            .parse::<u64>()
            .map_err(|_| AptError::new("invalid_index", "the package size is invalid"))?;
        offers.push(AptOffer {
            package: package.clone(),
            version,
            architecture,
            filename,
            size,
            sha256,
            depends: split_depends(fields.get("Depends")),
            summary: fields.get("Description").cloned().unwrap_or_default(),
        });
    }
    Ok(offers)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AptOptions {
    pub suite: String,
    pub components: Vec<String>,
    pub architectures: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AptDefinition {
    pub kind: String,
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub verification: AptVerification,
    pub options: AptOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AptVerification {
    pub scheme: String,
    pub key_id: String,
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedAptSource {
    pub label: String,
    pub enabled: bool,
    pub profile: String,
    pub base_url: String,
    pub suite: String,
    pub components: Vec<String>,
    pub architectures: Vec<String>,
    pub key_id: String,
    pub public_key: String,
    pub fingerprint: String,
    pub endpoint_key: String,
    pub cache_key: String,
    pub config_json: String,
    pub verification_json: String,
    pub deb822: String,
    pub key_path: String,
    pub trust: String,
    pub scheme: String,
}

/// A profile-scoped cache identity: the same URL, suite and components in two
/// profiles never share cached index state.
#[must_use]
pub fn cache_key_for(
    profile: &crate::services::packages::guest::GuestProfile,
    base_url: &str,
    suite: &str,
    components: &[String],
    architectures: &[String],
) -> String {
    sha256_hex(
        format!(
            "apt-cache-v1\0{}\0{}\0{base_url}\0{suite}\0{}\0{}",
            profile.family,
            profile_digest_for(profile),
            components.join(","),
            architectures.join(",")
        )
        .as_bytes(),
    )
}

pub fn normalize(definition: &AptDefinition) -> Result<NormalizedAptSource, AptError> {
    if definition.kind != KIND_APT {
        return Err(AptError::new(
            "unsupported_source",
            "only APT sources are supported here",
        ));
    }
    let profile = profile_for(&definition.profile).ok_or_else(|| {
        AptError::new(
            "unsupported_source",
            "only the pinned Debian and Ubuntu apt profiles are supported here",
        )
    })?;
    let label = definition.label.trim();
    if label.is_empty() || label.len() > 96 || label.chars().any(char::is_control) {
        return Err(AptError::new("invalid_label", "the source label is invalid"));
    }
    let url =
        Url::parse(&definition.base_url).map_err(|_| AptError::new("invalid_url", "the repository URL is invalid"))?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(AptError::new(
            "invalid_url",
            "the repository URL must be a clean HTTPS URL",
        ));
    }
    let suite = definition.options.suite.trim();
    if suite.is_empty() || suite.len() > 64 || suite.contains('/') || suite.chars().any(char::is_control) {
        return Err(AptError::new("invalid_suite", "the Debian suite is invalid"));
    }
    if suite != suite_for(profile) {
        return Err(AptError::new(
            "wrong_suite",
            format!(
                "the pinned {} release uses suite {}",
                profile.family,
                suite_for(profile)
            ),
        ));
    }
    let mut components = definition.options.components.clone();
    components.sort();
    components.dedup();
    if components.is_empty()
        || components.len() > 16
        || components
            .iter()
            .any(|component| component.is_empty() || component.contains('/') || component.chars().any(char::is_control))
    {
        return Err(AptError::new("invalid_components", "the Debian components are invalid"));
    }
    let mut architectures = definition.options.architectures.clone();
    architectures.sort();
    architectures.dedup();
    if architectures.is_empty()
        || architectures.len() > 4
        || architectures
            .iter()
            .any(|arch| !matches!(arch.as_str(), "amd64" | "all"))
    {
        return Err(AptError::new(
            "invalid_architectures",
            "the Debian architectures are invalid",
        ));
    }
    let key_id = definition.verification.key_id.trim().to_owned();
    match definition.verification.scheme.as_str() {
        "profile" if profile.native_key_ids.iter().any(|known| known == &key_id) => {}
        "pinned" if !key_id.is_empty() => {}
        _ => {
            return Err(AptError::new(
                "unsupported_verification",
                format!("use the {} archive key or an explicitly pinned key", profile.family),
            ));
        }
    }
    if key_id.is_empty()
        || key_id.len() > 64
        || !key_id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(AptError::new("invalid_key", "the signing key id is invalid"));
    }
    let public_key = definition.verification.public_key.trim();
    if public_key.is_empty() || public_key.len() > 1024 * 1024 {
        return Err(AptError::new("invalid_key", "the signing key is missing or too large"));
    }
    let fingerprint = sha256_hex(public_key.as_bytes());
    let trust = if definition.verification.scheme == "profile" {
        "profile"
    } else {
        "pinned"
    };
    let base_url = if definition.base_url.ends_with('/') {
        definition.base_url.clone()
    } else {
        format!("{}/", definition.base_url)
    };
    let profile_token = definition.profile.clone();
    let endpoint_key = sha256_hex(
        format!(
            "source-v1\0{KIND_APT}\0{profile_token}\0{base_url}\0{suite}\0{}\0{}",
            components.join(","),
            architectures.join(",")
        )
        .as_bytes(),
    );
    let cache_key = cache_key_for(profile, &base_url, suite, &components, &architectures);
    let config_json = serde_json::to_string(&serde_json::json!({
        "schema": 1,
        "profile": profile_token,
        "base_url": base_url,
        "options": {
            "suite": suite,
            "components": components,
            "architectures": architectures,
        }
    }))
    .map_err(|error| AptError::new("invalid_definition", error.to_string()))?;
    let verification_json = serde_json::to_string(&serde_json::json!({
        "scheme": definition.verification.scheme,
        "key_id": key_id,
        "public_key": public_key,
        "fingerprint": fingerprint,
    }))
    .map_err(|error| AptError::new("invalid_definition", error.to_string()))?;
    let deb822 = format!(
        "Types: deb\nURIs: {base_url}\nSuites: {suite}\nComponents: {}\nArchitectures: {}\nSigned-By: /home/ubuntu/aio/keyrings/{key_id}.asc\n",
        components.join(" "),
        architectures.join(" ")
    );
    Ok(NormalizedAptSource {
        label: label.to_owned(),
        enabled: definition.enabled,
        profile: profile_token,
        base_url,
        suite: suite.to_owned(),
        components,
        architectures,
        key_id: key_id.clone(),
        public_key: public_key.to_owned(),
        fingerprint,
        endpoint_key,
        cache_key,
        config_json,
        verification_json,
        deb822,
        key_path: format!("/home/ubuntu/aio/keyrings/{key_id}.asc"),
        trust: trust.to_owned(),
        scheme: definition.verification.scheme.clone(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DebPayload {
    pub files: Vec<String>,
    pub desktop_entry: Option<String>,
    pub display_name: Option<String>,
    pub entry_command: Option<Vec<String>>,
}

/// Read the data member's tar headers without writing any file. The desktop
/// entry text is bounded; no maintainer script is read or run.
pub fn inspect_payload(path: &Path) -> Result<DebPayload, AptError> {
    inspect_payload_for(path, "")
}

pub fn inspect_payload_for(path: &Path, package: &str) -> Result<DebPayload, AptError> {
    let metadata = std::fs::metadata(path).map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
    if !metadata.is_file() || metadata.len() > MAX_PACKAGE_BYTES {
        return Err(AptError::new(
            "invalid_size",
            "the package is not a bounded regular file",
        ));
    }
    let mut file = std::fs::File::open(path).map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
    let mut magic = [0_u8; 8];
    file.read_exact(&mut magic)
        .map_err(|_| AptError::new("invalid_ar", "the package is not an ar archive"))?;
    if magic != AR_MAGIC {
        return Err(AptError::new("invalid_ar", "the package is not a Debian ar archive"));
    }
    let mut data: Option<(u64, u64)> = None;
    loop {
        let mut header = [0_u8; 60];
        match file.read_exact(&mut header) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(_) => return Err(AptError::new("invalid_ar", "the ar member header is truncated")),
        }
        if &header[58..60] != b"`\n" {
            return Err(AptError::new("invalid_ar", "the ar member header is invalid"));
        }
        let name = String::from_utf8_lossy(&header[0..16])
            .trim()
            .trim_end_matches('/')
            .to_owned();
        let size = String::from_utf8_lossy(&header[48..58])
            .trim()
            .parse::<u64>()
            .map_err(|_| AptError::new("invalid_ar", "the ar member size is invalid"))?;
        if size > MAX_PACKAGE_BYTES {
            return Err(AptError::new("invalid_size", "an ar member is too large"));
        }
        let offset = file
            .stream_position()
            .map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
        if name.starts_with("data.tar") {
            data = Some((offset, size));
        }
        file.seek(SeekFrom::Start(offset + size + (size % 2)))
            .map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
    }
    let (offset, size) = data.ok_or_else(|| AptError::new("missing_data", "the data member is missing"))?;
    let mut file = std::fs::File::open(path).map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
    let mut peek = [0_u8; 6];
    let read = file
        .read(&mut peek)
        .map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|_| AptError::new("unreadable", "the package is unreadable"))?;
    let member = file.take(size);
    let reader: Box<dyn Read> = if read >= 2 && peek[..2] == [0x1f, 0x8b] {
        Box::new(flate2::read::GzDecoder::new(member))
    } else if read >= 6 && peek == [0xfd, b'7', b'z', b'X', b'Z', 0x00] {
        Box::new(xz2::read::XzDecoder::new(member))
    } else if read >= 4 && peek[..4] == [0x28, 0xb5, 0x2f, 0xfd] {
        Box::new(
            zstd::stream::read::Decoder::new(member)
                .map_err(|_| AptError::new("invalid_data", "the zstd data stream is invalid"))?,
        )
    } else if read >= 3 && &peek[..3] == b"BZh" {
        Box::new(bzip2::read::BzDecoder::new(member))
    } else {
        Box::new(member)
    };
    let mut archive = tar::Archive::new(reader);
    let entries = archive
        .entries()
        .map_err(|_| AptError::new("invalid_data", "the data tar is invalid"))?;
    let mut files = Vec::new();
    let mut desktop_entries: Vec<crate::services::packages::desktop::DesktopFile> = Vec::new();
    for entry in entries.take(20_000) {
        let mut entry = entry.map_err(|_| AptError::new("invalid_data", "the data tar entry is invalid"))?;
        let path = entry
            .path()
            .map_err(|_| AptError::new("invalid_data", "the data path is invalid"))?
            .to_string_lossy()
            .trim_start_matches("./")
            .to_owned();
        if entry.header().entry_type().is_file() {
            files.push(path.clone());
        }
        if path.ends_with(".desktop") && desktop_entries.len() < 64 {
            let mut text = String::new();
            entry
                .by_ref()
                .take(64 * 1024)
                .read_to_string(&mut text)
                .map_err(|_| AptError::new("invalid_data", "the desktop entry is invalid"))?;
            let full = format!("/{path}");
            if let Some(parsed) = crate::services::packages::desktop::parse(&full, &text) {
                desktop_entries.push(parsed);
            }
        }
    }
    let chosen = crate::services::packages::desktop::choose(desktop_entries, package);
    let (desktop_entry, display_name, entry_command) = match chosen {
        Some(entry) => (Some(entry.path), entry.name, Some(entry.command)),
        None => (None, None, None),
    };
    Ok(DebPayload {
        files,
        desktop_entry,
        display_name,
        entry_command,
    })
}

pub type SourceDefinition = AptDefinition;

/// The pinned APT profiles in stable order: Debian first, Ubuntu second.
#[must_use]
pub fn profiles() -> [&'static crate::services::packages::guest::GuestProfile; 2] {
    crate::services::packages::guest::apt_profiles()
}

/// Resolve one source profile token (`debian` or `ubuntu`) to its pinned profile.
#[must_use]
pub fn profile_for(family: &str) -> Option<&'static crate::services::packages::guest::GuestProfile> {
    crate::services::packages::guest::apt_profile(family)
}

#[must_use]
pub fn profile() -> &'static crate::services::packages::guest::GuestProfile {
    profiles()[0]
}

#[must_use]
pub fn profile_digest() -> String {
    crate::services::packages::guest::profile_digest_for(profile())
}

#[must_use]
pub fn profile_digest_for(profile: &crate::services::packages::guest::GuestProfile) -> String {
    crate::services::packages::guest::profile_digest_for(profile)
}

#[must_use]
pub fn suite_for(profile: &crate::services::packages::guest::GuestProfile) -> &str {
    profile.apt_suite.as_deref().unwrap_or_default()
}

/// The explicit target this build can plan for one profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DebianTarget {
    pub id: String,
    pub family: String,
    pub release: String,
    pub suite: String,
    pub guest_arch: String,
    pub profile: String,
    pub profile_digest: String,
    pub base_reference: String,
    pub base_sha256: String,
    pub test_image_reference: String,
    pub test_image_digest: String,
    pub components: Vec<String>,
    pub architectures: Vec<String>,
}

impl DebianTarget {
    /// A target identity that changes when the profile manifest changes, so a
    /// reviewed plan and a user's target choice cannot outlive the profile.
    #[must_use]
    pub fn revision(&self) -> String {
        format!("{}@sha256:{}", self.id, self.profile_digest)
    }
}

#[must_use]
pub fn target_from_parts(
    profile: &crate::services::packages::guest::GuestProfile,
    suite: &str,
    components: &[String],
    architectures: &[String],
) -> DebianTarget {
    DebianTarget {
        id: target_id_for(profile),
        family: profile.family.clone(),
        release: profile.release.clone(),
        suite: suite.to_owned(),
        guest_arch: profile.guest_arch.clone(),
        profile: profile.id.clone(),
        profile_digest: profile_digest_for(profile),
        base_reference: profile.base_reference.clone(),
        base_sha256: profile.base_sha256.clone(),
        test_image_reference: profile.test_image_reference.clone(),
        test_image_digest: profile.verified_test_image_digest.clone(),
        components: components.to_vec(),
        architectures: architectures.to_vec(),
    }
}

#[must_use]
pub fn target_for(
    profile: &crate::services::packages::guest::GuestProfile,
    source: &NormalizedAptSource,
) -> DebianTarget {
    target_from_parts(profile, &source.suite, &source.components, &source.architectures)
}

#[must_use]
pub fn target(source: &NormalizedAptSource) -> DebianTarget {
    target_for(profile_for(&source.profile).unwrap_or_else(profile), source)
}

#[must_use]
pub fn target_id_for(profile: &crate::services::packages::guest::GuestProfile) -> String {
    format!("{}:{}:{}", profile.family, suite_for(profile), profile.guest_arch)
}

#[must_use]
pub fn target_id() -> String {
    target_id_for(profile())
}

#[must_use]
pub fn profile_trusts(fingerprint: &str) -> bool {
    profile_trusts_for(profile(), fingerprint)
}

#[must_use]
pub fn profile_trusts_for(profile: &crate::services::packages::guest::GuestProfile, fingerprint: &str) -> bool {
    profile
        .native_key_fingerprints
        .iter()
        .any(|known| known.eq_ignore_ascii_case(fingerprint))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseFile {
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedRelease {
    pub suite: String,
    pub codename: String,
    pub architectures: Vec<String>,
    pub components: Vec<String>,
    pub date: i64,
    pub valid_until: Option<i64>,
    pub files: BTreeMap<String, ReleaseFile>,
}

/// Decode an ASCII-armored OpenPGP public key block without invoking a tool.
pub fn dearmor_public_key(armored: &str) -> Result<Vec<u8>, AptError> {
    crate::services::packages::openpgp::dearmor_public_key(armored)
        .map_err(|message| AptError::new("invalid_key", message))
}

/// Verify one clearsigned `InRelease` with a pinned profile's trusted keys and
/// return the signed release metadata.
pub async fn verify_inrelease(
    profile: &crate::services::packages::guest::GuestProfile,
    public_key: &str,
    bytes: &[u8],
    scratch: &Path,
) -> Result<VerifiedRelease, AptError> {
    verify_inrelease_trusted(public_key, bytes, scratch, &profile.native_key_fingerprints).await
}

/// The same verification with an explicit trust list, for the local fixture.
pub async fn verify_inrelease_trusted(
    public_key: &str,
    bytes: &[u8],
    scratch: &Path,
    trusted: &[String],
) -> Result<VerifiedRelease, AptError> {
    verify_inrelease_optional(public_key, bytes, scratch, Some(trusted)).await
}

pub async fn verify_inrelease_pinned(
    public_key: &str,
    bytes: &[u8],
    scratch: &Path,
) -> Result<VerifiedRelease, AptError> {
    verify_inrelease_optional(public_key, bytes, scratch, None).await
}

async fn verify_inrelease_optional(
    public_key: &str,
    bytes: &[u8],
    scratch: &Path,
    trusted: Option<&[String]>,
) -> Result<VerifiedRelease, AptError> {
    if bytes.len() > MAX_RELEASE_BYTES {
        return Err(AptError::new("invalid_release", "the InRelease file is too large"));
    }
    let text =
        std::str::from_utf8(bytes).map_err(|_| AptError::new("invalid_release", "the InRelease file is not UTF-8"))?;
    if !text.starts_with(INRELEASE_BEGIN) || !text.contains(SIGNATURE_BEGIN) {
        return Err(AptError::new(
            "invalid_release",
            "the InRelease file is not clearsigned",
        ));
    }
    let key = dearmor_public_key(public_key)?;
    std::fs::create_dir_all(scratch).map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    let keyring = scratch.join("debian-archive.gpg");
    let signed = scratch.join("InRelease");
    std::fs::write(&keyring, key).map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    std::fs::write(&signed, bytes).map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    let mut spec = CommandSpec::new(RunnerAction::Inspect, Program::Gpgv)
        .args([
            "--keyring".to_owned(),
            keyring.display().to_string(),
            "--status-fd".to_owned(),
            "1".to_owned(),
            signed.display().to_string(),
        ])
        .timeout(Duration::from_secs(30));
    spec = spec.env(
        "PATH",
        std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned()),
    );
    let output = runner::run(&spec)
        .await
        .map_err(|_| AptError::new("signature_invalid", "the signature tool could not run"))?;
    let _ = std::fs::remove_file(&signed);
    if output.code != Some(0) {
        return Err(AptError::new("signature_invalid", "the release signature is not valid"));
    }
    let fingerprint = output
        .stdout
        .lines()
        .find_map(|line| {
            line.strip_prefix("[GNUPG:] VALIDSIG ")
                .and_then(|rest| rest.split_whitespace().next())
        })
        .ok_or_else(|| AptError::new("signature_invalid", "the signature has no valid fingerprint"))?;
    if let Some(trusted) = trusted
        && !trusted.iter().any(|known| known.eq_ignore_ascii_case(fingerprint))
    {
        return Err(AptError::new(
            "untrusted_key",
            "the release is signed by a key outside the pinned profile",
        ));
    }
    let signed_text = text
        .find("\n\n")
        .map(|offset| &text[offset + 2..])
        .and_then(|rest| rest.split(SIGNATURE_BEGIN).next())
        .ok_or_else(|| AptError::new("invalid_release", "the signed body is missing"))?;
    parse_release(signed_text)
}

pub fn parse_release(text: &str) -> Result<VerifiedRelease, AptError> {
    let fields = parse_control(text)?;
    let suite = required(&fields, "Suite", "invalid_release")?;
    let codename = required(&fields, "Codename", "invalid_release")?;
    let date = required(&fields, "Date", "invalid_release")?;
    let date = parse_http_date(&date).ok_or_else(|| AptError::new("invalid_release", "the release date is invalid"))?;
    let valid_until = fields
        .get("Valid-Until")
        .map(|value| {
            parse_http_date(value).ok_or_else(|| AptError::new("invalid_release", "the Valid-Until date is invalid"))
        })
        .transpose()?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    if date > now + 60 * 60 {
        return Err(AptError::new(
            "release_not_yet_valid",
            "the release date is in the future",
        ));
    }
    if let Some(valid_until) = valid_until
        && valid_until < now
    {
        return Err(AptError::new(
            "release_expired",
            "the release validity window has ended",
        ));
    }
    let architectures = fields
        .get("Architectures")
        .map(|value| value.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();
    let components = fields
        .get("Components")
        .map(|value| value.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();
    let mut files = BTreeMap::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(hash), Some(size), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        if hash.len() != 64 || !hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(size) = size.parse::<u64>() else {
            continue;
        };
        files.insert(
            path.to_owned(),
            ReleaseFile {
                sha256: hash.to_owned(),
                size,
            },
        );
    }
    Ok(VerifiedRelease {
        suite,
        codename,
        architectures,
        components,
        date,
        valid_until,
        files,
    })
}

/// Check that a signed release describes the requested suite and architecture.
pub fn verify_release_scope(release: &VerifiedRelease, source: &NormalizedAptSource) -> Result<(), AptError> {
    let profile = profile_for(&source.profile)
        .ok_or_else(|| AptError::new("unsupported_source", "the APT profile is no longer pinned"))?;
    if release.codename != source.suite || release.codename != suite_for(profile) {
        return Err(AptError::new(
            "wrong_suite",
            "the signed release codename does not match the pinned suite",
        ));
    }
    if !release.architectures.is_empty()
        && !source
            .architectures
            .iter()
            .any(|arch| release.architectures.contains(arch))
    {
        return Err(AptError::new(
            "incompatible_arch",
            "the signed release does not publish the requested architecture",
        ));
    }
    if !release.components.is_empty()
        && !source
            .components
            .iter()
            .all(|component| release.components.contains(component))
    {
        return Err(AptError::new(
            "wrong_component",
            "the signed release does not publish the requested component",
        ));
    }
    Ok(())
}

pub fn index_path(component: &str, arch: &str, compression: &str) -> String {
    format!("{component}/binary-{arch}/Packages{compression}")
}

/// Verify one Packages index against the signed release hash table.
pub fn verify_index(release: &VerifiedRelease, path: &str, bytes: &[u8]) -> Result<(), AptError> {
    if bytes.len() > MAX_INDEX_BYTES {
        return Err(AptError::new("index_too_large", "the Packages index is too large"));
    }
    let expected = release
        .files
        .get(path)
        .ok_or_else(|| AptError::new("missing_index", "the signed release does not list this index"))?;
    let digest = crate::services::library::sha256_hex(bytes);
    if !digest.eq_ignore_ascii_case(&expected.sha256) || bytes.len() as u64 != expected.size {
        return Err(AptError::new(
            "index_digest",
            "the Packages index does not match the signed release",
        ));
    }
    Ok(())
}

/// Verify a downloaded artifact against the offers parsed from a verified index.
pub fn verify_artifact(offer: &AptOffer, bytes: &[u8]) -> Result<(), AptError> {
    if bytes.len() as u64 != offer.size {
        return Err(AptError::new(
            "artifact_size",
            "the artifact size does not match the index",
        ));
    }
    let digest = crate::services::library::sha256_hex(bytes);
    if !digest.eq_ignore_ascii_case(&offer.sha256) {
        return Err(AptError::new(
            "artifact_digest",
            "the artifact digest does not match the index",
        ));
    }
    Ok(())
}

/// Fetch and verify the full signed chain for a source's configured scope.
pub async fn sync_offers_parts(
    family: &str,
    base_url: &str,
    suite: &str,
    components: &[String],
    architectures: &[String],
    public_key: &str,
    scheme: &str,
) -> Result<Vec<AptOffer>, AptError> {
    let profile = profile_for(family)
        .ok_or_else(|| AptError::new("unsupported_source", "the APT profile is no longer pinned"))?;
    let cache_key = cache_key_for(profile, base_url, suite, components, architectures);
    let scratch = scratch_dir().join(format!("sync-{}", &cache_key[..16]));
    std::fs::create_dir_all(&scratch).map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    let result = async {
        let inrelease = fetch_bytes(&format!("{base_url}dists/{suite}/InRelease")).await?;
        let release = if scheme == "pinned" {
            verify_inrelease_pinned(public_key, &inrelease, &scratch).await?
        } else {
            verify_inrelease(profile, public_key, &inrelease, &scratch).await?
        };
        if release.codename != suite || release.codename != suite_for(profile) {
            return Err(AptError::new(
                "wrong_suite",
                "the signed release is not the pinned suite",
            ));
        }
        if !release.architectures.is_empty() && !architectures.iter().any(|arch| release.architectures.contains(arch)) {
            return Err(AptError::new(
                "incompatible_arch",
                "the release does not publish the requested architecture",
            ));
        }
        if !release.components.is_empty()
            && !components
                .iter()
                .all(|component| release.components.contains(component))
        {
            return Err(AptError::new(
                "wrong_component",
                "the release does not publish the requested component",
            ));
        }
        let mut offers = Vec::new();
        for component in components {
            for arch in architectures {
                let path = if release.files.contains_key(&index_path(component, arch, ".gz")) {
                    index_path(component, arch, ".gz")
                } else {
                    let plain = index_path(component, arch, "");
                    if release.files.contains_key(&plain) {
                        plain
                    } else {
                        return Err(AptError::new(
                            "missing_index",
                            "the signed release has no Packages index for this component and architecture",
                        ));
                    }
                };
                let bytes = fetch_bytes(&format!("{base_url}dists/{suite}/{path}")).await?;
                verify_index(&release, &path, &bytes)?;
                let decoded = decompress_index(&bytes)?;
                offers.extend(parse_packages(&decoded)?);
            }
        }
        Ok(offers)
    }
    .await;
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

/// Fetch and verify just the signed suite for a source change.
pub async fn verify_source(
    family: &str,
    base_url: &str,
    suite: &str,
    components: &[String],
    architectures: &[String],
    public_key: &str,
    scheme: &str,
) -> Result<VerifiedRelease, AptError> {
    let profile = profile_for(family)
        .ok_or_else(|| AptError::new("unsupported_source", "the APT profile is no longer pinned"))?;
    let cache_key = cache_key_for(profile, base_url, suite, components, architectures);
    let scratch = scratch_dir().join(format!("verify-{}", &cache_key[..16]));
    let inrelease = fetch_bytes(&format!("{base_url}dists/{suite}/InRelease")).await?;
    let release = if scheme == "pinned" {
        verify_inrelease_pinned(public_key, &inrelease, &scratch).await?
    } else {
        verify_inrelease(profile, public_key, &inrelease, &scratch).await?
    };
    let _ = std::fs::remove_dir_all(&scratch);
    if release.codename != suite || release.codename != suite_for(profile) {
        return Err(AptError::new(
            "wrong_suite",
            "the signed release codename does not match the pinned suite",
        ));
    }
    if !release.architectures.is_empty() && !architectures.iter().any(|arch| release.architectures.contains(arch)) {
        return Err(AptError::new(
            "incompatible_arch",
            "the signed release does not publish the requested architecture",
        ));
    }
    if !release.components.is_empty()
        && !components
            .iter()
            .all(|component| release.components.contains(component))
    {
        return Err(AptError::new(
            "wrong_component",
            "the signed release does not publish the requested component",
        ));
    }
    Ok(release)
}

/// Fetch a signed Debian suite and its Packages indices, then return typed
/// offers bound to the verified release.
pub async fn sync_offers(source: &NormalizedAptSource, scratch: &Path) -> Result<Vec<AptOffer>, AptError> {
    std::fs::create_dir_all(scratch).map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    let profile = profile_for(&source.profile)
        .ok_or_else(|| AptError::new("unsupported_source", "the APT profile is no longer pinned"))?;
    let inrelease = fetch_bytes(&format!("{}dists/{}/InRelease", source.base_url, source.suite)).await?;
    let release = verify_inrelease(profile, &source.public_key, &inrelease, scratch).await?;
    verify_release_scope(&release, source)?;
    let mut offers = Vec::new();
    for component in &source.components {
        for arch in &source.architectures {
            let path = index_path(component, arch, ".gz");
            let path = if release.files.contains_key(&path) {
                path
            } else {
                let plain = index_path(component, arch, "");
                if release.files.contains_key(&plain) {
                    plain
                } else {
                    return Err(AptError::new(
                        "missing_index",
                        "the signed release has no Packages index for this component and architecture",
                    ));
                }
            };
            let bytes = fetch_bytes(&format!("{}dists/{}/{}", source.base_url, source.suite, path)).await?;
            verify_index(&release, &path, &bytes)?;
            let decoded = decompress_index(&bytes)?;
            offers.extend(parse_packages(&decoded)?);
        }
    }
    Ok(offers)
}

async fn fetch_bytes(url: &str) -> Result<Vec<u8>, AptError> {
    let parsed = Url::parse(url).map_err(|_| AptError::new("invalid_url", "the source URL is invalid"))?;
    if parsed.scheme() != "https" {
        return Err(AptError::new("invalid_url", "the source URL must be HTTPS"));
    }
    let response = laravel::http::client::get(url)
        .timeout(laravel::time::ToSpan::seconds(15))
        .await
        .map_err(|error| {
            AptError::new(
                "unreachable",
                format!("the source could not be reached: {url} ({error})"),
            )
        })?;
    if !response.successful() {
        return Err(AptError::new(
            "unreachable",
            format!("the source returned HTTP {} for {url}", response.status()),
        ));
    }
    Ok(response.bytes().to_vec())
}

fn decompress_index(bytes: &[u8]) -> Result<Vec<u8>, AptError> {
    let mut output = Vec::new();
    if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(bytes)
            .take(MAX_INDEX_BYTES as u64)
            .read_to_end(&mut output)
            .map_err(|_| AptError::new("invalid_index", "the gzip index is invalid"))?;
    } else if bytes.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
        xz2::read::XzDecoder::new(bytes)
            .take(MAX_INDEX_BYTES as u64)
            .read_to_end(&mut output)
            .map_err(|_| AptError::new("invalid_index", "the xz index is invalid"))?;
    } else if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        zstd::stream::read::Decoder::new(bytes)
            .map_err(|_| AptError::new("invalid_index", "the zstd index is invalid"))?
            .take(MAX_INDEX_BYTES as u64)
            .read_to_end(&mut output)
            .map_err(|_| AptError::new("invalid_index", "the zstd index is invalid"))?;
    } else {
        output.extend_from_slice(bytes);
    }
    Ok(output)
}

fn parse_http_date(value: &str) -> Option<i64> {
    // The Release format uses RFC 2822 dates with an explicit UTC/GMT zone.
    let mut parts = value.split_whitespace();
    let _weekday = parts.next()?;
    let day = parts.next()?.trim_end_matches(',').parse::<i64>().ok()?;
    let month = match parts.next()? {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let year = parts.next()?.parse::<i64>().ok()?;
    let mut clock = parts.next()?.split(':');
    let hour = clock.next()?.parse::<i64>().ok()?;
    let minute = clock.next()?.parse::<i64>().ok()?;
    let second = clock.next()?.parse::<i64>().ok()?;
    if !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let shifted = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// A parsed native `apt-get --simulate` transaction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolverPlan {
    pub install: Vec<String>,
    pub remove: Vec<String>,
    pub upgrade: Vec<String>,
}

impl ResolverPlan {
    #[must_use]
    pub fn approved(&self, approved: &[String]) -> bool {
        self.remove.is_empty() && self.install.iter().all(|item| approved.contains(item))
    }
}

pub fn parse_simulation(stdout: &str) -> ResolverPlan {
    let mut plan = ResolverPlan::default();
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("Inst ") {
            if let Some(name) = rest.split_whitespace().next() {
                plan.install.push(name.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("Remv ") {
            if let Some(name) = rest.split_whitespace().next() {
                plan.remove.push(name.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("Conf ") {
            let _ = rest;
        }
    }
    plan.install.sort();
    plan.install.dedup();
    plan.remove.sort();
    plan.remove.dedup();
    plan
}

/// Parse `dpkg-query -W` output into a comparison identity.
pub fn parse_installed(stdout: &str) -> Result<DebPackage, AptError> {
    let mut parts = stdout.trim().split('|');
    let package = parts.next().unwrap_or_default();
    let version = parts.next().unwrap_or_default();
    let architecture = parts.next().unwrap_or_default();
    let status = parts.next().unwrap_or_default();
    if package.is_empty() || version.is_empty() || architecture.is_empty() || !status.contains("installed") {
        return Err(AptError::new("not_installed", "the package is not installed"));
    }
    Ok(DebPackage {
        package: package.to_owned(),
        version: version.to_owned(),
        architecture: architecture.to_owned(),
        source: None,
        installed_size: None,
        depends: Vec::new(),
        pre_depends: Vec::new(),
        control_member: String::new(),
        data_member: String::new(),
        sha256: String::new(),
        size: 0,
        trust: TRUST_LOCAL.to_owned(),
    })
}

/// Parse a desktop entry's `Exec=` field from a package-owned file.
pub fn parse_desktop_entry(text: &str) -> Option<Vec<String>> {
    text.lines()
        .find_map(|line| line.strip_prefix("Exec="))
        .and_then(crate::services::packages::desktop::parse_exec)
}

/// Ordinary scratch directory for release verification.
#[must_use]
pub fn scratch_dir() -> PathBuf {
    std::env::temp_dir().join(format!("aio-apt-{}", std::process::id()))
}

pub const GUEST_SCRATCH: &str = "/home/ubuntu/aio";

fn valid_package_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '+' | '-' | '.'))
}

fn apt_options() -> Vec<String> {
    [
        "-o",
        "Dir::Etc::sourcelist=/home/ubuntu/aio/empty.list",
        "-o",
        "Dir::Etc::sourceparts=/home/ubuntu/aio/sources",
        "-o",
        "APT::Get::List-Cleanup=0",
        "-o",
        "Dir::State::Lists=/home/ubuntu/aio/lists",
        "-o",
        "Dir::Cache=/home/ubuntu/aio/cache",
        "-o",
        "Dir::State::Lists=/home/ubuntu/aio/lists",
        "-o",
        "Acquire::AllowInsecureRepositories=false",
        "-o",
        "APT::Get::AllowUnauthenticated=false",
        "-o",
        "Acquire::https::CaInfo=/home/ubuntu/aio/ca-certificates.crt",
        "-o",
        "Dir::Etc::preferences=/home/ubuntu/aio/preferences",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// Ubuntu 24.04 lets this incomplete stand-in satisfy `libasound2`, and APT picks
/// it over the real library. Apps then stop with missing ALSA symbols.
const PREFERENCES: &str = "Package: liboss4-salsa-asound2\nPin: version *\nPin-Priority: -1\n";

const HOST_CERTIFICATES: [&str; 2] = ["/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt"];

/// The pinned base images contain no certificate authorities, so HTTPS sources
/// are checked against the host's list.
fn copy_host_certificates(scratch: &Path) -> Result<(), AptError> {
    let bundle = HOST_CERTIFICATES
        .iter()
        .find(|path| Path::new(path).is_file())
        .ok_or_else(|| {
            AptError::new(
                "certificates_missing",
                "this computer has no list of trusted HTTPS certificates",
            )
        })?;
    place_certificates(Path::new(bundle), scratch)
}

/// Planning and installing both do this. The host file is read-only on some
/// distributions, so its permissions must not be copied.
fn place_certificates(bundle: &Path, scratch: &Path) -> Result<(), AptError> {
    std::fs::read(bundle)
        .and_then(|content| std::fs::write(scratch.join("ca-certificates.crt"), content))
        .map_err(|error| AptError::new("storage_failed", error.to_string()))
}

/// Write the scoped deb822 source, its key and private APT state for one guest.
pub fn prepare_scratch(scratch: &Path, deb822: &str, public_key: &str, key_id: &str) -> Result<(), AptError> {
    if key_id.is_empty()
        || key_id.len() > 64
        || !key_id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(AptError::new("invalid_key", "the signing key id is invalid"));
    }
    for path in ["keyrings", "sources", "lists/partial", "cache/archives/partial"] {
        std::fs::create_dir_all(scratch.join(path))
            .map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    }
    copy_host_certificates(scratch)?;
    std::fs::write(scratch.join("keyrings").join(format!("{key_id}.asc")), public_key)
        .map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    std::fs::write(scratch.join("sources/aio.sources"), deb822)
        .map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    std::fs::write(scratch.join("preferences"), PREFERENCES)
        .map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    std::fs::write(scratch.join("empty.list"), b"")
        .map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    Ok(())
}

fn entry_args(program: &str, args: &[String]) -> Vec<String> {
    let mut command = vec![program.to_owned()];
    command.extend(args.iter().cloned());
    command
}

async fn update_and_simulate(container: &str, request: &str, update: bool) -> Result<ResolverPlan, AptError> {
    if update {
        let output = crate::services::packages::guest::exec_container(
            container,
            entry_args(
                "/usr/bin/apt-get",
                &apt_options()
                    .into_iter()
                    // Without this APT reports success after a failed download.
                    .chain(["-o", "APT::Update::Error-Mode=any", "-q", "update"].map(str::to_owned))
                    .collect::<Vec<_>>(),
            ),
            Duration::from_secs(240),
        )
        .await
        .map_err(|error| AptError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(AptError::new(
                "update_failed",
                format!("the scoped APT update failed: {}", tail(&output.stderr)),
            ));
        }
    }
    let mut args = apt_options();
    args.extend(["-s".to_owned(), "install".to_owned(), request.to_owned()]);
    let output = crate::services::packages::guest::exec_container(
        container,
        entry_args("/usr/bin/apt-get", &args),
        Duration::from_secs(180),
    )
    .await
    .map_err(|error| AptError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(AptError::new(
            "resolve_failed",
            format!("the APT resolver rejected the request: {}", tail(&output.stderr)),
        ));
    }
    Ok(parse_simulation(&output.stdout))
}

fn tail(text: &str) -> String {
    let trimmed = text.trim();
    let start = trimmed.len().saturating_sub(240);
    trimmed[start..].replace(char::is_control, " ")
}

/// Resolve and install one exact Debian repository version into a labeled
/// transient container, then publish the derived image.
pub struct AptInstallRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub package: &'a str,
    pub version: &'a str,
    pub approved: &'a [String],
}

pub async fn install_exact(
    request: &AptInstallRequest<'_>,
) -> Result<(ResolverPlan, crate::services::packages::guest::GuestImage), AptError> {
    let AptInstallRequest {
        profile,
        image_id,
        operation_key,
        installation_key,
        mounts,
        package,
        version,
        approved,
    } = *request;
    if !valid_package_name(package) {
        return Err(AptError::new("invalid_package", "the package name is invalid"));
    }
    validate_version(version)?;
    let container =
        crate::services::packages::guest::create_installer(profile, image_id, operation_key, installation_key, mounts)
            .await
            .map_err(|error| AptError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| AptError::new(error.code, error.message))?;
        let plan = update_and_simulate(&container, &format!("{package}={version}"), true).await?;
        if !plan.approved(approved) {
            return Err(AptError::new(
                "unapproved_transaction",
                "the resolver requested changes outside the approved set",
            ));
        }
        let mut args = apt_options();
        args.extend([
            "-y".to_owned(),
            "-q".to_owned(),
            "--no-install-recommends".to_owned(),
            "install".to_owned(),
            format!("{package}={version}"),
        ]);
        let output = crate::services::packages::guest::exec_container(
            &container,
            entry_args("/usr/bin/apt-get", &args),
            Duration::from_secs(300),
        )
        .await
        .map_err(|error| AptError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(AptError::new(
                "install_failed",
                format!("the approved APT transaction failed: {}", tail(&output.stderr)),
            ));
        }
        let image =
            crate::services::packages::guest::commit_image_for(profile, &container, operation_key, installation_key, 1)
                .await
                .map_err(|error| AptError::new(error.code, error.message))?;
        Ok((plan, image))
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

#[derive(Debug, Clone)]
pub struct GuestSource<'a> {
    pub key_id: &'a str,
    pub base_url: &'a str,
    pub suite: &'a str,
    pub components: &'a [String],
    pub architectures: &'a [String],
    pub public_key: &'a str,
}

#[must_use]
pub fn guest_deb822(source: &GuestSource<'_>) -> String {
    format!(
        "Types: deb\nURIs: {}\nSuites: {}\nComponents: {}\nArchitectures: {}\nSigned-By: /home/ubuntu/aio/keyrings/{}.asc\n",
        source.base_url,
        source.suite,
        source.components.join(" "),
        source.architectures.join(" "),
        source.key_id
    )
}

pub fn prepare_offline_scratch(scratch: &Path) -> Result<(), AptError> {
    for path in ["keyrings", "sources", "lists/partial", "cache/archives/partial"] {
        std::fs::create_dir_all(scratch.join(path))
            .map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    }
    std::fs::write(scratch.join("preferences"), PREFERENCES)
        .map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    std::fs::write(scratch.join("empty.list"), b"")
        .map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    std::fs::write(scratch.join("sources/empty.sources"), b"")
        .map_err(|error| AptError::new("storage_failed", error.to_string()))?;
    Ok(())
}

pub fn prepare_guest_source(scratch: &Path, source: &GuestSource<'_>) -> Result<(), AptError> {
    prepare_scratch(scratch, &guest_deb822(source), source.public_key, source.key_id)
}

pub struct AptSimulationRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub artifact_path: &'a str,
    pub update_sources: bool,
    pub host_network: bool,
}

pub async fn simulate_staged(request: &AptSimulationRequest<'_>) -> Result<ResolverPlan, AptError> {
    if !request.artifact_path.starts_with("/home/ubuntu/") || request.artifact_path.contains("..") {
        return Err(AptError::new("invalid_entry", "the staged artifact path is invalid"));
    }
    let container = crate::services::packages::guest::create_installer_with(
        request.profile,
        request.image_id,
        request.operation_key,
        request.installation_key,
        request.mounts,
        request.host_network,
    )
    .await
    .map_err(|error| AptError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| AptError::new(error.code, error.message))?;
        update_and_simulate(&container, request.artifact_path, request.update_sources).await
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

pub struct AptStagedRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub package: &'a str,
    pub version: &'a str,
    pub architecture: &'a str,
    pub artifact_path: &'a str,
    pub approved: &'a [String],
    pub update_sources: bool,
    pub host_network: bool,
}

/// Resolve, install and publish a staged `.deb` inside a labeled guest. The
/// request is an exact guest path under the private mount.
pub async fn install_staged(
    request: &AptStagedRequest<'_>,
) -> Result<(ResolverPlan, crate::services::packages::guest::GuestImage), AptError> {
    if !valid_package_name(request.package) {
        return Err(AptError::new("invalid_package", "the package name is invalid"));
    }
    validate_version(request.version)?;
    if !request.artifact_path.starts_with("/home/ubuntu/") || request.artifact_path.contains("..") {
        return Err(AptError::new("invalid_entry", "the staged artifact path is invalid"));
    }
    let container = crate::services::packages::guest::create_installer_with(
        request.profile,
        request.image_id,
        request.operation_key,
        request.installation_key,
        request.mounts,
        request.host_network,
    )
    .await
    .map_err(|error| AptError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| AptError::new(error.code, error.message))?;
        let plan = update_and_simulate(&container, request.artifact_path, request.update_sources).await?;
        if !plan.remove.is_empty() {
            return Err(AptError::new(
                "unapproved_transaction",
                "the resolver would remove packages",
            ));
        }
        if !plan
            .install
            .iter()
            .all(|item| request.approved.iter().any(|approved| approved == item))
        {
            return Err(AptError::new(
                "unapproved_transaction",
                "the resolver requested changes outside the approved set",
            ));
        }
        let mut args = apt_options();
        args.extend([
            "-y".to_owned(),
            "-q".to_owned(),
            "--no-install-recommends".to_owned(),
            "install".to_owned(),
            request.artifact_path.to_owned(),
        ]);
        let output = crate::services::packages::guest::exec_container(
            &container,
            entry_args("/usr/bin/apt-get", &args),
            Duration::from_secs(600),
        )
        .await
        .map_err(|error| AptError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(AptError::new(
                "install_failed",
                format!("the approved APT transaction failed: {}", tail(&output.stderr)),
            ));
        }
        let observed = observe_package(&container, request.package).await?;
        if observed.version != request.version || observed.architecture != request.architecture {
            return Err(AptError::new(
                "identity_changed",
                "the installed package identity does not match the reviewed plan",
            ));
        }
        let image = crate::services::packages::guest::commit_image_for(
            request.profile,
            &container,
            request.operation_key,
            request.installation_key,
            1,
        )
        .await
        .map_err(|error| AptError::new(error.code, error.message))?;
        Ok((plan, image))
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

async fn observe_package(container: &str, package: &str) -> Result<DebPackage, AptError> {
    let format = r"${Package}|${Version}|${Architecture}|${Status}\n".to_owned();
    let output = crate::services::packages::guest::exec_container(
        container,
        vec![
            "/usr/bin/dpkg-query".to_owned(),
            "-W".to_owned(),
            "-f".to_owned(),
            format,
            package.to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| AptError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(AptError::new(
            "not_installed",
            "the package is not installed in the guest",
        ));
    }
    parse_installed(&output.stdout)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledObservation {
    pub package: String,
    pub version: String,
    pub architecture: String,
    pub files: Vec<String>,
    pub desktop_entry: Option<String>,
    pub entry_command: Option<Vec<String>>,
    pub executable_owner: Option<String>,
}

/// Read the installed package database and package-owned files from a fresh
/// container, never from the installer that performed the change.
pub async fn observe_image(image_id: &str, package: &str) -> Result<InstalledObservation, AptError> {
    if !valid_package_name(package) {
        return Err(AptError::new("invalid_package", "the package name is invalid"));
    }
    let format = r"${Package}|${Version}|${Architecture}|${Status}\n".to_owned();
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec![
            "/usr/bin/dpkg-query".to_owned(),
            "-W".to_owned(),
            "-f".to_owned(),
            format,
            package.to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| AptError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(AptError::new(
            "not_installed",
            "the package is not installed in the guest",
        ));
    }
    let installed = parse_installed(&output.stdout)?;
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec!["/usr/bin/dpkg".to_owned(), "-L".to_owned(), package.to_owned()],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| AptError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(AptError::new("files_failed", "the package file list could not be read"));
    }
    let files: Vec<String> = output
        .stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    let mut desktops = Vec::new();
    for path in files.iter().filter(|path| path.ends_with(".desktop")).take(64) {
        let output = crate::services::packages::guest::run_once(
            image_id,
            vec!["/usr/bin/cat".to_owned(), path.clone()],
            Duration::from_secs(30),
        )
        .await
        .map_err(|error| AptError::new(error.code, error.message))?;
        if output.code == Some(0) {
            desktops.push((path.clone(), output.stdout));
        }
    }
    let selected = crate::services::packages::desktop::choose_text(desktops, package);
    let desktop_entry: Option<String> = selected.as_ref().map(|entry| entry.path.clone());
    let entry_command: Option<Vec<String>> = selected.map(|entry| entry.command);
    let mut executable_owner = None;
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
                vec!["/usr/bin/dpkg".to_owned(), "-S".to_owned(), executable],
                Duration::from_secs(30),
            )
            .await
            .map_err(|error| AptError::new(error.code, error.message))?;
            if output.code == Some(0) {
                executable_owner = Some(output.stdout.trim().to_owned());
            }
        }
    }
    Ok(InstalledObservation {
        package: installed.package,
        version: installed.version,
        architecture: installed.architecture,
        files,
        desktop_entry,
        entry_command,
        executable_owner,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_only_certificate_list_can_be_placed_twice() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let bundle = folder.path().join("host.crt");
        std::fs::write(&bundle, "certificates").unwrap();
        std::fs::set_permissions(&bundle, std::fs::Permissions::from_mode(0o444)).unwrap();
        let scratch = tempfile::tempdir().unwrap();
        for _ in 0..2 {
            place_certificates(&bundle, scratch.path()).unwrap();
        }
        let placed = std::fs::read_to_string(scratch.path().join("ca-certificates.crt")).unwrap();
        assert_eq!(placed, "certificates");
    }

    #[test]
    fn version_epochs_and_architectures_are_typed() {
        let package = DebPackage {
            package: "clock".to_owned(),
            version: "1:2.3-4".to_owned(),
            architecture: "all".to_owned(),
            source: None,
            installed_size: Some(12),
            depends: vec![],
            pre_depends: vec![],
            control_member: "control.tar.xz".to_owned(),
            data_member: "data.tar.xz".to_owned(),
            sha256: "0".repeat(64),
            size: 1,
            trust: TRUST_LOCAL.to_owned(),
        };
        assert_eq!(package.epoch(), Some(1));
        assert_eq!(package.upstream_version(), "2.3-4");
        assert!(package.compatible_with("amd64"));
        let mut native = package.clone();
        native.architecture = "amd64".to_owned();
        assert!(native.compatible_with("amd64"));
        assert!(!native.compatible_with("arm64"));
        assert!(validate_version("2:1.0~rc1-1").is_ok());
        assert!(validate_version("x:1.0").is_err());
    }

    #[test]
    fn apt_sources_are_canonical_and_reject_unsafe_input() {
        let definition = AptDefinition {
            kind: "apt".to_owned(),
            profile: "debian".to_owned(),
            label: "Debian main".to_owned(),
            enabled: true,
            base_url: "https://deb.debian.org/debian".to_owned(),
            verification: AptVerification {
                scheme: "profile".to_owned(),
                key_id: "debian-archive".to_owned(),
                public_key: "fixture-key".to_owned(),
            },
            options: AptOptions {
                suite: "trixie".to_owned(),
                components: vec!["main".to_owned()],
                architectures: vec!["amd64".to_owned()],
            },
        };
        let normalized = normalize(&definition).unwrap();
        assert!(normalized.deb822.contains("Suites: trixie"));
        assert!(normalized.base_url.ends_with('/'));
        let mut bad = definition.clone();
        bad.base_url = "http://deb.debian.org/debian".to_owned();
        assert_eq!(normalize(&bad).unwrap_err().code, "invalid_url");
        bad = definition;
        bad.options.architectures = vec!["arm64".to_owned()];
        assert_eq!(normalize(&bad).unwrap_err().code, "invalid_architectures");
    }
}
