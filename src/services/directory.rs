//! Verified web-published Popular repository directory.
//!
//! The directory is a signed suggestion list, never executable configuration. It
//! shares the small signed-envelope parser with portable indexes but uses its own
//! namespace and trust roots.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use laravel::db;
use laravel::http::client;
use laravel::time::{Timestamp, ToSpan};
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use url::Url;

use crate::models::Source;
use crate::services::library::sha256_hex;
use crate::services::sources::{self, SourceDefinition};

pub const NAMESPACE: &[u8] = b"aio-pac/directory/v1\0";
pub const MAX_ENVELOPE_BYTES: usize = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 4_096;
const MAX_TEXT: usize = 500;
const STALE_AFTER_SECONDS: i64 = 24 * 60 * 60;
const MAX_VALIDITY_SECONDS: i64 = 30 * 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryFailure {
    pub code: &'static str,
    pub message: String,
}

impl DirectoryFailure {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryRoot {
    pub key_id: String,
    pub public_key: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DirectoryTrust {
    roots: Vec<DirectoryRoot>,
    revoked_key_ids: BTreeSet<String>,
}

impl DirectoryTrust {
    pub fn new(
        roots: impl IntoIterator<Item = (String, String)>,
        revoked_key_ids: impl IntoIterator<Item = String>,
    ) -> Result<Self, DirectoryFailure> {
        let mut accepted = Vec::new();
        let mut seen = BTreeSet::new();
        for (key_id, public_key) in roots {
            let key_id =
                sources::normalize_key_id(&key_id).map_err(|error| DirectoryFailure::new(error.code, error.message))?;
            sources::decode_public_key(&public_key)
                .map_err(|error| DirectoryFailure::new(error.code, error.message))?;
            if !seen.insert(key_id.clone()) {
                return Err(DirectoryFailure::new(
                    "invalid_trust",
                    "the directory trust root is repeated",
                ));
            }
            accepted.push(DirectoryRoot {
                key_id,
                public_key: public_key.trim().to_owned(),
            });
        }
        Ok(Self {
            roots: accepted,
            revoked_key_ids: revoked_key_ids
                .into_iter()
                .map(|value| value.trim().to_owned())
                .collect(),
        })
    }

    fn root(&self, key_id: &str) -> Option<&DirectoryRoot> {
        if self.revoked_key_ids.contains(key_id) {
            return None;
        }
        self.roots.iter().find(|root| root.key_id == key_id)
    }
}

#[derive(Debug, Clone)]
pub struct DirectoryConfig {
    pub endpoint: String,
    pub trust: DirectoryTrust,
}

/// Read the release-configured directory endpoint and public roots.
pub fn config() -> Result<DirectoryConfig, DirectoryFailure> {
    let config = laravel::config();
    let section = config.section::<crate::config::services::Directory>();
    let endpoint = section.url.clone().unwrap_or_default();
    if endpoint.trim().is_empty() {
        return Err(DirectoryFailure::new(
            "directory_unconfigured",
            "no Popular directory endpoint is configured for this release",
        ));
    }
    let endpoint = normalize_endpoint(&endpoint)?;
    let mut roots = Vec::new();
    let primary_id = section.key_id.clone().unwrap_or_default();
    let primary_key = section.public_key.clone().unwrap_or_default();
    if !primary_id.trim().is_empty() || !primary_key.trim().is_empty() {
        if primary_id.trim().is_empty() || primary_key.trim().is_empty() {
            return Err(DirectoryFailure::new(
                "invalid_directory_config",
                "the primary directory key id and public key must be supplied together",
            ));
        }
        roots.push((primary_id, primary_key));
    }
    let next_id = section.next_key_id.clone().unwrap_or_default();
    let next_key = section.next_public_key.clone().unwrap_or_default();
    if !next_id.trim().is_empty() || !next_key.trim().is_empty() {
        if next_id.trim().is_empty() || next_key.trim().is_empty() {
            return Err(DirectoryFailure::new(
                "invalid_directory_config",
                "the next directory key id and public key must be supplied together",
            ));
        }
        roots.push((next_id, next_key));
    }
    if roots.is_empty() {
        return Err(DirectoryFailure::new(
            "directory_unconfigured",
            "no Popular directory trust root is configured for this release",
        ));
    }
    Ok(DirectoryConfig {
        endpoint,
        trust: DirectoryTrust::new(roots, section.revoked_key_ids.iter().cloned())?,
    })
}

fn normalize_endpoint(value: &str) -> Result<String, DirectoryFailure> {
    let url = Url::parse(value.trim())
        .map_err(|_| DirectoryFailure::new("invalid_directory_url", "the directory URL is invalid"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
    {
        return Err(DirectoryFailure::new(
            "invalid_directory_url",
            "the directory endpoint must be an absolute HTTPS URL without credentials, query or fragment",
        ));
    }
    Ok(url.to_string())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[allow(dead_code)]
struct Envelope {
    schema: u32,
    key_id: String,
    payload: String,
    signature: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DirectoryPayload {
    schema: u32,
    sequence: u64,
    issued_at: Timestamp,
    expires_at: Timestamp,
    count: usize,
    entries: Vec<DirectoryEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DirectoryEntry {
    pub preset_id: String,
    pub display_name: String,
    pub publisher_label: String,
    pub description: String,
    pub rank: i64,
    pub definition: SourceDefinition,
    pub supported_profile_releases: Vec<String>,
    pub status: String,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct VerifiedDirectory {
    pub sequence: u64,
    pub payload_digest: String,
    pub issued_at: Timestamp,
    pub expires_at: Timestamp,
    pub key_id: String,
    pub entries: Vec<ValidatedEntry>,
}

#[derive(Debug, Clone)]
pub struct ValidatedEntry {
    pub entry: DirectoryEntry,
    pub digest: String,
    pub target: String,
    pub supported: bool,
}

/// Verify a directory envelope against the release-configured roots.
pub fn verify_envelope(bytes: &[u8], trust: &DirectoryTrust) -> Result<VerifiedDirectory, DirectoryFailure> {
    if bytes.len() > MAX_ENVELOPE_BYTES {
        return Err(DirectoryFailure::new(
            "directory_too_large",
            "the directory document is too large",
        ));
    }
    reject_duplicate_keys(bytes)?;
    let envelope: Envelope = serde_json::from_slice(bytes)
        .map_err(|_| DirectoryFailure::new("invalid_directory", "the signed directory envelope is malformed"))?;
    if envelope.schema != 1 {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "unsupported directory envelope schema",
        ));
    }
    let key_id = sources::normalize_key_id(&envelope.key_id)
        .map_err(|_| DirectoryFailure::new("invalid_directory", "the directory key id is invalid"))?;
    if trust.revoked_key_ids.contains(&key_id) {
        return Err(DirectoryFailure::new(
            "revoked_key",
            "the directory signing key is revoked",
        ));
    }
    let root = trust
        .root(&key_id)
        .ok_or_else(|| DirectoryFailure::new("unknown_key", "the directory signature uses an unknown key"))?;
    let payload = sources::verify_signed_bytes(bytes, NAMESPACE, &root.key_id, &root.public_key, MAX_ENVELOPE_BYTES)
        .map_err(|error| DirectoryFailure::new(error.code, error.message))?;
    reject_duplicate_keys(&payload)?;
    let parsed: DirectoryPayload = serde_json::from_slice(&payload)
        .map_err(|_| DirectoryFailure::new("invalid_directory", "the signed directory payload is malformed"))?;
    if parsed.schema != 1 {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "unsupported directory payload schema",
        ));
    }
    if parsed.sequence == 0 {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "the directory sequence is not positive",
        ));
    }
    if parsed.entries.len() > MAX_ENTRIES {
        return Err(DirectoryFailure::new(
            "directory_too_large",
            "the directory has too many entries",
        ));
    }
    if parsed.count != parsed.entries.len() {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "the directory count does not match its entries",
        ));
    }
    let now = laravel::now().timestamp().as_second();
    let issued = parsed.issued_at.as_second();
    let expires = parsed.expires_at.as_second();
    if issued > now + 300 {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "the directory is issued in the future",
        ));
    }
    if expires <= issued {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "the directory expiry is invalid",
        ));
    }
    if expires - issued > MAX_VALIDITY_SECONDS {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "the directory validity is too long",
        ));
    }

    let mut ids = BTreeSet::new();
    let mut entries = Vec::with_capacity(parsed.entries.len());
    for entry in parsed.entries {
        let validated = validate_entry(entry)?;
        if !ids.insert(validated.entry.preset_id.clone()) {
            return Err(DirectoryFailure::new(
                "invalid_directory",
                "the directory repeats a preset id",
            ));
        }
        entries.push(validated);
    }
    entries.sort_by(|left, right| {
        left.entry
            .rank
            .cmp(&right.entry.rank)
            .then_with(|| left.entry.preset_id.cmp(&right.entry.preset_id))
    });
    Ok(VerifiedDirectory {
        sequence: parsed.sequence,
        payload_digest: sha256_hex(&payload),
        issued_at: parsed.issued_at,
        expires_at: parsed.expires_at,
        key_id,
        entries,
    })
}

fn validate_entry(entry: DirectoryEntry) -> Result<ValidatedEntry, DirectoryFailure> {
    if !slug(&entry.preset_id) {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "a preset id is not a stable slug",
        ));
    }
    let display_name = sources::sanitize_text(&entry.display_name, 96)
        .ok_or_else(|| DirectoryFailure::new("invalid_directory", "a preset has no display name"))?;
    let publisher = sources::sanitize_text(&entry.publisher_label, 96)
        .ok_or_else(|| DirectoryFailure::new("invalid_directory", "a preset has no publisher"))?;
    let description = sources::sanitize_text(&entry.description, MAX_TEXT)
        .ok_or_else(|| DirectoryFailure::new("invalid_directory", "a preset has no description"))?;
    if !matches!(entry.status.as_str(), "active" | "withdrawn") {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "a preset has an invalid status",
        ));
    }
    let reason = match entry.reason.as_deref() {
        Some(value) => Some(
            sources::sanitize_text(value, 200)
                .ok_or_else(|| DirectoryFailure::new("invalid_directory", "a preset reason is empty"))?,
        ),
        None => None,
    };
    if entry.rank < 0 || entry.rank > 1_000_000 {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "a preset rank is out of range",
        ));
    }
    let supported = validate_supported(&entry.supported_profile_releases)?;
    let normalized =
        sources::normalize(&entry.definition).map_err(|error| DirectoryFailure::new(error.code, error.message))?;
    if entry.status == "active" && !entry.definition.enabled {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "an active preset must define an enabled source",
        ));
    }
    let target = supported_target(&normalized);
    let is_supported = supported.contains(&target);
    let entry = DirectoryEntry {
        preset_id: entry.preset_id,
        display_name,
        publisher_label: publisher,
        description,
        rank: entry.rank,
        definition: entry.definition,
        supported_profile_releases: supported.into_iter().collect(),
        status: entry.status,
        reason,
    };
    let digest = entry_digest(&entry)?;
    Ok(ValidatedEntry {
        entry,
        digest,
        target,
        supported: is_supported,
    })
}

fn validate_supported(values: &[String]) -> Result<BTreeSet<String>, DirectoryFailure> {
    if values.is_empty() || values.len() > 32 {
        return Err(DirectoryFailure::new(
            "invalid_directory",
            "a preset must list its supported profile releases",
        ));
    }
    let mut set = BTreeSet::new();
    for value in values {
        let value = value.trim();
        if value.is_empty()
            || value.len() > 96
            || !value
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || matches!(character, ':' | '-' | '_' | '.'))
        {
            return Err(DirectoryFailure::new(
                "invalid_directory",
                "a supported profile release is invalid",
            ));
        }
        if !set.insert(value.to_owned()) {
            return Err(DirectoryFailure::new(
                "invalid_directory",
                "a supported profile release is repeated",
            ));
        }
    }
    Ok(set)
}

fn supported_target(source: &sources::NormalizedSource) -> String {
    use crate::services::packages::guest;
    let profile = match source.kind.as_str() {
        sources::KIND_APT => guest::apt_profile(&source.profile),
        sources::KIND_DNF => Some(guest::fedora_profile()),
        sources::KIND_PACMAN => Some(guest::arch_profile()),
        sources::KIND_APK => Some(guest::alpine_profile()),
        sources::KIND_XBPS => Some(guest::void_profile()),
        sources::KIND_SLACKWARE => Some(guest::slackware_profile()),
        _ => None,
    };
    if let Some(profile) = profile {
        let release = if source.kind == sources::KIND_APT {
            source.suite.clone()
        } else {
            profile.release.clone()
        };
        return format!("{}:{}:{}", profile.family, release, profile.guest_arch);
    }
    match source.kind.as_str() {
        sources::KIND_AUR => "aur:arch:x86_64".to_owned(),
        sources::KIND_FLATPAK => "flatpak:user:amd64".to_owned(),
        _ => format!("{}:{}:{}", source.kind, "portable", std::env::consts::ARCH),
    }
}

fn entry_digest(entry: &DirectoryEntry) -> Result<String, DirectoryFailure> {
    let bytes = serde_json::to_vec(entry)
        .map_err(|_| DirectoryFailure::new("invalid_directory", "a preset could not be canonicalized"))?;
    Ok(sha256_hex(bytes))
}

fn slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.'))
        && value.bytes().any(|byte| byte.is_ascii_alphanumeric())
}

#[derive(Debug, Clone, Default)]
pub struct DirectoryState {
    pub highest_sequence: u64,
    pub payload_digest: Option<String>,
    pub verified_envelope: Option<String>,
    pub key_id: Option<String>,
    pub issued_at: Option<Timestamp>,
    pub expires_at: Option<Timestamp>,
    pub checked_at: Option<Timestamp>,
    pub etag: Option<String>,
    pub last_error_code: Option<String>,
}

pub async fn load_state() -> Result<DirectoryState, DirectoryFailure> {
    let rows = db::query!(
        "SELECT highest_sequence, payload_digest, verified_envelope, key_id, issued_at, expires_at, checked_at, etag, last_error_code \
         FROM directory_state WHERE id = 1 LIMIT 1"
    )
    .select()
    .await
    .map_err(|error| DirectoryFailure::new("database", error.to_string()))?;
    let Some(row) = rows.first() else {
        return Ok(DirectoryState::default());
    };
    Ok(DirectoryState {
        highest_sequence: row.try_get("highest_sequence").unwrap_or(0),
        payload_digest: row.try_get("payload_digest").ok(),
        verified_envelope: row.try_get("verified_envelope").ok(),
        key_id: row.try_get("key_id").ok(),
        issued_at: row.try_get::<Option<Timestamp>>("issued_at").ok().flatten(),
        expires_at: row.try_get::<Option<Timestamp>>("expires_at").ok().flatten(),
        checked_at: row.try_get::<Option<Timestamp>>("checked_at").ok().flatten(),
        etag: row.try_get("etag").ok(),
        last_error_code: row.try_get("last_error_code").ok(),
    })
}

async fn record_error(code: &str) {
    let _ = db::query!("UPDATE directory_state SET last_error_code = {code} WHERE id = 1")
        .update()
        .await;
}

/// Keep the last good envelope on every failed replacement.
pub async fn publish_envelope(
    verified: &VerifiedDirectory,
    envelope: &[u8],
    etag: Option<&str>,
) -> Result<StoreOutcome, DirectoryFailure> {
    if verified.expires_at.as_second() <= laravel::now().timestamp().as_second() {
        record_error("expired_directory").await;
        return Err(DirectoryFailure::new(
            "expired_directory",
            "the published directory has already expired",
        ));
    }
    let state = load_state().await?;
    if verified.sequence < state.highest_sequence {
        record_error("rollback").await;
        return Err(DirectoryFailure::new(
            "rollback",
            "the directory sequence moved backwards",
        ));
    }
    if verified.sequence == state.highest_sequence {
        if state.payload_digest.as_deref() != Some(verified.payload_digest.as_str()) {
            record_error("sequence_conflict").await;
            return Err(DirectoryFailure::new(
                "sequence_conflict",
                "the same directory sequence has different signed bytes",
            ));
        }
        let checked = db::query!(
            "UPDATE directory_state SET checked_at = CURRENT_TIMESTAMP, etag = {etag}, last_error_code = NULL WHERE id = 1"
        )
        .update()
        .await
        .map_err(|error| DirectoryFailure::new("database", error.to_string()))?;
        let _ = checked;
        flag_withdrawn(&verified.entries).await;
        return Ok(StoreOutcome::Unchanged);
    }

    let envelope_text = std::str::from_utf8(envelope)
        .map_err(|_| DirectoryFailure::new("invalid_directory", "the directory envelope is not UTF-8"))?;
    let expected_sequence = state.highest_sequence;
    let expected_digest = state.payload_digest.clone().unwrap_or_default();
    let sequence = verified.sequence;
    let digest = verified.payload_digest.clone();
    let key_id = verified.key_id.clone();
    let issued_at = verified.issued_at;
    let expires_at = verified.expires_at;
    let updated = db::query!(
        "UPDATE directory_state SET highest_sequence = {sequence}, payload_digest = {digest}, \
         verified_envelope = {envelope_text}, key_id = {key_id}, issued_at = {issued_at}, expires_at = {expires_at}, \
         checked_at = CURRENT_TIMESTAMP, etag = {etag}, last_error_code = NULL \
         WHERE id = 1 AND highest_sequence = {expected_sequence} AND COALESCE(payload_digest, '') = {expected_digest}"
    )
    .update()
    .await
    .map_err(|error| DirectoryFailure::new("database", error.to_string()))?;
    if updated == 0 {
        let current = load_state().await?;
        if current.highest_sequence == sequence && current.payload_digest.as_deref() == Some(digest.as_str()) {
            return Ok(StoreOutcome::Unchanged);
        }
        record_error("concurrent_refresh").await;
        return Err(DirectoryFailure::new(
            "concurrent_refresh",
            "another directory refresh changed the stored sequence",
        ));
    }
    flag_withdrawn(&verified.entries).await;
    Ok(StoreOutcome::Published)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreOutcome {
    Published,
    Unchanged,
}

async fn flag_withdrawn(entries: &[ValidatedEntry]) {
    let active: BTreeSet<&str> = entries
        .iter()
        .filter(|entry| entry.entry.status == "active" && entry.supported)
        .map(|entry| entry.entry.preset_id.as_str())
        .collect();
    let Ok(sources) = Source::query().filter(Source::retired_at.is_null()).get().await else {
        return;
    };
    for source in sources.into_iter().filter(|source| source.preset_id.is_some()) {
        let Some(preset_id) = source.preset_id.as_deref() else {
            continue;
        };
        if active.contains(preset_id) {
            if source.last_error_code.as_deref() == Some("preset_withdrawn") {
                let _ = db::query!(
                    "UPDATE sources SET last_error_code = NULL, updated_at = CURRENT_TIMESTAMP WHERE public_key = {source.public_key}"
                )
                .update()
                .await;
            }
        } else if source.last_error_code.as_deref() != Some("preset_withdrawn") {
            let _ = db::query!(
                "UPDATE sources SET last_error_code = 'preset_withdrawn', updated_at = CURRENT_TIMESTAMP WHERE public_key = {source.public_key}"
            )
            .update()
            .await;
        }
    }
}

/// Re-check a cached envelope without extending its signed expiry.
pub async fn note_not_modified(etag: Option<&str>, trust: &DirectoryTrust) -> Result<StoreOutcome, DirectoryFailure> {
    let state = load_state().await?;
    let envelope = state
        .verified_envelope
        .as_deref()
        .ok_or_else(|| DirectoryFailure::new("no_cached_directory", "there is no verified directory to keep"))?;
    let verified = verify_envelope(envelope.as_bytes(), trust)?;
    if verified.sequence != state.highest_sequence
        || state.payload_digest.as_deref() != Some(verified.payload_digest.as_str())
    {
        record_error("invalid_cache").await;
        return Err(DirectoryFailure::new(
            "invalid_cache",
            "the cached directory no longer matches its recorded digest",
        ));
    }
    let etag = etag.or(state.etag.as_deref());
    db::query!(
        "UPDATE directory_state SET checked_at = CURRENT_TIMESTAMP, etag = {etag}, last_error_code = NULL WHERE id = 1"
    )
    .update()
    .await
    .map_err(|error| DirectoryFailure::new("database", error.to_string()))?;
    Ok(StoreOutcome::Unchanged)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshOutcome {
    NotModified,
    Published,
    Unchanged,
}

/// Fetch one conditional directory update and keep the last good envelope on failure.
pub async fn refresh() -> Result<RefreshOutcome, DirectoryFailure> {
    let config = config()?;
    let state = load_state().await?;
    let mut request = client::get(&config.endpoint).timeout(10.seconds());
    if let Some(etag) = state.etag.as_deref() {
        request = request.header("if-none-match", etag);
    }
    let response = match request.await {
        Ok(response) => response,
        Err(error) => {
            record_error("unreachable").await;
            return Err(DirectoryFailure::new(
                "unreachable",
                format!("the Popular directory could not be reached: {error}"),
            ));
        }
    };
    if !origin_matches(&config.endpoint, response.url()) {
        record_error("endpoint_changed").await;
        return Err(DirectoryFailure::new(
            "endpoint_changed",
            "the directory response moved to a different origin",
        ));
    }
    if response.status() == 304 {
        note_not_modified(response.header("etag"), &config.trust).await?;
        return Ok(RefreshOutcome::NotModified);
    }
    if !response.successful() {
        let status = response.status();
        record_error("unreachable").await;
        return Err(DirectoryFailure::new(
            "unreachable",
            format!("the Popular directory returned HTTP {status}"),
        ));
    }
    let body = response.bytes();
    if body.len() > MAX_ENVELOPE_BYTES {
        record_error("directory_too_large").await;
        return Err(DirectoryFailure::new(
            "directory_too_large",
            "the Popular directory is too large",
        ));
    }
    let etag = response.header("etag");
    let verified = match verify_envelope(body, &config.trust) {
        Ok(verified) => verified,
        Err(error) => {
            record_error(error.code).await;
            return Err(error);
        }
    };
    if verified.expires_at.as_second() <= laravel::now().timestamp().as_second() {
        record_error("expired_directory").await;
        return Err(DirectoryFailure::new(
            "expired_directory",
            "the published directory has already expired",
        ));
    }
    match publish_envelope(&verified, body, etag).await {
        Ok(StoreOutcome::Published) => Ok(RefreshOutcome::Published),
        Ok(StoreOutcome::Unchanged) => Ok(RefreshOutcome::Unchanged),
        Err(error) => {
            record_error(error.code).await;
            Err(error)
        }
    }
}

fn origin_matches(expected: &str, actual: &str) -> bool {
    let (Ok(expected), Ok(actual)) = (Url::parse(expected), Url::parse(actual)) else {
        return false;
    };
    expected.scheme() == actual.scheme()
        && expected.host_str() == actual.host_str()
        && expected.port_or_known_default() == actual.port_or_known_default()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryPreset {
    pub preset_id: String,
    pub display_name: String,
    pub publisher_label: String,
    pub description: String,
    pub rank: i64,
    pub digest: String,
    pub target: String,
    pub supported_profile_releases: Vec<String>,
    pub status: String,
    pub reason: Option<String>,
    pub eligible: bool,
    pub unavailable_reason: Option<String>,
    pub definition: SourceDefinition,
    pub source_key: Option<String>,
    pub added: bool,
    pub update_available: bool,
    pub locally_edited: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryView {
    pub configured: bool,
    pub sequence: Option<u64>,
    pub payload_digest: Option<String>,
    pub key_id: Option<String>,
    pub issued_at: Option<String>,
    pub expires_at: Option<String>,
    pub checked_at: Option<String>,
    pub etag: Option<String>,
    pub error_code: Option<String>,
    pub expired: bool,
    pub stale: bool,
    pub entries: Vec<DirectoryPreset>,
}

impl DirectoryView {
    fn unconfigured(error: DirectoryFailure) -> Self {
        Self {
            configured: false,
            sequence: None,
            payload_digest: None,
            key_id: None,
            issued_at: None,
            expires_at: None,
            checked_at: None,
            etag: None,
            error_code: Some(error.code.to_owned()),
            expired: false,
            stale: false,
            entries: Vec::new(),
        }
    }
}

/// Build the Popular page projection from the verified cache and local sources.
pub async fn view() -> DirectoryView {
    let config = match config() {
        Ok(config) => config,
        Err(error) => return DirectoryView::unconfigured(error),
    };
    let state = match load_state().await {
        Ok(state) => state,
        Err(error) => return DirectoryView::unconfigured(error),
    };
    let Some(envelope) = state.verified_envelope.as_deref() else {
        return DirectoryView {
            configured: true,
            sequence: None,
            payload_digest: None,
            key_id: None,
            issued_at: None,
            expires_at: None,
            checked_at: state.checked_at.map(|value| value.to_string()),
            etag: state.etag.clone(),
            error_code: state.last_error_code.clone(),
            expired: false,
            stale: false,
            entries: Vec::new(),
        };
    };
    let verified = match verify_envelope(envelope.as_bytes(), &config.trust) {
        Ok(verified) => verified,
        Err(error) => {
            return DirectoryView {
                configured: true,
                sequence: Some(state.highest_sequence),
                payload_digest: state.payload_digest.clone(),
                key_id: state.key_id.clone(),
                issued_at: state.issued_at.map(|value| value.to_string()),
                expires_at: state.expires_at.map(|value| value.to_string()),
                checked_at: state.checked_at.map(|value| value.to_string()),
                etag: state.etag.clone(),
                error_code: Some(error.code.to_owned()),
                expired: false,
                stale: false,
                entries: Vec::new(),
            };
        }
    };
    let now = laravel::now().timestamp().as_second();
    let expired = verified.expires_at.as_second() <= now;
    let stale = state
        .checked_at
        .is_some_and(|checked| now - checked.as_second() > STALE_AFTER_SECONDS);
    let sources = Source::query()
        .filter(Source::retired_at.is_null())
        .get()
        .await
        .unwrap_or_default();
    let mut by_preset: BTreeMap<String, Source> = BTreeMap::new();
    for source in sources {
        if let Some(preset_id) = source.preset_id.clone() {
            by_preset.insert(preset_id, source);
        }
    }
    let entries = verified
        .entries
        .into_iter()
        .map(|validated| {
            let source = by_preset.get(&validated.entry.preset_id);
            let update_available = source.is_some_and(|source| {
                if source.locally_edited {
                    return false;
                }
                source.preset_digest.as_deref() != Some(validated.digest.as_str())
            });
            let unavailable_reason = if validated.entry.status != "active" {
                Some("withdrawn".to_owned())
            } else if !validated.supported {
                Some("unsupported_target".to_owned())
            } else if expired {
                Some("expired_directory".to_owned())
            } else {
                None
            };
            DirectoryPreset {
                preset_id: validated.entry.preset_id.clone(),
                display_name: validated.entry.display_name.clone(),
                publisher_label: validated.entry.publisher_label.clone(),
                description: validated.entry.description.clone(),
                rank: validated.entry.rank,
                digest: validated.digest.clone(),
                target: validated.target.clone(),
                supported_profile_releases: validated.entry.supported_profile_releases.clone(),
                status: validated.entry.status.clone(),
                reason: validated.entry.reason.clone(),
                eligible: unavailable_reason.is_none(),
                unavailable_reason,
                definition: validated.entry.definition,
                source_key: source.map(|source| source.public_key.clone()),
                added: source.is_some(),
                update_available,
                locally_edited: source.is_some_and(|source| source.locally_edited),
            }
        })
        .collect();
    DirectoryView {
        configured: true,
        sequence: Some(verified.sequence),
        payload_digest: Some(verified.payload_digest),
        key_id: Some(verified.key_id),
        issued_at: Some(verified.issued_at.to_string()),
        expires_at: Some(verified.expires_at.to_string()),
        checked_at: state.checked_at.map(|value| value.to_string()),
        etag: state.etag,
        error_code: state.last_error_code,
        expired,
        stale,
        entries,
    }
}

/// Result of re-checking one published preset against the local verified cache.
#[derive(Debug, Clone)]
pub enum PresetAuthorization {
    Add {
        preset_id: String,
        sequence: u64,
        digest: String,
        display_name: String,
        definition: Box<SourceDefinition>,
    },
    AlreadyAdded {
        source_key: String,
    },
    Changed {
        source_key: String,
    },
}

pub async fn authorize_add(
    preset_id: &str,
    expected_sequence: u64,
    expected_digest: &str,
) -> Result<PresetAuthorization, DirectoryFailure> {
    let config = config()?;
    let state = load_state().await?;
    let envelope = state
        .verified_envelope
        .as_deref()
        .ok_or_else(|| DirectoryFailure::new("no_cached_directory", "there is no verified Popular directory"))?;
    let verified = verify_envelope(envelope.as_bytes(), &config.trust)?;
    if verified.sequence != expected_sequence {
        return Err(DirectoryFailure::new(
            "stale_preset",
            "the Popular directory changed; reload it before adding",
        ));
    }
    if verified.expires_at.as_second() <= laravel::now().timestamp().as_second() {
        return Err(DirectoryFailure::new(
            "expired_directory",
            "the Popular directory has expired",
        ));
    }
    let validated = verified
        .entries
        .into_iter()
        .find(|entry| entry.entry.preset_id == preset_id)
        .ok_or_else(|| DirectoryFailure::new("unknown_preset", "the preset is no longer published"))?;
    if validated.digest != expected_digest {
        return Err(DirectoryFailure::new(
            "stale_preset",
            "the preset changed; reload the Popular directory before adding",
        ));
    }
    if validated.entry.status != "active" {
        return Err(DirectoryFailure::new(
            "withdrawn_preset",
            "the preset has been withdrawn",
        ));
    }
    if !validated.supported {
        return Err(DirectoryFailure::new(
            "unsupported_target",
            "the preset targets a profile release this build does not support",
        ));
    }
    if let Some(source) = Source::query()
        .filter(Source::preset_id.eq(preset_id))
        .filter(Source::retired_at.is_null())
        .first()
        .await
        .map_err(|error| DirectoryFailure::new("database", error.to_string()))?
    {
        if source.preset_digest.as_deref() == Some(validated.digest.as_str()) {
            return Ok(PresetAuthorization::AlreadyAdded {
                source_key: source.public_key,
            });
        }
        return Ok(PresetAuthorization::Changed {
            source_key: source.public_key,
        });
    }
    Ok(PresetAuthorization::Add {
        preset_id: validated.entry.preset_id,
        sequence: verified.sequence,
        digest: validated.digest,
        display_name: validated.entry.display_name,
        definition: Box::new(validated.entry.definition),
    })
}

/// Re-check one update against the source's recorded preset binding.
pub async fn authorize_update(
    preset_id: &str,
    expected_sequence: u64,
    expected_digest: &str,
    source_key: &str,
) -> Result<(String, SourceDefinition), DirectoryFailure> {
    let config = config()?;
    let source = Source::query()
        .filter(Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(|error| DirectoryFailure::new("database", error.to_string()))?
        .ok_or_else(|| DirectoryFailure::new("unknown_source", "the source is missing"))?;
    if source.retired_at.is_some() || source.preset_id.as_deref() != Some(preset_id) {
        return Err(DirectoryFailure::new(
            "preset_mismatch",
            "this source was not added from that preset",
        ));
    }
    if source.locally_edited {
        return Err(DirectoryFailure::new(
            "local_edit",
            "this source has local edits and will not be replaced by the directory",
        ));
    }
    let state = load_state().await?;
    let envelope = state
        .verified_envelope
        .as_deref()
        .ok_or_else(|| DirectoryFailure::new("no_cached_directory", "there is no verified Popular directory"))?;
    let verified = verify_envelope(envelope.as_bytes(), &config.trust)?;
    if verified.sequence != expected_sequence {
        return Err(DirectoryFailure::new(
            "stale_preset",
            "the Popular directory changed; reload it before updating",
        ));
    }
    if verified.expires_at.as_second() <= laravel::now().timestamp().as_second() {
        return Err(DirectoryFailure::new(
            "expired_directory",
            "the Popular directory has expired",
        ));
    }
    let validated = verified
        .entries
        .into_iter()
        .find(|entry| entry.entry.preset_id == preset_id)
        .ok_or_else(|| DirectoryFailure::new("withdrawn_preset", "the preset has been withdrawn"))?;
    if validated.digest != expected_digest {
        return Err(DirectoryFailure::new(
            "stale_preset",
            "the preset changed; reload the Popular directory before updating",
        ));
    }
    if validated.entry.status != "active" || !validated.supported {
        return Err(DirectoryFailure::new(
            "withdrawn_preset",
            "the preset is no longer available for this build",
        ));
    }
    Ok((validated.entry.display_name, validated.entry.definition))
}

/// Find one current preset definition for the Edit-first draft.
pub async fn draft_definition(preset_id: &str) -> Result<DirectoryPreset, DirectoryFailure> {
    let view = view().await;
    view.entries
        .into_iter()
        .find(|entry| entry.preset_id == preset_id)
        .ok_or_else(|| DirectoryFailure::new("unknown_preset", "the preset is no longer published"))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DirectorySyncPlan {
    pub endpoint: String,
    pub sequence: Option<u64>,
    pub checked_at: Option<String>,
    pub expires_at: Option<String>,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

/// Describe one on-demand refresh before the fetch happens.
pub async fn plan_sync() -> Result<DirectorySyncPlan, DirectoryFailure> {
    let config = config()?;
    let state = load_state().await?;
    let mut warnings = Vec::new();
    if let Some(expires_at) = state.expires_at
        && expires_at.as_second() <= laravel::now().timestamp().as_second()
    {
        warnings.push("The cached directory has expired; a verified newer sequence is required.".to_owned());
    }
    if let Some(error) = state.last_error_code.as_deref() {
        warnings.push(format!("The last directory check reported {error}."));
    }
    Ok(DirectorySyncPlan {
        endpoint: config.endpoint,
        sequence: (state.verified_envelope.is_some()).then_some(state.highest_sequence),
        checked_at: state.checked_at.map(|value| value.to_string()),
        expires_at: state.expires_at.map(|value| value.to_string()),
        effects: vec![
            "Fetch the release-configured signed Popular directory once".to_owned(),
            "Keep the current verified list when the signature, sequence or expiry is invalid".to_owned(),
            "Enable one-click additions only for active presets compatible with this build".to_owned(),
        ],
        warnings,
    })
}

/// Confirm that the cached directory is still valid after a refresh.
pub async fn observe_sync(plan: &DirectorySyncPlan) -> crate::services::operations::Observation {
    use crate::services::operations::Observation;
    let Ok(config) = config() else {
        return Observation::Unknown;
    };
    let Ok(state) = load_state().await else {
        return Observation::Unknown;
    };
    let Some(envelope) = state.verified_envelope.as_deref() else {
        return Observation::Absent;
    };
    let Ok(verified) = verify_envelope(envelope.as_bytes(), &config.trust) else {
        return Observation::Different;
    };
    if plan.sequence.is_some_and(|sequence| verified.sequence < sequence) {
        return Observation::Different;
    }
    Observation::Exact
}

/// Load one explicit update draft for a preset-derived source.
pub async fn update_draft(source_key: &str) -> Result<(u64, DirectoryPreset), DirectoryFailure> {
    let source = Source::query()
        .filter(Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(|error| DirectoryFailure::new("database", error.to_string()))?
        .ok_or_else(|| DirectoryFailure::new("unknown_source", "the source is missing"))?;
    if source.retired_at.is_some() {
        return Err(DirectoryFailure::new("unknown_source", "the source is retired"));
    }
    let Some(preset_id) = source.preset_id.clone() else {
        return Err(DirectoryFailure::new("preset_mismatch", "this source has no preset"));
    };
    if source.locally_edited {
        return Err(DirectoryFailure::new(
            "local_edit",
            "this source has local edits and will not be replaced by the directory",
        ));
    }
    let entry = draft_definition(&preset_id).await?;
    if entry.unavailable_reason.is_some() {
        return Err(DirectoryFailure::new(
            "withdrawn_preset",
            "the preset is no longer available for this build",
        ));
    }
    if !entry.update_available {
        return Err(DirectoryFailure::new(
            "no_update",
            "the source already matches the published preset",
        ));
    }
    let view = view().await;
    let sequence = view
        .sequence
        .ok_or_else(|| DirectoryFailure::new("no_cached_directory", "there is no verified Popular directory"))?;
    Ok((sequence, entry))
}

/// Reject duplicate object keys anywhere in a JSON document.
fn reject_duplicate_keys(bytes: &[u8]) -> Result<(), DirectoryFailure> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    deserializer
        .deserialize_any(DuplicateKeyGuard)
        .map(|_| ())
        .map_err(|_| DirectoryFailure::new("invalid_directory", "the directory contains duplicate JSON keys"))
}

struct DuplicateKeyGuard;

impl<'de> Deserialize<'de> for DuplicateKeyGuard {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(DuplicateKeyGuard)
    }
}

impl<'de> Visitor<'de> for DuplicateKeyGuard {
    type Value = DuplicateKeyGuard;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value without duplicate object keys")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut keys = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !keys.insert(key) {
                return Err(serde::de::Error::custom("duplicate object key"));
            }
            map.next_value::<DuplicateKeyGuard>()?;
        }
        Ok(DuplicateKeyGuard)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
        while sequence.next_element::<DuplicateKeyGuard>()?.is_some() {}
        Ok(DuplicateKeyGuard)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok(DuplicateKeyGuard)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok(DuplicateKeyGuard)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok(DuplicateKeyGuard)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok(DuplicateKeyGuard)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
        Ok(DuplicateKeyGuard)
    }

    fn visit_string<E>(self, _: String) -> Result<Self::Value, E> {
        Ok(DuplicateKeyGuard)
    }

    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(DuplicateKeyGuard)
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(DuplicateKeyGuard)
    }
}
