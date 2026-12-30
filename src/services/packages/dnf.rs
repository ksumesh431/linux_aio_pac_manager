//! Fedora RPM inspection and DNF5 source grammar.
//!
//! This module parses RPM headers and bounded payload metadata without
//! installing anything or executing scripts. Signature verification is a
//! native guest operation, not a claim made by this parser.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::services::library::sha256_hex;

pub const KIND_DNF: &str = "dnf";
pub const PROFILE_FEDORA: &str = "fedora";
pub const TRUST_LOCAL: &str = "local_origin";
pub const TRUST_PACKAGE_SIGNED: &str = "package_signed";
pub const TRUST_METADATA_TRANSPORT: &str = "metadata_transport_only";

pub const RPM_MAGIC: &[u8] = &[0xed, 0xab, 0xee, 0xdb];
pub const HEADER_MAGIC: &[u8] = &[0x8e, 0xad, 0xe8, 0x01];
const MAX_PACKAGE_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_HEADER_BYTES: u64 = 256 * 1024 * 1024;

const TAG_NAME: u32 = 1000;
const TAG_VERSION: u32 = 1001;
const TAG_RELEASE: u32 = 1002;
const TAG_EPOCH: u32 = 1003;
const TAG_SUMMARY: u32 = 1004;
const TAG_SIZE: u32 = 1009;
const TAG_ARCH: u32 = 1022;
const TAG_SOURCERPM: u32 = 1044;
const TAG_REQUIRENAME: u32 = 1049;
const TAG_REQUIREVERSION: u32 = 1050;
const TAG_REQUIREFLAGS: u32 = 1048;
const TAG_DIRINDEXES: u32 = 1116;
const TAG_BASENAMES: u32 = 1117;
const TAG_DIRNAMES: u32 = 1118;
const TAG_PAYLOADFORMAT: u32 = 1124;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnfError {
    pub code: &'static str,
    pub message: String,
}

impl DnfError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RpmPackage {
    pub name: String,
    pub epoch: Option<u64>,
    pub version: String,
    pub release: String,
    pub arch: String,
    pub summary: String,
    pub installed_size: Option<u64>,
    pub source_rpm: Option<String>,
    pub requires: Vec<String>,
    pub files: Vec<String>,
    pub desktop_entry: Option<String>,
    pub display_name: Option<String>,
    pub entry_command: Option<Vec<String>>,
    pub signature_present: bool,
    pub sha256: String,
    pub size: u64,
    pub trust: String,
}

impl RpmPackage {
    #[must_use]
    pub fn full_version(&self) -> String {
        match self.epoch {
            Some(epoch) => format!("{epoch}:{}-{}", self.version, self.release),
            None => format!("{}-{}", self.version, self.release),
        }
    }

    #[must_use]
    pub fn nevra(&self) -> String {
        format!("{}-{}.{}", self.name, self.full_version(), self.arch)
    }

    #[must_use]
    pub fn is_source(&self) -> bool {
        matches!(self.arch.as_str(), "src" | "nosrc")
    }

    #[must_use]
    pub fn compatible_with(&self, guest_arch: &str) -> bool {
        self.arch == guest_arch || self.arch == "noarch"
    }

    /// An absent epoch and an explicit zero epoch are the same NEVRA identity.
    #[must_use]
    pub fn epoch_or_zero(&self) -> u64 {
        self.epoch.unwrap_or(0)
    }
}

#[derive(Debug, Clone)]
struct IndexEntry {
    kind: u32,
    offset: usize,
    count: usize,
}

#[derive(Debug)]
struct Header {
    entries: BTreeMap<u32, IndexEntry>,
    data: Vec<u8>,
}

impl Header {
    fn parse(bytes: &[u8]) -> Result<Self, DnfError> {
        if bytes.len() < 16 || &bytes[..4] != HEADER_MAGIC {
            return Err(DnfError::new("invalid_header", "the RPM header magic is invalid"));
        }
        let count = read_u32(bytes, 8)? as usize;
        let data_len = read_u32(bytes, 12)? as usize;
        if count > 100_000 || data_len > MAX_HEADER_BYTES as usize {
            return Err(DnfError::new("invalid_header", "the RPM header is not bounded"));
        }
        let index_end = 16usize
            .checked_add(count.saturating_mul(16))
            .ok_or_else(|| DnfError::new("invalid_header", "the RPM header index overflows"))?;
        let end = index_end
            .checked_add(data_len)
            .ok_or_else(|| DnfError::new("invalid_header", "the RPM header data overflows"))?;
        if end > bytes.len() {
            return Err(DnfError::new("invalid_header", "the RPM header is truncated"));
        }
        let data = bytes[index_end..end].to_vec();
        let mut entries = BTreeMap::new();
        for index in 0..count {
            let offset = 16 + index * 16;
            let tag = read_u32(bytes, offset)?;
            let kind = read_u32(bytes, offset + 4)?;
            let data_offset = read_u32(bytes, offset + 8)? as usize;
            let item_count = read_u32(bytes, offset + 12)? as usize;
            if data_offset > data.len() {
                return Err(DnfError::new("invalid_header", "an RPM header entry is out of bounds"));
            }
            entries.insert(
                tag,
                IndexEntry {
                    kind,
                    offset: data_offset,
                    count: item_count,
                },
            );
        }
        Ok(Self { entries, data })
    }

    fn entry(&self, tag: u32) -> Option<&IndexEntry> {
        self.entries.get(&tag)
    }

    fn string(&self, tag: u32) -> Option<String> {
        let entry = self.entry(tag)?;
        if entry.kind != 6 && entry.kind != 8 && entry.kind != 9 {
            return None;
        }
        let (value, _) = self.string_at(entry.offset)?;
        Some(value)
    }

    fn string_array(&self, tag: u32) -> Option<Vec<String>> {
        let entry = self.entry(tag)?;
        if entry.kind != 8 && entry.kind != 9 {
            return None;
        }
        let mut values = Vec::new();
        let mut offset = entry.offset;
        for _ in 0..entry.count.min(1_000_000) {
            let (value, next) = self.string_at(offset)?;
            values.push(value);
            offset = next;
            if offset >= self.data.len() {
                break;
            }
        }
        Some(values)
    }

    fn string_at(&self, offset: usize) -> Option<(String, usize)> {
        let rest = self.data.get(offset..)?;
        let end = rest.iter().position(|byte| *byte == 0)?;
        let value = std::str::from_utf8(&rest[..end]).ok()?.to_owned();
        Some((value, offset + end + 1))
    }

    fn u64(&self, tag: u32) -> Option<u64> {
        let entry = self.entry(tag)?;
        match entry.kind {
            3 => {
                let bytes = self.data.get(entry.offset..entry.offset + 2)?;
                Some(u64::from(u16::from_be_bytes([bytes[0], bytes[1]])))
            }
            4 => {
                let bytes = self.data.get(entry.offset..entry.offset + 4)?;
                Some(u64::from(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])))
            }
            5 => {
                let bytes = self.data.get(entry.offset..entry.offset + 8)?;
                Some(u64::from_be_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                ]))
            }
            _ => None,
        }
    }

    fn u32_array(&self, tag: u32) -> Option<Vec<u32>> {
        let entry = self.entry(tag)?;
        if entry.kind != 4 {
            return None;
        }
        let mut values = Vec::new();
        for index in 0..entry.count.min(1_000_000) {
            let offset = entry.offset + index * 4;
            let bytes = self.data.get(offset..offset + 4)?;
            values.push(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
        }
        Some(values)
    }
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, DnfError> {
    let bytes = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| DnfError::new("invalid_header", "the RPM header is truncated"))?;
    Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn align8(value: usize) -> usize {
    value.div_ceil(8) * 8
}

pub fn inspect(path: &Path) -> Result<RpmPackage, DnfError> {
    let metadata = std::fs::metadata(path).map_err(|_| DnfError::new("unreadable", "the package is unreadable"))?;
    if !metadata.is_file() || metadata.len() > MAX_PACKAGE_BYTES {
        return Err(DnfError::new(
            "invalid_size",
            "the package is not a bounded regular file",
        ));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|mut file| file.read_to_end(&mut bytes))
        .map_err(|_| DnfError::new("unreadable", "the package is unreadable"))?;
    if bytes.len() < 96 + 16 || &bytes[..4] != RPM_MAGIC {
        return Err(DnfError::new("invalid_rpm", "the package is not an RPM archive"));
    }
    if bytes.len() > 8 && u16::from_be_bytes([bytes[6], bytes[7]]) == 1 {
        return Err(DnfError::new(
            "source_rpm",
            "a source RPM cannot be installed as a binary package",
        ));
    }
    let signature_start = 96;
    let signature = Header::parse(&bytes[signature_start..])?;
    let signature_len = 16 + signature.entries.len() * 16 + signature.data.len();
    let main_start = align8(signature_start + signature_len);
    let main = Header::parse(
        bytes
            .get(main_start..)
            .ok_or_else(|| DnfError::new("invalid_rpm", "the RPM header is truncated"))?,
    )?;
    let name = main
        .string(TAG_NAME)
        .filter(|value| valid_name(value))
        .ok_or_else(|| DnfError::new("invalid_name", "the RPM package name is invalid"))?;
    let version = main
        .string(TAG_VERSION)
        .filter(|value| valid_version(value))
        .ok_or_else(|| DnfError::new("invalid_version", "the RPM version is invalid"))?;
    let release = main
        .string(TAG_RELEASE)
        .filter(|value| valid_version(value))
        .ok_or_else(|| DnfError::new("invalid_version", "the RPM release is invalid"))?;
    let arch = main
        .string(TAG_ARCH)
        .filter(|value| valid_arch(value))
        .ok_or_else(|| DnfError::new("invalid_arch", "the RPM architecture is invalid"))?;
    if matches!(arch.as_str(), "src" | "nosrc") {
        return Err(DnfError::new(
            "source_rpm",
            "a source RPM cannot be installed as a binary package",
        ));
    }
    let epoch = main.u64(TAG_EPOCH).filter(|epoch| *epoch != 0);
    let summary = main.string(TAG_SUMMARY).unwrap_or_default();
    let source_rpm = main.string(TAG_SOURCERPM).filter(|value| !value.is_empty());
    let installed_size = main.u64(TAG_SIZE).map(|size| size / 1024);
    let requires = requirements(&main, &name);
    let files = file_list(&main)?;
    let signature_present = [1002_u32, 1005, 267, 268]
        .iter()
        .any(|tag| signature.entry(*tag).is_some());
    let payload = payload_offset(&bytes, &main, main_start)?;
    let (desktop_entry, display_name, entry_command) = desktop_entry(path, payload, &files, &name);
    let sha256 = sha256_file_bytes(&bytes);
    Ok(RpmPackage {
        name,
        epoch,
        version,
        release,
        arch,
        summary,
        installed_size,
        source_rpm,
        requires,
        files,
        desktop_entry,
        display_name,
        entry_command,
        signature_present,
        sha256,
        size: bytes.len() as u64,
        trust: TRUST_LOCAL.to_owned(),
    })
}

fn requirements(header: &Header, package: &str) -> Vec<String> {
    let names = header.string_array(TAG_REQUIRENAME).unwrap_or_default();
    let versions = header.string_array(TAG_REQUIREVERSION).unwrap_or_default();
    let flags = header.u32_array(TAG_REQUIREFLAGS).unwrap_or_default();
    let mut requires = Vec::new();
    for (index, name) in names.iter().enumerate() {
        if name.is_empty() || name.starts_with("rpmlib(") || name == package {
            continue;
        }
        let version = versions.get(index).map(String::as_str).unwrap_or_default();
        let flag = flags.get(index).copied().unwrap_or(0);
        let op = match flag & 0x0f {
            0x02 => Some("<"),
            0x04 => Some(">"),
            0x08 => Some("="),
            0x0a => Some("<="),
            0x0c => Some(">="),
            _ => None,
        };
        match op {
            Some(op) if !version.is_empty() => requires.push(format!("{name} {op} {version}")),
            _ => requires.push(name.clone()),
        }
    }
    requires
}

fn file_list(header: &Header) -> Result<Vec<String>, DnfError> {
    let Some(basenames) = header.string_array(TAG_BASENAMES) else {
        return Ok(Vec::new());
    };
    let dirnames = header.string_array(TAG_DIRNAMES).unwrap_or_default();
    let indexes = header.u32_array(TAG_DIRINDEXES).unwrap_or_default();
    if indexes.len() != basenames.len() || basenames.len() > 500_000 {
        return Err(DnfError::new("invalid_files", "the RPM file list is inconsistent"));
    }
    let mut files = Vec::with_capacity(basenames.len());
    for (basename, index) in basenames.iter().zip(indexes.iter()) {
        let dirname = dirnames
            .get(*index as usize)
            .ok_or_else(|| DnfError::new("invalid_files", "the RPM file list is inconsistent"))?;
        files.push(format!("{dirname}{basename}"));
    }
    Ok(files)
}

fn payload_offset(bytes: &[u8], header: &Header, start: usize) -> Result<usize, DnfError> {
    let count = read_u32(bytes, start + 8)? as usize;
    let data_len = read_u32(bytes, start + 12)? as usize;
    let format = header.string(TAG_PAYLOADFORMAT).unwrap_or_default();
    if !format.is_empty() && format != "cpio" {
        return Err(DnfError::new(
            "unsupported_payload",
            "only the cpio RPM payload format is supported",
        ));
    }
    let end = start
        .checked_add(16 + count * 16 + data_len)
        .ok_or_else(|| DnfError::new("invalid_rpm", "the RPM header overflows"))?;
    if end > bytes.len() {
        return Err(DnfError::new("invalid_rpm", "the RPM payload is missing"));
    }
    Ok(end)
}

fn desktop_entry(
    path: &Path,
    payload: usize,
    files: &[String],
    package: &str,
) -> (Option<String>, Option<String>, Option<Vec<String>>) {
    let candidates: Vec<String> = files
        .iter()
        .filter(|file| file.ends_with(".desktop"))
        .take(64)
        .cloned()
        .collect();
    if candidates.is_empty() {
        let executable = files
            .iter()
            .find(|file| *file == &format!("/usr/bin/{package}"))
            .cloned();
        return match executable {
            Some(executable) => (None, Some(package.to_owned()), Some(vec![executable])),
            None => (None, None, None),
        };
    }
    let texts = read_desktops(path, payload, &candidates).unwrap_or_default();
    let parsed: Vec<crate::services::packages::desktop::DesktopFile> = texts
        .iter()
        .filter_map(|(candidate, text)| crate::services::packages::desktop::parse(candidate, text))
        .collect();
    if let Some(chosen) = crate::services::packages::desktop::choose(parsed, package) {
        return (Some(chosen.path), chosen.name, Some(chosen.command));
    }
    (None, None, None)
}

fn read_desktops(path: &Path, payload: usize, candidates: &[String]) -> Result<Vec<(String, String)>, DnfError> {
    let mut targets: BTreeMap<String, String> = candidates
        .iter()
        .map(|candidate| (candidate.trim_start_matches('/').to_owned(), candidate.clone()))
        .collect();
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let mut file = std::fs::File::open(path).map_err(|_| DnfError::new("unreadable", "the package is unreadable"))?;
    file.seek(SeekFrom::Start(payload as u64))
        .map_err(|_| DnfError::new("unreadable", "the package payload is unreadable"))?;
    let mut compressed = Vec::new();
    file.take(MAX_PACKAGE_BYTES)
        .read_to_end(&mut compressed)
        .map_err(|_| DnfError::new("unreadable", "the package payload is unreadable"))?;
    let mut reader: Box<dyn Read> = if compressed.starts_with(&[0x1f, 0x8b]) {
        Box::new(flate2::read::GzDecoder::new(compressed.as_slice()))
    } else if compressed.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
        Box::new(xz2::read::XzDecoder::new(compressed.as_slice()))
    } else if compressed.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Box::new(
            zstd::stream::read::Decoder::new(compressed.as_slice())
                .map_err(|_| DnfError::new("invalid_payload", "the zstd RPM payload is invalid"))?,
        )
    } else if compressed.starts_with(b"BZh") {
        Box::new(bzip2::read::BzDecoder::new(compressed.as_slice()))
    } else {
        Box::new(compressed.as_slice())
    };
    let mut archive = Vec::new();
    reader
        .by_ref()
        .take(256 * 1024 * 1024)
        .read_to_end(&mut archive)
        .map_err(|_| DnfError::new("invalid_payload", "the RPM payload is invalid"))?;
    let mut collected = Vec::new();
    let mut offset = 0usize;
    for _ in 0..50_000 {
        let magic = archive
            .get(offset..offset + 6)
            .ok_or_else(|| DnfError::new("invalid_payload", "the cpio payload ended"))?;
        if magic != b"070701" && magic != b"070702" {
            return Err(DnfError::new("invalid_payload", "the cpio payload is malformed"));
        }
        let header = archive
            .get(offset..offset + 110)
            .ok_or_else(|| DnfError::new("invalid_payload", "the cpio header is truncated"))?;
        let field = |index: usize| -> Option<usize> {
            let start = 6 + index * 8;
            std::str::from_utf8(&header[start..start + 8])
                .ok()
                .and_then(|value| usize::from_str_radix(value, 16).ok())
        };
        let mode = field(1).unwrap_or(0);
        let file_size = field(6).unwrap_or(0);
        let name_size = field(11).unwrap_or(0);
        if name_size == 0 || name_size > 4096 {
            return Err(DnfError::new("invalid_payload", "the cpio name is invalid"));
        }
        let name_start = offset + 110;
        let name_bytes = archive
            .get(name_start..name_start + name_size)
            .ok_or_else(|| DnfError::new("invalid_payload", "the cpio name is truncated"))?;
        let name = String::from_utf8_lossy(&name_bytes[..name_size.saturating_sub(1)])
            .trim_start_matches('.')
            .to_owned();
        let data_start = (name_start + name_size).div_ceil(4) * 4;
        let data_end = data_start
            .checked_add(file_size)
            .ok_or_else(|| DnfError::new("invalid_payload", "the cpio data overflows"))?;
        if name == "TRAILER!!!" {
            break;
        }
        if mode & 0o170000 == 0o100000
            && let Some(original) = targets.remove(name.trim_start_matches('/'))
        {
            let text = archive
                .get(data_start..data_end)
                .ok_or_else(|| DnfError::new("invalid_payload", "the desktop file is truncated"))?;
            collected.push((original, String::from_utf8_lossy(text).into_owned()));
            if targets.is_empty() {
                break;
            }
        }
        offset = data_end.div_ceil(4) * 4;
    }
    Ok(collected)
}

/// Read the `Exec=` field of a desktop entry.
#[must_use]
pub fn parse_desktop_entry(text: &str) -> Option<Vec<String>> {
    text.lines()
        .find_map(|line| line.strip_prefix("Exec="))
        .and_then(crate::services::packages::desktop::parse_exec)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '+' | '.'))
}

fn valid_version(version: &str) -> bool {
    !version.is_empty() && version.len() <= 128 && !version.chars().any(char::is_control)
}

fn valid_arch(arch: &str) -> bool {
    !arch.is_empty()
        && arch.len() <= 32
        && arch
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
}

fn sha256_file_bytes(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}

/// A profile-scoped DNF source definition.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DnfSource {
    pub kind: String,
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub verification: DnfVerification,
    pub options: DnfOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DnfVerification {
    pub scheme: String,
    pub key_id: String,
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DnfOptions {
    pub release: String,
    pub repo_id: String,
    pub architectures: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedDnfSource {
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub release: String,
    pub repo_id: String,
    pub architectures: Vec<String>,
    pub key_id: String,
    pub public_key: String,
    pub fingerprint: String,
    pub endpoint_key: String,
    pub cache_key: String,
    pub config_json: String,
    pub verification_json: String,
    pub repo_file: String,
    pub key_path: String,
    pub trust: String,
}

pub fn normalize(definition: &DnfSource) -> Result<NormalizedDnfSource, DnfError> {
    if definition.kind != KIND_DNF || definition.profile != PROFILE_FEDORA {
        return Err(DnfError::new(
            "unsupported_source",
            "only the pinned Fedora DNF profile is supported here",
        ));
    }
    let label = definition.label.trim();
    if label.is_empty() || label.len() > 96 || label.chars().any(char::is_control) {
        return Err(DnfError::new("invalid_label", "the source label is invalid"));
    }
    let url = url::Url::parse(&definition.base_url)
        .map_err(|_| DnfError::new("invalid_url", "the repository URL is invalid"))?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(DnfError::new(
            "invalid_url",
            "the repository URL must be a clean HTTPS URL",
        ));
    }
    let release = definition.options.release.trim();
    if release.is_empty() || release.len() > 16 || release.chars().any(char::is_control) {
        return Err(DnfError::new("invalid_release", "the Fedora release is invalid"));
    }
    let repo_id = definition.options.repo_id.trim();
    if repo_id.is_empty()
        || repo_id.len() > 64
        || !repo_id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(DnfError::new("invalid_repo", "the DNF repository id is invalid"));
    }
    let mut architectures = definition.options.architectures.clone();
    architectures.sort();
    architectures.dedup();
    if architectures.is_empty()
        || architectures.len() > 4
        || architectures
            .iter()
            .any(|arch| !matches!(arch.as_str(), "x86_64" | "noarch"))
    {
        return Err(DnfError::new(
            "invalid_architectures",
            "the Fedora architectures are invalid",
        ));
    }
    let key_id = definition.verification.key_id.trim().to_owned();
    if definition.verification.scheme != "pinned" && definition.verification.scheme != "profile" {
        return Err(DnfError::new(
            "unsupported_verification",
            "use the Fedora profile key or an explicitly pinned key",
        ));
    }
    if key_id.is_empty()
        || key_id.len() > 64
        || !key_id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(DnfError::new("invalid_key", "the signing key id is invalid"));
    }
    let public_key = definition.verification.public_key.trim();
    if public_key.is_empty() || public_key.len() > 1024 * 1024 {
        return Err(DnfError::new("invalid_key", "the signing key is missing or too large"));
    }
    let fingerprint = sha256_hex(public_key.as_bytes());
    let base_url = if definition.base_url.ends_with('/') {
        definition.base_url.clone()
    } else {
        format!("{}/", definition.base_url)
    };
    let endpoint_key = sha256_hex(
        format!(
            "source-v1\0{KIND_DNF}\0{PROFILE_FEDORA}\0{base_url}\0{release}\0{repo_id}\0{}",
            architectures.join(",")
        )
        .as_bytes(),
    );
    let cache_key = sha256_hex(
        format!(
            "dnf-cache-v1\0{PROFILE_FEDORA}\0{base_url}\0{release}\0{repo_id}\0{}",
            architectures.join(",")
        )
        .as_bytes(),
    );
    let repo_file = format!(
        "[{repo_id}]\nname=AIO {label}\nbaseurl={base_url}\nenabled=1\ngpgcheck=1\nrepo_gpgcheck=0\nskip_if_unavailable=0\ngpgkey=file:///home/ubuntu/aio/keyrings/{key_id}.asc\nmetadata_expire=0\n"
    );
    let config_json = serde_json::to_string(&serde_json::json!({
        "schema": 1,
        "profile": PROFILE_FEDORA,
        "base_url": base_url,
        "options": {
            "release": release,
            "repo_id": repo_id,
            "architectures": architectures,
        }
    }))
    .map_err(|error| DnfError::new("invalid_definition", error.to_string()))?;
    let verification_json = serde_json::to_string(&serde_json::json!({
        "scheme": definition.verification.scheme,
        "key_id": key_id,
        "public_key": public_key,
        "fingerprint": fingerprint,
    }))
    .map_err(|error| DnfError::new("invalid_definition", error.to_string()))?;
    Ok(NormalizedDnfSource {
        profile: PROFILE_FEDORA.to_owned(),
        label: label.to_owned(),
        enabled: definition.enabled,
        base_url,
        release: release.to_owned(),
        repo_id: repo_id.to_owned(),
        architectures,
        key_id: key_id.clone(),
        public_key: public_key.to_owned(),
        fingerprint,
        endpoint_key,
        cache_key,
        config_json,
        verification_json,
        repo_file,
        key_path: format!("/home/ubuntu/aio/keyrings/{key_id}.asc"),
        trust: TRUST_PACKAGE_SIGNED.to_owned(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DnfOffer {
    pub name: String,
    pub epoch: Option<u64>,
    pub version: String,
    pub release: String,
    pub arch: String,
    pub repo_id: String,
    pub location: String,
    pub checksum: String,
    pub size: u64,
    pub summary: String,
    pub requires: Vec<String>,
}

impl DnfOffer {
    #[must_use]
    pub fn full_version(&self) -> String {
        match self.epoch {
            Some(epoch) => format!("{epoch}:{}-{}", self.version, self.release),
            None => format!("{}-{}", self.version, self.release),
        }
    }

    #[must_use]
    pub fn nevra(&self) -> String {
        format!("{}-{}.{}", self.name, self.full_version(), self.arch)
    }
}

/// The documented DNF5 query format. `LC_ALL=C` is set by the caller.
pub fn query_format() -> &'static str {
    r"%{name}|%{epoch}|%{version}|%{release}|%{arch}|%{repoid}|%{location}|%{downloadsize}|%{summary}\n"
}

pub fn parse_query(stdout: &str) -> Result<Vec<DnfOffer>, DnfError> {
    let mut offers = Vec::new();
    for line in stdout.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split('|');
        let name = parts.next().unwrap_or_default();
        let epoch = parts.next().unwrap_or_default();
        let version = parts.next().unwrap_or_default();
        let release = parts.next().unwrap_or_default();
        let arch = parts.next().unwrap_or_default();
        let repo_id = parts.next().unwrap_or_default();
        let location = parts.next().unwrap_or_default();
        let size = parts.next().unwrap_or_default();
        let summary = parts.next().unwrap_or_default();
        if !valid_name(name)
            || !valid_version(version)
            || !valid_version(release)
            || !valid_arch(arch)
            || location.is_empty()
            || location.contains("..")
            || summary.chars().any(char::is_control)
        {
            return Err(DnfError::new(
                "invalid_query",
                "the DNF5 package query returned an invalid row",
            ));
        }
        let epoch = parse_epoch(epoch);
        let size = size
            .parse::<u64>()
            .map_err(|_| DnfError::new("invalid_query", "the DNF5 package size is invalid"))?;
        offers.push(DnfOffer {
            name: name.to_owned(),
            epoch,
            version: version.to_owned(),
            release: release.to_owned(),
            arch: arch.to_owned(),
            repo_id: repo_id.to_owned(),
            location: location.to_owned(),
            checksum: String::new(),
            size,
            summary: summary.to_owned(),
            requires: Vec::new(),
        });
    }
    Ok(offers)
}

fn parse_epoch(value: &str) -> Option<u64> {
    let value = value.trim();
    if value.is_empty() || value == "(none)" || value == "0" {
        return None;
    }
    value.parse::<u64>().ok()
}

/// Validate one query row against the normalized source scope.
pub fn source_accepts(source: &NormalizedDnfSource, offer: &DnfOffer) -> bool {
    offer.repo_id == source.repo_id
        && source
            .architectures
            .iter()
            .any(|arch| offer.arch == *arch || offer.arch == "noarch")
        && offer.release.contains(&format!(".fc{}", source.release))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FedoraTarget {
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

impl FedoraTarget {
    #[must_use]
    pub fn revision(&self) -> String {
        format!("{}@sha256:{}", self.id, self.profile_digest)
    }
}

#[must_use]
pub fn profile() -> &'static crate::services::packages::guest::GuestProfile {
    crate::services::packages::guest::fedora_profile()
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
pub fn target(source: &NormalizedDnfSource) -> FedoraTarget {
    FedoraTarget {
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
pub fn scratch_dir() -> PathBuf {
    std::env::temp_dir().join(format!("aio-dnf-{}", std::process::id()))
}

pub const GUEST_SCRATCH: &str = "/home/ubuntu/aio";

/// Write a scoped DNF repository file, its key and cache root for one guest.
pub fn prepare_scratch(scratch: &Path, source: &NormalizedDnfSource) -> Result<(), DnfError> {
    for path in ["keyrings", "repos", "cache", "tmp"] {
        std::fs::create_dir_all(scratch.join(path))
            .map_err(|error| DnfError::new("storage_failed", error.to_string()))?;
    }
    std::fs::write(
        scratch.join("keyrings").join(format!("{}.asc", source.key_id)),
        &source.public_key,
    )
    .map_err(|error| DnfError::new("storage_failed", error.to_string()))?;
    std::fs::write(
        scratch.join("repos").join(format!("{}.repo", source.repo_id)),
        &source.repo_file,
    )
    .map_err(|error| DnfError::new("storage_failed", error.to_string()))?;
    Ok(())
}

pub fn prepare_offline_scratch(scratch: &Path) -> Result<(), DnfError> {
    for path in ["keyrings", "repos", "cache", "tmp"] {
        std::fs::create_dir_all(scratch.join(path))
            .map_err(|error| DnfError::new("storage_failed", error.to_string()))?;
    }
    Ok(())
}

pub struct DnfQueryRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub source: &'a NormalizedDnfSource,
}

/// Run the native DNF5 query against the scoped repository inside a transient
/// guest. The repository metadata is checked by DNF5; package signatures are
/// enforced later when the transaction is applied.
pub async fn query_source(request: &DnfQueryRequest<'_>) -> Result<Vec<DnfOffer>, DnfError> {
    let container = crate::services::packages::guest::create_installer_with(
        request.profile,
        request.image_id,
        request.operation_key,
        request.installation_key,
        request.mounts,
        true,
    )
    .await
    .map_err(|error| DnfError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| DnfError::new(error.code, error.message))?;
        update_and_query(&container, request.source, "*").await
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

/// Verify and sync one scoped repository from the host side.
pub async fn sync_offers(
    source: &NormalizedDnfSource,
    operation_key: &str,
    installation_key: &str,
) -> Result<Vec<DnfOffer>, DnfError> {
    let scratch = scratch_dir().join(format!("sync-{}", &source.cache_key[..16]));
    prepare_scratch(&scratch, source)?;
    let profile = profile();
    let runtime = crate::services::packages::guest::ensure_runtime_image(profile)
        .await
        .map_err(|error| DnfError::new(error.code, error.message))?;
    let mounts = [crate::services::packages::guest::InstallerMount {
        source: scratch.clone(),
        target: "/home/ubuntu/aio".to_owned(),
        read_only: false,
    }];
    let offers = query_source(&DnfQueryRequest {
        profile,
        image_id: &runtime.id,
        operation_key,
        installation_key,
        mounts: &mounts,
        source,
    })
    .await;
    let _ = std::fs::remove_dir_all(&scratch);
    let mut offers = offers?;
    offers.retain(|offer| !matches!(offer.arch.as_str(), "src" | "nosrc"));
    if offers.iter().any(|offer| !source_accepts(source, offer)) {
        return Err(DnfError::new(
            "wrong_scope",
            "the repository publishes packages outside its pinned release, architecture or repo id",
        ));
    }
    Ok(offers)
}

/// Check that a source change still resolves its metadata in the pinned guest.
pub async fn verify_source(source: &NormalizedDnfSource) -> Result<(), DnfError> {
    let offers = sync_offers(source, &"a".repeat(32), &"b".repeat(32)).await?;
    if offers.is_empty() {
        return Err(DnfError::new(
            "empty_repository",
            "the pinned Fedora repository publishes no packages",
        ));
    }
    Ok(())
}

fn dnf_options() -> Vec<String> {
    [
        "--setopt=reposdir=/home/ubuntu/aio/repos",
        "--setopt=cachedir=/home/ubuntu/aio/cache",
        "--setopt=persistdir=/home/ubuntu/aio/tmp",
        "--setopt=install_weak_deps=True",
        "--setopt=clean_requirements_on_remove=False",
        "--setopt=skip_if_unavailable=False",
        "--setopt=optional_metadata_types=",
        "--setopt=metadata_expire=0",
    ]
    .map(str::to_owned)
    .to_vec()
}

async fn update_and_query(
    container: &str,
    source: &NormalizedDnfSource,
    pattern: &str,
) -> Result<Vec<DnfOffer>, DnfError> {
    let key_path = format!("/home/ubuntu/aio/keyrings/{}.asc", source.key_id);
    let output = crate::services::packages::guest::exec_container(
        container,
        vec!["/usr/bin/rpm".to_owned(), "--import".to_owned(), key_path],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| DnfError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(DnfError::new(
            "invalid_key",
            "the pinned RPM signing key could not be imported",
        ));
    }
    let mut args = vec!["/usr/bin/dnf5".to_owned()];
    args.extend(dnf_options());
    args.extend(["-y".to_owned(), "makecache".to_owned()]);
    let output =
        crate::services::packages::guest::exec_container(container, with_locale(args), Duration::from_secs(300))
            .await
            .map_err(|error| DnfError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(DnfError::new(
            "makecache_failed",
            format!("the scoped DNF5 metadata check failed: {}", tail(&output.stderr)),
        ));
    }
    let mut args = vec!["/usr/bin/dnf5".to_owned()];
    args.extend(dnf_options());
    args.extend([
        "repoquery".to_owned(),
        "--available".to_owned(),
        format!("--queryformat={}", query_format()),
        pattern.to_owned(),
    ]);
    let output =
        crate::services::packages::guest::exec_container(container, with_locale(args), Duration::from_secs(300))
            .await
            .map_err(|error| DnfError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(DnfError::new(
            "query_failed",
            format!("the DNF5 package query failed: {}", tail(&output.stderr)),
        ));
    }
    let offers = parse_query(&output.stdout)?;
    if offers.is_empty() {
        return Err(DnfError::new(
            "empty_repository",
            "the pinned Fedora repository publishes no packages",
        ));
    }
    Ok(offers)
}

fn with_locale(argv: Vec<String>) -> Vec<String> {
    // `exec_container` runs the vector directly, so wrap it in `env`.
    let mut args = vec!["/usr/bin/env".to_owned(), "LC_ALL=C".to_owned(), "LANG=C".to_owned()];
    args.extend(argv);
    args
}

fn tail(text: &str) -> String {
    let trimmed = text.trim();
    let start = trimmed.len().saturating_sub(240);
    trimmed[start..].replace(char::is_control, " ")
}

/// One RPM transaction stored by DNF5 with `--store`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DnfPlan {
    pub install: Vec<String>,
    pub other: Vec<String>,
}

impl DnfPlan {
    #[must_use]
    pub fn approved(&self, approved: &[String]) -> bool {
        self.other.is_empty() && self.install.iter().all(|item| approved.contains(item))
    }
}

pub fn parse_transaction(text: &str) -> Result<DnfPlan, DnfError> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|_| DnfError::new("invalid_transaction", "the DNF5 transaction is not valid JSON"))?;
    let mut plan = DnfPlan::default();
    let mut visit = |value: &serde_json::Value| {
        let Some(items) = value.as_array() else {
            return;
        };
        for item in items {
            let action = item.get("action").and_then(|value| value.as_str()).unwrap_or_default();
            let nevra = item
                .get("nevra")
                .and_then(|value| value.as_str())
                .or_else(|| item.get("package").and_then(|value| value.as_str()))
                .unwrap_or_default();
            if nevra.is_empty() {
                continue;
            }
            // An app may need a newer version of a library that the guest image already has.
            // `Replaced` is the old side of that upgrade.
            match action.to_ascii_lowercase().as_str() {
                "install" | "upgrade" => plan.install.push(nevra.to_owned()),
                "replaced" | "reason change" => {}
                _ => plan.other.push(format!("{action}:{nevra}")),
            }
        }
    };
    visit(&value);
    if let Some(items) = value.get("transaction") {
        visit(items);
    }
    if let Some(items) = value.get("packages") {
        visit(items);
    }
    if let Some(items) = value.get("rpms") {
        visit(items);
    }
    plan.install.sort();
    plan.install.dedup();
    plan.other.sort();
    plan.other.dedup();
    Ok(plan)
}

pub struct RpmResolveRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub source: Option<&'a NormalizedDnfSource>,
    pub local_path: Option<&'a str>,
    pub nevra: &'a str,
    pub verify_local: bool,
}

/// Resolve one exact RPM transaction with DNF5's stored-transaction API.
pub async fn resolve_transaction(request: &RpmResolveRequest<'_>) -> Result<DnfPlan, DnfError> {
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
    .map_err(|error| DnfError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| DnfError::new(error.code, error.message))?;
        import_key(&container, request.source).await?;
        if request.verify_local
            && request.source.is_some()
            && let Some(local) = request.local_path
        {
            verify_rpm_signature(&container, local).await?;
        }
        let mut args = vec!["/usr/bin/dnf5".to_owned()];
        args.extend(dnf_options());
        if request.local_path.is_some() {
            args.push("--setopt=localpkg_gpgcheck=0".to_owned());
        }
        args.extend([
            "-y".to_owned(),
            "install".to_owned(),
            "--store=/home/ubuntu/aio/txn".to_owned(),
            request.local_path.unwrap_or(request.nevra).to_owned(),
        ]);
        let output =
            crate::services::packages::guest::exec_container(&container, with_locale(args), Duration::from_secs(900))
                .await
                .map_err(|error| DnfError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(DnfError::new(
                "resolve_failed",
                format!("the DNF5 resolver rejected the request: {}", tail(&output.stderr)),
            ));
        }
        let output = crate::services::packages::guest::exec_container(
            &container,
            vec![
                "/usr/bin/cat".to_owned(),
                "/home/ubuntu/aio/txn/transaction.json".to_owned(),
            ],
            Duration::from_secs(30),
        )
        .await
        .map_err(|error| DnfError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(DnfError::new(
                "invalid_transaction",
                "the DNF5 transaction was not stored",
            ));
        }
        let plan = parse_transaction(&output.stdout)?;
        if request.source.is_some() {
            verify_downloaded_signatures(&container, &transaction_local_files(&output.stdout)).await?;
        }
        Ok(plan)
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

async fn import_key(container: &str, source: Option<&NormalizedDnfSource>) -> Result<(), DnfError> {
    let Some(source) = source else {
        return Ok(());
    };
    let output = crate::services::packages::guest::exec_container(
        container,
        vec![
            "/usr/bin/rpm".to_owned(),
            "--import".to_owned(),
            format!("/home/ubuntu/aio/keyrings/{}.asc", source.key_id),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| DnfError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(DnfError::new(
            "invalid_key",
            "the pinned RPM signing key could not be imported",
        ));
    }
    Ok(())
}

async fn verify_rpm_signature(container: &str, path: &str) -> Result<(), DnfError> {
    let output = crate::services::packages::guest::exec_container(
        container,
        vec!["/usr/bin/rpm".to_owned(), "-K".to_owned(), path.to_owned()],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| DnfError::new(error.code, error.message))?;
    if output.code != Some(0)
        || output.stdout.contains("NOKEY")
        || output.stdout.contains("NOTOK")
        || !output.stdout.contains("signatures OK")
    {
        return Err(DnfError::new(
            "signature_invalid",
            "the staged RPM is not signed by the pinned key",
        ));
    }
    Ok(())
}

fn transaction_local_files(text: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    if let Some(rpms) = value.get("rpms").and_then(|value| value.as_array()) {
        for rpm in rpms {
            if rpm.get("repo_id").and_then(|value| value.as_str()) != Some("@commandline") {
                continue;
            }
            let Some(path) = rpm.get("package_path").and_then(|value| value.as_str()) else {
                continue;
            };
            let name = path.rsplit('/').next().unwrap_or(path);
            if !name.is_empty()
                && name
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | '+'))
            {
                files.push(name.to_owned());
            }
        }
    }
    files
}

async fn verify_downloaded_signatures(container: &str, skip: &[String]) -> Result<(), DnfError> {
    let skip_list = if skip.is_empty() {
        String::new()
    } else {
        format!(" {} ", skip.join(" "))
    };
    let script = format!(
        "for rpm in /home/ubuntu/aio/txn/packages/*.rpm; do [ -e \"$rpm\" ] || continue; name=$(basename \"$rpm\"); case \"{skip_list}\" in *\" $name \"*) continue;; esac; /usr/bin/rpm -K \"$rpm\" || exit 1; done"
    );
    let output = crate::services::packages::guest::exec_container(
        container,
        vec!["/bin/sh".to_owned(), "-c".to_owned(), script],
        Duration::from_secs(60),
    )
    .await
    .map_err(|error| DnfError::new(error.code, error.message))?;
    if output.code != Some(0) || output.stdout.contains("NOKEY") || output.stdout.contains("NOTOK") {
        return Err(DnfError::new(
            "signature_invalid",
            "a downloaded RPM is not signed by the pinned key",
        ));
    }
    Ok(())
}

pub struct RpmApplyRequest<'a> {
    pub profile: &'a crate::services::packages::guest::GuestProfile,
    pub image_id: &'a str,
    pub operation_key: &'a str,
    pub installation_key: &'a str,
    pub mounts: &'a [crate::services::packages::guest::InstallerMount],
    pub source: Option<&'a NormalizedDnfSource>,
    pub local_path: Option<&'a str>,
    pub nevras: &'a [String],
    pub verify_local: bool,
    pub log_path: Option<&'a Path>,
}

/// Apply an exact approved NEVRA set and publish the derived image.
pub async fn install_transaction(
    request: &RpmApplyRequest<'_>,
) -> Result<crate::services::packages::guest::GuestImage, DnfError> {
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
    .map_err(|error| DnfError::new(error.code, error.message))?;
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| DnfError::new(error.code, error.message))?;
        import_key(&container, request.source).await?;
        if request.verify_local
            && request.source.is_some()
            && let Some(local) = request.local_path
        {
            verify_rpm_signature(&container, local).await?;
        }
        let mut args = vec!["/usr/bin/dnf5".to_owned()];
        args.extend(dnf_options());
        if request.local_path.is_some() {
            args.push("--setopt=localpkg_gpgcheck=0".to_owned());
        }
        args.extend(["-y".to_owned(), "install".to_owned()]);
        if let Some(local) = request.local_path {
            args.push(local.to_owned());
        }
        args.extend(request.nevras.iter().cloned());
        let output = crate::services::packages::guest::exec_container_with_log(
            &container,
            with_locale(args),
            Duration::from_secs(1800),
            request.log_path,
        )
        .await
        .map_err(|error| DnfError::new(error.code, error.message))?;
        if output.code != Some(0) {
            return Err(DnfError::new(
                "install_failed",
                format!("the approved DNF5 transaction failed: {}", tail(&output.stderr)),
            ));
        }
        if let Some(log_path) = request.log_path {
            crate::services::operation_log::append_path(
                log_path,
                "AIO PAC Manager: committing the installed guest image…",
            );
        }
        crate::services::packages::guest::commit_image_for(
            request.profile,
            &container,
            request.operation_key,
            request.installation_key,
            1,
        )
        .await
        .map_err(|error| DnfError::new(error.code, error.message))
    }
    .await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    result
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstalledRpmObservation {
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

/// Read the installed RPM database and package-owned files from a fresh image.
pub async fn observe_image(image_id: &str, name: &str) -> Result<InstalledRpmObservation, DnfError> {
    if !valid_name(name) {
        return Err(DnfError::new("invalid_package", "the package name is invalid"));
    }
    let format = r"%{NAME}|%{EPOCH}|%{VERSION}|%{RELEASE}|%{ARCH}\n".to_owned();
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec![
            "/usr/bin/rpm".to_owned(),
            "-q".to_owned(),
            "--qf".to_owned(),
            format,
            name.to_owned(),
        ],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| DnfError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(DnfError::new(
            "not_installed",
            "the package is not installed in the guest",
        ));
    }
    let line = output.stdout.trim();
    let mut parts = line.split('|');
    let name = parts.next().unwrap_or_default();
    let epoch = parse_epoch(parts.next().unwrap_or_default());
    let version = parts.next().unwrap_or_default();
    let release = parts.next().unwrap_or_default();
    let arch = parts.next().unwrap_or_default();
    if name.is_empty() || version.is_empty() || release.is_empty() || arch.is_empty() {
        return Err(DnfError::new(
            "not_installed",
            "the installed RPM identity is incomplete",
        ));
    }
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec!["/usr/bin/rpm".to_owned(), "-ql".to_owned(), name.to_owned()],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| DnfError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(DnfError::new("files_failed", "the package file list could not be read"));
    }
    let files: Vec<String> = output
        .stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    let desktop_candidates: Vec<String> = files
        .iter()
        .filter(|path| path.ends_with(".desktop"))
        .take(64)
        .cloned()
        .collect();
    let mut desktop_files = Vec::new();
    for path in &desktop_candidates {
        let output = crate::services::packages::guest::run_once(
            image_id,
            vec!["/usr/bin/cat".to_owned(), path.clone()],
            Duration::from_secs(30),
        )
        .await
        .map_err(|error| DnfError::new(error.code, error.message))?;
        if output.code == Some(0)
            && let Some(parsed) = crate::services::packages::desktop::parse(path, &output.stdout)
        {
            desktop_files.push(parsed);
        }
    }
    let selected = crate::services::packages::desktop::choose(desktop_files, name);
    let desktop_entry = selected.as_ref().map(|entry| entry.path.clone());
    let entry_command = selected.map(|entry| entry.command);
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
                vec!["/usr/bin/rpm".to_owned(), "-qf".to_owned(), executable],
                Duration::from_secs(30),
            )
            .await
            .map_err(|error| DnfError::new(error.code, error.message))?;
            if output.code == Some(0) {
                executable_owner = Some(output.stdout.trim().to_owned());
            }
        }
    }
    Ok(InstalledRpmObservation {
        name: name.to_owned(),
        epoch,
        version: version.to_owned(),
        release: release.to_owned(),
        arch: arch.to_owned(),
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
    fn guests_install_weak_dependencies_like_a_terminal() {
        assert!(super::dnf_options().contains(&"--setopt=install_weak_deps=True".to_owned()));
    }

    #[test]
    fn epochs_and_architectures_are_typed() {
        let package = RpmPackage {
            name: "desk-clock".to_owned(),
            epoch: Some(1),
            version: "1.2.3".to_owned(),
            release: "1.fc43".to_owned(),
            arch: "x86_64".to_owned(),
            summary: String::new(),
            installed_size: Some(4),
            source_rpm: Some("desk-clock-1.2.3-1.fc43.src.rpm".to_owned()),
            requires: vec![],
            files: vec![],
            desktop_entry: None,
            display_name: None,
            entry_command: None,
            signature_present: true,
            sha256: "0".repeat(64),
            size: 1,
            trust: TRUST_LOCAL.to_owned(),
        };
        assert_eq!(package.full_version(), "1:1.2.3-1.fc43");
        assert_eq!(package.nevra(), "desk-clock-1:1.2.3-1.fc43.x86_64");
        assert!(package.compatible_with("x86_64"));
        let mut noarch = package.clone();
        noarch.arch = "noarch".to_owned();
        assert!(noarch.compatible_with("x86_64"));
        let mut source = package;
        source.arch = "src".to_owned();
        assert!(source.is_source());
    }

    #[test]
    fn query_rows_require_scope_and_size() {
        let row =
            "desk-clock|1|1.2.3|1.fc43|x86_64|fedora|Packages/d/desk-clock-1.2.3-1.fc43.x86_64.rpm|1234|Desk clock\n";
        let offers = parse_query(row).unwrap();
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].epoch, Some(1));
        assert_eq!(offers[0].nevra(), "desk-clock-1:1.2.3-1.fc43.x86_64");
        assert!(parse_query("bad|row\n").is_err());
        let absent = parse_query("desk-clock|(none)|1.2.3|1.fc43|noarch|fedora|p.rpm|1|s\n").unwrap();
        assert_eq!(absent[0].epoch, None);
        assert_eq!(absent[0].full_version(), "1.2.3-1.fc43");
    }

    #[test]
    fn transaction_json_rejects_removals_and_unapproved_installs() {
        let plan = parse_transaction(
            r#"{"transaction":[{"action":"Install","nevra":"a-1.0-1.x86_64"},{"action":"Remove","nevra":"b-1.0-1.x86_64"}]}"#,
        )
        .unwrap();
        assert_eq!(plan.install, vec!["a-1.0-1.x86_64"]);
        assert_eq!(plan.other, vec!["Remove:b-1.0-1.x86_64"]);
        assert!(!plan.approved(&["a-1.0-1.x86_64".to_owned()]));
        let clean = parse_transaction(r#"{"packages":[{"action":"Install","nevra":"a-1.0-1.x86_64"}]}"#).unwrap();
        assert!(clean.approved(&["a-1.0-1.x86_64".to_owned()]));
        let stored = parse_transaction(r#"{"rpms":[{"action":"Install","nevra":"a-2:1.0-1.x86_64"}]}"#).unwrap();
        assert_eq!(stored.install, vec!["a-2:1.0-1.x86_64"]);
    }

    #[test]
    fn transaction_json_accepts_upgrades_of_guest_libraries() {
        let plan = parse_transaction(
            r#"{"rpms":[{"action":"Upgrade","nevra":"lib-0:2.0-1.x86_64"},{"action":"Replaced","nevra":"lib-0:1.0-1.x86_64"}]}"#,
        )
        .unwrap();
        assert_eq!(plan.install, vec!["lib-0:2.0-1.x86_64"]);
        assert!(plan.other.is_empty());
        assert!(!plan.approved(&[]));
    }

    #[test]
    fn transaction_local_files_excludes_only_commandline_packages() {
        let text = r#"{"rpms":[
            {"nevra":"desk-clock-1:1.2.3-1.fc43.x86_64","action":"Install","repo_id":"@commandline","package_path":"./packages/payload.rpm"},
            {"nevra":"zenity-4.0-1.fc43.x86_64","action":"Install","repo_id":"fedora","package_path":"./packages/zenity-4.0-1.fc43.x86_64.rpm"}
        ]}"#;
        assert_eq!(transaction_local_files(text), vec!["payload.rpm"]);
        assert!(transaction_local_files("not json").is_empty());
    }
}
