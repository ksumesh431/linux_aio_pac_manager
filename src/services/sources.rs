//! Typed portable source definitions, signed index verification and source changes.

use std::collections::BTreeSet;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, VerifyingKey};
use laravel::db;
use laravel::http::client;
use laravel::model::create;
use laravel::time::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use url::Url;

use crate::models::Source;
use crate::services::library::{generate_key, sha256_hex};
use crate::services::operations::{self, Failure, Intent, KIND_CATALOG_SYNC, Observation};

pub const KIND_PORTABLE: &str = "portable";
pub const PROFILE_PORTABLE: &str = "portable";
pub const TRUST_PINNED: &str = "pinned";
pub const ENVELOPE_NAMESPACE: &[u8] = b"aio-pac/portable/v1\0";
pub const MAX_INDEX_BYTES: usize = 16 * 1024 * 1024;
const MAX_LABEL: usize = 96;
const MAX_PATH: usize = 1024;
const MAX_KEY_ID: usize = 128;
const MAX_ENTRIES: usize = 100_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SourceDefinition {
    pub kind: String,
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub base_url: String,
    pub verification: VerificationInput,
    pub options: PortableOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VerificationInput {
    pub scheme: String,
    pub key_id: String,
    pub public_key: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortableOptions {
    pub index_path: String,
    #[serde(default)]
    pub suite: String,
    #[serde(default)]
    pub components: Vec<String>,
    #[serde(default)]
    pub architectures: Vec<String>,
    #[serde(default)]
    pub release: String,
    #[serde(default)]
    pub repo_id: String,
    #[serde(default)]
    pub repodata: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedSource {
    pub kind: String,
    pub profile: String,
    pub label: String,
    pub base_url: String,
    pub index_path: String,
    pub key_id: String,
    pub public_key: String,
    pub fingerprint: String,
    pub endpoint_key: String,
    #[serde(default)]
    pub cache_key: String,
    pub config_json: String,
    pub verification_json: String,
    pub trust: String,
    pub enabled: bool,
    #[serde(default)]
    pub suite: String,
    #[serde(default)]
    pub components: Vec<String>,
    #[serde(default)]
    pub architectures: Vec<String>,
    #[serde(default)]
    pub deb822: String,
    #[serde(default)]
    pub key_path: String,
    #[serde(default)]
    pub scheme: String,
    #[serde(default)]
    pub release: String,
    #[serde(default)]
    pub repo_id: String,
    #[serde(default)]
    pub repo_file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceSummary {
    pub public_key: String,
    pub kind: String,
    pub profile: String,
    pub label: String,
    pub enabled: bool,
    pub managed: bool,
    pub retired: bool,
    pub revision: i64,
    pub endpoint_label: String,
    pub fingerprint: String,
    pub trust: String,
    pub last_error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PresetBinding {
    pub preset_id: String,
    pub sequence: u64,
    pub digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceChangePlan {
    pub action: String,
    pub source_key: Option<String>,
    pub expected_revision: Option<i64>,
    pub definition: Option<NormalizedSource>,
    pub current: Option<SourceSummary>,
    pub label: String,
    pub endpoint_label: String,
    pub fingerprint: String,
    pub enabled: bool,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub preset: Option<PresetBinding>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFailure {
    pub code: &'static str,
    pub message: String,
}

impl SourceFailure {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Envelope {
    schema: u32,
    key_id: String,
    payload: String,
    signature: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IndexPayload {
    schema: u32,
    sequence: u64,
    issued_at: Timestamp,
    expires_at: Timestamp,
    count: usize,
    entries: Vec<IndexEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IndexEntry {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub provider: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub artifact_path: String,
    pub sha256: String,
    pub download_bytes: u64,
    #[serde(default)]
    pub installed_bytes: Option<u64>,
    #[serde(default)]
    pub icon_path: Option<String>,
    #[serde(default)]
    pub icon_sha256: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct VerifiedIndex {
    pub sequence: u64,
    pub payload_digest: String,
    pub expires_at: Timestamp,
    pub entry_count: usize,
    pub entries: Vec<IndexEntry>,
}

pub const KIND_FLATPAK: &str = "flatpak";
pub const KIND_APT: &str = "apt";
pub const KIND_DNF: &str = "dnf";
pub const KIND_PACMAN: &str = "pacman";
pub const KIND_AUR: &str = "aur";
pub const KIND_APK: &str = "apk";
pub const KIND_XBPS: &str = "xbps";
pub const KIND_SLACKWARE: &str = "slackware";
pub const PROFILE_FEDORA: &str = "fedora";
pub const PROFILE_ARCH: &str = "arch";
pub const PROFILE_ALPINE: &str = "alpine";
pub const PROFILE_VOID: &str = "void";
pub const PROFILE_SLACKWARE: &str = "slackware";
pub const TRUST_PACKAGE_SIGNED: &str = "package_signed";
pub const PROFILE_DEBIAN: &str = "debian";
pub const TRUST_SIGNED_SUITE: &str = "signed_suite";
pub const PROFILE_FLATPAK: &str = "user-remote";
pub const TRUST_GPG: &str = "gpg";

#[cfg(feature = "flatpak")]
fn normalize_flatpak(definition: &SourceDefinition) -> Result<NormalizedSource, SourceFailure> {
    let label = sanitize_text(&definition.label, MAX_LABEL)
        .ok_or_else(|| SourceFailure::new("invalid_label", "the label is empty or unsafe"))?;
    let parsed = Url::parse(&definition.base_url)
        .map_err(|_| SourceFailure::new("invalid_url", "the repository URL is invalid"))?;
    if !matches!(parsed.scheme(), "https" | "file") || parsed.host_str().is_none() && parsed.scheme() == "https" {
        return Err(SourceFailure::new("invalid_url", "the repository URL is invalid"));
    }
    let base_url = if definition.base_url.ends_with('/') {
        definition.base_url.clone()
    } else {
        format!("{}/", definition.base_url)
    };
    if definition.verification.scheme != "gpg" {
        return Err(SourceFailure::new(
            "unsupported_verification",
            "a Flatpak remote needs its GPG signing key",
        ));
    }
    let remote = crate::services::packages::flatpak::remote_name_for_url(&base_url);
    let public_key = definition.verification.public_key.trim().to_owned();
    if public_key.is_empty() || public_key.len() > 1024 * 1024 {
        return Err(SourceFailure::new(
            "invalid_key",
            "the remote signing key is missing or too large",
        ));
    }
    let key_id = if definition.verification.key_id.trim().is_empty() {
        sha256_hex(public_key.as_bytes())[..16].to_owned()
    } else {
        normalize_key_id(&definition.verification.key_id)?
    };
    let endpoint_key = sha256_hex(format!("flatpak\0{base_url}\0{key_id}"));
    let config_json = serde_json::to_string(&json!({
        "schema": 1,
        "base_url": base_url,
        "remote": remote,
        "options": {},
    }))
    .map_err(|error| SourceFailure::new("invalid_definition", error.to_string()))?;
    let verification_json = serde_json::to_string(&json!({
        "scheme": "gpg",
        "key_id": key_id.clone(),
        "public_key": public_key,
        "fingerprint": key_id.clone(),
    }))
    .map_err(|error| SourceFailure::new("invalid_definition", error.to_string()))?;

    Ok(NormalizedSource {
        kind: KIND_FLATPAK.to_owned(),
        profile: PROFILE_FLATPAK.to_owned(),
        label,
        base_url,
        index_path: String::new(),
        key_id: key_id.clone(),
        public_key,
        fingerprint: key_id,
        endpoint_key: endpoint_key.clone(),
        cache_key: endpoint_key,
        config_json,
        verification_json,
        trust: TRUST_GPG.to_owned(),
        enabled: definition.enabled,
        suite: String::new(),
        components: Vec::new(),
        architectures: Vec::new(),
        deb822: String::new(),
        key_path: String::new(),
        scheme: String::new(),
        release: String::new(),
        repo_id: String::new(),
        repo_file: String::new(),
    })
}

/// Build a reviewed source definition from a parsed `.flatpakrepo` file.
#[cfg(feature = "flatpak")]
pub fn flatpak_definition_from_repo(
    repo: &crate::services::packages::flatpak::FlatpakRepoFile,
    label: Option<&str>,
) -> SourceDefinition {
    let host = Url::parse(&repo.url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| "Flatpak repository".to_owned());
    SourceDefinition {
        kind: KIND_FLATPAK.to_owned(),
        profile: PROFILE_FLATPAK.to_owned(),
        label: label.map(str::to_owned).or_else(|| repo.title.clone()).unwrap_or(host),
        enabled: true,
        base_url: repo.url.clone(),
        verification: VerificationInput {
            scheme: "gpg".to_owned(),
            key_id: String::new(),
            public_key: repo.gpg_key.clone().unwrap_or_default(),
        },
        options: PortableOptions {
            index_path: String::new(),
            ..PortableOptions::default()
        },
    }
}

/// Remote name recorded for a stored Flatpak source.
#[cfg(feature = "flatpak")]
pub fn flatpak_remote_name(source: &Source) -> Option<String> {
    let config: serde_json::Value = serde_json::from_str(&source.config_json).ok()?;
    config.get("remote").and_then(|value| value.as_str()).map(str::to_owned)
}

#[cfg(feature = "flatpak")]
fn validate_flatpak_definition(definition: &NormalizedSource) -> Result<(), SourceFailure> {
    let remote = crate::services::packages::flatpak::find_remote(
        &crate::services::packages::flatpak::remote_name_for_url(&definition.base_url),
    )
    .map_err(|error| SourceFailure::new(error.code, error.message))?;
    if let Some(remote) = remote {
        return Err(SourceFailure::new(
            "managed_elsewhere",
            format!(
                "a user Flatpak remote already points at this repository: {}",
                remote.name
            ),
        ));
    }
    Ok(())
}

#[cfg(not(feature = "flatpak"))]
fn validate_flatpak_definition(_definition: &NormalizedSource) -> Result<(), SourceFailure> {
    Err(SourceFailure::new(
        "provider_unavailable",
        "this build does not include the Flatpak provider",
    ))
}

#[cfg(feature = "flatpak")]
fn apply_flatpak_source(definition: &NormalizedSource) -> Result<(), Failure> {
    crate::services::packages::flatpak::add_remote(
        &crate::services::packages::flatpak::remote_name_for_url(&definition.base_url),
        &definition.base_url,
        Some(&definition.public_key),
    )
    .map_err(|error| Failure::Known(error.code.to_owned()))
}

#[cfg(not(feature = "flatpak"))]
fn apply_flatpak_source(_definition: &NormalizedSource) -> Result<(), Failure> {
    Err(Failure::Known("provider_unavailable".to_owned()))
}

#[cfg(feature = "flatpak")]
fn rollback_flatpak_source(definition: &NormalizedSource) {
    let _ = crate::services::packages::flatpak::remove_remote(
        &crate::services::packages::flatpak::remote_name_for_url(&definition.base_url),
    );
}

#[cfg(not(feature = "flatpak"))]
fn rollback_flatpak_source(_definition: &NormalizedSource) {}

#[cfg(feature = "flatpak")]
fn observe_flatpak_source(definition: &NormalizedSource, enabled: bool) -> Observation {
    let name = crate::services::packages::flatpak::remote_name_for_url(&definition.base_url);
    match crate::services::packages::flatpak::find_remote(&name) {
        Ok(Some(remote)) if remote.url.trim_end_matches('/') == definition.base_url.trim_end_matches('/') => {
            if remote.disabled == !enabled {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        Ok(Some(_)) | Ok(None) => Observation::Different,
        Err(_) => Observation::Unknown,
    }
}

#[cfg(not(feature = "flatpak"))]
fn observe_flatpak_source(_definition: &NormalizedSource, _enabled: bool) -> Observation {
    Observation::Unknown
}

fn normalize_apt(definition: &SourceDefinition) -> Result<NormalizedSource, SourceFailure> {
    use crate::services::packages::apt;
    let apt_definition = apt::AptDefinition {
        kind: definition.kind.clone(),
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        verification: apt::AptVerification {
            scheme: definition.verification.scheme.clone(),
            key_id: definition.verification.key_id.clone(),
            public_key: definition.verification.public_key.clone(),
        },
        options: apt::AptOptions {
            suite: definition.options.suite.clone(),
            components: definition.options.components.clone(),
            architectures: definition.options.architectures.clone(),
        },
    };
    let normalized = apt::normalize(&apt_definition).map_err(|error| SourceFailure::new(error.code, error.message))?;
    Ok(NormalizedSource {
        kind: KIND_APT.to_owned(),
        profile: normalized.profile.clone(),
        label: normalized.label.clone(),
        base_url: normalized.base_url.clone(),
        index_path: String::new(),
        key_id: normalized.key_id.clone(),
        public_key: normalized.public_key.clone(),
        fingerprint: normalized.fingerprint.clone(),
        endpoint_key: normalized.endpoint_key.clone(),
        cache_key: normalized.cache_key.clone(),
        config_json: normalized.config_json.clone(),
        verification_json: normalized.verification_json.clone(),
        trust: TRUST_SIGNED_SUITE.to_owned(),
        enabled: normalized.enabled,
        suite: normalized.suite.clone(),
        components: normalized.components.clone(),
        architectures: normalized.architectures.clone(),
        deb822: normalized.deb822.clone(),
        key_path: normalized.key_path.clone(),
        scheme: normalized.scheme.clone(),
        release: String::new(),
        repo_id: String::new(),
        repo_file: String::new(),
    })
}

fn normalize_dnf(definition: &SourceDefinition) -> Result<NormalizedSource, SourceFailure> {
    use crate::services::packages::dnf;
    let dnf_definition = dnf::DnfSource {
        kind: definition.kind.clone(),
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        verification: dnf::DnfVerification {
            scheme: definition.verification.scheme.clone(),
            key_id: definition.verification.key_id.clone(),
            public_key: definition.verification.public_key.clone(),
        },
        options: dnf::DnfOptions {
            release: definition.options.release.clone(),
            repo_id: definition.options.repo_id.clone(),
            architectures: definition.options.architectures.clone(),
        },
    };
    let normalized = dnf::normalize(&dnf_definition).map_err(|error| SourceFailure::new(error.code, error.message))?;
    Ok(NormalizedSource {
        kind: KIND_DNF.to_owned(),
        profile: PROFILE_FEDORA.to_owned(),
        label: normalized.label.clone(),
        base_url: normalized.base_url.clone(),
        index_path: String::new(),
        key_id: normalized.key_id.clone(),
        public_key: normalized.public_key.clone(),
        fingerprint: normalized.fingerprint.clone(),
        endpoint_key: normalized.endpoint_key.clone(),
        cache_key: normalized.cache_key.clone(),
        config_json: normalized.config_json.clone(),
        verification_json: normalized.verification_json.clone(),
        trust: normalized.trust.clone(),
        enabled: normalized.enabled,
        suite: normalized.release.clone(),
        components: Vec::new(),
        architectures: normalized.architectures.clone(),
        deb822: String::new(),
        key_path: normalized.key_path.clone(),
        scheme: definition.verification.scheme.clone(),
        release: normalized.release.clone(),
        repo_id: normalized.repo_id.clone(),
        repo_file: normalized.repo_file.clone(),
    })
}

fn normalize_pacman(definition: &SourceDefinition) -> Result<NormalizedSource, SourceFailure> {
    use crate::services::packages::pacman;
    let pacman_definition = pacman::PacmanSource {
        kind: definition.kind.clone(),
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        verification: pacman::PacmanVerification {
            scheme: definition.verification.scheme.clone(),
            key_id: definition.verification.key_id.clone(),
            public_key: definition.verification.public_key.clone(),
        },
        options: pacman::PacmanOptions {
            repo_id: definition.options.repo_id.clone(),
            architectures: definition.options.architectures.clone(),
            release: definition.options.release.clone(),
        },
    };
    let normalized =
        pacman::normalize(&pacman_definition).map_err(|error| SourceFailure::new(error.code, error.message))?;
    Ok(NormalizedSource {
        kind: KIND_PACMAN.to_owned(),
        profile: PROFILE_ARCH.to_owned(),
        label: normalized.label.clone(),
        base_url: normalized.base_url.clone(),
        index_path: String::new(),
        key_id: normalized.key_id.clone(),
        public_key: normalized.public_key.clone(),
        fingerprint: normalized.fingerprint.clone(),
        endpoint_key: normalized.endpoint_key.clone(),
        cache_key: normalized.cache_key.clone(),
        config_json: normalized.config_json.clone(),
        verification_json: normalized.verification_json.clone(),
        trust: normalized.trust.clone(),
        enabled: normalized.enabled,
        suite: String::new(),
        components: Vec::new(),
        architectures: normalized.architectures.clone(),
        deb822: String::new(),
        key_path: normalized.key_path.clone(),
        scheme: definition.verification.scheme.clone(),
        release: normalized.release.clone(),
        repo_id: normalized.repo_id.clone(),
        repo_file: normalized.pacman_conf.clone(),
    })
}

fn normalize_apk(definition: &SourceDefinition) -> Result<NormalizedSource, SourceFailure> {
    use crate::services::packages::apk;
    let apk_definition = apk::ApkSource {
        kind: definition.kind.clone(),
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        verification: apk::ApkVerification {
            scheme: definition.verification.scheme.clone(),
            key_id: definition.verification.key_id.clone(),
            public_key: definition.verification.public_key.clone(),
        },
        options: apk::ApkOptions {
            branch: definition.options.release.clone(),
            component: definition.options.repo_id.clone(),
            architectures: definition.options.architectures.clone(),
        },
    };
    let normalized = apk::normalize(&apk_definition).map_err(|error| SourceFailure::new(error.code, error.message))?;
    Ok(NormalizedSource {
        kind: KIND_APK.to_owned(),
        profile: PROFILE_ALPINE.to_owned(),
        label: normalized.label.clone(),
        base_url: normalized.base_url.clone(),
        index_path: String::new(),
        key_id: normalized.key_id.clone(),
        public_key: normalized.public_key.clone(),
        fingerprint: normalized.fingerprint.clone(),
        endpoint_key: normalized.endpoint_key.clone(),
        cache_key: normalized.cache_key.clone(),
        config_json: normalized.config_json.clone(),
        verification_json: normalized.verification_json.clone(),
        trust: normalized.trust.clone(),
        enabled: normalized.enabled,
        suite: String::new(),
        components: Vec::new(),
        architectures: normalized.architectures.clone(),
        deb822: String::new(),
        key_path: normalized.key_path.clone(),
        scheme: definition.verification.scheme.clone(),
        release: normalized.branch.clone(),
        repo_id: normalized.component.clone(),
        repo_file: normalized.repositories.clone(),
    })
}

fn normalize_slackware(definition: &SourceDefinition) -> Result<NormalizedSource, SourceFailure> {
    use crate::services::packages::slackware;
    let slack_definition = slackware::SlackwareSource {
        kind: definition.kind.clone(),
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        verification: slackware::SlackVerification {
            scheme: definition.verification.scheme.clone(),
            key_id: definition.verification.key_id.clone(),
            public_key: definition.verification.public_key.clone(),
        },
        options: slackware::SlackOptions {
            release: definition.options.release.clone(),
            architectures: definition.options.architectures.clone(),
            checksums: definition.options.repodata.clone(),
            packages: definition.options.index_path.clone(),
        },
    };
    let normalized =
        slackware::normalize(&slack_definition).map_err(|error| SourceFailure::new(error.code, error.message))?;
    Ok(NormalizedSource {
        kind: KIND_SLACKWARE.to_owned(),
        profile: PROFILE_SLACKWARE.to_owned(),
        label: normalized.label.clone(),
        base_url: normalized.base_url.clone(),
        index_path: normalized.packages.clone(),
        key_id: normalized.key_id.clone(),
        public_key: normalized.public_key.clone(),
        fingerprint: normalized.fingerprint.clone(),
        endpoint_key: normalized.endpoint_key.clone(),
        cache_key: normalized.cache_key.clone(),
        config_json: normalized.config_json.clone(),
        verification_json: normalized.verification_json.clone(),
        trust: normalized.trust.clone(),
        enabled: normalized.enabled,
        suite: String::new(),
        components: Vec::new(),
        architectures: normalized.architectures.clone(),
        deb822: String::new(),
        key_path: normalized.key_path.clone(),
        scheme: definition.verification.scheme.clone(),
        release: normalized.release.clone(),
        repo_id: String::new(),
        repo_file: normalized.checksums.clone(),
    })
}

fn normalize_xbps(definition: &SourceDefinition) -> Result<NormalizedSource, SourceFailure> {
    use crate::services::packages::xbps;
    let xbps_definition = xbps::XbpsSource {
        kind: definition.kind.clone(),
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        verification: xbps::XbpsVerification {
            scheme: definition.verification.scheme.clone(),
            key_id: definition.verification.key_id.clone(),
            public_key: definition.verification.public_key.clone(),
        },
        options: xbps::XbpsOptions {
            release: definition.options.release.clone(),
            architectures: definition.options.architectures.clone(),
            repodata: definition.options.repodata.clone(),
        },
    };
    let normalized =
        xbps::normalize(&xbps_definition).map_err(|error| SourceFailure::new(error.code, error.message))?;
    Ok(NormalizedSource {
        kind: KIND_XBPS.to_owned(),
        profile: PROFILE_VOID.to_owned(),
        label: normalized.label.clone(),
        base_url: normalized.base_url.clone(),
        index_path: String::new(),
        key_id: normalized.key_id.clone(),
        public_key: normalized.public_key.clone(),
        fingerprint: normalized.fingerprint.clone(),
        endpoint_key: normalized.endpoint_key.clone(),
        cache_key: normalized.cache_key.clone(),
        config_json: normalized.config_json.clone(),
        verification_json: normalized.verification_json.clone(),
        trust: normalized.trust.clone(),
        enabled: normalized.enabled,
        suite: String::new(),
        components: Vec::new(),
        architectures: normalized.architectures.clone(),
        deb822: String::new(),
        key_path: normalized.key_path.clone(),
        scheme: definition.verification.scheme.clone(),
        release: normalized.release.clone(),
        repo_id: String::new(),
        repo_file: normalized.repodata.clone(),
    })
}

fn normalize_aur(definition: &SourceDefinition) -> Result<NormalizedSource, SourceFailure> {
    use crate::services::packages::aur;
    let aur_definition = aur::AurSource {
        kind: definition.kind.clone(),
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        verification: aur::AurVerification {
            scheme: definition.verification.scheme.clone(),
        },
        options: aur::AurOptions {
            metadata_path: definition.options.index_path.clone(),
            snapshot_root: definition.options.release.clone(),
        },
    };
    let normalized = aur::normalize(&aur_definition).map_err(|error| SourceFailure::new(error.code, error.message))?;
    Ok(NormalizedSource {
        kind: KIND_AUR.to_owned(),
        profile: PROFILE_ARCH.to_owned(),
        label: normalized.label.clone(),
        base_url: normalized.base_url.clone(),
        index_path: normalized.metadata_path.clone(),
        key_id: String::new(),
        public_key: String::new(),
        fingerprint: String::new(),
        endpoint_key: normalized.endpoint_key.clone(),
        cache_key: normalized.cache_key.clone(),
        config_json: normalized.config_json.clone(),
        verification_json: normalized.verification_json.clone(),
        trust: normalized.trust.clone(),
        enabled: normalized.enabled,
        suite: String::new(),
        components: Vec::new(),
        architectures: Vec::new(),
        deb822: String::new(),
        key_path: String::new(),
        scheme: "recipe".to_owned(),
        release: normalized.snapshot_root.clone(),
        repo_id: String::new(),
        repo_file: String::new(),
    })
}

fn endpoint_label_for(definition: &SourceDefinition) -> String {
    if definition.kind == KIND_AUR {
        format!(
            "{}{}",
            definition.base_url.trim_end_matches('/'),
            definition.options.index_path
        )
    } else if definition.kind == KIND_PACMAN {
        format!(
            "{}{}/os/{}",
            definition.base_url.trim_end_matches('/'),
            definition.options.repo_id,
            definition.options.architectures.first().cloned().unwrap_or_default()
        )
    } else if definition.kind == KIND_APK {
        format!(
            "{}{}/{} [{}]",
            definition.base_url.trim_end_matches('/'),
            definition.options.release,
            definition.options.repo_id,
            definition.options.architectures.join(" ")
        )
    } else if definition.kind == KIND_XBPS || definition.kind == KIND_SLACKWARE {
        format!(
            "{}{} [{}]",
            definition.base_url.trim_end_matches('/'),
            definition.options.release,
            definition.options.architectures.join(" ")
        )
    } else if definition.kind == KIND_DNF {
        format!(
            "{}/{} {} [{}]",
            definition.base_url.trim_end_matches('/'),
            definition.options.release,
            definition.options.repo_id,
            definition.options.architectures.join(" ")
        )
    } else if definition.kind == KIND_APT {
        format!(
            "{}/{} {} [{}]",
            definition.base_url.trim_end_matches('/'),
            definition.options.suite,
            definition.options.components.join(" "),
            definition.options.architectures.join(" ")
        )
    } else {
        format!("{}{}", definition.base_url, definition.options.index_path)
    }
}

fn normalized_endpoint_label(definition: &NormalizedSource) -> String {
    if definition.kind == KIND_AUR {
        format!("{}{}", definition.base_url.trim_end_matches('/'), definition.index_path)
    } else if definition.kind == KIND_PACMAN {
        format!(
            "{}{}/os/{}",
            definition.base_url.trim_end_matches('/'),
            definition.repo_id,
            definition.architectures.first().cloned().unwrap_or_default()
        )
    } else if definition.kind == KIND_APK {
        format!(
            "{}{}/{} [{}]",
            definition.base_url.trim_end_matches('/'),
            definition.release,
            definition.repo_id,
            definition.architectures.join(" ")
        )
    } else if definition.kind == KIND_XBPS || definition.kind == KIND_SLACKWARE {
        format!(
            "{}{} [{}]",
            definition.base_url.trim_end_matches('/'),
            definition.release,
            definition.architectures.join(" ")
        )
    } else if definition.kind == KIND_DNF {
        format!(
            "{}/{} {} [{}]",
            definition.base_url.trim_end_matches('/'),
            definition.release,
            definition.repo_id,
            definition.architectures.join(" ")
        )
    } else if definition.kind == KIND_APT {
        format!(
            "{}/{} {} [{}]",
            definition.base_url.trim_end_matches('/'),
            definition.suite,
            definition.components.join(" "),
            definition.architectures.join(" ")
        )
    } else {
        format!("{}{}", definition.base_url, definition.index_path)
    }
}

/// Rebuild the native DNF view of a normalized source row.
pub fn dnf_definition(definition: &NormalizedSource) -> crate::services::packages::dnf::NormalizedDnfSource {
    crate::services::packages::dnf::NormalizedDnfSource {
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        release: definition.release.clone(),
        repo_id: definition.repo_id.clone(),
        architectures: definition.architectures.clone(),
        key_id: definition.key_id.clone(),
        public_key: definition.public_key.clone(),
        fingerprint: definition.fingerprint.clone(),
        endpoint_key: definition.endpoint_key.clone(),
        cache_key: definition.cache_key.clone(),
        config_json: definition.config_json.clone(),
        verification_json: definition.verification_json.clone(),
        repo_file: definition.repo_file.clone(),
        key_path: definition.key_path.clone(),
        trust: definition.trust.clone(),
    }
}

/// Rebuild the native pacman view of a normalized source row.
pub fn pacman_definition(definition: &NormalizedSource) -> crate::services::packages::pacman::NormalizedPacmanSource {
    crate::services::packages::pacman::NormalizedPacmanSource {
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        repo_id: definition.repo_id.clone(),
        architectures: definition.architectures.clone(),
        release: definition.release.clone(),
        key_id: definition.key_id.clone(),
        public_key: definition.public_key.clone(),
        fingerprint: definition.fingerprint.clone(),
        endpoint_key: definition.endpoint_key.clone(),
        cache_key: definition.cache_key.clone(),
        config_json: definition.config_json.clone(),
        verification_json: definition.verification_json.clone(),
        pacman_conf: definition.repo_file.clone(),
        key_path: definition.key_path.clone(),
        trust: definition.trust.clone(),
        metadata_trust: crate::services::packages::pacman::METADATA_SIGNED.to_owned(),
        official: false,
    }
}

/// Rebuild the native Slackware view of a normalized source row.
pub fn slackware_definition(
    definition: &NormalizedSource,
) -> crate::services::packages::slackware::NormalizedSlackwareSource {
    crate::services::packages::slackware::NormalizedSlackwareSource {
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        release: definition.release.clone(),
        architectures: definition.architectures.clone(),
        key_id: definition.key_id.clone(),
        public_key: definition.public_key.clone(),
        fingerprint: definition.fingerprint.clone(),
        endpoint_key: definition.endpoint_key.clone(),
        cache_key: definition.cache_key.clone(),
        config_json: definition.config_json.clone(),
        verification_json: definition.verification_json.clone(),
        checksums: definition.repo_file.clone(),
        packages: definition.index_path.clone(),
        key_path: definition.key_path.clone(),
        trust: definition.trust.clone(),
        metadata_trust: crate::services::packages::slackware::METADATA_SIGNED_CHECKSUMS.to_owned(),
    }
}

/// Rebuild the native XBPS view of a normalized source row.
pub fn xbps_definition(definition: &NormalizedSource) -> crate::services::packages::xbps::NormalizedXbpsSource {
    crate::services::packages::xbps::NormalizedXbpsSource {
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        release: definition.release.clone(),
        architectures: definition.architectures.clone(),
        key_id: definition.key_id.clone(),
        public_key: definition.public_key.clone(),
        fingerprint: definition.fingerprint.clone(),
        endpoint_key: definition.endpoint_key.clone(),
        cache_key: definition.cache_key.clone(),
        config_json: definition.config_json.clone(),
        verification_json: definition.verification_json.clone(),
        repodata: definition.repo_file.clone(),
        key_path: definition.key_path.clone(),
        trust: definition.trust.clone(),
        metadata_trust: crate::services::packages::xbps::METADATA_PINNED.to_owned(),
    }
}

/// Rebuild the native apk view of a normalized source row.
pub fn apk_definition(definition: &NormalizedSource) -> crate::services::packages::apk::NormalizedApkSource {
    crate::services::packages::apk::NormalizedApkSource {
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        branch: definition.release.clone(),
        component: definition.repo_id.clone(),
        repo_id: definition.repo_id.clone(),
        architectures: definition.architectures.clone(),
        key_id: definition.key_id.clone(),
        public_key: definition.public_key.clone(),
        fingerprint: definition.fingerprint.clone(),
        endpoint_key: definition.endpoint_key.clone(),
        cache_key: definition.cache_key.clone(),
        config_json: definition.config_json.clone(),
        verification_json: definition.verification_json.clone(),
        repositories: definition.repo_file.clone(),
        key_path: definition.key_path.clone(),
        trust: definition.trust.clone(),
        metadata_trust: crate::services::packages::apk::METADATA_SIGNED.to_owned(),
    }
}

/// Rebuild the native AUR view of a normalized source row.
pub fn aur_definition(definition: &NormalizedSource) -> crate::services::packages::aur::NormalizedAurSource {
    crate::services::packages::aur::NormalizedAurSource {
        profile: definition.profile.clone(),
        label: definition.label.clone(),
        enabled: definition.enabled,
        base_url: definition.base_url.clone(),
        metadata_path: definition.index_path.clone(),
        snapshot_root: definition.release.clone(),
        endpoint_key: definition.endpoint_key.clone(),
        cache_key: definition.cache_key.clone(),
        config_json: definition.config_json.clone(),
        verification_json: definition.verification_json.clone(),
        trust: definition.trust.clone(),
    }
}

/// Canonicalize and validate one portable source definition.
pub fn normalize(definition: &SourceDefinition) -> Result<NormalizedSource, SourceFailure> {
    if definition.kind == KIND_FLATPAK {
        #[cfg(feature = "flatpak")]
        {
            return normalize_flatpak(definition);
        }
        #[cfg(not(feature = "flatpak"))]
        {
            return Err(SourceFailure::new(
                "provider_unavailable",
                "this build does not include the Flatpak provider",
            ));
        }
    }
    if definition.kind == KIND_APT {
        return normalize_apt(definition);
    }
    if definition.kind == KIND_DNF {
        return normalize_dnf(definition);
    }
    if definition.kind == KIND_PACMAN {
        return normalize_pacman(definition);
    }
    if definition.kind == KIND_AUR {
        return normalize_aur(definition);
    }
    if definition.kind == KIND_APK {
        return normalize_apk(definition);
    }
    if definition.kind == KIND_XBPS {
        return normalize_xbps(definition);
    }
    if definition.kind == KIND_SLACKWARE {
        return normalize_slackware(definition);
    }
    if definition.kind != KIND_PORTABLE || definition.profile != PROFILE_PORTABLE {
        return Err(SourceFailure::new(
            "unsupported_source",
            "only the portable source kind/profile is available",
        ));
    }
    let label = sanitize_text(&definition.label, MAX_LABEL)
        .ok_or_else(|| SourceFailure::new("invalid_label", "the label is empty or unsafe"))?;
    let base_url = normalize_base_url(&definition.base_url)?;
    let index_path = normalize_index_path(&definition.options.index_path)?;
    if definition.verification.scheme != "ed25519" {
        return Err(SourceFailure::new(
            "unsupported_verification",
            "only a pinned Ed25519 key is supported",
        ));
    }
    let key_id = normalize_key_id(&definition.verification.key_id)?;
    let (public_key, fingerprint, _) = decode_public_key(&definition.verification.public_key)?;
    let endpoint_key = endpoint_key(&base_url, &index_path);
    let config_json = serde_json::to_string(&json!({
        "schema": 1,
        "base_url": base_url,
        "options": { "index_path": index_path },
    }))
    .map_err(|error| SourceFailure::new("invalid_definition", error.to_string()))?;
    let verification_json = serde_json::to_string(&json!({
        "scheme": "ed25519",
        "key_id": key_id,
        "public_key": public_key,
        "fingerprint": fingerprint,
    }))
    .map_err(|error| SourceFailure::new("invalid_definition", error.to_string()))?;

    Ok(NormalizedSource {
        kind: KIND_PORTABLE.to_owned(),
        profile: PROFILE_PORTABLE.to_owned(),
        label,
        base_url,
        index_path,
        key_id,
        public_key,
        fingerprint,
        endpoint_key: endpoint_key.clone(),
        cache_key: endpoint_key,
        config_json,
        verification_json,
        trust: TRUST_PINNED.to_owned(),
        enabled: definition.enabled,
        suite: String::new(),
        components: Vec::new(),
        architectures: Vec::new(),
        deb822: String::new(),
        key_path: String::new(),
        scheme: String::new(),
        release: String::new(),
        repo_id: String::new(),
        repo_file: String::new(),
    })
}

/// Rebuild the editable definition from a stored source row.
pub fn definition_from_row(source: &Source) -> SourceDefinition {
    let config: serde_json::Value = serde_json::from_str(&source.config_json).unwrap_or_default();
    let verification: serde_json::Value = serde_json::from_str(&source.verification_json).unwrap_or_default();
    SourceDefinition {
        kind: source.kind.clone(),
        profile: source.profile.clone(),
        label: source.label.clone(),
        enabled: source.enabled,
        base_url: config
            .get("base_url")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned(),
        verification: VerificationInput {
            scheme: verification
                .get("scheme")
                .and_then(|value| value.as_str())
                .unwrap_or("ed25519")
                .to_owned(),
            key_id: verification
                .get("key_id")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_owned(),
            public_key: verification
                .get("public_key")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_owned(),
        },
        options: PortableOptions {
            index_path: config
                .get("options")
                .and_then(|value| value.get("index_path"))
                .or_else(|| config.get("options").and_then(|value| value.get("metadata_path")))
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_owned(),
            suite: config
                .get("options")
                .and_then(|value| value.get("suite"))
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_owned(),
            release: config
                .get("options")
                .and_then(|value| value.get("release"))
                .or_else(|| config.get("options").and_then(|value| value.get("snapshot_root")))
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_owned(),
            repo_id: config
                .get("options")
                .and_then(|value| value.get("repo_id"))
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_owned(),
            repodata: config
                .get("options")
                .and_then(|value| value.get("repodata"))
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_owned(),
            components: config
                .get("options")
                .and_then(|value| value.get("components"))
                .and_then(|value| value.as_array())
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            architectures: config
                .get("options")
                .and_then(|value| value.get("architectures"))
                .and_then(|value| value.as_array())
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        },
    }
}

pub fn summary_from_row(source: &Source) -> SourceSummary {
    let definition = definition_from_row(source);
    let verification: serde_json::Value = serde_json::from_str(&source.verification_json).unwrap_or_default();
    SourceSummary {
        public_key: source.public_key.clone(),
        kind: source.kind.clone(),
        profile: source.profile.clone(),
        label: source.label.clone(),
        enabled: source.enabled,
        managed: source.managed,
        retired: source.retired_at.is_some(),
        revision: source.revision,
        endpoint_label: endpoint_label_for(&definition),
        fingerprint: verification
            .get("fingerprint")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned(),
        trust: source.trust.clone(),
        last_error_code: source.last_error_code.clone(),
    }
}

/// Build the review for a source add/edit/disable/retire operation.
pub async fn plan_change(intent: &Intent) -> Result<SourceChangePlan, SourceFailure> {
    let action = intent.mode.as_deref().unwrap_or_default();
    match action {
        "add" => {
            let (normalized, preset) = if let Some(preset_id) = intent.preset_id.as_deref() {
                let sequence = intent
                    .preset_sequence
                    .ok_or_else(|| SourceFailure::new("invalid_preset", "the preset sequence is missing"))?;
                let digest = intent
                    .preset_digest
                    .as_deref()
                    .ok_or_else(|| SourceFailure::new("invalid_preset", "the preset digest is missing"))?;
                match Box::pin(crate::services::directory::authorize_add(preset_id, sequence, digest)).await {
                    Ok(crate::services::directory::PresetAuthorization::Add {
                        preset_id,
                        sequence,
                        digest,
                        definition,
                        ..
                    }) => (
                        normalize(&definition)?,
                        Some(PresetBinding {
                            preset_id,
                            sequence,
                            digest,
                        }),
                    ),
                    Ok(crate::services::directory::PresetAuthorization::AlreadyAdded { source_key }) => {
                        return Err(SourceFailure::new(
                            "already_added",
                            format!("this preset is already configured as {source_key}"),
                        ));
                    }
                    Ok(crate::services::directory::PresetAuthorization::Changed { source_key }) => {
                        return Err(SourceFailure::new(
                            "preset_changed",
                            format!("the preset changed; review the update for {source_key}"),
                        ));
                    }
                    Err(error) => return Err(SourceFailure::new(error.code, error.message)),
                }
            } else {
                let definition = intent
                    .source_definition
                    .as_ref()
                    .ok_or_else(|| SourceFailure::new("invalid_definition", "the source definition is missing"))?;
                (normalize(definition)?, None)
            };
            let source_key = intent
                .source_key
                .clone()
                .filter(|key| require_key(key).is_ok())
                .unwrap_or_else(generate_key);
            ensure_endpoint_available(&normalized, None).await?;
            if normalized.kind == KIND_FLATPAK && normalized.enabled {
                validate_flatpak_definition(&normalized)?;
            }
            let effect_kind = normalized.kind.clone();
            let effect_profile = normalized.profile.clone();
            Ok(SourceChangePlan {
                action: action.to_owned(),
                source_key: Some(source_key),
                expected_revision: None,
                label: normalized.label.clone(),
                endpoint_label: normalized_endpoint_label(&normalized),
                fingerprint: normalized.fingerprint.clone(),
                enabled: normalized.enabled,
                current: None,
                definition: Some(normalized.clone()),
                effects: source_effects(action, normalized.enabled, &effect_kind, &effect_profile),
                warnings: {
                    let mut warnings = source_warnings(normalized.enabled);
                    if normalized.kind == KIND_DNF {
                        warnings.push(
                            "Repository metadata is not GPG-signed; only RPM package signatures are trusted."
                                .to_owned(),
                        );
                    } else if normalized.kind == KIND_PACMAN {
                        warnings.push(
                            "Arch repositories are rolling; every reviewed package is bound to a signed sync-database snapshot."
                                .to_owned(),
                        );
                    } else if normalized.kind == KIND_AUR {
                        warnings.push(
                            "This is a recipe source, not a binary repository. Every recipe requires manual review and an acknowledged disposable build."
                                .to_owned(),
                        );
                    } else if normalized.kind == KIND_APK {
                        warnings.push(
                            "Alpine is musl-based; packages run only inside the pinned Alpine guest, never on the glibc host."
                                .to_owned(),
                        );
                    } else if normalized.kind == KIND_XBPS {
                        warnings.push(
                            "Void glibc packages run only inside the pinned Void guest; the repodata and every package signature are pinned."
                                .to_owned(),
                        );
                    } else if normalized.kind == KIND_SLACKWARE {
                        warnings.push(
                            "Slackware pkgtools has no dependency solver; only the single reviewed package on the pinned base is supported."
                                .to_owned(),
                        );
                    }
                    warnings
                },
                preset,
            })
        }
        "edit" => {
            let source_key = intent
                .source_key
                .as_deref()
                .ok_or_else(|| SourceFailure::new("unknown_source", "the source key is missing"))?;
            let current = load_source(source_key).await?;
            require_editable(&current)?;
            let revision = intent
                .expected_revision
                .ok_or_else(|| SourceFailure::new("stale", "the source revision is missing"))?;
            if current.revision != revision {
                return Err(SourceFailure::new("stale", "the source changed; reload it"));
            }
            let candidate = normalize(
                intent
                    .source_definition
                    .as_ref()
                    .ok_or_else(|| SourceFailure::new("invalid_definition", "the source definition is missing"))?,
            )?;
            let (normalized, preset) = if let Some(preset_id) = intent.preset_id.as_deref() {
                let sequence = intent
                    .preset_sequence
                    .ok_or_else(|| SourceFailure::new("invalid_preset", "the preset sequence is missing"))?;
                let digest = intent
                    .preset_digest
                    .as_deref()
                    .ok_or_else(|| SourceFailure::new("invalid_preset", "the preset digest is missing"))?;
                match crate::services::directory::authorize_update(preset_id, sequence, digest, &current.public_key)
                    .await
                {
                    Ok((_, definition)) => {
                        let published = normalize(&definition)?;
                        let mut requested = candidate.clone();
                        let mut expected = published;
                        requested.enabled = true;
                        expected.enabled = true;
                        if requested != expected {
                            return Err(SourceFailure::new(
                                "preset_modified",
                                "the update form differs from the published preset; use Edit first for local changes",
                            ));
                        }
                        (
                            candidate,
                            Some(PresetBinding {
                                preset_id: preset_id.to_owned(),
                                sequence,
                                digest: digest.to_owned(),
                            }),
                        )
                    }
                    Err(error) => return Err(SourceFailure::new(error.code, error.message)),
                }
            } else {
                (candidate, None)
            };
            if normalized.kind != current.kind || normalized.profile != current.profile {
                return Err(SourceFailure::new(
                    "identity_changed",
                    "changing kind or profile requires a new source",
                ));
            }
            ensure_endpoint_available(&normalized, Some(&current.public_key)).await?;
            let effect_kind = normalized.kind.clone();
            let effect_profile = normalized.profile.clone();
            Ok(SourceChangePlan {
                action: action.to_owned(),
                source_key: Some(current.public_key.clone()),
                expected_revision: Some(current.revision),
                label: normalized.label.clone(),
                endpoint_label: normalized_endpoint_label(&normalized),
                fingerprint: normalized.fingerprint.clone(),
                enabled: normalized.enabled,
                current: Some(summary_from_row(&current)),
                definition: Some(normalized.clone()),
                effects: source_effects(action, normalized.enabled, &effect_kind, &effect_profile),
                warnings: {
                    let mut warnings = source_warnings(normalized.enabled);
                    if normalized.kind == KIND_DNF {
                        warnings.push(
                            "Repository metadata is not GPG-signed; only RPM package signatures are trusted."
                                .to_owned(),
                        );
                    } else if normalized.kind == KIND_PACMAN {
                        warnings.push(
                            "Arch repositories are rolling; every reviewed package is bound to a signed sync-database snapshot."
                                .to_owned(),
                        );
                    } else if normalized.kind == KIND_AUR {
                        warnings.push(
                            "This is a recipe source, not a binary repository. Every recipe requires manual review and an acknowledged disposable build."
                                .to_owned(),
                        );
                    } else if normalized.kind == KIND_APK {
                        warnings.push(
                            "Alpine is musl-based; packages run only inside the pinned Alpine guest, never on the glibc host."
                                .to_owned(),
                        );
                    } else if normalized.kind == KIND_XBPS {
                        warnings.push(
                            "Void glibc packages run only inside the pinned Void guest; the repodata and every package signature are pinned."
                                .to_owned(),
                        );
                    } else if normalized.kind == KIND_SLACKWARE {
                        warnings.push(
                            "Slackware pkgtools has no dependency solver; only the single reviewed package on the pinned base is supported."
                                .to_owned(),
                        );
                    }
                    warnings
                },
                preset,
            })
        }
        "disable" | "retire" => {
            let source_key = intent
                .source_key
                .as_deref()
                .ok_or_else(|| SourceFailure::new("unknown_source", "the source key is missing"))?;
            let current = load_source(source_key).await?;
            require_editable(&current)?;
            let revision = intent
                .expected_revision
                .ok_or_else(|| SourceFailure::new("stale", "the source revision is missing"))?;
            if current.revision != revision {
                return Err(SourceFailure::new("stale", "the source changed; reload it"));
            }
            let summary = summary_from_row(&current);
            Ok(SourceChangePlan {
                action: action.to_owned(),
                source_key: Some(current.public_key.clone()),
                expected_revision: Some(current.revision),
                label: summary.label.clone(),
                endpoint_label: summary.endpoint_label.clone(),
                fingerprint: summary.fingerprint.clone(),
                enabled: false,
                current: Some(summary),
                definition: None,
                effects: if action == "retire" {
                    vec![
                        "Retire this source from new installs".to_owned(),
                        "Keep installed copies and historical provenance".to_owned(),
                    ]
                } else {
                    vec!["Disable this source for new installs".to_owned()]
                },
                warnings: Vec::new(),
                preset: None,
            })
        }
        _ => Err(SourceFailure::new("invalid_action", "unsupported source change")),
    }
}

/// Apply one reviewed source change. Enabling performs a bounded signed-index check first.
pub async fn apply_change(plan: &SourceChangePlan) -> Result<(), Failure> {
    match plan.action.as_str() {
        "add" => {
            let definition = plan
                .definition
                .as_ref()
                .ok_or_else(|| Failure::Known("invalid_definition".to_owned()))?;
            let source_key = plan
                .source_key
                .as_deref()
                .ok_or_else(|| Failure::Known("invalid_source".to_owned()))?;
            let validation = if definition.kind == KIND_FLATPAK {
                apply_flatpak_source(definition)?;
                None
            } else if definition.kind == KIND_PACMAN {
                if definition.enabled {
                    crate::services::packages::pacman::verify_source(&pacman_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_AUR {
                if definition.enabled {
                    crate::services::packages::aur::sync_index(&aur_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_APK {
                if definition.enabled {
                    crate::services::packages::apk::verify_source(&apk_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_XBPS {
                if definition.enabled {
                    crate::services::packages::xbps::verify_source(&xbps_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_SLACKWARE {
                if definition.enabled {
                    crate::services::packages::slackware::verify_source(&slackware_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_DNF {
                if definition.enabled {
                    crate::services::packages::dnf::verify_source(&dnf_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_APT {
                if definition.enabled {
                    crate::services::packages::apt::verify_source(
                        &definition.profile,
                        &definition.base_url,
                        &definition.suite,
                        &definition.components,
                        &definition.architectures,
                        &definition.public_key,
                        &definition.scheme,
                    )
                    .await
                    .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.enabled {
                Some(
                    validate_remote(definition)
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?,
                )
            } else {
                None
            };
            let verification_json = verification_json_with_state(definition, validation.as_ref())?;
            let preset_id = plan.preset.as_ref().map(|preset| preset.preset_id.clone());
            let preset_sequence = plan.preset.as_ref().map(|preset| preset.sequence as i64);
            let preset_digest = plan.preset.as_ref().map(|preset| preset.digest.clone());
            let created = create!(Source {
                public_key: source_key.to_owned(),
                kind: definition.kind.clone(),
                profile: definition.profile.clone(),
                label: definition.label.clone(),
                endpoint_key: definition.endpoint_key.clone(),
                config_json: definition.config_json.clone(),
                revision: 1,
                enabled: definition.enabled,
                retired_at: None,
                trust: definition.trust.clone(),
                verification_json,
                managed: true,
                preset_id,
                preset_sequence,
                preset_digest,
                locally_edited: false,
                active_generation: None,
                last_attempt_at: None,
                last_success_at: validation.as_ref().map(|_| laravel::now()),
                last_error_code: None,
                etag: None,
            })
            .await
            .map_err(|error| {
                if definition.kind == KIND_FLATPAK {
                    rollback_flatpak_source(definition);
                }
                if laravel::db::is_unique_violation(&error) {
                    Failure::Known("duplicate_source".to_owned())
                } else {
                    Failure::Known(format!("database:{error}"))
                }
            })?;
            let _ = created;
            if plan.preset.is_some() {
                schedule_preset_sync(source_key, &definition.label).await;
            }
            Ok(())
        }
        "edit" => {
            let definition = plan
                .definition
                .as_ref()
                .ok_or_else(|| Failure::Known("invalid_definition".to_owned()))?;
            let source_key = plan
                .source_key
                .as_deref()
                .ok_or_else(|| Failure::Known("invalid_source".to_owned()))?;
            let current = load_source(source_key)
                .await
                .map_err(|error| Failure::Known(error.code.to_owned()))?;
            require_editable_failure(&current)?;
            if Some(current.revision) != plan.expected_revision {
                return Err(Failure::Known("stale".to_owned()));
            }
            if definition.kind == KIND_FLATPAK && definition.endpoint_key != current.endpoint_key {
                return Err(Failure::Known("identity_changed".to_owned()));
            }
            let validation = if definition.kind == KIND_FLATPAK {
                None
            } else if definition.kind == KIND_PACMAN {
                if definition.enabled {
                    crate::services::packages::pacman::verify_source(&pacman_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_AUR {
                if definition.enabled {
                    crate::services::packages::aur::sync_index(&aur_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_APK {
                if definition.enabled {
                    crate::services::packages::apk::verify_source(&apk_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_XBPS {
                if definition.enabled {
                    crate::services::packages::xbps::verify_source(&xbps_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_SLACKWARE {
                if definition.enabled {
                    crate::services::packages::slackware::verify_source(&slackware_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_DNF {
                if definition.enabled {
                    crate::services::packages::dnf::verify_source(&dnf_definition(definition))
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.kind == KIND_APT {
                if definition.enabled {
                    crate::services::packages::apt::verify_source(
                        &definition.profile,
                        &definition.base_url,
                        &definition.suite,
                        &definition.components,
                        &definition.architectures,
                        &definition.public_key,
                        &definition.scheme,
                    )
                    .await
                    .map_err(|error| Failure::Known(error.code.to_owned()))?;
                }
                None
            } else if definition.enabled {
                Some(
                    validate_remote(definition)
                        .await
                        .map_err(|error| Failure::Known(error.code.to_owned()))?,
                )
            } else {
                None
            };
            if let Some(validation) = validation.as_ref()
                && current_key(&current.verification_json).as_deref() == Some(definition.public_key.as_str())
                && let Some((sequence, digest)) = verification_state(&current.verification_json)
                && (validation.sequence < sequence
                    || (validation.sequence == sequence && validation.payload_digest != digest))
            {
                return Err(Failure::Known("sequence".to_owned()));
            }
            let verification_json = verification_json_with_state(definition, validation.as_ref())?;
            let label = definition.label.clone();
            let endpoint_key = definition.endpoint_key.clone();
            let config_json = definition.config_json.clone();
            let enabled = definition.enabled;
            let trust = definition.trust.clone();
            let revision = plan.expected_revision.unwrap_or(0);
            let validated = validation.is_some();
            let updated = if let Some(preset) = plan.preset.as_ref() {
                let preset_id = preset.preset_id.clone();
                let preset_sequence = preset.sequence as i64;
                let preset_digest = preset.digest.clone();
                db::query!(
                    "UPDATE sources SET label = {label}, endpoint_key = {endpoint_key}, \
                     config_json = {config_json}, verification_json = {verification_json}, \
                     enabled = {enabled}, trust = {trust}, revision = revision + 1, \
                     retired_at = NULL, preset_id = {preset_id}, preset_sequence = {preset_sequence}, \
                     preset_digest = {preset_digest}, locally_edited = FALSE, \
                     last_success_at = CASE WHEN {validated} THEN CURRENT_TIMESTAMP ELSE last_success_at END, \
                     last_error_code = NULL, updated_at = CURRENT_TIMESTAMP \
                     WHERE public_key = {source_key} AND revision = {revision} AND retired_at IS NULL AND managed = TRUE"
                )
                .update()
                .await
            } else {
                db::query!(
                    "UPDATE sources SET label = {label}, endpoint_key = {endpoint_key}, \
                     config_json = {config_json}, verification_json = {verification_json}, \
                     enabled = {enabled}, trust = {trust}, revision = revision + 1, \
                     retired_at = NULL, \
                     locally_edited = CASE WHEN preset_id IS NOT NULL THEN TRUE ELSE locally_edited END, \
                     last_success_at = CASE WHEN {validated} THEN CURRENT_TIMESTAMP ELSE last_success_at END, \
                     last_error_code = NULL, updated_at = CURRENT_TIMESTAMP \
                     WHERE public_key = {source_key} AND revision = {revision} AND retired_at IS NULL AND managed = TRUE"
                )
                .update()
                .await
            }
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
            if updated == 0 {
                return Err(Failure::Known("stale".to_owned()));
            }
            bump_catalog_state().await?;
            Ok(())
        }
        "disable" => update_state(plan, false, false).await,
        "retire" => update_state(plan, false, true).await,
        _ => Err(Failure::Known("invalid_action".to_owned())),
    }
}

async fn schedule_preset_sync(source_key: &str, label: &str) {
    if operations::unresolved_catalog_sync(source_key)
        .await
        .ok()
        .flatten()
        .is_some()
    {
        return;
    }
    let intent = Intent {
        marker: "catalog".to_owned(),
        mode: Some("catalog_sync".to_owned()),
        source_key: Some(source_key.to_owned()),
        expected_revision: Some(1),
        ..Intent::default()
    };
    let _ = operations::submit(&generate_key(), KIND_CATALOG_SYNC, label, intent).await;
}

async fn update_state(plan: &SourceChangePlan, enabled: bool, retire: bool) -> Result<(), Failure> {
    let source_key = plan
        .source_key
        .as_deref()
        .ok_or_else(|| Failure::Known("invalid_source".to_owned()))?;
    let current = load_source(source_key)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    require_editable_failure(&current)?;
    if Some(current.revision) != plan.expected_revision {
        return Err(Failure::Known("stale".to_owned()));
    }
    let updated = if retire {
        db::query!(
            "UPDATE sources SET enabled = FALSE, retired_at = CURRENT_TIMESTAMP, revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {source_key} AND revision = {plan.expected_revision} AND retired_at IS NULL AND managed = TRUE"
        )
        .update()
        .await
    } else {
        db::query!(
            "UPDATE sources SET enabled = {enabled}, revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {source_key} AND revision = {plan.expected_revision} AND retired_at IS NULL AND managed = TRUE"
        )
        .update()
        .await
    }
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if updated == 0 {
        return Err(Failure::Known("stale".to_owned()));
    }
    bump_catalog_state().await?;
    Ok(())
}

async fn bump_catalog_state() -> Result<(), Failure> {
    db::query!("UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1")
        .update()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(())
}

pub async fn observe_change(plan: &SourceChangePlan) -> Observation {
    let Some(source_key) = plan.source_key.as_deref() else {
        return Observation::Unknown;
    };
    let Ok(Some(source)) = Source::query().filter(Source::public_key.eq(source_key)).first().await else {
        return Observation::Absent;
    };
    match plan.action.as_str() {
        "add" | "edit" => {
            let expected_enabled = plan.definition.as_ref().map(|definition| definition.enabled);
            if expected_enabled == Some(source.enabled)
                && plan.definition.as_ref().is_some_and(|definition| {
                    definition.endpoint_key == source.endpoint_key && definition.kind == source.kind
                })
                && source.retired_at.is_none()
            {
                if let Some(definition) = plan.definition.as_ref()
                    && definition.kind == KIND_FLATPAK
                {
                    return observe_flatpak_source(definition, source.enabled);
                }
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        "disable" => {
            if source.enabled {
                Observation::Different
            } else if source.retired_at.is_none() {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        "retire" => {
            if source.retired_at.is_some() {
                Observation::Exact
            } else {
                Observation::Different
            }
        }
        _ => Observation::Unknown,
    }
}

/// Fetch and verify the signed portable index for an enabled source.
pub async fn validate_remote(definition: &NormalizedSource) -> Result<VerifiedIndex, SourceFailure> {
    let base =
        Url::parse(&definition.base_url).map_err(|_| SourceFailure::new("invalid_url", "the base URL is invalid"))?;
    let url = base
        .join(&definition.index_path)
        .map_err(|_| SourceFailure::new("invalid_url", "the index path is invalid"))?;
    let response = client::get(url.as_str())
        .timeout(5.seconds())
        .await
        .map_err(|error| SourceFailure::new("unreachable", format!("the source could not be reached: {error}")))?;
    if !response.successful() {
        return Err(SourceFailure::new(
            "unreachable",
            format!("the source returned HTTP {}", response.status()),
        ));
    }
    let final_url = Url::parse(response.url())
        .map_err(|_| SourceFailure::new("endpoint_changed", "the final source URL is invalid"))?;
    if final_url.scheme() != "https"
        || final_url.host_str() != base.host_str()
        || final_url.port_or_known_default() != base.port_or_known_default()
    {
        return Err(SourceFailure::new(
            "endpoint_changed",
            "the verified index moved to a different origin",
        ));
    }
    let body = response.bytes();
    if body.len() > MAX_INDEX_BYTES {
        return Err(SourceFailure::new("index_too_large", "the signed index is too large"));
    }
    verify_envelope(body, &definition.key_id, &definition.public_key)
}

/// Open and verify one signed envelope, returning the exact decoded payload bytes.
///
/// Portable indexes and the Popular directory share this parser but must use
/// distinct namespaces and trust roots.
pub fn verify_signed_bytes(
    bytes: &[u8],
    namespace: &[u8],
    expected_key_id: &str,
    public_key: &str,
    max_payload: usize,
) -> Result<Vec<u8>, SourceFailure> {
    if bytes.len() > max_payload {
        return Err(SourceFailure::new(
            "index_too_large",
            "the signed document is too large",
        ));
    }
    let envelope: Envelope = serde_json::from_slice(bytes)
        .map_err(|_| SourceFailure::new("invalid_envelope", "the signed envelope is malformed"))?;
    if envelope.schema != 1 || envelope.key_id != expected_key_id {
        return Err(SourceFailure::new(
            "invalid_envelope",
            "the envelope schema or key id is wrong",
        ));
    }
    let payload = STANDARD
        .decode(envelope.payload)
        .map_err(|_| SourceFailure::new("invalid_envelope", "the payload is not valid base64"))?;
    let signature_bytes = STANDARD
        .decode(envelope.signature)
        .map_err(|_| SourceFailure::new("invalid_envelope", "the signature is not valid base64"))?;
    if payload.len() > max_payload {
        return Err(SourceFailure::new(
            "index_too_large",
            "the decoded document is too large",
        ));
    }
    let (_, _, key_bytes) = decode_public_key(public_key)?;
    let verifying = VerifyingKey::from_bytes(&key_bytes)
        .map_err(|_| SourceFailure::new("invalid_verification", "the public key is invalid"))?;
    let signature = Signature::from_slice(&signature_bytes)
        .map_err(|_| SourceFailure::new("invalid_signature", "the signature shape is invalid"))?;
    let mut signed = namespace.to_vec();
    signed.extend_from_slice(&payload);
    verifying
        .verify_strict(&signed, &signature)
        .map_err(|_| SourceFailure::new("invalid_signature", "the document signature is invalid"))?;
    Ok(payload)
}

pub fn verify_envelope(bytes: &[u8], expected_key_id: &str, public_key: &str) -> Result<VerifiedIndex, SourceFailure> {
    let payload = verify_signed_bytes(bytes, ENVELOPE_NAMESPACE, expected_key_id, public_key, MAX_INDEX_BYTES)?;
    let parsed: IndexPayload = serde_json::from_slice(&payload)
        .map_err(|_| SourceFailure::new("invalid_index", "the signed index payload is malformed"))?;
    if parsed.schema != 1 {
        return Err(SourceFailure::new("invalid_index", "unsupported index schema"));
    }
    if parsed.sequence == 0 {
        return Err(SourceFailure::new(
            "invalid_index",
            "the index sequence is not positive",
        ));
    }
    if parsed.entries.len() > MAX_ENTRIES {
        return Err(SourceFailure::new("index_too_large", "the index has too many entries"));
    }
    if parsed.count != parsed.entries.len() {
        return Err(SourceFailure::new(
            "invalid_index",
            "the index count does not match its entries",
        ));
    }
    let now = laravel::now().timestamp().as_second();
    let issued = parsed.issued_at.as_second();
    let expires = parsed.expires_at.as_second();
    if issued > now + 300 {
        return Err(SourceFailure::new("invalid_index", "the index is issued in the future"));
    }
    if expires <= issued {
        return Err(SourceFailure::new("invalid_index", "the index expiry is invalid"));
    }
    if expires <= now {
        return Err(SourceFailure::new("expired_index", "the signed index has expired"));
    }
    if expires - issued > 30 * 24 * 60 * 60 {
        return Err(SourceFailure::new("invalid_index", "the index validity is too long"));
    }
    let mut ids = BTreeSet::new();
    for entry in &parsed.entries {
        validate_entry(entry)?;
        if !ids.insert(entry.id.clone()) {
            return Err(SourceFailure::new("invalid_index", "the index repeats an entry id"));
        }
    }
    Ok(VerifiedIndex {
        sequence: parsed.sequence,
        payload_digest: hex(&Sha256::digest(&payload)),
        expires_at: parsed.expires_at,
        entry_count: parsed.entries.len(),
        entries: parsed.entries,
    })
}

fn validate_entry(entry: &IndexEntry) -> Result<(), SourceFailure> {
    if !matches!(entry.provider.as_str(), "appimage" | "tar") {
        return Err(SourceFailure::new(
            "invalid_index",
            "an entry has an unsupported provider",
        ));
    }
    for (name, value) in [
        ("id", entry.id.as_str()),
        ("name", entry.name.as_str()),
        ("version", entry.version.as_str()),
        ("arch", entry.arch.as_str()),
        ("channel", entry.channel.as_str()),
    ] {
        if value.is_empty() || value.len() > 255 || value.chars().any(char::is_control) {
            return Err(SourceFailure::new(
                "invalid_index",
                format!("an entry has an invalid {name}"),
            ));
        }
    }
    if entry.name.len() > 160 || entry.summary.len() > 500 || entry.summary.chars().any(char::is_control) {
        return Err(SourceFailure::new("invalid_index", "an entry has invalid display text"));
    }
    if !safe_relative(&entry.artifact_path) {
        return Err(SourceFailure::new("invalid_index", "an artifact path is unsafe"));
    }
    if entry.sha256.len() != 64
        || !entry
            .sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(SourceFailure::new("invalid_index", "an artifact digest is invalid"));
    }
    if entry.download_bytes == 0 || entry.download_bytes > 4 * 1024 * 1024 * 1024 {
        return Err(SourceFailure::new("invalid_index", "an artifact size is invalid"));
    }
    if entry
        .installed_bytes
        .is_some_and(|bytes| bytes == 0 || bytes > 16 * 1024 * 1024 * 1024)
    {
        return Err(SourceFailure::new("invalid_index", "an installed size is invalid"));
    }
    match (&entry.icon_path, &entry.icon_sha256) {
        (Some(path), Some(digest)) => {
            if !safe_relative(path) {
                return Err(SourceFailure::new("invalid_index", "an icon path is unsafe"));
            }
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            {
                return Err(SourceFailure::new("invalid_index", "an icon digest is invalid"));
            }
        }
        (None, None) => {}
        _ => {
            return Err(SourceFailure::new("invalid_index", "an icon path requires its digest"));
        }
    }
    if entry.aliases.len() > 16
        || entry
            .aliases
            .iter()
            .any(|alias| alias.is_empty() || alias.len() > 160 || alias.chars().any(char::is_control))
    {
        return Err(SourceFailure::new("invalid_index", "an entry has invalid aliases"));
    }
    Ok(())
}

fn source_effects(action: &str, enabled: bool, kind: &str, profile: &str) -> Vec<String> {
    let apt = kind == KIND_APT;
    let family = match profile {
        "ubuntu" => "Ubuntu",
        "fedora" => "Fedora",
        "arch" => "Arch",
        "alpine" => "Alpine",
        "void" => "Void",
        "slackware" => "Slackware",
        _ => "Debian",
    };
    let mut effects = vec![
        if action == "add" {
            if kind == KIND_DNF {
                "Create a Fedora DNF source definition".to_owned()
            } else if kind == KIND_PACMAN {
                "Create an Arch pacman source definition".to_owned()
            } else if kind == KIND_AUR {
                "Create an AUR recipe source (never a binary pacman mirror)".to_owned()
            } else if kind == KIND_APK {
                "Create an Alpine apk source definition".to_owned()
            } else if kind == KIND_XBPS {
                "Create a Void XBPS source definition".to_owned()
            } else if kind == KIND_SLACKWARE {
                "Create a Slackware release-tree source definition".to_owned()
            } else if apt {
                format!(
                    "Create {} {family} APT source definition",
                    if family == "Ubuntu" { "an" } else { "a" }
                )
            } else {
                "Create a portable source definition".to_owned()
            }
        } else if kind == KIND_DNF {
            "Update the Fedora DNF source definition".to_owned()
        } else if kind == KIND_PACMAN {
            "Update the Arch pacman source definition".to_owned()
        } else if kind == KIND_AUR {
            "Update the AUR recipe source (never a binary pacman mirror)".to_owned()
        } else if kind == KIND_APK {
            "Update the Alpine apk source definition".to_owned()
        } else if kind == KIND_XBPS {
            "Update the Void XBPS source definition".to_owned()
        } else if kind == KIND_SLACKWARE {
            "Update the Slackware release-tree source definition".to_owned()
        } else if apt {
            format!("Update the {family} APT source definition")
        } else {
            "Update the portable source definition".to_owned()
        },
        "Keep installed applications and their receipts unchanged".to_owned(),
    ];
    if enabled {
        effects.push(if kind == KIND_DNF {
            "Fetch the repository metadata with DNF5; package signatures are enforced when an RPM is installed"
                .to_owned()
        } else if kind == KIND_PACMAN {
            "Verify the signed Arch sync database and record a coherent rolling snapshot".to_owned()
        } else if kind == KIND_AUR {
            "Fetch bounded AUR recipe metadata; every package remains manual review only".to_owned()
        } else if kind == KIND_APK {
            "Verify the signed Alpine index and record its exact package checksums".to_owned()
        } else if kind == KIND_XBPS {
            "Verify the pinned Void repodata and record exact package versions and hashes".to_owned()
        } else if kind == KIND_SLACKWARE {
            "Verify the signed Slackware release tree and record exact package hashes".to_owned()
        } else if apt {
            "Fetch and verify the signed InRelease and suite scope before enabling".to_owned()
        } else {
            "Fetch and verify the signed portable index before enabling".to_owned()
        });
    } else {
        effects.push("Store the draft disabled without contacting the source".to_owned());
    }
    effects
}

fn source_warnings(enabled: bool) -> Vec<String> {
    if enabled {
        vec!["The public key is a local trust choice; changing it requires a new review.".to_owned()]
    } else {
        vec!["This draft is not verified and cannot supply offers until enabled.".to_owned()]
    }
}

async fn ensure_endpoint_available(definition: &NormalizedSource, own_key: Option<&str>) -> Result<(), SourceFailure> {
    if let Some(existing) = Source::query()
        .filter(Source::endpoint_key.eq(&definition.endpoint_key))
        .filter(Source::retired_at.is_null())
        .first()
        .await
        .map_err(|error| SourceFailure::new("database", error.to_string()))?
        && Some(existing.public_key.as_str()) != own_key
    {
        let existing_verification: serde_json::Value =
            serde_json::from_str(&existing.verification_json).unwrap_or_default();
        let existing_key = existing_verification
            .get("public_key")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        if existing_key == definition.public_key {
            return Err(SourceFailure::new(
                "duplicate_source",
                "this source is already configured",
            ));
        }
        return Err(SourceFailure::new(
            "trust_conflict",
            "the same endpoint is already configured with a different key",
        ));
    }
    Ok(())
}

async fn load_source(source_key: &str) -> Result<Source, SourceFailure> {
    if require_key(source_key).is_err() {
        return Err(SourceFailure::new("unknown_source", "the source key is invalid"));
    }
    Source::query()
        .filter(Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(|error| SourceFailure::new("database", error.to_string()))?
        .ok_or_else(|| SourceFailure::new("unknown_source", "the source does not exist"))
}

fn require_editable(source: &Source) -> Result<(), SourceFailure> {
    if !source.managed {
        return Err(SourceFailure::new("not_owned", "this source is managed elsewhere"));
    }
    if source.retired_at.is_some() {
        return Err(SourceFailure::new("retired", "this source was retired"));
    }
    Ok(())
}

fn require_editable_failure(source: &Source) -> Result<(), Failure> {
    if !source.managed || source.retired_at.is_some() {
        return Err(Failure::Known("not_owned".to_owned()));
    }
    Ok(())
}

fn current_key(verification_json: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(verification_json)
        .ok()?
        .get("public_key")?
        .as_str()
        .map(str::to_owned)
}

fn verification_state(verification_json: &str) -> Option<(u64, String)> {
    let value: serde_json::Value = serde_json::from_str(verification_json).ok()?;
    Some((
        value.get("validated_sequence")?.as_u64()?,
        value.get("validated_digest")?.as_str()?.to_owned(),
    ))
}

fn verification_json_with_state(
    definition: &NormalizedSource,
    validation: Option<&VerifiedIndex>,
) -> Result<String, Failure> {
    let mut value: serde_json::Value = serde_json::from_str(&definition.verification_json)
        .map_err(|error| Failure::Known(format!("invalid_verification:{error}")))?;
    if let Some(validation) = validation {
        value["validated_sequence"] = json!(validation.sequence);
        value["validated_digest"] = json!(validation.payload_digest);
        value["validated_at"] = json!(laravel::now().to_string());
        value["expires_at"] = json!(validation.expires_at.to_string());
        value["entry_count"] = json!(validation.entry_count);
    }
    Ok(value.to_string())
}

fn normalize_base_url(value: &str) -> Result<String, SourceFailure> {
    if value.contains("%2e") || value.contains("%2E") || value.contains("%2f") || value.contains("%2F") {
        return Err(SourceFailure::new(
            "invalid_url",
            "the base URL contains encoded separators",
        ));
    }
    let mut url = Url::parse(value).map_err(|_| SourceFailure::new("invalid_url", "the base URL is invalid"))?;
    if url.scheme() != "https" {
        return Err(SourceFailure::new("invalid_url", "the source base URL must use HTTPS"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(SourceFailure::new(
            "invalid_url",
            "the base URL must not contain credentials",
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(SourceFailure::new(
            "invalid_url",
            "the base URL must not contain a query or fragment",
        ));
    }
    if url.host_str().is_none() {
        return Err(SourceFailure::new("invalid_url", "the base URL needs a host"));
    }
    if url.path().split('/').any(|part| part == "." || part == "..") {
        return Err(SourceFailure::new("invalid_url", "the base URL contains traversal"));
    }
    if url.port() == Some(443) {
        let _ = url.set_port(None);
    }
    let path = url.path().trim_end_matches('/').to_owned();
    url.set_path(&format!("{path}/"));
    Ok(url.to_string())
}

fn normalize_index_path(value: &str) -> Result<String, SourceFailure> {
    let value = value.trim();
    if !safe_relative(value) || value.len() > MAX_PATH {
        return Err(SourceFailure::new(
            "invalid_index_path",
            "the index path must be a bounded relative path",
        ));
    }
    Ok(value.to_owned())
}

pub(crate) fn normalize_key_id(value: &str) -> Result<String, SourceFailure> {
    let value = value.trim();
    if value.is_empty()
        || value.len() > MAX_KEY_ID
        || !value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | ':'))
    {
        return Err(SourceFailure::new("invalid_key_id", "the key id is invalid"));
    }
    Ok(value.to_owned())
}

pub(crate) fn decode_public_key(value: &str) -> Result<(String, String, [u8; 32]), SourceFailure> {
    let value = value.trim();
    let bytes = if value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        let mut bytes = Vec::with_capacity(32);
        for index in (0..64).step_by(2) {
            bytes.push(
                u8::from_str_radix(&value[index..index + 2], 16)
                    .map_err(|_| SourceFailure::new("invalid_key", "the public key is invalid"))?,
            );
        }
        bytes
    } else {
        STANDARD
            .decode(value)
            .map_err(|_| SourceFailure::new("invalid_key", "the public key is not valid base64"))?
    };
    let bytes: [u8; 32] = bytes
        .try_into()
        .map_err(|_| SourceFailure::new("invalid_key", "the Ed25519 public key must be 32 bytes"))?;
    let encoded = STANDARD.encode(bytes);
    let fingerprint = hex(&Sha256::digest(bytes));
    Ok((encoded, fingerprint, bytes))
}

fn endpoint_key(base_url: &str, index_path: &str) -> String {
    sha256_hex(format!(
        "source-v1\0{KIND_PORTABLE}\0{PROFILE_PORTABLE}\0{base_url}\0{index_path}"
    ))
}

pub(crate) fn safe_relative(value: &str) -> bool {
    if value.is_empty()
        || value.len() > MAX_PATH
        || value.starts_with('/')
        || value.contains('\\')
        || value.contains('?')
        || value.contains('#')
        || value.chars().any(char::is_control)
    {
        return false;
    }
    value
        .split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

pub(crate) fn sanitize_text(value: &str, limit: usize) -> Option<String> {
    let cleaned: String = value
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(limit)
        .collect();
    if cleaned.is_empty() { None } else { Some(cleaned) }
}

fn require_key(value: &str) -> Result<(), ()> {
    if value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        Ok(())
    } else {
        Err(())
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}
