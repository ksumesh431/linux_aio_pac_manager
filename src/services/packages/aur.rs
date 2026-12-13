//! AUR recipe source, snapshot inspection and disposable native builds.
//!
//! AUR is a recipe source, never a pacman binary mirror. Nothing here sources a
//! PKGBUILD or runs a package tool during preview. The only code execution is
//! the explicit, acknowledged build inside a disposable unprivileged builder.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::services::library::sha256_hex;
use crate::services::packages::pacman;
use laravel::time::ToSpan;

pub const KIND_AUR: &str = "aur";
pub const PROFILE_ARCH: &str = "arch";
pub const TRUST_RECIPE: &str = "recipe";
pub const ACK_REVIEWED_RECIPE: &str = "reviewed_recipe";
pub const BUILDER_IMAGE: &str = "localhost/aio-arch-builder:dev";
pub const BUILDER_IMAGE_DIGEST: &str = "sha256:6eff6d66053df100242fec79046c05053bedcf3d6da7b017597dd2095c130b76";
pub const BUILDER_MEMORY_MB: u64 = 512;
pub const BUILDER_CPUS: u32 = 1;
pub const BUILDER_PIDS: u32 = 128;
pub const BUILDER_TIMEOUT_SECONDS: u64 = 300;

const MAX_INDEX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 1000;
const MAX_SNAPSHOT_BYTES: usize = 8 * 1024 * 1024;
const MAX_RECIPE_TOTAL_BYTES: usize = 16 * 1024 * 1024;
const MAX_RECIPE_FILE_BYTES: usize = 2 * 1024 * 1024;
const MAX_RECIPE_FILES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AurError {
    pub code: &'static str,
    pub message: String,
}

impl AurError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AurSource {
    pub kind: String,
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub verification: AurVerification,
    pub options: AurOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AurVerification {
    pub scheme: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AurOptions {
    pub metadata_path: String,
    pub snapshot_root: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedAurSource {
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub metadata_path: String,
    pub snapshot_root: String,
    pub endpoint_key: String,
    pub cache_key: String,
    pub config_json: String,
    pub verification_json: String,
    pub trust: String,
}

pub fn normalize(definition: &AurSource) -> Result<NormalizedAurSource, AurError> {
    if definition.kind != KIND_AUR || definition.profile != PROFILE_ARCH {
        return Err(AurError::new(
            "unsupported_source",
            "only the Arch AUR recipe profile is supported here",
        ));
    }
    if definition.verification.scheme != "recipe" {
        return Err(AurError::new(
            "unsupported_verification",
            "AUR sources use recipe trust; they have no binary publisher signature",
        ));
    }
    let label = definition.label.trim();
    if label.is_empty() || label.len() > 96 || label.chars().any(char::is_control) {
        return Err(AurError::new("invalid_label", "the source label is invalid"));
    }
    let url = url::Url::parse(&definition.base_url)
        .map_err(|_| AurError::new("invalid_url", "the recipe source URL is invalid"))?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(AurError::new(
            "invalid_url",
            "the recipe source URL must be a clean HTTPS URL",
        ));
    }
    let metadata_path = safe_relative_path(&definition.options.metadata_path, "invalid_metadata_path")?;
    if metadata_path.is_empty() {
        return Err(AurError::new(
            "invalid_metadata_path",
            "the AUR metadata path is missing",
        ));
    }
    let snapshot_root = safe_relative_path(&definition.options.snapshot_root, "invalid_snapshot_root")?;
    let base_url = if definition.base_url.ends_with('/') {
        definition.base_url.clone()
    } else {
        format!("{}/", definition.base_url)
    };
    let endpoint_key = sha256_hex(
        format!("source-v1\0{KIND_AUR}\0{PROFILE_ARCH}\0{base_url}\0{metadata_path}\0{snapshot_root}").as_bytes(),
    );
    let cache_key =
        sha256_hex(format!("aur-cache-v1\0{PROFILE_ARCH}\0{base_url}\0{metadata_path}\0{snapshot_root}").as_bytes());
    let config_json = serde_json::to_string(&serde_json::json!({
        "schema": 1,
        "profile": PROFILE_ARCH,
        "base_url": base_url,
        "options": {
            "metadata_path": metadata_path,
            "snapshot_root": snapshot_root,
        }
    }))
    .map_err(|error| AurError::new("invalid_definition", error.to_string()))?;
    let verification_json = serde_json::to_string(&serde_json::json!({
        "scheme": "recipe",
        "key_id": "",
        "public_key": "",
        "fingerprint": "",
    }))
    .map_err(|error| AurError::new("invalid_definition", error.to_string()))?;
    Ok(NormalizedAurSource {
        profile: PROFILE_ARCH.to_owned(),
        label: label.to_owned(),
        enabled: definition.enabled,
        base_url,
        metadata_path,
        snapshot_root,
        endpoint_key,
        cache_key,
        config_json,
        verification_json,
        trust: TRUST_RECIPE.to_owned(),
    })
}

fn safe_relative_path(value: &str, code: &'static str) -> Result<String, AurError> {
    let value = value.trim();
    if value.len() > 1024 || value.chars().any(char::is_control) {
        return Err(AurError::new(code, "a recipe source path is invalid"));
    }
    let path = Path::new(value);
    if path.is_absolute() {
        return Err(AurError::new(code, "a recipe source path must be relative"));
    }
    for component in path.components() {
        match component {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(AurError::new(code, "a recipe source path escapes its origin"));
            }
        }
    }
    Ok(path
        .components()
        .filter_map(|component| match component {
            Component::Normal(value) => Some(value.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/"))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IndexDocument {
    schema: u32,
    packages: Vec<IndexEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IndexEntry {
    pkgbase: String,
    version: String,
    outputs: Vec<String>,
    snapshot_path: String,
    snapshot_sha256: String,
    snapshot_bytes: u64,
    #[serde(default)]
    maintainer: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    depends: Vec<String>,
    #[serde(default)]
    makedepends: Vec<String>,
    #[serde(default)]
    checkdepends: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AurRecipeEntry {
    pub pkgbase: String,
    pub version: String,
    pub outputs: Vec<String>,
    pub snapshot_path: String,
    pub snapshot_sha256: String,
    pub snapshot_bytes: u64,
    pub maintainer: String,
    pub status: String,
    pub depends: Vec<String>,
    pub makedepends: Vec<String>,
    pub checkdepends: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AurIndex {
    pub entries: Vec<AurRecipeEntry>,
    pub digest: String,
    pub snapshot: String,
}

pub async fn sync_index(source: &NormalizedAurSource) -> Result<AurIndex, AurError> {
    let url = format!("{}{}", source.base_url, source.metadata_path);
    let bytes = fetch_bytes(&url, MAX_INDEX_BYTES, "metadata_fetch_failed").await?;
    let document: IndexDocument = serde_json::from_slice(&bytes).map_err(|error| {
        AurError::new(
            "invalid_metadata",
            format!("the AUR metadata index is not valid JSON: {error}"),
        )
    })?;
    if document.schema != 1 {
        return Err(AurError::new(
            "invalid_metadata",
            "the AUR metadata schema is unsupported",
        ));
    }
    if document.packages.is_empty() || document.packages.len() > MAX_ENTRIES {
        return Err(AurError::new(
            "invalid_metadata",
            "the AUR metadata package count is invalid",
        ));
    }
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in document.packages {
        let recipe = validate_index_entry(source, entry)?;
        if !seen.insert(recipe.pkgbase.clone()) {
            return Err(AurError::new(
                "invalid_metadata",
                "the AUR metadata publishes one package base twice",
            ));
        }
        entries.push(recipe);
    }
    entries.sort_by(|left, right| left.pkgbase.cmp(&right.pkgbase));
    let digest = sha256_hex(&bytes);
    Ok(AurIndex {
        snapshot: digest[..16].to_owned(),
        entries,
        digest,
    })
}

fn validate_index_entry(source: &NormalizedAurSource, entry: IndexEntry) -> Result<AurRecipeEntry, AurError> {
    if !valid_name(&entry.pkgbase) {
        return Err(AurError::new("invalid_metadata", "an AUR package base is invalid"));
    }
    let (_, version, release) =
        pacman::parse_full_version(&entry.version).map_err(|error| AurError::new("invalid_metadata", error.message))?;
    let full = if let Some((epoch, _)) = entry.version.split_once(':') {
        format!("{epoch}:{version}-{release}")
    } else {
        format!("{version}-{release}")
    };
    if entry.outputs.is_empty() || entry.outputs.len() > 64 {
        return Err(AurError::new("invalid_metadata", "an AUR output list is invalid"));
    }
    let mut outputs = Vec::new();
    for output in entry.outputs {
        if !valid_name(&output) || outputs.contains(&output) {
            return Err(AurError::new("invalid_metadata", "an AUR split output is invalid"));
        }
        outputs.push(output);
    }
    let snapshot_path = safe_relative_path(&entry.snapshot_path, "invalid_metadata")?;
    if snapshot_path.is_empty()
        || !snapshot_path.ends_with(".tar.gz")
            && !snapshot_path.ends_with(".tar.xz")
            && !snapshot_path.ends_with(".tar.zst")
            && !snapshot_path.ends_with(".tar.bz2")
    {
        return Err(AurError::new(
            "invalid_metadata",
            "an AUR snapshot path is not a supported archive",
        ));
    }
    if !source.snapshot_root.is_empty() && !snapshot_path.starts_with(&format!("{}/", source.snapshot_root)) {
        return Err(AurError::new(
            "invalid_metadata",
            "an AUR snapshot is outside the source snapshot root",
        ));
    }
    if entry.snapshot_sha256.len() != 64 || !entry.snapshot_sha256.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(AurError::new("invalid_metadata", "an AUR snapshot checksum is invalid"));
    }
    if entry.snapshot_bytes == 0 || entry.snapshot_bytes as usize > MAX_SNAPSHOT_BYTES {
        return Err(AurError::new(
            "invalid_metadata",
            "an AUR snapshot size is outside the bound",
        ));
    }
    for value in [&entry.maintainer, &entry.status] {
        if value.len() > 128 || value.chars().any(char::is_control) {
            return Err(AurError::new("invalid_metadata", "an AUR metadata value is invalid"));
        }
    }
    Ok(AurRecipeEntry {
        pkgbase: entry.pkgbase,
        version: full,
        outputs,
        snapshot_path,
        snapshot_sha256: entry.snapshot_sha256,
        snapshot_bytes: entry.snapshot_bytes,
        maintainer: entry.maintainer,
        status: if entry.status.is_empty() {
            "active".to_owned()
        } else {
            entry.status
        },
        depends: valid_dependencies(&entry.depends)?,
        makedepends: valid_dependencies(&entry.makedepends)?,
        checkdepends: valid_dependencies(&entry.checkdepends)?,
    })
}

fn valid_dependencies(values: &[String]) -> Result<Vec<String>, AurError> {
    let mut output = Vec::new();
    for value in values {
        let value = value.trim();
        if value.is_empty()
            || value.len() > 128
            || value.chars().any(char::is_control)
            || value.contains(char::is_whitespace)
        {
            return Err(AurError::new("invalid_metadata", "an AUR dependency is invalid"));
        }
        if !output.iter().any(|known: &String| known == value) {
            output.push(value.to_owned());
        }
    }
    Ok(output)
}

pub async fn fetch_snapshot(source: &NormalizedAurSource, entry: &AurRecipeEntry) -> Result<Vec<u8>, AurError> {
    let url = format!("{}{}", source.base_url, entry.snapshot_path);
    let base = url::Url::parse(&source.base_url)
        .map_err(|_| AurError::new("invalid_url", "the recipe source URL is invalid"))?;
    let parsed =
        url::Url::parse(&url).map_err(|_| AurError::new("invalid_snapshot", "the AUR snapshot URL is invalid"))?;
    if parsed.scheme() != "https" || parsed.host_str() != base.host_str() || !parsed.path().starts_with(base.path()) {
        return Err(AurError::new(
            "invalid_snapshot",
            "the AUR snapshot is outside the pinned source origin",
        ));
    }
    let bytes = fetch_bytes(&url, MAX_SNAPSHOT_BYTES, "snapshot_fetch_failed").await?;
    if bytes.len() as u64 != entry.snapshot_bytes || sha256_hex(&bytes) != entry.snapshot_sha256 {
        return Err(AurError::new(
            "snapshot_changed",
            "the AUR snapshot does not match its pinned size or SHA-256",
        ));
    }
    Ok(bytes)
}

async fn fetch_bytes(url: &str, limit: usize, code: &'static str) -> Result<Vec<u8>, AurError> {
    let response = laravel::http::client::get(url)
        .timeout(60.seconds())
        .await
        .map_err(|error| AurError::new(code, format!("{url} could not be fetched: {error}")))?;
    if !response.successful() {
        return Err(AurError::new(
            code,
            format!("{url} returned HTTP {}", response.status()),
        ));
    }
    let bytes = response.bytes();
    if bytes.len() > limit {
        return Err(AurError::new(code, "the fetched recipe metadata is too large"));
    }
    Ok(bytes.to_vec())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecipeFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecipeSource {
    pub name: String,
    pub checksum: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecipeSnapshot {
    pub pkgbase: String,
    pub version: String,
    pub epoch: Option<u64>,
    pub pkgver: String,
    pub pkgrel: String,
    pub outputs: Vec<String>,
    pub arch: Vec<String>,
    pub depends: Vec<String>,
    pub makedepends: Vec<String>,
    pub checkdepends: Vec<String>,
    pub provides: Vec<String>,
    pub conflicts: Vec<String>,
    pub replaces: Vec<String>,
    pub sources: Vec<RecipeSource>,
    pub files: Vec<RecipeFile>,
    pub graph_digest: String,
    pub snapshot_sha256: String,
    #[serde(skip)]
    pub raw_files: BTreeMap<String, Vec<u8>>,
}

impl RecipeSnapshot {
    #[must_use]
    pub fn selected_output(&self, output: &str) -> Option<&String> {
        self.outputs.iter().find(|value| value.as_str() == output)
    }
}

#[derive(Debug, Clone, Default)]
pub struct RecipeBuild {
    pub output_path: PathBuf,
    pub output_sha256: String,
    pub output_package: Option<pacman::ArchPackage>,
    pub build_seconds: f64,
    pub peak_memory_bytes: Option<u64>,
    pub build_log_tail: String,
}

pub fn inspect_snapshot(bytes: &[u8], expected_sha256: Option<&str>) -> Result<RecipeSnapshot, AurError> {
    if bytes.len() > MAX_SNAPSHOT_BYTES {
        return Err(AurError::new("invalid_snapshot", "the AUR snapshot is too large"));
    }
    let digest = sha256_hex(bytes);
    if let Some(expected) = expected_sha256
        && digest != expected
    {
        return Err(AurError::new("snapshot_changed", "the AUR snapshot SHA-256 changed"));
    }
    let decoded = decompress(bytes)?;
    let mut archive = tar::Archive::new(Cursor::new(decoded));
    let entries = archive
        .entries()
        .map_err(|_| AurError::new("invalid_snapshot", "the AUR snapshot is not a valid tar archive"))?;
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut total = 0_usize;
    for (index, entry) in entries.enumerate() {
        if index >= MAX_RECIPE_FILES {
            return Err(AurError::new(
                "invalid_snapshot",
                "the AUR snapshot has too many entries",
            ));
        }
        let entry =
            entry.map_err(|_| AurError::new("invalid_snapshot", "the AUR snapshot is incomplete or corrupt"))?;
        let path = entry
            .path()
            .map_err(|_| AurError::new("invalid_snapshot", "an AUR snapshot path is invalid"))?
            .to_string_lossy()
            .into_owned();
        let normalized = normalize_entry(&path)?;
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            continue;
        }
        if !kind.is_file() {
            return Err(AurError::new(
                "unsupported_snapshot",
                "the AUR snapshot contains a link or special file",
            ));
        }
        let mut body = Vec::new();
        entry
            .take(MAX_RECIPE_FILE_BYTES as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|_| AurError::new("invalid_snapshot", "an AUR snapshot file is unreadable"))?;
        if body.len() > MAX_RECIPE_FILE_BYTES {
            return Err(AurError::new("invalid_snapshot", "an AUR snapshot file is too large"));
        }
        total += body.len();
        if total > MAX_RECIPE_TOTAL_BYTES {
            return Err(AurError::new(
                "invalid_snapshot",
                "the AUR snapshot expands beyond the bound",
            ));
        }
        if files.insert(normalized, body).is_some() {
            return Err(AurError::new(
                "invalid_snapshot",
                "the AUR snapshot contains a duplicate path",
            ));
        }
    }
    let Some(pkgbuild_path) = files
        .keys()
        .find(|path| path.as_str() == "PKGBUILD" || path.ends_with("/PKGBUILD"))
    else {
        return Err(AurError::new("invalid_snapshot", "the AUR snapshot has no PKGBUILD"));
    };
    let Some(srcinfo_path) = files
        .keys()
        .find(|path| path.as_str() == ".SRCINFO" || path.ends_with("/.SRCINFO"))
    else {
        return Err(AurError::new("invalid_snapshot", "the AUR snapshot has no .SRCINFO"));
    };
    let root = pkgbuild_path
        .trim_end_matches("PKGBUILD")
        .trim_end_matches('/')
        .to_owned();
    if srcinfo_path.trim_end_matches(".SRCINFO").trim_end_matches('/') != root {
        return Err(AurError::new(
            "invalid_snapshot",
            "the AUR PKGBUILD and .SRCINFO are in different directories",
        ));
    }
    if !root.is_empty() && files.keys().any(|path| !path.starts_with(&format!("{root}/"))) {
        return Err(AurError::new(
            "invalid_snapshot",
            "the AUR snapshot contains files outside the recipe directory",
        ));
    }
    let pkgbuild = text_file(&files, pkgbuild_path)?;
    let srcinfo = text_file(&files, srcinfo_path)?;
    let parsed = parse_srcinfo(&srcinfo)?;
    if !root.is_empty() && root.rsplit('/').next() != Some(parsed.pkgbase.as_str()) {
        return Err(AurError::new(
            "invalid_snapshot",
            "the AUR snapshot directory does not match its package base",
        ));
    }
    if root.is_empty() && parsed.pkgbase.contains('/') {
        return Err(AurError::new("invalid_snapshot", "the AUR package base is invalid"));
    }
    let blocklist = [
        "makepkg",
        "yay",
        "paru",
        "pikaur",
        "trizen",
        "sudo ",
        "systemctl",
        "podman",
        "docker",
        "dbus-send",
        "systemd-run",
    ];
    let lowered = pkgbuild.to_ascii_lowercase();
    if let Some(helper) = blocklist.iter().find(|helper| lowered.contains(**helper)) {
        return Err(AurError::new(
            "unsupported_helper",
            format!("the PKGBUILD invokes an unsupported helper or host service: {helper}"),
        ));
    }
    if lowered.contains("pkgver()") {
        return Err(AurError::new(
            "unpinned_source",
            "a generated pkgver() is not an exact reviewed build",
        ));
    }
    let mut allowed: BTreeSet<String> = ["PKGBUILD".to_owned(), ".SRCINFO".to_owned()].into_iter().collect();
    let mut sources = Vec::new();
    for (index, source) in parsed.sources.iter().enumerate() {
        if source.contains("://")
            || source.starts_with("git+")
            || source.starts_with("svn+")
            || source.starts_with("hg+")
            || source.starts_with("bzr+")
        {
            return Err(AurError::new(
                "unsupported_source",
                format!("the AUR source {source} is not a staged local input"),
            ));
        }
        let name = Path::new(source)
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .ok_or_else(|| AurError::new("invalid_srcinfo", "an AUR source name is invalid"))?;
        let checksum = parsed
            .checksums
            .get(index)
            .ok_or_else(|| AurError::new("unpinned_source", "an AUR source has no checksum"))?;
        if checksum == "SKIP" || checksum.is_empty() {
            return Err(AurError::new(
                "unpinned_source",
                "an AUR source is marked SKIP without a pinned checksum",
            ));
        }
        if checksum.len() != 64 || !checksum.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(AurError::new(
                "unsupported_source",
                "only SHA-256 pinned local AUR sources are supported",
            ));
        }
        let file_path = if root.is_empty() {
            name.to_owned()
        } else {
            format!("{root}/{name}")
        };
        let bytes = files
            .get(&file_path)
            .ok_or_else(|| AurError::new("invalid_snapshot", format!("the AUR source {name} is missing")))?;
        if sha256_hex(bytes) != *checksum {
            return Err(AurError::new(
                "invalid_checksum",
                format!("the AUR source {name} does not match its SHA-256"),
            ));
        }
        allowed.insert(file_path);
        sources.push(RecipeSource {
            name: name.to_owned(),
            checksum: checksum.clone(),
        });
    }
    if let Some(install) = parsed.install.as_deref() {
        let path = if root.is_empty() {
            install.to_owned()
        } else {
            format!("{root}/{install}")
        };
        if !files.contains_key(&path) {
            return Err(AurError::new(
                "invalid_snapshot",
                "the declared AUR install file is missing",
            ));
        }
        allowed.insert(path);
    }
    for path in files.keys() {
        if !allowed.contains(path) && path != pkgbuild_path && path != srcinfo_path {
            return Err(AurError::new(
                "unreviewed_input",
                format!("the AUR snapshot contains an undeclared file: {path}"),
            ));
        }
    }
    let mut reviewed_files = Vec::new();
    for (path, bytes) in &files {
        let relative = if root.is_empty() {
            path.clone()
        } else {
            path.trim_start_matches(&format!("{root}/")).to_owned()
        };
        if relative.is_empty() {
            continue;
        }
        let text = std::str::from_utf8(bytes).ok().map(str::to_owned);
        reviewed_files.push(RecipeFile {
            path: relative,
            sha256: sha256_hex(bytes),
            size: bytes.len() as u64,
            text,
        });
    }
    reviewed_files.sort_by(|left, right| left.path.cmp(&right.path));
    let graph_digest = graph_digest(&parsed, &reviewed_files);
    let raw_files = files
        .iter()
        .map(|(path, bytes)| {
            let relative = if root.is_empty() {
                path.clone()
            } else {
                path.trim_start_matches(&format!("{root}/")).to_owned()
            };
            (relative, bytes.clone())
        })
        .collect();
    Ok(RecipeSnapshot {
        pkgbase: parsed.pkgbase,
        version: parsed.version,
        epoch: parsed.epoch,
        pkgver: parsed.pkgver,
        pkgrel: parsed.pkgrel,
        outputs: parsed.outputs,
        arch: parsed.arch,
        depends: parsed.depends,
        makedepends: parsed.makedepends,
        checkdepends: parsed.checkdepends,
        provides: parsed.provides,
        conflicts: parsed.conflicts,
        replaces: parsed.replaces,
        sources,
        files: reviewed_files,
        graph_digest,
        snapshot_sha256: digest,
        raw_files,
    })
}

#[derive(Debug)]
struct SrcInfo {
    pkgbase: String,
    outputs: Vec<String>,
    version: String,
    epoch: Option<u64>,
    pkgver: String,
    pkgrel: String,
    arch: Vec<String>,
    depends: Vec<String>,
    makedepends: Vec<String>,
    checkdepends: Vec<String>,
    provides: Vec<String>,
    conflicts: Vec<String>,
    replaces: Vec<String>,
    sources: Vec<String>,
    checksums: Vec<String>,
    install: Option<String>,
}

fn parse_srcinfo(text: &str) -> Result<SrcInfo, AurError> {
    if text.len() > MAX_RECIPE_FILE_BYTES {
        return Err(AurError::new("invalid_srcinfo", "the .SRCINFO is too large"));
    }
    let mut fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(AurError::new("invalid_srcinfo", "an .SRCINFO line is malformed"));
        };
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() || value.chars().any(char::is_control) {
            return Err(AurError::new("invalid_srcinfo", "an .SRCINFO value is invalid"));
        }
        fields.entry(key.to_owned()).or_default().push(value.to_owned());
    }
    let pkgbase = single(&fields, "pkgbase", "invalid_srcinfo")?;
    if !valid_name(&pkgbase) {
        return Err(AurError::new("invalid_srcinfo", "the AUR package base is invalid"));
    }
    let outputs = fields.get("pkgname").cloned().unwrap_or_default();
    if outputs.is_empty() || outputs.iter().any(|value| !valid_name(value)) {
        return Err(AurError::new("invalid_srcinfo", "the AUR split outputs are invalid"));
    }
    let pkgver = single(&fields, "pkgver", "invalid_srcinfo")?;
    let pkgrel = single(&fields, "pkgrel", "invalid_srcinfo")?;
    let epoch = fields
        .get("epoch")
        .and_then(|values| values.first())
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value != 0);
    let version = match epoch {
        Some(epoch) => format!("{epoch}:{pkgver}-{pkgrel}"),
        None => format!("{pkgver}-{pkgrel}"),
    };
    pacman::parse_full_version(&version).map_err(|error| AurError::new("invalid_srcinfo", error.message))?;
    let arch = fields.get("arch").cloned().unwrap_or_default();
    if arch.is_empty() || !arch.iter().any(|value| value == "x86_64" || value == "any") {
        return Err(AurError::new(
            "incompatible_arch",
            "the AUR recipe does not target x86_64 or any",
        ));
    }
    let sources = fields.get("source").cloned().unwrap_or_default();
    let mut checksums = Vec::new();
    for key in ["sha256sums", "md5sums", "b2sums"] {
        if let Some(values) = fields.get(key) {
            checksums = values.clone();
            break;
        }
    }
    Ok(SrcInfo {
        pkgbase,
        outputs,
        version,
        epoch,
        pkgver,
        pkgrel,
        arch,
        depends: fields.get("depends").cloned().unwrap_or_default(),
        makedepends: fields.get("makedepends").cloned().unwrap_or_default(),
        checkdepends: fields.get("checkdepends").cloned().unwrap_or_default(),
        provides: fields.get("provides").cloned().unwrap_or_default(),
        conflicts: fields.get("conflicts").cloned().unwrap_or_default(),
        replaces: fields.get("replaces").cloned().unwrap_or_default(),
        sources,
        checksums,
        install: fields.get("install").and_then(|values| values.first()).cloned(),
    })
}

fn single(fields: &BTreeMap<String, Vec<String>>, key: &str, code: &'static str) -> Result<String, AurError> {
    fields
        .get(key)
        .and_then(|values| values.first())
        .filter(|value| !value.is_empty())
        .cloned()
        .ok_or_else(|| AurError::new(code, format!("the .SRCINFO {key} is missing")))
}

fn graph_digest(parsed: &SrcInfo, files: &[RecipeFile]) -> String {
    let value = serde_json::json!({
        "schema": 1,
        "pkgbase": parsed.pkgbase,
        "version": parsed.version,
        "outputs": parsed.outputs,
        "arch": parsed.arch,
        "depends": parsed.depends,
        "makedepends": parsed.makedepends,
        "checkdepends": parsed.checkdepends,
        "provides": parsed.provides,
        "conflicts": parsed.conflicts,
        "replaces": parsed.replaces,
        "sources": parsed.sources,
        "checksums": parsed.checksums,
        "files": files.iter().map(|file| serde_json::json!({
            "path": file.path,
            "sha256": file.sha256,
            "size": file.size,
            "text": file.text,
        })).collect::<Vec<_>>(),
    });
    sha256_hex(value.to_string())
}

fn decompress(bytes: &[u8]) -> Result<Vec<u8>, AurError> {
    let reader: Box<dyn Read> = if bytes.starts_with(&[0x1f, 0x8b]) {
        Box::new(flate2::read::GzDecoder::new(bytes))
    } else if bytes.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
        Box::new(xz2::read::XzDecoder::new(bytes))
    } else if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Box::new(
            zstd::stream::read::Decoder::new(bytes)
                .map_err(|_| AurError::new("invalid_snapshot", "the zstd AUR snapshot is invalid"))?,
        )
    } else if bytes.starts_with(b"BZh") {
        Box::new(bzip2::read::BzDecoder::new(bytes))
    } else {
        Box::new(Cursor::new(bytes))
    };
    let mut decoded = Vec::new();
    reader
        .take(MAX_RECIPE_TOTAL_BYTES as u64 * 2)
        .read_to_end(&mut decoded)
        .map_err(|_| AurError::new("invalid_snapshot", "the AUR snapshot is incomplete or corrupt"))?;
    Ok(decoded)
}

fn normalize_entry(path: &str) -> Result<String, AurError> {
    let path = path.trim_start_matches("./").trim_start_matches('/');
    if path.is_empty()
        || path.len() > 1024
        || path.chars().any(char::is_control)
        || path.split('/').any(|part| part == "..")
    {
        return Err(AurError::new("invalid_snapshot", "an AUR snapshot path is unsafe"));
    }
    Ok(path.to_owned())
}

fn text_file(files: &BTreeMap<String, Vec<u8>>, path: &str) -> Result<String, AurError> {
    let bytes = files
        .get(path)
        .ok_or_else(|| AurError::new("invalid_snapshot", "a required AUR recipe file is missing"))?;
    String::from_utf8(bytes.clone()).map_err(|_| AurError::new("invalid_snapshot", "an AUR recipe file is not UTF-8"))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '@' | '_' | '+' | '-' | '.'))
        && name.chars().next().is_some_and(|ch| ch.is_ascii_alphanumeric())
}

/// Return a reachable AUR-only dependency cycle, if one exists.
pub fn dependency_cycle(entries: &[AurRecipeEntry], start: &str) -> Option<Vec<String>> {
    let map: BTreeMap<&str, &AurRecipeEntry> = entries.iter().map(|entry| (entry.pkgbase.as_str(), entry)).collect();
    fn visit<'a>(
        name: &'a str,
        map: &BTreeMap<&'a str, &'a AurRecipeEntry>,
        stack: &mut Vec<&'a str>,
        seen: &mut BTreeSet<&'a str>,
    ) -> Option<Vec<String>> {
        if let Some(index) = stack.iter().position(|known| *known == name) {
            return Some(
                stack[index..]
                    .iter()
                    .map(|value| (*value).to_owned())
                    .chain(std::iter::once(name.to_owned()))
                    .collect(),
            );
        }
        if !seen.insert(name) {
            return None;
        }
        let entry = map.get(name)?;
        stack.push(name);
        for dep in &entry.depends {
            let dep = dependency_name(dep);
            if map.contains_key(dep)
                && let Some(cycle) = visit(dep, map, stack, seen)
            {
                return Some(cycle);
            }
        }
        stack.pop();
        None
    }
    let mut stack = Vec::new();
    let mut seen = BTreeSet::new();
    visit(start, &map, &mut stack, &mut seen)
}

pub fn aur_dependencies(entries: &[AurRecipeEntry], recipe: &AurRecipeEntry) -> Vec<String> {
    let names: BTreeSet<&str> = entries.iter().map(|entry| entry.pkgbase.as_str()).collect();
    recipe
        .depends
        .iter()
        .chain(recipe.makedepends.iter())
        .chain(recipe.checkdepends.iter())
        .map(|value| dependency_name(value).to_owned())
        .filter(|value| names.contains(value.as_str()) && value != &recipe.pkgbase)
        .collect()
}

fn dependency_name(value: &str) -> &str {
    value
        .find(['<', '>', '='])
        .map(|index| &value[..index])
        .unwrap_or(value)
        .trim()
}

pub async fn installed_names(image_id: &str) -> Result<BTreeSet<String>, AurError> {
    let output = crate::services::packages::guest::run_once(
        image_id,
        vec!["/usr/bin/pacman".to_owned(), "-Q".to_owned()],
        Duration::from_secs(30),
    )
    .await
    .map_err(|error| AurError::new(error.code, error.message))?;
    if output.code != Some(0) {
        return Err(AurError::new(
            "builder_unavailable",
            "the package database for the recipe check could not be read",
        ));
    }
    Ok(output
        .stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next().map(str::to_owned))
        .collect())
}

pub async fn check_dependencies(image_id: &str, label: &str, depends: &[String]) -> Result<(), AurError> {
    let installed = installed_names(image_id).await?;
    let missing: Vec<String> = depends
        .iter()
        .map(|value| dependency_name(value).to_owned())
        .filter(|value| !installed.contains(value))
        .collect();
    if !missing.is_empty() {
        return Err(AurError::new(
            "unsupported_dependency",
            format!(
                "the {label} does not provide the exact dependency: {}",
                missing.join(", ")
            ),
        ));
    }
    Ok(())
}

pub async fn verify_builder() -> Result<crate::services::packages::guest::GuestImage, AurError> {
    let image = crate::services::packages::guest::inspect_image(BUILDER_IMAGE)
        .await
        .map_err(|error| AurError::new("builder_unavailable", error.message))?;
    if image.id != BUILDER_IMAGE_DIGEST {
        return Err(AurError::new(
            "builder_changed",
            "the pinned disposable Arch builder image does not match its digest",
        ));
    }
    Ok(image)
}

pub async fn build_recipe(
    profile: &crate::services::packages::guest::GuestProfile,
    operation_key: &str,
    installation_key: &str,
    scratch: &Path,
    recipe: &RecipeSnapshot,
    selected_output: &str,
) -> Result<RecipeBuild, AurError> {
    let image = verify_builder().await?;
    let home = scratch.join("home");
    std::fs::create_dir_all(&home).map_err(|error| AurError::new("storage_failed", error.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700));
    }
    let container =
        crate::services::packages::guest::create_builder(profile, &image.id, operation_key, installation_key, scratch)
            .await
            .map_err(|error| AurError::new(error.code, error.message))?;
    let started = Instant::now();
    let result = async {
        crate::services::packages::guest::start_container(&container)
            .await
            .map_err(|error| AurError::new(error.code, error.message))?;
        let output = crate::services::packages::guest::exec_container(
            &container,
            vec![
                "/usr/bin/env".to_owned(),
                "HOME=/home/builder/build/home".to_owned(),
                "CARCH=x86_64".to_owned(),
                "LC_ALL=C".to_owned(),
                "/usr/bin/makepkg".to_owned(),
                "--noconfirm".to_owned(),
                "--nodeps".to_owned(),
                "--cleanbuild".to_owned(),
                "--clean".to_owned(),
            ],
            Duration::from_secs(BUILDER_TIMEOUT_SECONDS),
        )
        .await
        .map_err(|error| match error.code {
            "provider_timeout" => AurError::new("build_timeout", "the AUR build exceeded its deadline"),
            _ => AurError::new(error.code, error.message),
        })?;
        if output.code != Some(0) {
            return Err(AurError::new(
                "build_failed",
                format!("makepkg failed: {}", tail(&output.stderr)),
            ));
        }
        Ok(output)
    }
    .await;
    let build_seconds = started.elapsed().as_secs_f64();
    let peak_memory = crate::services::packages::guest::container_memory_peak(&container).await;
    let _ = crate::services::packages::guest::remove_container(&container).await;
    let output = result?;
    let mut packages = Vec::new();
    let mut names = BTreeSet::new();
    for entry in std::fs::read_dir(scratch).map_err(|error| AurError::new("build_output_missing", error.to_string()))? {
        let entry = entry.map_err(|error| AurError::new("build_output_missing", error.to_string()))?;
        let path = entry.path();
        let name = path.file_name().and_then(std::ffi::OsStr::to_str).unwrap_or_default();
        if !name.contains(".pkg.tar.") || name.ends_with(".sig") {
            continue;
        }
        let package = pacman::inspect(&path).map_err(|error| AurError::new(error.code, error.message))?;
        names.insert(package.name.clone());
        packages.push((path, package));
    }
    let expected: BTreeSet<String> = recipe.outputs.iter().cloned().collect();
    if names != expected {
        return Err(AurError::new(
            "unexpected_output",
            "the AUR build produced outputs that do not match the reviewed recipe",
        ));
    }
    let (path, package) = packages
        .into_iter()
        .find(|(_, package)| package.name == selected_output)
        .ok_or_else(|| AurError::new("build_output_missing", "the selected AUR output was not produced"))?;
    if package.full_version() != recipe.version || !package.compatible_with(&profile.guest_arch) {
        return Err(AurError::new(
            "output_changed",
            "the AUR output identity does not match the reviewed recipe",
        ));
    }
    let declared: BTreeSet<String> = recipe.depends.iter().cloned().collect();
    let produced: BTreeSet<String> = package.depends.iter().cloned().collect();
    if declared != produced {
        return Err(AurError::new(
            "output_changed",
            "the AUR output dependency set does not match the reviewed recipe",
        ));
    }
    let output_sha256 = package.sha256.clone();
    Ok(RecipeBuild {
        output_path: path,
        output_sha256,
        output_package: Some(package),
        build_seconds,
        peak_memory_bytes: peak_memory,
        build_log_tail: tail(&output.stdout),
    })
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
    fn recipe_names_and_architectures_are_typed() {
        assert!(valid_name("desk-clock-aur"));
        assert!(!valid_name("-bad"));
        assert!(pacman::parse_full_version("1:1.0-1").is_ok());
    }

    #[test]
    fn dependency_cycles_are_detected() {
        let entries = vec![
            AurRecipeEntry {
                pkgbase: "a".to_owned(),
                version: "1-1".to_owned(),
                outputs: vec!["a".to_owned()],
                snapshot_path: "snapshots/a.tar.gz".to_owned(),
                snapshot_sha256: "0".repeat(64),
                snapshot_bytes: 1,
                maintainer: String::new(),
                status: "active".to_owned(),
                depends: vec!["b".to_owned()],
                makedepends: Vec::new(),
                checkdepends: Vec::new(),
            },
            AurRecipeEntry {
                pkgbase: "b".to_owned(),
                version: "1-1".to_owned(),
                outputs: vec!["b".to_owned()],
                snapshot_path: "snapshots/b.tar.gz".to_owned(),
                snapshot_sha256: "1".repeat(64),
                snapshot_bytes: 1,
                maintainer: String::new(),
                status: "active".to_owned(),
                depends: vec!["a".to_owned()],
                makedepends: Vec::new(),
                checkdepends: Vec::new(),
            },
        ];
        assert_eq!(
            dependency_cycle(&entries, "a"),
            Some(vec!["a".to_owned(), "b".to_owned(), "a".to_owned()])
        );
    }
}
