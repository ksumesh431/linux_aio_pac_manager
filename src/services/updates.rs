//! Read-only update availability checks for exact installed copies.

use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::db;
use laravel::time::{Dates, Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::models::{Installation, InstallationUpdate, Source};
use crate::services::catalog::{self, CatalogSyncPlan};
use crate::services::installations::{self, verify_installed_copy};
use crate::services::library::{DesktopPaths, Locator, Receipt, receipt_digest};
use crate::services::operations::Failure;

pub const STATUS_NOT_CHECKED: &str = "not_checked";
pub const STATUS_CURRENT: &str = "current";
pub const STATUS_AVAILABLE: &str = "available";
pub const STATUS_MANUAL_INPUT: &str = "manual_input";
pub const STATUS_BLOCKED: &str = "blocked";
pub const STATUS_UNKNOWN: &str = "unknown";

pub const FRESHNESS_NONE: &str = "none";
pub const FRESHNESS_FRESH: &str = "fresh";
pub const FRESHNESS_STALE: &str = "stale";

pub const REASON_PROVIDER_NOT_WIRED: &str = "provider_not_wired";
pub const REASON_LOCAL_ORIGIN: &str = "local_origin";
pub const REASON_NO_VERIFIED_SOURCE: &str = "no_verified_update_source";
pub const REASON_SOURCE_MISSING: &str = "source_missing";
pub const REASON_SOURCE_DISABLED: &str = "source_disabled";
pub const REASON_SOURCE_RETIRED: &str = "source_retired";
pub const REASON_SOURCE_CHANGED: &str = "source_changed";
pub const REASON_STALE_REVISION: &str = "stale_revision";
pub const REASON_UNKNOWN_INSTALLATION: &str = "unknown_installation";
pub const REASON_NOT_INSTALLED: &str = "not_installed";
pub const REASON_ALREADY_REMOVED: &str = "already_removed";
pub const REASON_INVALID_BINDING: &str = "invalid_binding";
pub const REASON_INVALID_RECEIPT: &str = "invalid_receipt";
pub const REASON_RECEIPT_CHANGED: &str = "receipt_changed";
pub const REASON_VERSION_UNKNOWN: &str = "version_unknown";
pub const REASON_NO_MATCHING_OFFER: &str = "no_matching_offer";
pub const REASON_AMBIGUOUS_VERSION: &str = "ambiguous_version";
pub const REASON_AMBIGUOUS_SUCCESSOR: &str = "ambiguous_successor";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTarget {
    pub installation_key: String,
    pub revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckTargetView {
    pub installation_key: String,
    pub revision: i64,
    pub name: String,
    pub provider: String,
    pub profile: String,
    pub version: String,
    pub source_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckPlan {
    pub targets: Vec<UpdateCheckTargetView>,
    pub target_count: usize,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub installation_key: String,
    pub revision: i64,
    pub name: String,
    pub provider: String,
    pub profile: String,
    pub current_version: String,
    pub status: String,
    pub reason_code: Option<String>,
    pub candidate_version: Option<String>,
    pub source_label: Option<String>,
    pub checked_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    pub status: String,
    pub freshness: String,
    pub reason_code: Option<String>,
    pub last_error_code: Option<String>,
    pub checked_at: Option<Timestamp>,
    pub verified_at: Option<Timestamp>,
    pub valid_until: Option<Timestamp>,
    pub candidate_version: Option<String>,
    pub candidate_source_label: Option<String>,
    pub candidate_artifact_pin: Option<String>,
    pub candidate_digest: Option<String>,
    pub can_plan: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateBinding {
    pub schema: u32,
    pub family: String,
    pub scope: String,
    pub provider: String,
    pub profile: String,
    pub index_id: String,
    pub installed_native_id: String,
    pub arch: String,
    pub channel: String,
    pub source_key: String,
    pub source_endpoint_key: String,
    pub source_fingerprint: String,
    pub source_revision: i64,
    pub offer_key: Option<String>,
    pub artifact_pin: String,
}

impl UpdateBinding {
    pub fn stream_digest(&self) -> String {
        hash_tuple(&[
            "update-stream-v1",
            &self.family,
            &self.scope,
            &self.provider,
            &self.profile,
            &self.index_id,
            &self.arch,
            &self.channel,
            &self.source_key,
            &self.source_endpoint_key,
            &self.source_fingerprint,
        ])
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.schema != 1 || self.family != "portable" || self.scope != "user" {
            return Err(REASON_INVALID_BINDING);
        }
        if !matches!(self.provider.as_str(), "appimage" | "tar") || self.profile != "portable" {
            return Err(REASON_INVALID_BINDING);
        }
        if self.index_id.is_empty()
            || self.installed_native_id.is_empty()
            || self.arch.is_empty()
            || self.channel.is_empty()
            || !is_key(&self.source_key)
            || self.source_endpoint_key.is_empty()
            || self.source_fingerprint.is_empty()
            || !is_hash(&self.artifact_pin)
            || self.source_revision < 1
        {
            return Err(REASON_INVALID_BINDING);
        }
        Ok(())
    }

    fn matches_installation(&self, installation: &Installation) -> bool {
        self.validate().is_ok()
            && self.provider == installation.provider
            && self.profile == installation.profile
            && self.installed_native_id == installation.native_id
            && self.arch == installation.arch
            && self.artifact_pin == installation.artifact_pin
            && installation.source_key.as_deref() == Some(self.source_key.as_str())
            && installation
                .source_revision
                .is_none_or(|revision| revision == self.source_revision)
    }
}

pub fn parse_binding(json: &str) -> Option<UpdateBinding> {
    let binding: UpdateBinding = serde_json::from_str(json).ok()?;
    binding.validate().ok()?;
    Some(binding)
}

/// Build the normalized authenticated stream evidence for a new portable install.
#[allow(clippy::too_many_arguments)]
pub async fn portable_binding_json(
    provider: &str,
    profile: &str,
    source_key: Option<&str>,
    source_revision: Option<i64>,
    offer_key: Option<&str>,
    index_id: Option<&str>,
    installed_native_id: &str,
    arch: &str,
    channel: &str,
    artifact_pin: &str,
) -> Option<String> {
    if !matches!(provider, "appimage" | "tar") || profile != "portable" {
        return None;
    }
    let source_key = source_key?;
    let source_revision = source_revision?;
    let index_id = index_id?;
    if !is_key(source_key) || source_revision < 1 || index_id.is_empty() || !is_hash(artifact_pin) {
        return None;
    }
    let source = Source::query()
        .filter(Source::public_key.eq(source_key))
        .first()
        .await
        .ok()
        .flatten()?;
    if source.kind != "portable" || source.profile != "portable" || source.revision != source_revision {
        return None;
    }
    let fingerprint = source_fingerprint(&source)?;
    let binding = UpdateBinding {
        schema: 1,
        family: "portable".to_owned(),
        scope: "user".to_owned(),
        provider: provider.to_owned(),
        profile: profile.to_owned(),
        index_id: index_id.to_owned(),
        installed_native_id: installed_native_id.to_owned(),
        arch: arch.to_owned(),
        channel: channel.to_owned(),
        source_key: source_key.to_owned(),
        source_endpoint_key: source.endpoint_key,
        source_fingerprint: fingerprint,
        source_revision,
        offer_key: offer_key.map(str::to_owned),
        artifact_pin: artifact_pin.to_owned(),
    };
    binding.validate().ok()?;
    serde_json::to_string(&binding).ok()
}

fn source_fingerprint(source: &Source) -> Option<String> {
    let verification: serde_json::Value = serde_json::from_str(&source.verification_json).ok()?;
    let value = verification
        .get("fingerprint")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
        .or_else(|| verification.get("key_id").and_then(|value| value.as_str()))?;
    (!value.is_empty()).then(|| value.to_owned())
}

/// Parse only the supported portable `MAJOR.MINOR.PATCH` numeric version form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PortableVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

pub fn portable_version(value: &str) -> Option<PortableVersion> {
    let mut parts = value.split('.');
    let major = parse_component(parts.next()?)?;
    let minor = parse_component(parts.next()?)?;
    let patch = parse_component(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some(PortableVersion { major, minor, patch })
}

fn parse_component(value: &str) -> Option<u64> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if value.len() > 1 && value.starts_with('0') {
        return None;
    }
    value.parse().ok()
}

pub async fn plan_check(targets: &[UpdateTarget]) -> Result<UpdateCheckPlan, Failure> {
    let keys: Vec<String> = targets.iter().map(|target| target.installation_key.clone()).collect();
    let installations = Installation::query()
        .filter(Installation::public_key.is_in(keys))
        .get()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?;
    let by_key: HashMap<String, Installation> = installations
        .into_iter()
        .map(|installation| (installation.public_key.clone(), installation))
        .collect();
    let views = targets
        .iter()
        .map(|target| {
            let installation = by_key.get(&target.installation_key);
            UpdateCheckTargetView {
                installation_key: target.installation_key.clone(),
                revision: target.revision,
                name: installation
                    .map(|installation| installation.display_name.clone())
                    .unwrap_or_else(|| "Unknown application".to_owned()),
                provider: installation
                    .map(|installation| installation.provider.clone())
                    .unwrap_or_default(),
                profile: installation
                    .map(|installation| installation.profile.clone())
                    .unwrap_or_default(),
                version: installation
                    .map(|installation| installation.version.clone())
                    .unwrap_or_default(),
                source_label: installation
                    .map(installation_source_label)
                    .unwrap_or_else(|| "Unknown source".to_owned()),
            }
        })
        .collect::<Vec<_>>();
    Ok(UpdateCheckPlan {
        target_count: views.len(),
        targets: views,
        effects: vec![
            "Refresh verified metadata for each selected source".to_owned(),
            "Compare each exact installed copy against its bound stream".to_owned(),
            "Record update availability without downloading app payloads or changing installed files".to_owned(),
        ],
        warnings: vec![
            "This check uses the network to refresh source metadata. It does not download application payloads, run installers or change installed files."
                .to_owned(),
        ],
    })
}

pub async fn run_check(
    paths: &DesktopPaths,
    applications: &std::path::Path,
    plan: &UpdateCheckPlan,
) -> Result<Vec<UpdateCheckResult>, Failure> {
    let targets: Vec<UpdateTarget> = plan
        .targets
        .iter()
        .map(|target| UpdateTarget {
            installation_key: target.installation_key.clone(),
            revision: target.revision,
        })
        .collect();
    let views: HashMap<String, UpdateCheckTargetView> = plan
        .targets
        .iter()
        .map(|view| (view.installation_key.clone(), view.clone()))
        .collect();
    let mut results: Vec<Option<UpdateCheckResult>> = vec![None; targets.len()];
    let mut groups: BTreeMap<String, Vec<(usize, PendingTarget)>> = BTreeMap::new();

    for (index, target) in targets.iter().enumerate() {
        let view = views
            .get(&target.installation_key)
            .cloned()
            .unwrap_or_else(|| UpdateCheckTargetView {
                installation_key: target.installation_key.clone(),
                revision: target.revision,
                name: "Unknown application".to_owned(),
                provider: String::new(),
                profile: String::new(),
                version: String::new(),
                source_label: "Unknown source".to_owned(),
            });
        let installation = Installation::query()
            .filter(Installation::public_key.eq(&target.installation_key))
            .first()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
        let Some(installation) = installation else {
            results[index] = Some(result_for_view(
                &view,
                STATUS_BLOCKED,
                Some(REASON_UNKNOWN_INSTALLATION),
                None,
                None,
            ));
            continue;
        };
        if installation.revision != target.revision {
            results[index] = Some(result_for_view(
                &view,
                STATUS_BLOCKED,
                Some(REASON_STALE_REVISION),
                None,
                None,
            ));
            continue;
        }
        if installation.state == "removed" {
            results[index] = Some(result_for_view(
                &view,
                STATUS_BLOCKED,
                Some(REASON_ALREADY_REMOVED),
                None,
                None,
            ));
            continue;
        }
        if installation.state != "installed" {
            write_blocked(&installation, None, 0, None, REASON_NOT_INSTALLED).await?;
            results[index] = Some(result_for_view(
                &view,
                STATUS_BLOCKED,
                Some(REASON_NOT_INSTALLED),
                None,
                None,
            ));
            continue;
        }
        #[cfg(feature = "flatpak")]
        if installation.provider == installations::FLATPAK_PROVIDER {
            results[index] = Some(check_flatpak(&installation, &view).await?);
            continue;
        }
        if !matches!(installation.provider.as_str(), "appimage" | "tar") || installation.profile != "portable" {
            write_manual(&installation, REASON_PROVIDER_NOT_WIRED).await?;
            results[index] = Some(result_for_view(
                &view,
                STATUS_MANUAL_INPUT,
                Some(REASON_PROVIDER_NOT_WIRED),
                None,
                None,
            ));
            continue;
        }
        let binding = match resolve_binding(&installation).await {
            Ok(binding) => binding,
            Err(problem) => {
                let (status, reason) = match problem {
                    BindingProblem::Manual(reason) => (STATUS_MANUAL_INPUT, reason),
                    BindingProblem::Blocked(reason) => (STATUS_BLOCKED, reason),
                };
                if status == STATUS_MANUAL_INPUT {
                    write_manual(&installation, reason).await?;
                } else {
                    write_blocked(&installation, None, 0, installation.receipt_digest.as_deref(), reason).await?;
                }
                results[index] = Some(result_for_view(&view, status, Some(reason), None, None));
                continue;
            }
        };
        let receipt = match installed_receipt(&installation, &binding) {
            Ok(receipt) => receipt,
            Err(reason) => {
                write_blocked(
                    &installation,
                    Some(&binding),
                    0,
                    installation.receipt_digest.as_deref(),
                    reason,
                )
                .await?;
                results[index] = Some(result_for_view(&view, STATUS_BLOCKED, Some(reason), None, None));
                continue;
            }
        };
        if let Err(code) = verify_installed_copy(
            paths,
            applications,
            &installation.public_key,
            &installation.state,
            installation.receipt_json.as_deref(),
            installation.receipt_digest.as_deref(),
        ) {
            write_blocked(
                &installation,
                Some(&binding),
                i64::from(receipt.generation),
                installation.receipt_digest.as_deref(),
                code,
            )
            .await?;
            results[index] = Some(result_for_view(&view, STATUS_BLOCKED, Some(code), None, None));
            continue;
        }
        let source = Source::query()
            .filter(Source::public_key.eq(&binding.source_key))
            .first()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
        let Some(source) = source else {
            write_blocked(
                &installation,
                Some(&binding),
                i64::from(receipt.generation),
                installation.receipt_digest.as_deref(),
                REASON_SOURCE_MISSING,
            )
            .await?;
            results[index] = Some(result_for_view(
                &view,
                STATUS_BLOCKED,
                Some(REASON_SOURCE_MISSING),
                None,
                None,
            ));
            continue;
        };
        let source_reason = source_problem(&source, &binding);
        if let Some(reason) = source_reason {
            write_blocked(
                &installation,
                Some(&binding),
                i64::from(receipt.generation),
                installation.receipt_digest.as_deref(),
                reason,
            )
            .await?;
            results[index] = Some(result_for_view(&view, STATUS_BLOCKED, Some(reason), None, None));
            continue;
        }
        groups.entry(source.public_key.clone()).or_default().push((
            index,
            PendingTarget {
                target: target.clone(),
                view,
                installation,
                binding,
                receipt,
            },
        ));
    }

    for (source_key, pending) in groups {
        let source = Source::query()
            .filter(Source::public_key.eq(&source_key))
            .first()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
        let Some(source) = source else {
            for (index, pending) in pending {
                write_blocked(
                    &pending.installation,
                    Some(&pending.binding),
                    i64::from(pending.receipt.generation),
                    pending.installation.receipt_digest.as_deref(),
                    REASON_SOURCE_MISSING,
                )
                .await?;
                results[index] = Some(result_for_view(
                    &pending.view,
                    STATUS_BLOCKED,
                    Some(REASON_SOURCE_MISSING),
                    None,
                    None,
                ));
            }
            continue;
        };
        let refresh_plan = CatalogSyncPlan {
            source_key: source.public_key.clone(),
            source_revision: source.revision,
            label: source.label.clone(),
            effects: vec!["Refresh verified source metadata".to_owned()],
            warnings: Vec::new(),
        };
        let refreshed = catalog::apply_sync(&refresh_plan).await;
        if let Err(Failure::Known(code)) = refreshed {
            let (blocked_reason, failure_code) = match code.as_str() {
                "source_disabled" => (Some(REASON_SOURCE_DISABLED), None),
                "stale" => (Some(REASON_SOURCE_CHANGED), None),
                "source_retired" => (Some(REASON_SOURCE_RETIRED), None),
                _ => (None, Some(code)),
            };
            for (index, pending) in pending {
                if let Some(reason) = blocked_reason {
                    write_blocked(
                        &pending.installation,
                        Some(&pending.binding),
                        i64::from(pending.receipt.generation),
                        pending.installation.receipt_digest.as_deref(),
                        reason,
                    )
                    .await?;
                    results[index] = Some(result_for_view(&pending.view, STATUS_BLOCKED, Some(reason), None, None));
                } else if let Some(code) = failure_code.as_deref() {
                    let result = write_failure(
                        &pending.installation,
                        Some(&pending.binding),
                        i64::from(pending.receipt.generation),
                        code,
                    )
                    .await?;
                    results[index] = Some(result_for_view(
                        &pending.view,
                        &result.status,
                        Some(code),
                        result.candidate_version.as_deref(),
                        result.source_label.as_deref(),
                    ));
                }
            }
            continue;
        }
        let source_after = Source::query()
            .filter(Source::public_key.eq(&source_key))
            .first()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
        let Some(source_after) = source_after else {
            for (index, pending) in pending {
                write_blocked(
                    &pending.installation,
                    Some(&pending.binding),
                    i64::from(pending.receipt.generation),
                    pending.installation.receipt_digest.as_deref(),
                    REASON_SOURCE_MISSING,
                )
                .await?;
                results[index] = Some(result_for_view(
                    &pending.view,
                    STATUS_BLOCKED,
                    Some(REASON_SOURCE_MISSING),
                    None,
                    None,
                ));
            }
            continue;
        };
        let source_moved = source_after.revision != source.revision
            || source_after.endpoint_key != source.endpoint_key
            || source_after.retired_at.is_some()
            || !source_after.enabled
            || source_after.kind != "portable"
            || source_after.profile != "portable";
        if source_moved {
            for (index, pending) in pending {
                write_blocked(
                    &pending.installation,
                    Some(&pending.binding),
                    i64::from(pending.receipt.generation),
                    pending.installation.receipt_digest.as_deref(),
                    REASON_SOURCE_CHANGED,
                )
                .await?;
                results[index] = Some(result_for_view(
                    &pending.view,
                    STATUS_BLOCKED,
                    Some(REASON_SOURCE_CHANGED),
                    None,
                    None,
                ));
            }
            continue;
        }
        let Some(generation) = source_after.active_generation.clone() else {
            for (index, pending) in pending {
                let result = write_failure(
                    &pending.installation,
                    Some(&pending.binding),
                    i64::from(pending.receipt.generation),
                    "no_generation",
                )
                .await?;
                results[index] = Some(result_for_view(
                    &pending.view,
                    &result.status,
                    Some("no_generation"),
                    result.candidate_version.as_deref(),
                    result.source_label.as_deref(),
                ));
            }
            continue;
        };
        let expires_at = source_expiry(&source_after);
        let valid_until = expiry_deadline(expires_at);
        for (index, pending) in pending {
            let current = Installation::query()
                .filter(Installation::public_key.eq(&pending.installation.public_key))
                .first()
                .await
                .map_err(|error| Failure::Known(format!("database:{error}")))?;
            let Some(current) = current else {
                results[index] = Some(result_for_view(
                    &pending.view,
                    STATUS_BLOCKED,
                    Some(REASON_UNKNOWN_INSTALLATION),
                    None,
                    None,
                ));
                continue;
            };
            if current.revision != pending.target.revision
                || current.state != "installed"
                || current.receipt_digest != pending.installation.receipt_digest
                || current.update_binding_json != pending.installation.update_binding_json
            {
                results[index] = Some(result_for_view(
                    &pending.view,
                    STATUS_BLOCKED,
                    Some(REASON_STALE_REVISION),
                    None,
                    None,
                ));
                continue;
            }
            if let Err(code) = verify_installed_copy(
                paths,
                applications,
                &current.public_key,
                &current.state,
                current.receipt_json.as_deref(),
                current.receipt_digest.as_deref(),
            ) {
                results[index] = Some(result_for_view(&pending.view, STATUS_BLOCKED, Some(code), None, None));
                continue;
            }
            let source_now = Source::query()
                .filter(Source::public_key.eq(&source_key))
                .first()
                .await
                .map_err(|error| Failure::Known(format!("database:{error}")))?;
            let Some(source_now) = source_now else {
                results[index] = Some(result_for_view(
                    &pending.view,
                    STATUS_BLOCKED,
                    Some(REASON_SOURCE_MISSING),
                    None,
                    None,
                ));
                continue;
            };
            if source_now.active_generation.as_deref() != Some(generation.as_str())
                || source_now.revision != source_after.revision
                || source_now.endpoint_key != source_after.endpoint_key
            {
                results[index] = Some(result_for_view(
                    &pending.view,
                    STATUS_BLOCKED,
                    Some(REASON_SOURCE_CHANGED),
                    None,
                    None,
                ));
                continue;
            }
            let offers = load_stream_offers(&source_now, &generation, &pending.binding).await?;
            let decision = decide(
                &pending.receipt.identity.version,
                &pending.receipt.artifact_pin,
                &offers,
            );
            let stream_digest = pending.binding.stream_digest();
            let now = laravel::now().timestamp();
            let (status, reason, candidate, decision_digest) = match decision {
                Decision::Current => (
                    STATUS_CURRENT,
                    None,
                    None,
                    Some(decision_digest(&DecisionStamp {
                        stream_digest: &stream_digest,
                        receipt_digest: pending.installation.receipt_digest.as_deref(),
                        status: STATUS_CURRENT,
                        source_key: &source_now.public_key,
                        source_revision: source_now.revision,
                        generation: &generation,
                        offer_key: None,
                        candidate_version: None,
                        artifact_pin: None,
                    })),
                ),
                Decision::Available(offer) => (
                    STATUS_AVAILABLE,
                    None,
                    Some(offer.clone()),
                    Some(decision_digest(&DecisionStamp {
                        stream_digest: &stream_digest,
                        receipt_digest: pending.installation.receipt_digest.as_deref(),
                        status: STATUS_AVAILABLE,
                        source_key: &source_now.public_key,
                        source_revision: source_now.revision,
                        generation: &generation,
                        offer_key: Some(&offer.offer_key),
                        candidate_version: Some(&offer.version),
                        artifact_pin: Some(&offer.artifact_pin),
                    })),
                ),
                Decision::Unknown(reason) => (
                    STATUS_UNKNOWN,
                    Some(reason),
                    None,
                    Some(decision_digest(&DecisionStamp {
                        stream_digest: &stream_digest,
                        receipt_digest: pending.installation.receipt_digest.as_deref(),
                        status: STATUS_UNKNOWN,
                        source_key: &source_now.public_key,
                        source_revision: source_now.revision,
                        generation: &generation,
                        offer_key: None,
                        candidate_version: None,
                        artifact_pin: None,
                    })),
                ),
            };
            let row = RowWrite {
                installation_key: pending.installation.public_key.clone(),
                receipt_generation: i64::from(pending.receipt.generation),
                receipt_digest: pending.installation.receipt_digest.clone(),
                stream_digest: Some(stream_digest),
                checked_at: Some(now),
                verified_at: Some(now),
                valid_until: Some(valid_until),
                status: status.to_owned(),
                reason_code: reason.map(str::to_owned),
                last_error_code: None,
                source_key: Some(source_now.public_key.clone()),
                source_revision: Some(source_now.revision),
                generation: Some(generation.clone()),
                offer_key: candidate.as_ref().map(|offer| offer.offer_key.clone()),
                candidate_version: candidate.as_ref().map(|offer| offer.version.clone()),
                artifact_pin: candidate.as_ref().map(|offer| offer.artifact_pin.clone()),
                decision_digest,
            };
            save_row(&row).await?;
            results[index] = Some(result_for_view(
                &pending.view,
                status,
                reason,
                candidate.as_ref().map(|offer| offer.version.as_str()),
                Some(&source_now.label),
            ));
        }
    }

    Ok(results
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            result.unwrap_or_else(|| {
                let target = &targets[index];
                UpdateCheckResult {
                    installation_key: target.installation_key.clone(),
                    revision: target.revision,
                    name: views
                        .get(&target.installation_key)
                        .map(|view| view.name.clone())
                        .unwrap_or_else(|| "Unknown application".to_owned()),
                    provider: String::new(),
                    profile: String::new(),
                    current_version: String::new(),
                    status: STATUS_UNKNOWN.to_owned(),
                    reason_code: Some("internal_error".to_owned()),
                    candidate_version: None,
                    source_label: None,
                    checked_at: laravel::now().timestamp(),
                }
            })
        })
        .collect())
}

/// A Flatpak app is bound to its own remote, not to one of the manager's sources.
#[cfg(feature = "flatpak")]
async fn check_flatpak(
    installation: &Installation,
    view: &UpdateCheckTargetView,
) -> Result<UpdateCheckResult, Failure> {
    use installations::FlatpakUpdate;
    let (status, commit) = match installations::check_flatpak_update(installation).await {
        FlatpakUpdate::Current => (STATUS_CURRENT, None),
        FlatpakUpdate::Available(commit) => (STATUS_AVAILABLE, Some(commit)),
        FlatpakUpdate::Blocked(reason) => {
            let generation = installation_receipt_generation(installation);
            let digest = installation.receipt_digest.as_deref();
            write_blocked(installation, None, generation, digest, reason).await?;
            return Ok(result_for_view(view, STATUS_BLOCKED, Some(reason), None, None));
        }
        FlatpakUpdate::Failed(code) => {
            let generation = installation_receipt_generation(installation);
            let kept = write_failure(installation, None, generation, code).await?;
            let version = kept.candidate_version.as_deref();
            return Ok(result_for_view(view, &kept.status, Some(code), version, None));
        }
    };
    let version = commit.as_deref().map(installations::flatpak_version);
    let now = laravel::now().timestamp();
    save_row(&RowWrite {
        installation_key: installation.public_key.clone(),
        receipt_generation: installation_receipt_generation(installation),
        receipt_digest: installation.receipt_digest.clone(),
        stream_digest: None,
        checked_at: Some(now),
        verified_at: Some(now),
        valid_until: Some(expiry_deadline(None)),
        status: status.to_owned(),
        reason_code: None,
        last_error_code: None,
        source_key: None,
        source_revision: None,
        generation: None,
        offer_key: None,
        candidate_version: version.clone(),
        artifact_pin: commit.clone(),
        decision_digest: Some(decision_digest(&DecisionStamp {
            stream_digest: installations::FLATPAK_PROVIDER,
            receipt_digest: installation.receipt_digest.as_deref(),
            status,
            source_key: "",
            source_revision: 0,
            generation: "",
            offer_key: None,
            candidate_version: version.as_deref(),
            artifact_pin: commit.as_deref(),
        })),
    })
    .await?;
    Ok(result_for_view(view, status, None, version.as_deref(), None))
}

struct PendingTarget {
    target: UpdateTarget,
    view: UpdateCheckTargetView,
    installation: Installation,
    binding: UpdateBinding,
    receipt: Receipt,
}

enum BindingProblem {
    Manual(&'static str),
    Blocked(&'static str),
}

async fn resolve_binding(installation: &Installation) -> Result<UpdateBinding, BindingProblem> {
    if let Some(json) = installation.update_binding_json.as_deref() {
        let binding = parse_binding(json).ok_or(BindingProblem::Blocked(REASON_INVALID_BINDING))?;
        if !binding.matches_installation(installation) {
            return Err(BindingProblem::Blocked(REASON_INVALID_BINDING));
        }
        return Ok(binding);
    }
    if installation.source_key.is_none() {
        return Err(BindingProblem::Manual(REASON_LOCAL_ORIGIN));
    }
    if installation.native_id.starts_with("local.") || installation.channel == "local" {
        return Err(BindingProblem::Blocked(REASON_NO_VERIFIED_SOURCE));
    }
    let receipt = installed_receipt(
        installation,
        &UpdateBinding {
            schema: 1,
            family: "portable".to_owned(),
            scope: "user".to_owned(),
            provider: installation.provider.clone(),
            profile: installation.profile.clone(),
            index_id: installation.native_id.clone(),
            installed_native_id: installation.native_id.clone(),
            arch: installation.arch.clone(),
            channel: installation.channel.clone(),
            source_key: installation.source_key.clone().unwrap_or_default(),
            source_endpoint_key: "legacy".to_owned(),
            source_fingerprint: "legacy".to_owned(),
            source_revision: installation.source_revision.unwrap_or(0),
            offer_key: None,
            artifact_pin: installation.artifact_pin.clone(),
        },
    )
    .map_err(|_| BindingProblem::Blocked(REASON_NO_VERIFIED_SOURCE))?;
    let source_key = installation
        .source_key
        .clone()
        .ok_or(BindingProblem::Blocked(REASON_NO_VERIFIED_SOURCE))?;
    let source_revision = installation
        .source_revision
        .ok_or(BindingProblem::Blocked(REASON_NO_VERIFIED_SOURCE))?;
    let source = Source::query()
        .filter(Source::public_key.eq(&source_key))
        .first()
        .await
        .map_err(|_| BindingProblem::Blocked(REASON_NO_VERIFIED_SOURCE))?
        .ok_or(BindingProblem::Blocked(REASON_NO_VERIFIED_SOURCE))?;
    if source.kind != "portable"
        || source.profile != "portable"
        || source.revision != source_revision
        || source.retired_at.is_some()
        || !source.enabled
    {
        return Err(BindingProblem::Blocked(REASON_NO_VERIFIED_SOURCE));
    }
    let fingerprint = source_fingerprint(&source).ok_or(BindingProblem::Blocked(REASON_NO_VERIFIED_SOURCE))?;
    let binding = UpdateBinding {
        schema: 1,
        family: "portable".to_owned(),
        scope: "user".to_owned(),
        provider: installation.provider.clone(),
        profile: installation.profile.clone(),
        index_id: receipt.identity.native_id.clone(),
        installed_native_id: installation.native_id.clone(),
        arch: installation.arch.clone(),
        channel: installation.channel.clone(),
        source_key,
        source_endpoint_key: source.endpoint_key,
        source_fingerprint: fingerprint,
        source_revision,
        offer_key: None,
        artifact_pin: installation.artifact_pin.clone(),
    };
    binding.validate().map_err(BindingProblem::Blocked)?;
    Ok(binding)
}

/// The stored update stream after a finished update: the same stream, the new file.
pub(crate) fn binding_after_update(
    installation: &Installation,
    plan: &crate::services::update_operation::UpdatePlan,
) -> Option<String> {
    let mut binding = parse_binding(installation.update_binding_json.as_deref()?)?;
    binding.artifact_pin.clone_from(&plan.candidate_pin);
    if let Some(identity) = &plan.details.identity {
        binding.installed_native_id.clone_from(&identity.native_id);
    }
    binding.offer_key.clone_from(&plan.offer_key);
    if let Some(revision) = plan.source_revision {
        binding.source_revision = revision;
    }
    serde_json::to_string(&binding).ok()
}

fn installed_receipt(installation: &Installation, binding: &UpdateBinding) -> Result<Receipt, &'static str> {
    let stored = installation.receipt_json.as_deref().ok_or(REASON_INVALID_RECEIPT)?;
    let receipt: Receipt = serde_json::from_str(stored).map_err(|_| REASON_INVALID_RECEIPT)?;
    receipt.validate().map_err(|_| REASON_INVALID_RECEIPT)?;
    if receipt.installation_key != installation.public_key
        || receipt.provider != installation.provider
        || receipt.profile != installation.profile
        || receipt.identity.native_id != installation.native_id
        || receipt.identity.version != installation.version
        || receipt.identity.arch != installation.arch
        || receipt.identity.channel != installation.channel
        || receipt.origin.source_key.as_deref() != Some(binding.source_key.as_str())
        || receipt.artifact_pin != binding.artifact_pin
        || !matches!(receipt.locator, Locator::Portable { .. })
    {
        return Err(REASON_RECEIPT_CHANGED);
    }
    let digest = receipt_digest(&receipt).map_err(|_| REASON_INVALID_RECEIPT)?;
    if installation.receipt_digest.as_deref() != Some(digest.as_str()) {
        return Err(REASON_RECEIPT_CHANGED);
    }
    Ok(receipt)
}

fn source_problem(source: &Source, binding: &UpdateBinding) -> Option<&'static str> {
    if source.retired_at.is_some() {
        return Some(REASON_SOURCE_RETIRED);
    }
    if !source.enabled {
        return Some(REASON_SOURCE_DISABLED);
    }
    if source.kind != "portable" || source.profile != "portable" {
        return Some(REASON_SOURCE_CHANGED);
    }
    if source.endpoint_key != binding.source_endpoint_key {
        return Some(REASON_SOURCE_CHANGED);
    }
    if source_fingerprint(source).as_deref() != Some(binding.source_fingerprint.as_str()) {
        return Some(REASON_SOURCE_CHANGED);
    }
    None
}

fn source_expiry(source: &Source) -> Option<Timestamp> {
    let value: serde_json::Value = serde_json::from_str(&source.verification_json).ok()?;
    value.get("expires_at")?.as_str()?.parse().ok()
}

fn expiry_deadline(expires_at: Option<Timestamp>) -> Timestamp {
    let now = laravel::now().timestamp();
    let fallback = now.plus(24.hours());
    match expires_at {
        Some(expires_at) if expires_at < fallback => expires_at,
        _ => fallback,
    }
}

#[derive(Clone)]
struct StreamOffer {
    offer_key: String,
    version: String,
    artifact_pin: String,
    generation: String,
}

async fn load_stream_offers(
    source: &Source,
    generation: &str,
    binding: &UpdateBinding,
) -> Result<Vec<StreamOffer>, Failure> {
    let source_id = source.id;
    let generation = generation.to_owned();
    let provider = binding.provider.clone();
    let native_id = binding.index_id.clone();
    let arch = binding.arch.clone();
    let channel = binding.channel.clone();
    let rows = db::query!(
        "SELECT offer_key, version, artifact_pin, generation FROM offers \
         WHERE source_id = {source_id} AND generation = {generation} AND provider = {provider} \
         AND profile = 'portable' AND native_id = {native_id} AND arch = {arch} AND channel = {channel} \
         ORDER BY offer_key ASC"
    )
    .select()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    rows.iter()
        .map(|row| {
            Ok(StreamOffer {
                offer_key: row
                    .try_get("offer_key")
                    .map_err(|error| Failure::Known(format!("database:{error}")))?,
                version: row
                    .try_get("version")
                    .map_err(|error| Failure::Known(format!("database:{error}")))?,
                artifact_pin: row
                    .try_get("artifact_pin")
                    .map_err(|error| Failure::Known(format!("database:{error}")))?,
                generation: row
                    .try_get("generation")
                    .map_err(|error| Failure::Known(format!("database:{error}")))?,
            })
        })
        .collect()
}

enum Decision {
    Current,
    Available(StreamOffer),
    Unknown(&'static str),
}

fn decide(installed_version: &str, installed_pin: &str, offers: &[StreamOffer]) -> Decision {
    // An app installed before its version was recorded is current while the list names its file.
    let listed = || offers.iter().find(|offer| offer.artifact_pin == installed_pin);
    let Some(installed) =
        portable_version(installed_version).or_else(|| listed().and_then(|offer| portable_version(&offer.version)))
    else {
        return Decision::Unknown(REASON_VERSION_UNKNOWN);
    };
    if offers.is_empty() {
        return Decision::Unknown(REASON_NO_MATCHING_OFFER);
    }
    let mut parsed = Vec::with_capacity(offers.len());
    for offer in offers {
        let Some(version) = portable_version(&offer.version) else {
            return Decision::Unknown(REASON_VERSION_UNKNOWN);
        };
        parsed.push((version, offer));
    }
    for (version, offer) in &parsed {
        if *version == installed && offer.artifact_pin != installed_pin {
            return Decision::Unknown(REASON_AMBIGUOUS_VERSION);
        }
    }
    let mut newer: BTreeMap<PortableVersion, Vec<&StreamOffer>> = BTreeMap::new();
    for (version, offer) in parsed {
        if version > installed {
            newer.entry(version).or_default().push(offer);
        }
    }
    let Some((_, candidates)) = newer.into_iter().next_back() else {
        return Decision::Current;
    };
    let mut pins = HashSet::new();
    for candidate in &candidates {
        pins.insert(candidate.artifact_pin.as_str());
    }
    if pins.len() > 1 {
        return Decision::Unknown(REASON_AMBIGUOUS_SUCCESSOR);
    }
    Decision::Available(StreamOffer {
        offer_key: candidates[0].offer_key.clone(),
        version: candidates[0].version.clone(),
        artifact_pin: candidates[0].artifact_pin.clone(),
        generation: candidates[0].generation.clone(),
    })
}

struct DecisionStamp<'a> {
    stream_digest: &'a str,
    receipt_digest: Option<&'a str>,
    status: &'a str,
    source_key: &'a str,
    source_revision: i64,
    generation: &'a str,
    offer_key: Option<&'a str>,
    candidate_version: Option<&'a str>,
    artifact_pin: Option<&'a str>,
}

fn decision_digest(stamp: &DecisionStamp<'_>) -> String {
    let revision = stamp.source_revision.to_string();
    hash_tuple(&[
        "update-decision-v1",
        stamp.stream_digest,
        stamp.receipt_digest.unwrap_or_default(),
        stamp.status,
        stamp.source_key,
        &revision,
        stamp.generation,
        stamp.offer_key.unwrap_or_default(),
        stamp.candidate_version.unwrap_or_default(),
        stamp.artifact_pin.unwrap_or_default(),
    ])
}

struct RowWrite {
    installation_key: String,
    receipt_generation: i64,
    receipt_digest: Option<String>,
    stream_digest: Option<String>,
    checked_at: Option<Timestamp>,
    verified_at: Option<Timestamp>,
    valid_until: Option<Timestamp>,
    status: String,
    reason_code: Option<String>,
    last_error_code: Option<String>,
    source_key: Option<String>,
    source_revision: Option<i64>,
    generation: Option<String>,
    offer_key: Option<String>,
    candidate_version: Option<String>,
    artifact_pin: Option<String>,
    decision_digest: Option<String>,
}

async fn save_row(row: &RowWrite) -> Result<(), Failure> {
    let installation_key = row.installation_key.clone();
    let receipt_generation = row.receipt_generation;
    let receipt_digest = row.receipt_digest.clone();
    let stream_digest = row.stream_digest.clone();
    let checked_at = row.checked_at;
    let verified_at = row.verified_at;
    let valid_until = row.valid_until;
    let status = row.status.clone();
    let reason_code = row.reason_code.clone();
    let last_error_code = row.last_error_code.clone();
    let source_key = row.source_key.clone();
    let source_revision = row.source_revision;
    let generation = row.generation.clone();
    let offer_key = row.offer_key.clone();
    let candidate_version = row.candidate_version.clone();
    let artifact_pin = row.artifact_pin.clone();
    let decision_digest = row.decision_digest.clone();
    db::query!(
        "INSERT INTO installation_updates \
         (installation_key, receipt_generation, receipt_digest, stream_digest, checked_at, verified_at, valid_until, \
          status, reason_code, last_error_code, source_key, source_revision, generation, offer_key, candidate_version, \
          artifact_pin, decision_digest, created_at, updated_at) \
         VALUES ({installation_key}, {receipt_generation}, {receipt_digest}, {stream_digest}, {checked_at}, {verified_at}, \
          {valid_until}, {status}, {reason_code}, {last_error_code}, {source_key}, {source_revision}, {generation}, \
          {offer_key}, {candidate_version}, {artifact_pin}, {decision_digest}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP) \
         ON CONFLICT(installation_key) DO UPDATE SET \
          receipt_generation = excluded.receipt_generation, receipt_digest = excluded.receipt_digest, \
          stream_digest = excluded.stream_digest, checked_at = excluded.checked_at, verified_at = excluded.verified_at, \
          valid_until = excluded.valid_until, status = excluded.status, reason_code = excluded.reason_code, \
          last_error_code = excluded.last_error_code, source_key = excluded.source_key, \
          source_revision = excluded.source_revision, generation = excluded.generation, offer_key = excluded.offer_key, \
          candidate_version = excluded.candidate_version, artifact_pin = excluded.artifact_pin, \
          decision_digest = excluded.decision_digest, updated_at = CURRENT_TIMESTAMP"
    )
    .insert()
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    Ok(())
}

async fn write_blocked(
    installation: &Installation,
    binding: Option<&UpdateBinding>,
    receipt_generation: i64,
    receipt_digest: Option<&str>,
    reason: &str,
) -> Result<(), Failure> {
    save_row(&RowWrite {
        installation_key: installation.public_key.clone(),
        receipt_generation,
        receipt_digest: receipt_digest.map(str::to_owned),
        stream_digest: binding.map(UpdateBinding::stream_digest),
        checked_at: Some(laravel::now().timestamp()),
        verified_at: None,
        valid_until: None,
        status: STATUS_BLOCKED.to_owned(),
        reason_code: Some(reason.to_owned()),
        last_error_code: None,
        source_key: binding.map(|binding| binding.source_key.clone()),
        source_revision: binding.map(|binding| binding.source_revision),
        generation: None,
        offer_key: None,
        candidate_version: None,
        artifact_pin: None,
        decision_digest: None,
    })
    .await
}

async fn write_manual(installation: &Installation, reason: &str) -> Result<(), Failure> {
    save_row(&RowWrite {
        installation_key: installation.public_key.clone(),
        receipt_generation: installation_receipt_generation(installation),
        receipt_digest: installation.receipt_digest.clone(),
        stream_digest: None,
        checked_at: Some(laravel::now().timestamp()),
        verified_at: None,
        valid_until: None,
        status: STATUS_MANUAL_INPUT.to_owned(),
        reason_code: Some(reason.to_owned()),
        last_error_code: None,
        source_key: None,
        source_revision: None,
        generation: None,
        offer_key: None,
        candidate_version: None,
        artifact_pin: None,
        decision_digest: None,
    })
    .await
}

struct FailureResult {
    status: String,
    candidate_version: Option<String>,
    source_label: Option<String>,
}

async fn write_failure(
    installation: &Installation,
    binding: Option<&UpdateBinding>,
    receipt_generation: i64,
    code: &str,
) -> Result<FailureResult, Failure> {
    let existing = InstallationUpdate::query()
        .filter(InstallationUpdate::installation_key.eq(&installation.public_key))
        .first()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if let Some(existing) = existing
        && existing.verified_at.is_some()
    {
        let installation_key = installation.public_key.clone();
        let code = code.to_owned();
        db::query!(
            "UPDATE installation_updates SET checked_at = CURRENT_TIMESTAMP, last_error_code = {code}, \
             updated_at = CURRENT_TIMESTAMP WHERE installation_key = {installation_key}"
        )
        .update()
        .await
        .map_err(|error| Failure::Known(format!("database:{error}")))?;
        let source_key = binding.map(|binding| binding.source_key.clone()).unwrap_or_default();
        let source_label = Source::query()
            .filter(Source::public_key.eq(&source_key))
            .first()
            .await
            .ok()
            .flatten()
            .map(|source| source.label);
        return Ok(FailureResult {
            status: existing.status,
            candidate_version: existing.candidate_version,
            source_label,
        });
    }
    save_row(&RowWrite {
        installation_key: installation.public_key.clone(),
        receipt_generation,
        receipt_digest: installation.receipt_digest.clone(),
        stream_digest: binding.map(UpdateBinding::stream_digest),
        checked_at: Some(laravel::now().timestamp()),
        verified_at: None,
        valid_until: None,
        status: STATUS_UNKNOWN.to_owned(),
        reason_code: Some("refresh_failed".to_owned()),
        last_error_code: Some(code.to_owned()),
        source_key: binding.map(|binding| binding.source_key.clone()),
        source_revision: binding.map(|binding| binding.source_revision),
        generation: None,
        offer_key: None,
        candidate_version: None,
        artifact_pin: None,
        decision_digest: None,
    })
    .await?;
    Ok(FailureResult {
        status: STATUS_UNKNOWN.to_owned(),
        candidate_version: None,
        source_label: None,
    })
}

fn result_for_view(
    view: &UpdateCheckTargetView,
    status: &str,
    reason_code: Option<&str>,
    candidate_version: Option<&str>,
    source_label: Option<&str>,
) -> UpdateCheckResult {
    UpdateCheckResult {
        installation_key: view.installation_key.clone(),
        revision: view.revision,
        name: view.name.clone(),
        provider: view.provider.clone(),
        profile: view.profile.clone(),
        current_version: view.version.clone(),
        status: status.to_owned(),
        reason_code: reason_code.map(str::to_owned),
        candidate_version: candidate_version.map(str::to_owned),
        source_label: source_label.map(str::to_owned),
        checked_at: laravel::now().timestamp(),
    }
}

/// Build the read-only projection for one Installed page row from persisted metadata.
pub fn view_for(installation: &Installation, row: Option<&InstallationUpdate>, source: Option<&Source>) -> UpdateView {
    let Some(row) = row else {
        return UpdateView {
            status: STATUS_NOT_CHECKED.to_owned(),
            freshness: FRESHNESS_NONE.to_owned(),
            reason_code: None,
            last_error_code: None,
            checked_at: None,
            verified_at: None,
            valid_until: None,
            candidate_version: None,
            candidate_source_label: None,
            candidate_artifact_pin: None,
            candidate_digest: None,
            can_plan: false,
        };
    };
    let mut status = row.status.clone();
    let mut reason_code = row.reason_code.clone();
    let receipt_generation = installation
        .receipt_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
        .and_then(|value| value.get("generation").and_then(|value| value.as_u64()))
        .map(|value| value as i64);
    let mut freshness = freshness(row, laravel::now().timestamp());
    if matches!(status.as_str(), STATUS_CURRENT | STATUS_AVAILABLE)
        && (row.receipt_digest != installation.receipt_digest
            || receipt_generation.is_some_and(|generation| generation != row.receipt_generation))
    {
        status = STATUS_BLOCKED.to_owned();
        reason_code = Some(REASON_RECEIPT_CHANGED.to_owned());
        freshness = FRESHNESS_NONE.to_owned();
    }
    if let Some(binding) = installation.update_binding_json.as_deref().and_then(parse_binding)
        && row
            .stream_digest
            .as_deref()
            .is_some_and(|digest| digest != binding.stream_digest())
    {
        status = STATUS_BLOCKED.to_owned();
        reason_code = Some(REASON_INVALID_BINDING.to_owned());
        freshness = FRESHNESS_NONE.to_owned();
    }
    if let Some(source_key) = row.source_key.as_deref() {
        match source {
            None => {
                status = STATUS_BLOCKED.to_owned();
                reason_code = Some(REASON_SOURCE_MISSING.to_owned());
                freshness = FRESHNESS_NONE.to_owned();
            }
            Some(source) if source.retired_at.is_some() => {
                status = STATUS_BLOCKED.to_owned();
                reason_code = Some(REASON_SOURCE_RETIRED.to_owned());
                freshness = FRESHNESS_NONE.to_owned();
            }
            Some(source) if !source.enabled => {
                status = STATUS_BLOCKED.to_owned();
                reason_code = Some(REASON_SOURCE_DISABLED.to_owned());
                freshness = FRESHNESS_NONE.to_owned();
            }
            Some(source) => {
                if source.public_key != source_key {
                    status = STATUS_BLOCKED.to_owned();
                    reason_code = Some(REASON_SOURCE_CHANGED.to_owned());
                    freshness = FRESHNESS_NONE.to_owned();
                } else if row.source_revision.is_some_and(|revision| revision != source.revision)
                    || row
                        .generation
                        .as_deref()
                        .is_some_and(|generation| source.active_generation.as_deref() != Some(generation))
                {
                    freshness = FRESHNESS_STALE.to_owned();
                }
            }
        }
    }
    let can_plan = installations::can_update(&installation.provider)
        && installation.state == "installed"
        && status == STATUS_AVAILABLE
        && freshness == FRESHNESS_FRESH
        && row.decision_digest.is_some();
    UpdateView {
        status,
        freshness,
        reason_code,
        last_error_code: row.last_error_code.clone(),
        checked_at: row.checked_at,
        verified_at: row.verified_at,
        valid_until: row.valid_until,
        candidate_version: row.candidate_version.clone(),
        candidate_source_label: source.map(|source| source.label.clone()),
        candidate_artifact_pin: row.artifact_pin.clone(),
        candidate_digest: row.decision_digest.clone(),
        can_plan,
    }
}

fn freshness(row: &InstallationUpdate, now: Timestamp) -> String {
    if row.verified_at.is_none() {
        return FRESHNESS_NONE.to_owned();
    }
    if row.last_error_code.is_some() || row.valid_until.is_none_or(|until| until <= now) {
        return FRESHNESS_STALE.to_owned();
    }
    FRESHNESS_FRESH.to_owned()
}

fn installation_receipt_generation(installation: &Installation) -> i64 {
    installation
        .receipt_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
        .and_then(|value| value.get("generation").and_then(|value| value.as_u64()))
        .map(|value| value as i64)
        .unwrap_or(0)
}

fn installation_source_label(installation: &Installation) -> String {
    serde_json::from_str::<serde_json::Value>(&installation.origin_json)
        .ok()
        .and_then(|origin| origin.get("label").and_then(|label| label.as_str()).map(str::to_owned))
        .unwrap_or_else(|| {
            if installation.source_key.is_some() {
                "Repository".to_owned()
            } else {
                "Local file".to_owned()
            }
        })
}

fn hash_tuple(fields: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for field in fields {
        hasher.update((field.len() as u32).to_be_bytes());
        hasher.update(field.as_bytes());
    }
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn is_key(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn is_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_versions_compare_numerically_and_reject_unsupported_forms() {
        assert!(portable_version("1.10.0").unwrap() > portable_version("1.9.0").unwrap());
        assert_eq!(
            portable_version("0.0.0"),
            Some(PortableVersion {
                major: 0,
                minor: 0,
                patch: 0
            })
        );
        for value in [
            "",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.02.3",
            "1.2.03",
            "v1.2.3",
            "1.2.x",
            "1.2.3-rc1",
        ] {
            assert!(portable_version(value).is_none(), "{value}");
        }
    }
}
