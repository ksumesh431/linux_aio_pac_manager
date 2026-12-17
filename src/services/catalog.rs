//! Verified portable catalog publication and reads.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Arc;

use laravel::db;
use laravel::http::client;
use laravel::model::create;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::models::{Installation, Offer, Source};
use crate::services::library::{generate_key, sha256_hex};
use crate::services::operations::Failure;
use crate::services::search;
use crate::services::sources::{self, SourceFailure};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSyncPlan {
    pub source_key: String,
    pub source_revision: i64,
    pub label: String,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

#[cfg(feature = "flatpak")]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakOfferCache {
    pub offers: Vec<crate::services::packages::flatpak::FlatpakOffer>,
    pub stale: bool,
    pub error_code: Option<String>,
}

#[cfg(feature = "flatpak")]
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedFlatpakOffers {
    remote: String,
    cached_at: String,
    offers: Vec<crate::services::packages::flatpak::FlatpakOffer>,
}

#[cfg(feature = "flatpak")]
pub fn flatpak_offers_cached(data_dir: Option<&std::path::Path>, remote: &str) -> FlatpakOfferCache {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;

    let cache = data_dir.map(|data_dir| {
        data_dir
            .join("flatpak-offers")
            .join(format!("{}.json", sha256_hex(remote.as_bytes())))
    });
    match crate::services::packages::flatpak::remote_offers(remote) {
        Ok(offers) => {
            if let Some(path) = cache.as_ref()
                && let Some(parent) = path.parent()
                && std::fs::create_dir_all(parent).is_ok()
                && std::fs::set_permissions(parent, std::os::unix::fs::PermissionsExt::from_mode(0o700)).is_ok()
                && let Ok(serialized) = serde_json::to_vec(&CachedFlatpakOffers {
                    remote: remote.to_owned(),
                    cached_at: laravel::now().to_string(),
                    offers: offers.clone(),
                })
            {
                let temp = parent.join(format!(".{}.{}.tmp", remote, &generate_key()[..8]));
                let written = std::fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .mode(0o600)
                    .open(&temp)
                    .and_then(|mut file| {
                        file.write_all(&serialized)?;
                        file.sync_all()?;
                        std::fs::rename(&temp, path)
                    });
                if written.is_err() {
                    let _ = std::fs::remove_file(&temp);
                }
            }
            FlatpakOfferCache {
                offers,
                stale: false,
                error_code: None,
            }
        }
        Err(error) => {
            let cached = cache
                .as_ref()
                .and_then(|path| std::fs::read(path).ok())
                .filter(|bytes| bytes.len() <= 1024 * 1024)
                .and_then(|bytes| serde_json::from_slice::<CachedFlatpakOffers>(&bytes).ok())
                .filter(|cached| cached.remote == remote)
                .map(|cached| cached.offers)
                .unwrap_or_default();
            FlatpakOfferCache {
                offers: cached,
                stale: true,
                error_code: Some(error.code.to_owned()),
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferRow {
    pub offer_key: String,
    pub app_key: String,
    pub name: String,
    pub summary: Option<String>,
    pub provider: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub source_key: String,
    pub source_label: String,
    pub source_revision: i64,
    pub generation: String,
    pub download_bytes: Option<u64>,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipeRow {
    pub recipe_key: String,
    pub pkgbase: String,
    pub version: String,
    pub outputs: Vec<String>,
    pub maintainer: String,
    pub status: String,
    pub snapshot_sha256: String,
    pub snapshot_bytes: u64,
    pub depends: Vec<String>,
    pub source_key: String,
    pub source_label: String,
    pub source_revision: i64,
    pub generation: String,
}

pub async fn visible_recipes(page: u64, per_page: u64) -> Result<Vec<RecipeRow>, laravel::Error> {
    let offset = (page.saturating_sub(1)) * per_page;
    let rows = db::query!(
        "SELECT o.offer_key, o.native_id, o.version, o.metadata_json, o.generation, \
         s.public_key AS source_key, s.label AS source_label, s.revision AS source_revision \
         FROM offers o JOIN sources s ON s.id = o.source_id \
         WHERE s.enabled = TRUE AND s.retired_at IS NULL AND o.generation = s.active_generation \
         AND o.provider = 'aur' \
         ORDER BY o.display_name ASC, o.offer_key ASC LIMIT {per_page} OFFSET {offset}"
    )
    .select()
    .await?;
    rows.iter().map(recipe_row).collect()
}

pub async fn visible_recipe(recipe_key: &str, generation: &str) -> Result<Option<RecipeRow>, laravel::Error> {
    let rows = db::query!(
        "SELECT o.offer_key, o.native_id, o.version, o.metadata_json, o.generation, \
         s.public_key AS source_key, s.label AS source_label, s.revision AS source_revision \
         FROM offers o JOIN sources s ON s.id = o.source_id \
         WHERE o.offer_key = {recipe_key} AND o.generation = {generation} AND s.enabled = TRUE \
         AND s.retired_at IS NULL AND o.generation = s.active_generation AND o.provider = 'aur' LIMIT 1"
    )
    .select()
    .await?;
    rows.first().map(recipe_row).transpose()
}

fn recipe_row(row: &laravel::db::Row) -> Result<RecipeRow, laravel::Error> {
    let metadata: Value = serde_json::from_str(&row.try_get::<String>("metadata_json")?).unwrap_or_default();
    Ok(RecipeRow {
        recipe_key: row.try_get("offer_key")?,
        pkgbase: row.try_get("native_id")?,
        version: row.try_get("version")?,
        outputs: metadata
            .get("outputs")
            .and_then(|value| value.as_array())
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        maintainer: metadata
            .get("maintainer")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned(),
        status: metadata
            .get("status")
            .and_then(|value| value.as_str())
            .unwrap_or("active")
            .to_owned(),
        snapshot_sha256: metadata
            .get("snapshot_sha256")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned(),
        snapshot_bytes: metadata
            .get("snapshot_bytes")
            .and_then(|value| value.as_u64())
            .unwrap_or(0),
        depends: metadata
            .get("depends")
            .and_then(|value| value.as_array())
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        source_key: row.try_get("source_key")?,
        source_label: row.try_get("source_label")?,
        source_revision: row.try_get("source_revision")?,
        generation: row.try_get("generation")?,
    })
}

pub async fn plan_sync(intent: &crate::services::operations::Intent) -> Result<CatalogSyncPlan, SourceFailure> {
    let source_key = intent
        .source_key
        .as_deref()
        .ok_or_else(|| SourceFailure::new("unknown_source", "the source key is missing"))?;
    let source = load_source(source_key).await?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(SourceFailure::new(
            "source_disabled",
            "enable this source before refreshing",
        ));
    }
    let revision = intent
        .expected_revision
        .ok_or_else(|| SourceFailure::new("stale", "the source revision is missing"))?;
    if source.revision != revision {
        return Err(SourceFailure::new("stale", "the source changed; reload it"));
    }
    let effects = if source.kind == sources::KIND_APT {
        vec![
            "Fetch and verify the signed InRelease, Packages index and suite scope".to_owned(),
            "Publish the Debian offers as a complete invisible generation, then swap it atomically".to_owned(),
            "Keep the previous visible generation if verification fails".to_owned(),
        ]
    } else if source.kind == sources::KIND_DNF {
        vec![
            "Fetch the Fedora repository metadata with the pinned DNF5 query".to_owned(),
            "Record package-signed trust and transport-only metadata trust for every offer".to_owned(),
            "Publish the offers as a complete invisible generation, then swap it atomically".to_owned(),
        ]
    } else if source.kind == sources::KIND_PACMAN {
        vec![
            "Verify the signed Arch sync database against the pinned key".to_owned(),
            "Record the coherent rolling snapshot digest and exact package checksums".to_owned(),
            "Publish the offers as a complete invisible generation, then swap it atomically".to_owned(),
        ]
    } else if source.kind == sources::KIND_AUR {
        vec![
            "Fetch bounded AUR recipe metadata; no recipe is built or executed".to_owned(),
            "Publish recipes as a complete invisible generation, then swap it atomically".to_owned(),
            "Mark every recipe manual review only; AUR is never a pacman binary mirror".to_owned(),
        ]
    } else if source.kind == sources::KIND_APK {
        vec![
            "Verify the signed Alpine index against the pinned RSA key".to_owned(),
            "Record exact package versions, architectures and index checksums".to_owned(),
            "Publish the offers as a complete invisible generation, then swap it atomically".to_owned(),
        ]
    } else if source.kind == sources::KIND_XBPS {
        vec![
            "Verify the pinned Void repodata SHA-256 and advertised signing key".to_owned(),
            "Record exact package versions, architectures and package hashes".to_owned(),
            "Publish the offers as a complete invisible generation, then swap it atomically".to_owned(),
        ]
    } else if source.kind == sources::KIND_SLACKWARE {
        vec![
            "Verify the signed Slackware release tree against its pinned checksums".to_owned(),
            "Record exact package tuples, locations and release hashes".to_owned(),
            "Publish the offers as a complete invisible generation, then swap it atomically".to_owned(),
        ]
    } else {
        vec![
            "Fetch and verify the signed portable index".to_owned(),
            "Publish a complete invisible offer generation, then swap it atomically".to_owned(),
            "Keep the previous visible generation if verification fails".to_owned(),
        ]
    };
    Ok(CatalogSyncPlan {
        source_key: source.public_key,
        source_revision: source.revision,
        label: source.label,
        effects,
        warnings: Vec::new(),
    })
}

pub async fn apply_sync(plan: &CatalogSyncPlan) -> Result<(), Failure> {
    let source = load_source(&plan.source_key)
        .await
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if !source.enabled || source.retired_at.is_some() {
        return Err(Failure::Known("source_disabled".to_owned()));
    }
    if source.revision != plan.source_revision {
        return Err(Failure::Known("stale".to_owned()));
    }
    let definition = sources::normalize(&sources::definition_from_row(&source))
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    if source.kind == sources::KIND_APT {
        return apply_apt_sync(&source, plan).await;
    }
    if source.kind == sources::KIND_DNF {
        return apply_dnf_sync(&source, plan).await;
    }
    if source.kind == sources::KIND_PACMAN {
        return apply_pacman_sync(&source, plan).await;
    }
    if source.kind == sources::KIND_AUR {
        return apply_aur_sync(&source, plan).await;
    }
    if source.kind == sources::KIND_APK {
        return apply_apk_sync(&source, plan).await;
    }
    if source.kind == sources::KIND_XBPS {
        return apply_xbps_sync(&source, plan).await;
    }
    if source.kind == sources::KIND_SLACKWARE {
        return apply_slackware_sync(&source, plan).await;
    }
    let verified = match sources::validate_remote(&definition).await {
        Ok(verified) => verified,
        Err(error) => {
            record_error(&plan.source_key, error.code).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    if let Some((sequence, digest)) = validated_state(&source.verification_json) {
        if verified.sequence < sequence || (verified.sequence == sequence && verified.payload_digest != digest) {
            record_error(&plan.source_key, "stale_sequence").await;
            return Err(Failure::Known("stale_sequence".to_owned()));
        }
        if verified.sequence == sequence && verified.payload_digest == digest && source.active_generation.is_some() {
            let source_key = plan.source_key.clone();
            db::query!(
                "UPDATE sources SET last_attempt_at = CURRENT_TIMESTAMP, last_success_at = CURRENT_TIMESTAMP, \
                 last_error_code = NULL, updated_at = CURRENT_TIMESTAMP WHERE public_key = {source_key}"
            )
            .update()
            .await
            .map_err(|error| Failure::Known(format!("database:{error}")))?;
            return Ok(());
        }
    }

    let generation = generate_key();
    let source_id = source.id;
    for entry in &verified.entries {
        let metadata = json!({
            "artifact_path": entry.artifact_path,
            "icon_path": entry.icon_path,
            "icon_sha256": entry.icon_sha256,
            "aliases": entry.aliases,
            "source_revision": plan.source_revision,
            "sequence": verified.sequence,
            "expires_at": verified.expires_at.to_string(),
        })
        .to_string();
        let aliases_json = serde_json::to_string(&entry.aliases).unwrap_or_else(|_| "[]".to_owned());
        let identity = crate::services::catalog_identity::classify(
            &source.endpoint_key,
            &plan.source_key,
            "portable",
            "portable",
            &entry.id,
            &entry.arch,
            &entry.channel,
            &entry.name,
            if entry.summary.is_empty() {
                None
            } else {
                Some(entry.summary.as_str())
            },
        );
        let app_key = identity.app_key.clone();
        let offer_key = tuple_hash(&[
            "offer-v1",
            &plan.source_key,
            "portable",
            &entry.provider,
            &entry.id,
            &entry.version,
            &entry.arch,
            &entry.channel,
            &entry.sha256,
        ]);
        if let Err(error) = create!(Offer {
            source_id,
            generation: generation.clone(),
            offer_key,
            app_key,
            provider: entry.provider.clone(),
            profile: "portable".to_owned(),
            native_id: entry.id.clone(),
            version: entry.version.clone(),
            arch: entry.arch.clone(),
            channel: entry.channel.clone(),
            display_name: entry.name.clone(),
            summary: if entry.summary.is_empty() {
                None
            } else {
                Some(entry.summary.clone())
            },
            group_name: Some(identity.group_name.clone()),
            group_summary: identity.group_summary.clone(),
            canonical_id: identity.canonical_id.clone(),
            edition: identity.edition.clone(),
            release_line: identity.release_line.clone(),
            auto_allowed: identity.auto_allowed,
            group_registry_version: identity.registry_version,
            aliases_json,
            icon_digest: entry.icon_sha256.clone(),
            artifact_pin: entry.sha256.clone(),
            download_bytes: Some(entry.download_bytes),
            installed_bytes: entry.installed_bytes,
            metadata_json: metadata,
            created_at: laravel::now(),
        })
        .await
        {
            let _ = delete_generation(source_id, &generation).await;
            record_error(&plan.source_key, "offer_insert_failed").await;
            return Err(Failure::Known(format!("database:{error}")));
        }
    }

    let source_key = plan.source_key.clone();
    let verification_json = with_validated_state(&source.verification_json, &verified);
    let generation_for_update = generation.clone();
    let revision = plan.source_revision;
    let swapped = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE sources SET active_generation = {generation_for_update}, last_attempt_at = CURRENT_TIMESTAMP, \
             last_success_at = CURRENT_TIMESTAMP, last_error_code = NULL, verification_json = {verification_json}, \
             updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {source_key} AND revision = {revision} AND enabled = TRUE AND retired_at IS NULL"
        )
        .update()
        .await?;
        if updated > 0 {
            db::query!("UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1")
                .update()
                .await?;
            let generation = generation.clone();
            db::query!("DELETE FROM offers WHERE source_id = {source_id} AND generation <> {generation}")
                .update()
                .await?;
        }
        Ok::<u64, laravel::Error>(updated)
    })
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if swapped == 0 {
        let _ = delete_generation(source_id, &generation).await;
        record_error(&plan.source_key, "stale").await;
        return Err(Failure::Known("stale".to_owned()));
    }
    Ok(())
}

async fn apply_dnf_sync(source: &Source, plan: &CatalogSyncPlan) -> Result<(), Failure> {
    use crate::services::packages::dnf;
    let definition = sources::normalize(&sources::definition_from_row(source))
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let native = sources::dnf_definition(&definition);
    let offers = match dnf::sync_offers(&native, &plan.source_key, &plan.source_key).await {
        Ok(offers) => offers,
        Err(error) => {
            record_error(&plan.source_key, error.code).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let offers: Vec<dnf::DnfOffer> = offers
        .into_iter()
        .filter(|offer| !matches!(offer.arch.as_str(), "src" | "nosrc"))
        .collect();
    let target = dnf::target(&native);
    let generation = generate_key();
    let source_id = source.id;
    for entry in &offers {
        let metadata = json!({
            "location": entry.location,
            "arch": entry.arch,
            "target_id": target.id,
            "target_revision": target.revision(),
            "profile_digest": target.profile_digest,
            "release": definition.release,
            "repo_id": definition.repo_id,
            "trust": dnf::TRUST_PACKAGE_SIGNED,
            "metadata_trust": dnf::TRUST_METADATA_TRANSPORT,
            "source_revision": plan.source_revision,
        })
        .to_string();
        let identity = crate::services::catalog_identity::classify(
            &source.endpoint_key,
            &plan.source_key,
            "dnf",
            "fedora",
            &entry.name,
            &entry.arch,
            &target.id,
            &entry.name,
            if entry.summary.is_empty() {
                None
            } else {
                Some(entry.summary.as_str())
            },
        );
        let app_key = identity.app_key.clone();
        let offer_key = tuple_hash(&[
            "offer-v1",
            &plan.source_key,
            "fedora",
            &entry.name,
            &entry.full_version(),
            &entry.arch,
            &target.id,
            &entry.location,
        ]);
        if let Err(error) = create!(Offer {
            source_id,
            generation: generation.clone(),
            offer_key,
            app_key,
            provider: "dnf".to_owned(),
            profile: "fedora".to_owned(),
            native_id: entry.name.clone(),
            version: entry.full_version(),
            arch: entry.arch.clone(),
            channel: target.id.clone(),
            display_name: entry.name.clone(),
            summary: if entry.summary.is_empty() {
                None
            } else {
                Some(entry.summary.clone())
            },
            group_name: Some(identity.group_name.clone()),
            group_summary: identity.group_summary.clone(),
            canonical_id: identity.canonical_id.clone(),
            edition: identity.edition.clone(),
            release_line: identity.release_line.clone(),
            auto_allowed: identity.auto_allowed,
            group_registry_version: identity.registry_version,
            aliases_json: "[]".to_owned(),
            icon_digest: None,
            artifact_pin: String::new(),
            download_bytes: Some(entry.size),
            installed_bytes: None,
            metadata_json: metadata,
            created_at: laravel::now(),
        })
        .await
        {
            let _ = delete_generation(source_id, &generation).await;
            record_error(&plan.source_key, "offer_insert_failed").await;
            return Err(Failure::Known(format!("database:{error}")));
        }
    }
    let source_key = plan.source_key.clone();
    let generation_for_update = generation.clone();
    let revision = plan.source_revision;
    let swapped = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE sources SET active_generation = {generation_for_update}, last_attempt_at = CURRENT_TIMESTAMP, \
             last_success_at = CURRENT_TIMESTAMP, last_error_code = NULL, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {source_key} AND revision = {revision} AND enabled = TRUE AND retired_at IS NULL"
        )
        .update()
        .await?;
        if updated > 0 {
            db::query!("UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1")
                .update()
                .await?;
            let generation = generation.clone();
            db::query!("DELETE FROM offers WHERE source_id = {source_id} AND generation <> {generation}")
                .update()
                .await?;
        }
        Ok::<u64, laravel::Error>(updated)
    })
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if swapped == 0 {
        let _ = delete_generation(source_id, &generation).await;
        record_error(&plan.source_key, "stale").await;
        return Err(Failure::Known("stale".to_owned()));
    }
    Ok(())
}

async fn apply_pacman_sync(source: &Source, plan: &CatalogSyncPlan) -> Result<(), Failure> {
    use crate::services::packages::pacman;
    let definition = sources::normalize(&sources::definition_from_row(source))
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let native = sources::pacman_definition(&definition);
    let snapshot = match pacman::fetch_snapshot(&native).await {
        Ok(snapshot) => snapshot,
        Err(error) => {
            record_error(&plan.source_key, error.code).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let target = pacman::target(&native);
    let generation = generate_key();
    let source_id = source.id;
    for entry in &snapshot.offers {
        let metadata = json!({
            "filename": entry.filename,
            "location": format!("{}/os/{}/{}", definition.repo_id, definition.architectures[0], entry.filename),
            "arch": entry.arch,
            "depends": entry.depends,
            "conflicts": entry.conflicts,
            "repo_id": definition.repo_id,
            "snapshot": snapshot.snapshot,
            "snapshot_digest": snapshot.digest,
            "target_id": target.id,
            "target_revision": target.revision(),
            "profile_digest": target.profile_digest,
            "trust": native.trust,
            "metadata_trust": native.metadata_trust,
            "source_revision": plan.source_revision,
        })
        .to_string();
        let identity = crate::services::catalog_identity::classify(
            &source.endpoint_key,
            &plan.source_key,
            "pacman",
            "arch",
            &entry.name,
            &entry.arch,
            &target.id,
            &entry.name,
            if entry.description.is_empty() {
                None
            } else {
                Some(entry.description.as_str())
            },
        );
        let app_key = identity.app_key.clone();
        let offer_key = tuple_hash(&[
            "offer-v1",
            &plan.source_key,
            "arch",
            &entry.name,
            &entry.full_version(),
            &entry.arch,
            &target.id,
            &entry.sha256,
        ]);
        if let Err(error) = create!(Offer {
            source_id,
            generation: generation.clone(),
            offer_key,
            app_key,
            provider: "pacman".to_owned(),
            profile: "arch".to_owned(),
            native_id: entry.name.clone(),
            version: entry.full_version(),
            arch: entry.arch.clone(),
            channel: target.id.clone(),
            display_name: entry.name.clone(),
            summary: if entry.description.is_empty() {
                None
            } else {
                Some(entry.description.clone())
            },
            group_name: Some(identity.group_name.clone()),
            group_summary: identity.group_summary.clone(),
            canonical_id: identity.canonical_id.clone(),
            edition: identity.edition.clone(),
            release_line: identity.release_line.clone(),
            auto_allowed: identity.auto_allowed,
            group_registry_version: identity.registry_version,
            aliases_json: "[]".to_owned(),
            icon_digest: None,
            artifact_pin: entry.sha256.clone(),
            download_bytes: Some(entry.size),
            installed_bytes: Some(entry.installed_size),
            metadata_json: metadata,
            created_at: laravel::now(),
        })
        .await
        {
            let _ = delete_generation(source_id, &generation).await;
            record_error(&plan.source_key, "offer_insert_failed").await;
            return Err(Failure::Known(format!("database:{error}")));
        }
    }
    let source_key = plan.source_key.clone();
    let generation_for_update = generation.clone();
    let revision = plan.source_revision;
    let swapped = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE sources SET active_generation = {generation_for_update}, last_attempt_at = CURRENT_TIMESTAMP, \
             last_success_at = CURRENT_TIMESTAMP, last_error_code = NULL, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {source_key} AND revision = {revision} AND enabled = TRUE AND retired_at IS NULL"
        )
        .update()
        .await?;
        if updated > 0 {
            db::query!("UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1")
                .update()
                .await?;
            let generation = generation.clone();
            db::query!("DELETE FROM offers WHERE source_id = {source_id} AND generation <> {generation}")
                .update()
                .await?;
        }
        Ok::<u64, laravel::Error>(updated)
    })
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if swapped == 0 {
        let _ = delete_generation(source_id, &generation).await;
        record_error(&plan.source_key, "stale").await;
        return Err(Failure::Known("stale".to_owned()));
    }
    Ok(())
}

async fn apply_apk_sync(source: &Source, plan: &CatalogSyncPlan) -> Result<(), Failure> {
    use crate::services::packages::apk;
    let definition = sources::normalize(&sources::definition_from_row(source))
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let native = sources::apk_definition(&definition);
    let snapshot = match apk::fetch_snapshot(&native).await {
        Ok(snapshot) => snapshot,
        Err(error) => {
            record_error(&plan.source_key, error.code).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let target = apk::target(&native);
    let generation = generate_key();
    let source_id = source.id;
    for entry in &snapshot.offers {
        let metadata = json!({
            "filename": entry.filename,
            "location": format!("{}/{}/{}/{}", entry.branch, entry.component, native.architectures[0], entry.filename),
            "arch": entry.arch,
            "depends": entry.depends,
            "conflicts": entry.conflicts,
            "provides": entry.provides,
            "checksum": entry.checksum,
            "branch": entry.branch,
            "component": entry.component,
            "snapshot": snapshot.snapshot,
            "snapshot_digest": snapshot.digest,
            "target_id": target.id,
            "target_revision": target.revision(),
            "profile_digest": target.profile_digest,
            "trust": native.trust,
            "metadata_trust": native.metadata_trust,
            "source_revision": plan.source_revision,
        })
        .to_string();
        let identity = crate::services::catalog_identity::classify(
            &source.endpoint_key,
            &plan.source_key,
            "apk",
            "alpine",
            &entry.name,
            &entry.arch,
            &target.id,
            &entry.name,
            if entry.description.is_empty() {
                None
            } else {
                Some(entry.description.as_str())
            },
        );
        let app_key = identity.app_key.clone();
        let offer_key = tuple_hash(&[
            "offer-v1",
            &plan.source_key,
            "alpine",
            &entry.name,
            &entry.version,
            &entry.arch,
            &target.id,
            &entry.checksum,
        ]);
        if let Err(error) = create!(Offer {
            source_id,
            generation: generation.clone(),
            offer_key,
            app_key,
            provider: "apk".to_owned(),
            profile: "alpine".to_owned(),
            native_id: entry.name.clone(),
            version: entry.version.clone(),
            arch: entry.arch.clone(),
            channel: target.id.clone(),
            display_name: entry.name.clone(),
            summary: if entry.description.is_empty() {
                None
            } else {
                Some(entry.description.clone())
            },
            group_name: Some(identity.group_name.clone()),
            group_summary: identity.group_summary.clone(),
            canonical_id: identity.canonical_id.clone(),
            edition: identity.edition.clone(),
            release_line: identity.release_line.clone(),
            auto_allowed: identity.auto_allowed,
            group_registry_version: identity.registry_version,
            aliases_json: "[]".to_owned(),
            icon_digest: None,
            artifact_pin: entry.checksum.clone(),
            download_bytes: Some(entry.size),
            installed_bytes: Some(entry.installed_size),
            metadata_json: metadata,
            created_at: laravel::now(),
        })
        .await
        {
            let _ = delete_generation(source_id, &generation).await;
            record_error(&plan.source_key, "offer_insert_failed").await;
            return Err(Failure::Known(format!("database:{error}")));
        }
    }
    let source_key = plan.source_key.clone();
    let generation_for_update = generation.clone();
    let revision = plan.source_revision;
    let swapped = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE sources SET active_generation = {generation_for_update}, last_attempt_at = CURRENT_TIMESTAMP, \
             last_success_at = CURRENT_TIMESTAMP, last_error_code = NULL, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {source_key} AND revision = {revision} AND enabled = TRUE AND retired_at IS NULL"
        )
        .update()
        .await?;
        if updated > 0 {
            db::query!("UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1")
                .update()
                .await?;
            let generation = generation.clone();
            db::query!("DELETE FROM offers WHERE source_id = {source_id} AND generation <> {generation}")
                .update()
                .await?;
        }
        Ok::<u64, laravel::Error>(updated)
    })
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if swapped == 0 {
        let _ = delete_generation(source_id, &generation).await;
        record_error(&plan.source_key, "stale").await;
        return Err(Failure::Known("stale".to_owned()));
    }
    Ok(())
}

async fn apply_xbps_sync(source: &Source, plan: &CatalogSyncPlan) -> Result<(), Failure> {
    use crate::services::packages::xbps;
    let definition = sources::normalize(&sources::definition_from_row(source))
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let native = sources::xbps_definition(&definition);
    let snapshot = match xbps::fetch_snapshot(&native).await {
        Ok(snapshot) => snapshot,
        Err(error) => {
            record_error(&plan.source_key, error.code).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let target = xbps::target(&native);
    let generation = generate_key();
    let source_id = source.id;
    for entry in &snapshot.offers {
        let metadata = json!({
            "filename": entry.filename,
            "location": format!("{}/{}", entry.release, entry.filename),
            "arch": entry.arch,
            "depends": entry.depends,
            "conflicts": entry.conflicts,
            "replaces": entry.replaces,
            "provides": entry.provides,
            "shlib_requires": entry.shlib_requires,
            "release": entry.release,
            "snapshot": snapshot.snapshot,
            "snapshot_digest": snapshot.digest,
            "target_id": target.id,
            "target_revision": target.revision(),
            "profile_digest": target.profile_digest,
            "trust": native.trust,
            "metadata_trust": native.metadata_trust,
            "source_revision": plan.source_revision,
        })
        .to_string();
        let identity = crate::services::catalog_identity::classify(
            &source.endpoint_key,
            &plan.source_key,
            "xbps",
            "void",
            &entry.name,
            &entry.arch,
            &target.id,
            &entry.name,
            if entry.description.is_empty() {
                None
            } else {
                Some(entry.description.as_str())
            },
        );
        let app_key = identity.app_key.clone();
        let offer_key = tuple_hash(&[
            "offer-v1",
            &plan.source_key,
            "void",
            &entry.name,
            &entry.version,
            &entry.arch,
            &target.id,
            &entry.sha256,
        ]);
        if let Err(error) = create!(Offer {
            source_id,
            generation: generation.clone(),
            offer_key,
            app_key,
            provider: "xbps".to_owned(),
            profile: "void".to_owned(),
            native_id: entry.name.clone(),
            version: entry.version.clone(),
            arch: entry.arch.clone(),
            channel: target.id.clone(),
            display_name: entry.name.clone(),
            summary: if entry.description.is_empty() {
                None
            } else {
                Some(entry.description.clone())
            },
            group_name: Some(identity.group_name.clone()),
            group_summary: identity.group_summary.clone(),
            canonical_id: identity.canonical_id.clone(),
            edition: identity.edition.clone(),
            release_line: identity.release_line.clone(),
            auto_allowed: identity.auto_allowed,
            group_registry_version: identity.registry_version,
            aliases_json: "[]".to_owned(),
            icon_digest: None,
            artifact_pin: entry.sha256.clone(),
            download_bytes: Some(entry.size),
            installed_bytes: Some(entry.installed_size),
            metadata_json: metadata,
            created_at: laravel::now(),
        })
        .await
        {
            let _ = delete_generation(source_id, &generation).await;
            record_error(&plan.source_key, "offer_insert_failed").await;
            return Err(Failure::Known(format!("database:{error}")));
        }
    }
    let source_key = plan.source_key.clone();
    let generation_for_update = generation.clone();
    let revision = plan.source_revision;
    let swapped = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE sources SET active_generation = {generation_for_update}, last_attempt_at = CURRENT_TIMESTAMP, \
             last_success_at = CURRENT_TIMESTAMP, last_error_code = NULL, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {source_key} AND revision = {revision} AND enabled = TRUE AND retired_at IS NULL"
        )
        .update()
        .await?;
        if updated > 0 {
            db::query!("UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1")
                .update()
                .await?;
            let generation = generation.clone();
            db::query!("DELETE FROM offers WHERE source_id = {source_id} AND generation <> {generation}")
                .update()
                .await?;
        }
        Ok::<u64, laravel::Error>(updated)
    })
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if swapped == 0 {
        let _ = delete_generation(source_id, &generation).await;
        record_error(&plan.source_key, "stale").await;
        return Err(Failure::Known("stale".to_owned()));
    }
    Ok(())
}

async fn apply_slackware_sync(source: &Source, plan: &CatalogSyncPlan) -> Result<(), Failure> {
    use crate::services::packages::slackware;
    let definition = sources::normalize(&sources::definition_from_row(source))
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let native = sources::slackware_definition(&definition);
    let snapshot = match slackware::fetch_snapshot(&native).await {
        Ok(snapshot) => snapshot,
        Err(error) => {
            record_error(&plan.source_key, error.code).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let target = slackware::target(&native);
    let generation = generate_key();
    let source_id = source.id;
    for entry in &snapshot.offers {
        let metadata = json!({
            "filename": entry.filename,
            "location": format!("{}/{}/{}", entry.release, entry.location.trim_start_matches("./"), entry.filename),
            "arch": entry.arch,
            "build": entry.build,
            "md5": entry.md5,
            "release": entry.release,
            "snapshot": snapshot.snapshot,
            "snapshot_digest": snapshot.digest,
            "target_id": target.id,
            "target_revision": target.revision(),
            "profile_digest": target.profile_digest,
            "trust": native.trust,
            "metadata_trust": native.metadata_trust,
            "source_revision": plan.source_revision,
        })
        .to_string();
        let identity = crate::services::catalog_identity::classify(
            &source.endpoint_key,
            &plan.source_key,
            "slackware",
            "slackware",
            &entry.name,
            &entry.arch,
            &target.id,
            &entry.name,
            if entry.description.is_empty() {
                None
            } else {
                Some(entry.description.as_str())
            },
        );
        let app_key = identity.app_key.clone();
        let offer_key = tuple_hash(&[
            "offer-v1",
            &plan.source_key,
            "slackware",
            &entry.name,
            &entry.version,
            &entry.arch,
            &entry.build,
            &target.id,
            &entry.md5,
        ]);
        if let Err(error) = create!(Offer {
            source_id,
            generation: generation.clone(),
            offer_key,
            app_key,
            provider: "slackware".to_owned(),
            profile: "slackware".to_owned(),
            native_id: entry.name.clone(),
            version: format!("{}-{}", entry.version, entry.build),
            arch: entry.arch.clone(),
            channel: target.id.clone(),
            display_name: entry.name.clone(),
            summary: if entry.description.is_empty() {
                None
            } else {
                Some(entry.description.clone())
            },
            group_name: Some(identity.group_name.clone()),
            group_summary: identity.group_summary.clone(),
            canonical_id: identity.canonical_id.clone(),
            edition: identity.edition.clone(),
            release_line: identity.release_line.clone(),
            auto_allowed: identity.auto_allowed,
            group_registry_version: identity.registry_version,
            aliases_json: "[]".to_owned(),
            icon_digest: None,
            artifact_pin: entry.md5.clone(),
            download_bytes: Some(entry.size),
            installed_bytes: None,
            metadata_json: metadata,
            created_at: laravel::now(),
        })
        .await
        {
            let _ = delete_generation(source_id, &generation).await;
            record_error(&plan.source_key, "offer_insert_failed").await;
            return Err(Failure::Known(format!("database:{error}")));
        }
    }
    let source_key = plan.source_key.clone();
    let generation_for_update = generation.clone();
    let revision = plan.source_revision;
    let swapped = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE sources SET active_generation = {generation_for_update}, last_attempt_at = CURRENT_TIMESTAMP, \
             last_success_at = CURRENT_TIMESTAMP, last_error_code = NULL, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {source_key} AND revision = {revision} AND enabled = TRUE AND retired_at IS NULL"
        )
        .update()
        .await?;
        if updated > 0 {
            db::query!("UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1")
                .update()
                .await?;
            let generation = generation.clone();
            db::query!("DELETE FROM offers WHERE source_id = {source_id} AND generation <> {generation}")
                .update()
                .await?;
        }
        Ok::<u64, laravel::Error>(updated)
    })
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if swapped == 0 {
        let _ = delete_generation(source_id, &generation).await;
        record_error(&plan.source_key, "stale").await;
        return Err(Failure::Known("stale".to_owned()));
    }
    Ok(())
}

async fn apply_aur_sync(source: &Source, plan: &CatalogSyncPlan) -> Result<(), Failure> {
    use crate::services::packages::aur;
    let definition = sources::normalize(&sources::definition_from_row(source))
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let native = sources::aur_definition(&definition);
    let index = match aur::sync_index(&native).await {
        Ok(index) => index,
        Err(error) => {
            record_error(&plan.source_key, error.code).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let generation = generate_key();
    let source_id = source.id;
    for entry in &index.entries {
        let metadata = json!({
            "pkgbase": entry.pkgbase,
            "version": entry.version,
            "outputs": entry.outputs,
            "snapshot_path": entry.snapshot_path,
            "snapshot_sha256": entry.snapshot_sha256,
            "snapshot_bytes": entry.snapshot_bytes,
            "maintainer": entry.maintainer,
            "status": entry.status,
            "depends": entry.depends,
            "makedepends": entry.makedepends,
            "checkdepends": entry.checkdepends,
            "metadata_digest": index.digest,
            "source_revision": plan.source_revision,
        })
        .to_string();
        let identity = crate::services::catalog_identity::classify(
            &source.endpoint_key,
            &plan.source_key,
            "aur",
            "arch",
            &entry.pkgbase,
            "x86_64",
            "aur",
            &entry.pkgbase,
            Some(entry.status.as_str()),
        );
        let app_key = identity.app_key.clone();
        let offer_key = tuple_hash(&[
            "offer-v1",
            &plan.source_key,
            "aur",
            &entry.pkgbase,
            &entry.version,
            &entry.snapshot_sha256,
        ]);
        if let Err(error) = create!(Offer {
            source_id,
            generation: generation.clone(),
            offer_key,
            app_key,
            provider: "aur".to_owned(),
            profile: "arch".to_owned(),
            native_id: entry.pkgbase.clone(),
            version: entry.version.clone(),
            arch: "x86_64".to_owned(),
            channel: "aur".to_owned(),
            display_name: entry.pkgbase.clone(),
            summary: if entry.maintainer.is_empty() {
                Some(entry.status.clone())
            } else {
                Some(format!("{} · {}", entry.maintainer, entry.status))
            },
            group_name: Some(identity.group_name.clone()),
            group_summary: identity.group_summary.clone(),
            canonical_id: identity.canonical_id.clone(),
            edition: identity.edition.clone(),
            release_line: identity.release_line.clone(),
            auto_allowed: identity.auto_allowed,
            group_registry_version: identity.registry_version,
            aliases_json: "[]".to_owned(),
            icon_digest: None,
            artifact_pin: entry.snapshot_sha256.clone(),
            download_bytes: Some(entry.snapshot_bytes),
            installed_bytes: None,
            metadata_json: metadata,
            created_at: laravel::now(),
        })
        .await
        {
            let _ = delete_generation(source_id, &generation).await;
            record_error(&plan.source_key, "offer_insert_failed").await;
            return Err(Failure::Known(format!("database:{error}")));
        }
    }
    let source_key = plan.source_key.clone();
    let generation_for_update = generation.clone();
    let revision = plan.source_revision;
    let swapped = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE sources SET active_generation = {generation_for_update}, last_attempt_at = CURRENT_TIMESTAMP, \
             last_success_at = CURRENT_TIMESTAMP, last_error_code = NULL, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {source_key} AND revision = {revision} AND enabled = TRUE AND retired_at IS NULL"
        )
        .update()
        .await?;
        if updated > 0 {
            db::query!("UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1")
                .update()
                .await?;
            let generation = generation.clone();
            db::query!("DELETE FROM offers WHERE source_id = {source_id} AND generation <> {generation}")
                .update()
                .await?;
        }
        Ok::<u64, laravel::Error>(updated)
    })
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if swapped == 0 {
        let _ = delete_generation(source_id, &generation).await;
        record_error(&plan.source_key, "stale").await;
        return Err(Failure::Known("stale".to_owned()));
    }
    Ok(())
}

async fn apply_apt_sync(source: &Source, plan: &CatalogSyncPlan) -> Result<(), Failure> {
    use crate::services::packages::apt;
    let definition = sources::normalize(&sources::definition_from_row(source))
        .map_err(|error| Failure::Known(error.code.to_owned()))?;
    let offers = match apt::sync_offers_parts(
        &definition.profile,
        &definition.base_url,
        &definition.suite,
        &definition.components,
        &definition.architectures,
        &definition.public_key,
        &definition.scheme,
    )
    .await
    {
        Ok(offers) => offers,
        Err(error) => {
            record_error(&plan.source_key, error.code).await;
            return Err(Failure::Known(error.code.to_owned()));
        }
    };
    let profile =
        apt::profile_for(&definition.profile).ok_or_else(|| Failure::Known("unsupported_source".to_owned()))?;
    let target = apt::target_from_parts(
        profile,
        &definition.suite,
        &definition.components,
        &definition.architectures,
    );
    let generation = generate_key();
    let source_id = source.id;
    for entry in &offers {
        let metadata = json!({
            "filename": entry.filename,
            "artifact_path": entry.filename,
            "depends": entry.depends,
            "target_id": target.id.clone(),
            "target_revision": target.revision(),
            "profile_digest": target.profile_digest.clone(),
            "trust": apt::TRUST_SIGNED_SUITE,
            "suite": definition.suite,
            "source_revision": plan.source_revision,
        })
        .to_string();
        let identity = crate::services::catalog_identity::classify(
            &source.endpoint_key,
            &plan.source_key,
            "apt",
            &definition.profile,
            &entry.package,
            &entry.architecture,
            &definition.suite,
            &entry.package,
            if entry.summary.is_empty() {
                None
            } else {
                Some(entry.summary.as_str())
            },
        );
        let app_key = identity.app_key.clone();
        let offer_key = tuple_hash(&[
            "offer-v1",
            &plan.source_key,
            &definition.profile,
            &entry.package,
            &entry.version,
            &entry.architecture,
            &definition.suite,
            &entry.sha256,
        ]);
        if let Err(error) = create!(Offer {
            source_id,
            generation: generation.clone(),
            offer_key,
            app_key,
            provider: "apt".to_owned(),
            profile: definition.profile.clone(),
            native_id: entry.package.clone(),
            version: entry.version.clone(),
            arch: entry.architecture.clone(),
            channel: definition.suite.clone(),
            display_name: entry.package.clone(),
            summary: if entry.summary.is_empty() {
                None
            } else {
                Some(entry.summary.clone())
            },
            group_name: Some(identity.group_name.clone()),
            group_summary: identity.group_summary.clone(),
            canonical_id: identity.canonical_id.clone(),
            edition: identity.edition.clone(),
            release_line: identity.release_line.clone(),
            auto_allowed: identity.auto_allowed,
            group_registry_version: identity.registry_version,
            aliases_json: "[]".to_owned(),
            icon_digest: None,
            artifact_pin: entry.sha256.clone(),
            download_bytes: Some(entry.size),
            installed_bytes: None,
            metadata_json: metadata,
            created_at: laravel::now(),
        })
        .await
        {
            let _ = delete_generation(source_id, &generation).await;
            record_error(&plan.source_key, "offer_insert_failed").await;
            return Err(Failure::Known(format!("database:{error}")));
        }
    }
    let source_key = plan.source_key.clone();
    let generation_for_update = generation.clone();
    let revision = plan.source_revision;
    let swapped = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE sources SET active_generation = {generation_for_update}, last_attempt_at = CURRENT_TIMESTAMP, \
             last_success_at = CURRENT_TIMESTAMP, last_error_code = NULL, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {source_key} AND revision = {revision} AND enabled = TRUE AND retired_at IS NULL"
        )
        .update()
        .await?;
        if updated > 0 {
            db::query!("UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1")
                .update()
                .await?;
            let generation = generation.clone();
            db::query!("DELETE FROM offers WHERE source_id = {source_id} AND generation <> {generation}")
                .update()
                .await?;
        }
        Ok::<u64, laravel::Error>(updated)
    })
    .await
    .map_err(|error| Failure::Known(format!("database:{error}")))?;
    if swapped == 0 {
        let _ = delete_generation(source_id, &generation).await;
        record_error(&plan.source_key, "stale").await;
        return Err(Failure::Known("stale".to_owned()));
    }
    Ok(())
}

pub async fn observe_sync(plan: &CatalogSyncPlan) -> crate::services::operations::Observation {
    let Ok(Some(source)) = Source::query()
        .filter(Source::public_key.eq(&plan.source_key))
        .first()
        .await
    else {
        return crate::services::operations::Observation::Absent;
    };
    if source.enabled && source.retired_at.is_none() && source.active_generation.is_some() {
        crate::services::operations::Observation::Exact
    } else {
        crate::services::operations::Observation::Different
    }
}

pub struct PreparedOffer {
    pub intake_key: String,
    pub provider: String,
    pub source_name: String,
    pub source_sha256: String,
    pub source_key: String,
    pub source_revision: i64,
    pub offer_key: String,
    pub native_id: String,
    pub channel: String,
    pub profile: String,
    pub target: Option<String>,
}

/// Download one exact offer and stage its verified bytes for the portable planner.
pub async fn prepare_offer(
    paths: &crate::services::library::DesktopPaths,
    operation_key: &str,
    intent: &crate::services::operations::Intent,
) -> Result<PreparedOffer, SourceFailure> {
    use crate::services::library::{ensure_private_dir, require_public_key};

    require_public_key(operation_key).map_err(|error| SourceFailure::new("storage", error.to_string()))?;
    let directory = paths.staging_root(operation_key);
    // A replan follows a choice or a restart before any external effect.
    if let Err(error) = std::fs::remove_dir_all(&directory)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        return Err(SourceFailure::new("storage", error.to_string()));
    }

    let offer_key = intent
        .offer_key
        .as_deref()
        .ok_or_else(|| SourceFailure::new("unknown_offer", "the offer key is missing"))?;
    let generation = intent
        .generation
        .as_deref()
        .ok_or_else(|| SourceFailure::new("unknown_offer", "the generation is missing"))?;
    let rows = db::query!(
        "SELECT o.offer_key, o.provider, o.display_name, o.native_id, o.version, o.arch, o.channel, o.artifact_pin, o.metadata_json,          o.generation, o.profile, s.public_key AS source_key, s.label AS source_label, s.revision AS source_revision,          s.active_generation, s.enabled, s.retired_at, s.config_json          FROM offers o JOIN sources s ON s.id = o.source_id WHERE o.offer_key = {offer_key} LIMIT 1"
    )
    .select()
    .await
    .map_err(|error| SourceFailure::new("database", error.to_string()))?;
    let Some(row) = rows.first() else {
        return Err(SourceFailure::new("unknown_offer", "the offer no longer exists"));
    };
    let state: Option<String> = row.try_get("retired_at").map_err(db_failure)?;
    let enabled: bool = row.try_get("enabled").map_err(db_failure)?;
    let active: Option<String> = row.try_get("active_generation").map_err(db_failure)?;
    let source_revision: i64 = row.try_get("source_revision").map_err(db_failure)?;
    if !enabled || state.is_some() || active.as_deref() != Some(generation) {
        return Err(SourceFailure::new("stale_offer", "the offer is no longer current"));
    }
    if intent.source_revision != Some(source_revision) {
        return Err(SourceFailure::new(
            "stale_offer",
            "the source changed; refresh the catalog",
        ));
    }
    let provider: String = row.try_get("provider").map_err(db_failure)?;
    let profile: String = row.try_get("profile").map_err(db_failure)?;
    let name: String = row.try_get("display_name").map_err(db_failure)?;
    let native_id: String = row.try_get("native_id").map_err(db_failure)?;
    let version: String = row.try_get("version").map_err(db_failure)?;
    let arch: String = row.try_get("arch").map_err(db_failure)?;
    let channel: String = row.try_get("channel").map_err(db_failure)?;
    let pin: String = row.try_get("artifact_pin").map_err(db_failure)?;
    let metadata_json: String = row.try_get("metadata_json").map_err(db_failure)?;
    let config_json: String = row.try_get("config_json").map_err(db_failure)?;
    let source_key: String = row.try_get("source_key").map_err(db_failure)?;
    let metadata: Value = serde_json::from_str(&metadata_json)
        .map_err(|_| SourceFailure::new("invalid_offer", "the offer metadata is malformed"))?;
    let artifact_path = metadata
        .get("artifact_path")
        .or_else(|| metadata.get("location"))
        .and_then(|value| value.as_str())
        .ok_or_else(|| SourceFailure::new("invalid_offer", "the artifact path is missing"))?;
    let config: Value = serde_json::from_str(&config_json)
        .map_err(|_| SourceFailure::new("invalid_source", "the source config is malformed"))?;
    let base = config
        .get("base_url")
        .and_then(|value| value.as_str())
        .ok_or_else(|| SourceFailure::new("invalid_source", "the source base URL is missing"))?;
    let base =
        url::Url::parse(base).map_err(|_| SourceFailure::new("invalid_source", "the source base URL is invalid"))?;
    let url = base
        .join(artifact_path)
        .map_err(|_| SourceFailure::new("invalid_offer", "the artifact path is invalid"))?;
    if url.scheme() != "https" || url.host_str() != base.host_str() || !url.path().starts_with(base.path()) {
        return Err(SourceFailure::new(
            "invalid_offer",
            "the artifact is outside the pinned repository origin",
        ));
    }
    let response = client::get(url.as_str()).timeout(60.seconds()).await.map_err(|error| {
        SourceFailure::new("download_failed", format!("the artifact could not be fetched: {error}"))
    })?;
    if !response.successful() {
        return Err(SourceFailure::new(
            "download_failed",
            format!("the artifact returned HTTP {}", response.status()),
        ));
    }
    let bytes = response.bytes();
    if bytes.len() > 4 * 1024 * 1024 * 1024 {
        return Err(SourceFailure::new("artifact_too_large", "the artifact is too large"));
    }
    let digest = sha256_hex(bytes);
    if provider != "apk" && provider != "slackware" && !pin.is_empty() && digest != pin {
        return Err(SourceFailure::new(
            "artifact_changed",
            "the artifact digest does not match the signed offer",
        ));
    }
    ensure_private_dir(&directory).map_err(|error| SourceFailure::new("storage", error.to_string()))?;
    let staged = directory.join("input");
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&staged)
        .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
    file.write_all(bytes)
        .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
    file.sync_all()
        .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
    let source_name = std::path::Path::new(artifact_path)
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or(&name)
        .to_owned();
    match provider.as_str() {
        "appimage" => {
            let header = &bytes[..bytes.len().min(11)];
            if header.len() < 11 || header[0..4] != [0x7f, b'E', b'L', b'F'] || header[8..10] != [0x41, 0x49] {
                return Err(SourceFailure::new(
                    "provider_mismatch",
                    "the signed offer says AppImage but the bytes are not an AppImage",
                ));
            }
        }
        "tar" => {
            use crate::services::intake::{Family, refine_tar};
            if refine_tar(Family::Tar, &staged, &source_name) != Family::Tar {
                return Err(SourceFailure::new(
                    "provider_mismatch",
                    "the signed tar offer is not a portable bundle",
                ));
            }
        }
        "apt" => {
            let pinned = crate::services::packages::apt::profile_for(&profile)
                .ok_or_else(|| SourceFailure::new("wrong_target", "the offer profile is no longer pinned"))?;
            let target = metadata
                .get("target_id")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if target != crate::services::packages::apt::target_id_for(pinned) {
                return Err(SourceFailure::new(
                    "wrong_target",
                    "the offer was published for a different APT target",
                ));
            }
            let inspected = crate::services::packages::apt::inspect(&staged)
                .map_err(|error| SourceFailure::new(error.code, error.message))?;
            if inspected.sha256 != pin {
                return Err(SourceFailure::new(
                    "artifact_changed",
                    "the staged package digest changed",
                ));
            }
        }
        "dnf" => {
            let target_revision = metadata
                .get("target_revision")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if target_revision != crate::services::packages::dnf::target_revision() {
                return Err(SourceFailure::new(
                    "wrong_target",
                    "the offer was published for a different Fedora target",
                ));
            }
            let inspected = crate::services::packages::dnf::inspect(&staged)
                .map_err(|error| SourceFailure::new(error.code, error.message))?;
            if inspected.sha256 != digest
                || inspected.name != native_id
                || inspected.full_version() != version
                || inspected.arch != arch
            {
                return Err(SourceFailure::new(
                    "artifact_changed",
                    "the downloaded RPM identity does not match the reviewed offer",
                ));
            }
        }
        "apk" => {
            let target_revision = metadata
                .get("target_revision")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if target_revision != crate::services::packages::apk::target_revision() {
                return Err(SourceFailure::new(
                    "wrong_target",
                    "the offer was published for a different Alpine target",
                ));
            }
            let checksum = metadata
                .get("checksum")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if !crate::services::packages::apk::checksum_matches(checksum, bytes) {
                return Err(SourceFailure::new(
                    "artifact_changed",
                    "the Alpine package checksum does not match the signed index",
                ));
            }
            let inspected = crate::services::packages::apk::inspect(&staged)
                .map_err(|error| SourceFailure::new(error.code, error.message))?;
            let arch_matches = inspected.arch == arch
                || (inspected.arch == "noarch" && arch == crate::services::packages::apk::profile().guest_arch);
            if inspected.sha256 != digest
                || inspected.name != native_id
                || inspected.version != version
                || !arch_matches
            {
                return Err(SourceFailure::new(
                    "artifact_changed",
                    "the downloaded Alpine package identity does not match the reviewed offer",
                ));
            }
        }
        "xbps" => {
            let target_revision = metadata
                .get("target_revision")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if target_revision != crate::services::packages::xbps::target_revision() {
                return Err(SourceFailure::new(
                    "wrong_target",
                    "the offer was published for a different Void target",
                ));
            }
            let inspected = crate::services::packages::xbps::inspect(&staged)
                .map_err(|error| SourceFailure::new(error.code, error.message))?;
            let arch_matches = inspected.arch == arch
                || (inspected.arch == "noarch" && arch == crate::services::packages::xbps::profile().guest_arch);
            if inspected.sha256 != digest
                || inspected.name != native_id
                || inspected.version != version
                || !arch_matches
            {
                return Err(SourceFailure::new(
                    "artifact_changed",
                    "the downloaded Void package identity does not match the reviewed offer",
                ));
            }
            let signature = client::get(format!("{url}.sig2"))
                .timeout(60.seconds())
                .await
                .map_err(|error| {
                    SourceFailure::new(
                        "signature_missing",
                        format!("the Void package signature could not be fetched: {error}"),
                    )
                })?;
            if !signature.successful() || signature.bytes().len() > 16 * 1024 || signature.bytes().is_empty() {
                return Err(SourceFailure::new(
                    "signature_missing",
                    "the Void package signature is missing or too large",
                ));
            }
            let signature_path = directory.join("input.sig2");
            use std::io::Write as _;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&signature_path)
                .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
            file.write_all(signature.bytes())
                .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
            file.sync_all()
                .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
        }
        "slackware" => {
            let target_revision = metadata
                .get("target_revision")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if target_revision != crate::services::packages::slackware::target_revision() {
                return Err(SourceFailure::new(
                    "wrong_target",
                    "the offer was published for a different Slackware target",
                ));
            }
            let md5 = metadata.get("md5").and_then(|value| value.as_str()).unwrap_or_default();
            if crate::services::packages::slackware::md5_hex(bytes) != md5 {
                return Err(SourceFailure::new(
                    "artifact_changed",
                    "the Slackware package does not match the signed release checksum",
                ));
            }
            let inspected = crate::services::packages::slackware::inspect_named(&staged, &source_name)
                .map_err(|error| SourceFailure::new(error.code, error.message))?;
            let build = metadata
                .get("build")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if inspected.name != native_id
                || format!("{}-{}", inspected.version, inspected.build) != version
                || inspected.build != build
                || inspected.arch != arch
            {
                return Err(SourceFailure::new(
                    "artifact_changed",
                    "the downloaded Slackware package identity does not match the reviewed offer",
                ));
            }
            let signature_url = base
                .join(&format!("{artifact_path}.asc"))
                .map_err(|_| SourceFailure::new("invalid_offer", "the Slackware signature path is invalid"))?;
            let signature = client::get(signature_url.as_str())
                .timeout(60.seconds())
                .await
                .map_err(|error| {
                    SourceFailure::new(
                        "signature_missing",
                        format!("the Slackware package signature could not be fetched: {error}"),
                    )
                })?;
            if !signature.successful() || signature.bytes().len() > 256 * 1024 || signature.bytes().is_empty() {
                return Err(SourceFailure::new(
                    "signature_missing",
                    "the Slackware package signature is missing or too large",
                ));
            }
            let signature_path = directory.join("input.asc");
            use std::io::Write as _;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&signature_path)
                .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
            file.write_all(signature.bytes())
                .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
            file.sync_all()
                .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
        }
        "pacman" => {
            let target_revision = metadata
                .get("target_revision")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if target_revision != crate::services::packages::pacman::target_revision() {
                return Err(SourceFailure::new(
                    "wrong_target",
                    "the offer was published for a different Arch target",
                ));
            }
            let inspected = crate::services::packages::pacman::inspect(&staged)
                .map_err(|error| SourceFailure::new(error.code, error.message))?;
            if inspected.sha256 != digest
                || inspected.name != native_id
                || inspected.full_version() != version
                || inspected.arch != arch
            {
                return Err(SourceFailure::new(
                    "artifact_changed",
                    "the downloaded Arch package identity does not match the reviewed offer",
                ));
            }
            let signature_url = base
                .join(&format!("{artifact_path}.sig"))
                .map_err(|_| SourceFailure::new("invalid_offer", "the Arch signature path is invalid"))?;
            if signature_url.scheme() != "https"
                || signature_url.host_str() != base.host_str()
                || !signature_url.path().starts_with(base.path())
            {
                return Err(SourceFailure::new(
                    "invalid_offer",
                    "the Arch signature is outside the pinned repository origin",
                ));
            }
            let signature = client::get(signature_url.as_str())
                .timeout(60.seconds())
                .await
                .map_err(|error| {
                    SourceFailure::new(
                        "signature_missing",
                        format!("the Arch package signature could not be fetched: {error}"),
                    )
                })?;
            if !signature.successful() || signature.bytes().len() > 64 * 1024 || signature.bytes().is_empty() {
                return Err(SourceFailure::new(
                    "signature_missing",
                    "the Arch package signature is missing or too large",
                ));
            }
            let signature_path = directory.join("input.sig");
            use std::io::Write as _;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&signature_path)
                .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
            file.write_all(signature.bytes())
                .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
            file.sync_all()
                .map_err(|error| SourceFailure::new("storage", error.to_string()))?;
        }
        _ => {
            return Err(SourceFailure::new(
                "provider_mismatch",
                "the offer provider is unsupported",
            ));
        }
    }
    let target = if provider == "apt" {
        Some(
            metadata
                .get("target_revision")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_owned(),
        )
    } else {
        None
    };
    Ok(PreparedOffer {
        intake_key: operation_key.to_owned(),
        provider,
        source_name,
        source_sha256: digest,
        source_key,
        source_revision,
        offer_key: offer_key.to_owned(),
        native_id,
        channel,
        profile,
        target,
    })
}

fn db_failure(error: laravel::Error) -> SourceFailure {
    SourceFailure::new("database", error.to_string())
}

#[derive(Debug, Clone, Default)]
pub struct CatalogQuery {
    pub q: Option<String>,
    pub source_key: Option<String>,
    pub page: Option<u64>,
    pub show_sources: Option<bool>,
    pub catalog_revision: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogFilters {
    pub q: Option<String>,
    pub source_key: Option<String>,
    pub show_sources: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledRef {
    pub installation_key: String,
    pub version: String,
    pub provider: String,
    pub revision: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogOffer {
    pub offer_key: String,
    pub generation: String,
    pub source_key: String,
    pub source_revision: i64,
    pub source_label: String,
    pub provider: String,
    pub profile: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub download_bytes: Option<u64>,
    pub trust: String,
    pub can_install: bool,
    pub reason_code: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogGroup {
    pub app_key: String,
    pub name: String,
    pub summary: Option<String>,
    pub icon_url: Option<String>,
    pub offer_count: u64,
    pub source_count: u64,
    pub installed: Vec<InstalledRef>,
    pub can_auto_install: bool,
    pub offers: Option<Vec<CatalogOffer>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceFilter {
    pub source_key: String,
    pub label: String,
    pub kind: String,
    pub profile: String,
    pub enabled: bool,
    pub reason_code: Option<String>,
    pub offer_count: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPage {
    pub groups: Vec<CatalogGroup>,
    pub filters: CatalogFilters,
    pub source_filters: Vec<SourceFilter>,
    pub catalog_revision: i64,
    pub total: u64,
    pub page: u64,
    pub per_page: u64,
    pub has_next: bool,
    pub notice: Option<String>,
}

struct GroupRow {
    app_key: String,
    group_name: String,
    group_summary: Option<String>,
    offer_count: u64,
    source_count: u64,
    grouped: bool,
    auto_allowed: bool,
}

struct PreparedGroup {
    app_key: String,
    display_name: String,
    normalized_name: String,
    summary: Option<String>,
    aliases: Vec<String>,
    ids: Vec<String>,
    source_offers: Vec<(u32, u32)>,
    grouped: bool,
    auto_allowed: bool,
}

struct SearchIndex {
    revision: i64,
    normalization_version: i64,
    source_index: HashMap<String, u32>,
    source_totals: Vec<u64>,
    compact: search::CompactIndex,
}

impl SearchIndex {
    fn source_matches(&self, selected: Option<u32>, has_filter: bool, index: usize) -> bool {
        if !has_filter {
            return true;
        }
        selected.is_some_and(|source| {
            self.compact
                .source_offers(index)
                .iter()
                .any(|(group_source, _)| *group_source == source)
        })
    }

    fn group_counts(&self, selected: Option<u32>, index: usize) -> (u64, u64) {
        let entries = self.compact.source_offers(index);
        match selected {
            None => {
                let offers = entries.iter().map(|(_, count)| u64::from(*count)).sum();
                (offers, entries.len() as u64)
            }
            Some(source) => {
                let offers = entries
                    .iter()
                    .find(|(group_source, _)| *group_source == source)
                    .map_or(0, |(_, count)| u64::from(*count));
                (offers, u64::from(offers > 0))
            }
        }
    }
}

pub struct SearchIndexState {
    cache: tokio::sync::Mutex<Option<Arc<SearchIndex>>>,
    searches: tokio::sync::Semaphore,
}

impl Default for SearchIndexState {
    fn default() -> Self {
        Self {
            cache: tokio::sync::Mutex::new(None),
            searches: tokio::sync::Semaphore::new(4),
        }
    }
}

impl SearchIndexState {
    async fn index_for(&self, revision: i64) -> Result<Arc<SearchIndex>, laravel::Error> {
        let mut cache = self.cache.lock().await;
        if let Some(index) = cache.as_ref()
            && index.revision == revision
            && index.normalization_version == search::NORMALIZATION_VERSION
        {
            return Ok(Arc::clone(index));
        }
        let index = Arc::new(build_search_index(revision).await?);
        *cache = Some(Arc::clone(&index));
        Ok(index)
    }
}

struct WorkingGroup {
    best_key: (String, String),
    summary: Option<String>,
    grouped: bool,
    auto_allowed: bool,
    source_offers: BTreeMap<u32, u32>,
    aliases: Vec<String>,
    ids: Vec<String>,
}

async fn build_search_index(revision: i64) -> Result<SearchIndex, laravel::Error> {
    let source_rows = db::query!(
        "SELECT public_key FROM sources WHERE enabled = TRUE AND retired_at IS NULL \
         ORDER BY public_key ASC"
    )
    .select()
    .await?;
    let mut source_index = HashMap::new();
    for (position, row) in source_rows.iter().enumerate() {
        let key: String = row.try_get("public_key")?;
        source_index.insert(key, position as u32);
    }
    let mut source_totals = vec![0_u64; source_rows.len()];
    let mut working: HashMap<String, WorkingGroup> = HashMap::new();
    let mut last_id = 0_u64;
    loop {
        let rows = db::query!(
            "SELECT o.id, o.app_key, o.offer_key, o.display_name, o.summary, o.group_name, \
             o.group_summary, o.canonical_id, o.auto_allowed, o.aliases_json, o.native_id, \
             s.public_key AS source_key \
             FROM offers o JOIN sources s ON s.id = o.source_id \
             WHERE s.enabled = TRUE AND s.retired_at IS NULL \
             AND o.generation = s.active_generation AND o.provider <> 'aur' \
             AND o.id > {last_id} ORDER BY o.id ASC LIMIT 500"
        )
        .select()
        .await?;
        if rows.is_empty() {
            break;
        }
        for row in &rows {
            let id: u64 = row.try_get("id")?;
            last_id = id;
            let app_key: String = row.try_get("app_key")?;
            let offer_key: String = row.try_get("offer_key")?;
            let display_name: String = row.try_get("display_name")?;
            let summary: Option<String> = row.try_get("summary")?;
            let group_name: Option<String> = row.try_get("group_name")?;
            let group_summary: Option<String> = row.try_get("group_summary")?;
            let canonical_id: Option<String> = row.try_get("canonical_id")?;
            let auto_allowed: bool = row.try_get("auto_allowed")?;
            let aliases_json: String = row.try_get("aliases_json")?;
            let native_id: String = row.try_get("native_id")?;
            let source_key: String = row.try_get("source_key")?;
            let Some(&source) = source_index.get(&source_key) else {
                continue;
            };
            source_totals[source as usize] += 1;
            let candidate_name = group_name.unwrap_or(display_name);
            let candidate_summary = group_summary.or(summary);
            let candidate_key = (candidate_name, offer_key);
            if let Some(entry) = working.get_mut(&app_key) {
                if candidate_key < entry.best_key {
                    entry.best_key = candidate_key;
                    entry.summary = candidate_summary;
                }
                entry.grouped |= canonical_id.is_some();
                entry.auto_allowed |= auto_allowed;
                *entry.source_offers.entry(source).or_insert(0) += 1;
                append_aliases(&mut entry.aliases, &aliases_json);
                append_ids(&mut entry.ids, canonical_id.as_deref(), &native_id);
            } else {
                let mut aliases = Vec::new();
                let mut ids = Vec::new();
                append_aliases(&mut aliases, &aliases_json);
                append_ids(&mut ids, canonical_id.as_deref(), &native_id);
                let mut source_offers = BTreeMap::new();
                source_offers.insert(source, 1);
                working.insert(
                    app_key,
                    WorkingGroup {
                        best_key: candidate_key,
                        summary: candidate_summary,
                        grouped: canonical_id.is_some(),
                        auto_allowed,
                        source_offers,
                        aliases,
                        ids,
                    },
                );
            }
        }
        tokio::task::yield_now().await;
    }
    let mut prepared: Vec<PreparedGroup> = working
        .into_iter()
        .map(|(app_key, group)| {
            let mut aliases = group.aliases;
            aliases.sort();
            aliases.dedup();
            let mut ids = group.ids;
            ids.sort();
            ids.dedup();
            PreparedGroup {
                normalized_name: search::normalize(&group.best_key.0),
                app_key,
                display_name: group.best_key.0,
                summary: group.summary,
                aliases,
                ids,
                source_offers: group.source_offers.into_iter().collect(),
                grouped: group.grouped,
                auto_allowed: group.auto_allowed,
            }
        })
        .collect();
    prepared.sort_by(|left, right| {
        left.normalized_name
            .cmp(&right.normalized_name)
            .then_with(|| left.app_key.cmp(&right.app_key))
    });
    let mut builder = search::CompactIndexBuilder::with_capacity(prepared.len());
    for group in prepared {
        builder.push_group(
            &group.app_key,
            &group.display_name,
            group.summary.as_deref(),
            &group.aliases,
            &group.ids,
            &group.source_offers,
            group.grouped,
            group.auto_allowed,
        );
    }
    let compact = builder.finish();
    release_free_memory();
    Ok(SearchIndex {
        revision,
        normalization_version: search::NORMALIZATION_VERSION,
        source_index,
        source_totals,
        compact,
    })
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn release_free_memory() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    // The disposable build maps can leave freed arenas in the desktop heap.
    unsafe {
        malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn release_free_memory() {}

fn append_aliases(aliases: &mut Vec<String>, aliases_json: &str) {
    if aliases.len() >= search::MAX_ALIASES {
        return;
    }
    let Ok(values) = serde_json::from_str::<Vec<String>>(aliases_json) else {
        return;
    };
    for alias in values {
        if aliases.len() == search::MAX_ALIASES {
            break;
        }
        let normalized = search::normalize(&alias);
        if !normalized.is_empty() && !aliases.contains(&normalized) {
            aliases.push(normalized);
        }
    }
}

fn append_ids(ids: &mut Vec<String>, canonical_id: Option<&str>, native_id: &str) {
    for id in [canonical_id, Some(native_id)].into_iter().flatten() {
        let normalized = search::normalize(id);
        if !normalized.is_empty() && !ids.contains(&normalized) {
            ids.push(normalized);
        }
    }
}

pub async fn visible_groups(query: CatalogQuery) -> Result<CatalogPage, laravel::Error> {
    let state = SearchIndexState::default();
    visible_groups_with_state(query, &state).await
}

pub async fn visible_groups_with_state(
    query: CatalogQuery,
    state: &SearchIndexState,
) -> Result<CatalogPage, laravel::Error> {
    ensure_identity_version().await?;
    let revision = current_catalog_revision().await?;
    let index = state.index_for(revision).await?;
    let _permit = state
        .searches
        .acquire()
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    let mut page = query.page.unwrap_or(1).max(1);
    let mut notice = None;
    if let Some(expected) = query.catalog_revision
        && expected != revision
    {
        page = 1;
        notice = Some("The catalog changed; showing page 1.".to_owned());
    }
    let q = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(search::MAX_QUERY_SCALARS).collect::<String>());
    let source_key = query
        .source_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(128).collect::<String>());
    let source_filters = source_filters(&index).await?;
    if let Some(selected) = source_key.as_deref()
        && !source_filters
            .iter()
            .any(|source| source.source_key == selected && source.enabled)
    {
        let message = if source_filters
            .iter()
            .any(|source| source.source_key == selected && source.reason_code.is_some())
        {
            "The selected source is disabled; no applications are shown."
        } else {
            "The selected source is unavailable; no applications are shown."
        };
        notice = Some(match notice {
            Some(existing) => format!("{existing} {message}"),
            None => message.to_owned(),
        });
    }
    let per_page = 30_u64;
    let terms = search::parse_query(q.as_deref().unwrap_or_default());
    let selected_source = source_key
        .as_deref()
        .and_then(|key| index.source_index.get(key).copied());
    let has_source_filter = source_key.is_some();
    let offset = page.saturating_sub(1).saturating_mul(per_page);
    let mut total = 0_u64;
    let mut rows = Vec::with_capacity(per_page as usize);
    if terms.is_empty() {
        for group_index in 0..index.compact.len() {
            if !index.source_matches(selected_source, has_source_filter, group_index) {
                continue;
            }
            if total >= offset && rows.len() < per_page as usize {
                let (offer_count, source_count) = index.group_counts(selected_source, group_index);
                rows.push(group_row(&index, group_index, offer_count, source_count));
            }
            total += 1;
        }
    } else {
        let mut matches = Vec::new();
        for group_index in 0..index.compact.len() {
            if !index.source_matches(selected_source, has_source_filter, group_index) {
                continue;
            }
            if let Some(result) = index.compact.score(group_index, &terms) {
                // Group index is the existing normalized name / app key tie-breaker.
                matches.push((Reverse(result.score), Reverse(result.exact_name), group_index));
            }
        }
        total = matches.len() as u64;
        if offset < total {
            let start = offset as usize;
            let end = start.saturating_add(per_page as usize).min(matches.len());
            if end < matches.len() {
                matches.select_nth_unstable(end);
            }
            let page = &mut matches[..end];
            if start > 0 {
                page.select_nth_unstable(start);
            }
            let page = &mut page[start..];
            page.sort_unstable();
            for &(_, _, group_index) in page.iter() {
                let (offer_count, source_count) = index.group_counts(selected_source, group_index);
                rows.push(group_row(&index, group_index, offer_count, source_count));
            }
        }
    }
    let app_keys: Vec<String> = rows.iter().map(|row| row.app_key.clone()).collect();
    let mut installed = installed_by_app(&app_keys).await?;
    let show_sources = query.show_sources.unwrap_or(false);
    let mut offers = if show_sources {
        offers_by_app(&app_keys, source_key.as_deref()).await?
    } else {
        BTreeMap::new()
    };
    let groups = rows
        .into_iter()
        .map(|row| {
            let installed_rows = installed.remove(&row.app_key).unwrap_or_default();
            let group_offers = offers.remove(&row.app_key);
            CatalogGroup {
                can_auto_install: row.grouped && row.auto_allowed && installed_rows.is_empty(),
                app_key: row.app_key,
                name: row.group_name,
                summary: row.group_summary,
                icon_url: None,
                offer_count: row.offer_count,
                source_count: row.source_count,
                installed: installed_rows,
                offers: group_offers,
            }
        })
        .collect();
    Ok(CatalogPage {
        groups,
        filters: CatalogFilters {
            q,
            source_key,
            show_sources,
        },
        source_filters,
        catalog_revision: revision,
        total,
        page,
        per_page,
        has_next: page.saturating_mul(per_page) < total,
        notice,
    })
}

fn group_row(index: &SearchIndex, group_index: usize, offer_count: u64, source_count: u64) -> GroupRow {
    GroupRow {
        app_key: index.compact.app_key(group_index).to_owned(),
        group_name: index.compact.name(group_index).to_owned(),
        group_summary: index.compact.summary(group_index).map(str::to_owned),
        offer_count,
        source_count,
        grouped: index.compact.grouped(group_index),
        auto_allowed: index.compact.auto_allowed(group_index),
    }
}

pub async fn catalog_revision() -> Result<i64, laravel::Error> {
    current_catalog_revision().await
}

async fn current_catalog_revision() -> Result<i64, laravel::Error> {
    Ok(db::query!("SELECT revision FROM catalog_state WHERE id = 1")
        .select()
        .await?
        .first()
        .and_then(|row| row.try_get("revision").ok())
        .unwrap_or(1))
}

async fn ensure_identity_version() -> Result<(), laravel::Error> {
    let version: i64 = db::query!("SELECT identity_version FROM catalog_state WHERE id = 1")
        .select()
        .await?
        .first()
        .and_then(|row| row.try_get("identity_version").ok())
        .unwrap_or(0);
    if version < crate::services::catalog_identity::REGISTRY_VERSION {
        rebuild_identity().await?;
    }
    Ok(())
}

async fn rebuild_identity() -> Result<(), laravel::Error> {
    let mut last_id = 0_u64;
    let mut changed = 0_u64;
    loop {
        let rows = db::query!(
            "SELECT o.id, o.offer_key, o.app_key, o.provider, o.profile, o.native_id, o.arch, o.channel, \
             o.display_name, o.summary, o.group_registry_version, s.endpoint_key, s.public_key AS source_key \
             FROM offers o JOIN sources s ON s.id = o.source_id WHERE o.id > {last_id} ORDER BY o.id ASC LIMIT 500"
        )
        .select()
        .await?;
        if rows.is_empty() {
            break;
        }
        for row in &rows {
            let id: u64 = row.try_get("id")?;
            last_id = id;
            let current_version: i64 = row.try_get("group_registry_version").unwrap_or(0);
            let identity = crate::services::catalog_identity::classify(
                &row.try_get::<String>("endpoint_key")?,
                &row.try_get::<String>("source_key")?,
                &row.try_get::<String>("provider")?,
                &row.try_get::<String>("profile")?,
                &row.try_get::<String>("native_id")?,
                &row.try_get::<String>("arch")?,
                &row.try_get::<String>("channel")?,
                &row.try_get::<String>("display_name")?,
                row.try_get::<Option<String>>("summary")?.as_deref(),
            );
            let current_app_key: String = row.try_get("app_key")?;
            if current_version == identity.registry_version && current_app_key == identity.app_key {
                continue;
            }
            let app_key = identity.app_key;
            let group_name = Some(identity.group_name);
            let group_summary = identity.group_summary;
            let canonical_id = identity.canonical_id;
            let edition = identity.edition;
            let release_line = identity.release_line;
            let auto_allowed = identity.auto_allowed;
            let registry_version = identity.registry_version;
            db::query!(
                "UPDATE offers SET app_key = {app_key}, group_name = {group_name}, group_summary = {group_summary}, \
                 canonical_id = {canonical_id}, edition = {edition}, release_line = {release_line}, \
                 auto_allowed = {auto_allowed}, group_registry_version = {registry_version} WHERE id = {id}"
            )
            .update()
            .await?;
            changed += 1;
        }
    }
    let version = crate::services::catalog_identity::REGISTRY_VERSION;
    if changed > 0 {
        db::query!(
            "UPDATE catalog_state SET identity_version = {version}, revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1"
        )
        .update()
        .await?;
    } else {
        db::query!("UPDATE catalog_state SET identity_version = {version} WHERE id = 1")
            .update()
            .await?;
    }
    Ok(())
}

async fn installed_by_app(
    app_keys: &[String],
) -> Result<std::collections::BTreeMap<String, Vec<InstalledRef>>, laravel::Error> {
    let mut map = std::collections::BTreeMap::new();
    if app_keys.is_empty() {
        return Ok(map);
    }
    let rows = Installation::query()
        .filter(Installation::state.eq("installed"))
        .filter(Installation::app_key.is_in(app_keys.to_vec()))
        .get()
        .await?;
    for row in rows {
        map.entry(row.app_key).or_insert_with(Vec::new).push(InstalledRef {
            installation_key: row.public_key,
            version: row.version,
            provider: row.provider,
            revision: row.revision,
        });
    }
    Ok(map)
}

async fn offers_by_app(
    app_keys: &[String],
    source_key: Option<&str>,
) -> Result<std::collections::BTreeMap<String, Vec<CatalogOffer>>, laravel::Error> {
    let mut map = std::collections::BTreeMap::new();
    if app_keys.is_empty() {
        return Ok(map);
    }
    let sources = Source::query()
        .filter(Source::retired_at.is_null())
        .get()
        .await?
        .into_iter()
        .map(|source| (source.id, source))
        .collect::<std::collections::HashMap<_, _>>();
    let rows = Offer::query()
        .filter(Offer::app_key.is_in(app_keys.to_vec()))
        .order_by(Offer::source_id.asc())
        .order_by(Offer::version.asc())
        .order_by(Offer::offer_key.asc())
        .get()
        .await?;
    for offer in rows {
        let Some(source) = sources.get(&offer.source_id) else {
            continue;
        };
        if !source.enabled || source.active_generation.as_deref() != Some(offer.generation.as_str()) {
            continue;
        }
        if let Some(filter) = source_key
            && filter != source.public_key
        {
            continue;
        }
        let metadata: Value = serde_json::from_str(&offer.metadata_json).unwrap_or_default();
        let trust = metadata
            .get("trust")
            .and_then(|value| value.as_str())
            .unwrap_or(source.trust.as_str())
            .to_owned();
        map.entry(offer.app_key.clone())
            .or_insert_with(Vec::new)
            .push(CatalogOffer {
                offer_key: offer.offer_key,
                generation: offer.generation,
                source_key: source.public_key.clone(),
                source_revision: source.revision,
                source_label: source.label.clone(),
                provider: offer.provider,
                profile: offer.profile,
                version: offer.version,
                arch: offer.arch,
                channel: offer.channel,
                download_bytes: offer.download_bytes,
                trust,
                can_install: true,
                reason_code: None,
            });
    }
    for offers in map.values_mut() {
        offers.sort_by(|left, right| {
            left.source_label
                .cmp(&right.source_label)
                .then_with(|| left.version.cmp(&right.version))
                .then_with(|| left.offer_key.cmp(&right.offer_key))
        });
    }
    Ok(map)
}

async fn source_filters(index: &SearchIndex) -> Result<Vec<SourceFilter>, laravel::Error> {
    let rows = db::query!(
        "SELECT public_key AS source_key, label, kind, profile, enabled \
         FROM sources WHERE retired_at IS NULL ORDER BY label ASC, public_key ASC"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            let source_key: String = row.try_get("source_key")?;
            let enabled: bool = row.try_get("enabled")?;
            let offer_count = if enabled {
                index
                    .source_index
                    .get(&source_key)
                    .and_then(|position| index.source_totals.get(*position as usize))
                    .copied()
                    .unwrap_or(0)
            } else {
                0
            };
            Ok(SourceFilter {
                source_key,
                label: row.try_get("label")?,
                kind: row.try_get("kind")?,
                profile: row.try_get("profile")?,
                enabled,
                reason_code: if enabled {
                    None
                } else {
                    Some("source_disabled".to_owned())
                },
                offer_count,
            })
        })
        .collect()
}

pub async fn visible_offers(page: u64, per_page: u64) -> Result<Vec<OfferRow>, laravel::Error> {
    let offset = (page.saturating_sub(1)) * per_page;
    let rows = db::query!(
        "SELECT o.offer_key, o.app_key, o.display_name, o.summary, o.provider, o.version, o.arch, o.channel, \
         o.generation, o.download_bytes, s.public_key AS source_key, s.label AS source_label, s.revision AS source_revision \
         FROM offers o JOIN sources s ON s.id = o.source_id \
         WHERE s.enabled = TRUE AND s.retired_at IS NULL AND o.generation = s.active_generation \
         AND o.provider <> 'aur' \
         ORDER BY o.display_name ASC, o.offer_key ASC LIMIT {per_page} OFFSET {offset}"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            Ok(OfferRow {
                offer_key: row.try_get("offer_key")?,
                app_key: row.try_get("app_key")?,
                name: row.try_get("display_name")?,
                summary: row.try_get("summary")?,
                provider: row.try_get("provider")?,
                version: row.try_get("version")?,
                arch: row.try_get("arch")?,
                channel: row.try_get("channel")?,
                source_key: row.try_get("source_key")?,
                source_label: row.try_get("source_label")?,
                source_revision: row.try_get("source_revision")?,
                generation: row.try_get("generation")?,
                download_bytes: row.try_get("download_bytes")?,
                icon_url: None,
            })
        })
        .collect()
}

pub async fn visible_offer(offer_key: &str, generation: &str) -> Result<Option<OfferRow>, laravel::Error> {
    let rows = db::query!(
        "SELECT o.offer_key, o.app_key, o.display_name, o.summary, o.provider, o.version, o.arch, o.channel, \
         o.generation, o.download_bytes, s.public_key AS source_key, s.label AS source_label, s.revision AS source_revision \
         FROM offers o JOIN sources s ON s.id = o.source_id \
         WHERE o.offer_key = {offer_key} AND o.generation = {generation} AND s.enabled = TRUE AND s.retired_at IS NULL \
         AND o.generation = s.active_generation LIMIT 1"
    )
    .select()
    .await?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    Ok(Some(OfferRow {
        offer_key: row.try_get("offer_key")?,
        app_key: row.try_get("app_key")?,
        name: row.try_get("display_name")?,
        summary: row.try_get("summary")?,
        provider: row.try_get("provider")?,
        version: row.try_get("version")?,
        arch: row.try_get("arch")?,
        channel: row.try_get("channel")?,
        source_key: row.try_get("source_key")?,
        source_label: row.try_get("source_label")?,
        source_revision: row.try_get("source_revision")?,
        generation: row.try_get("generation")?,
        download_bytes: row.try_get("download_bytes")?,
        icon_url: None,
    }))
}

async fn load_source(source_key: &str) -> Result<Source, SourceFailure> {
    Source::query()
        .filter(Source::public_key.eq(source_key))
        .first()
        .await
        .map_err(|error| SourceFailure::new("database", error.to_string()))?
        .ok_or_else(|| SourceFailure::new("unknown_source", "the source does not exist"))
}

async fn record_error(source_key: &str, code: &str) {
    let code = code.to_owned();
    let _ = db::query!(
        "UPDATE sources SET last_attempt_at = CURRENT_TIMESTAMP, last_error_code = {code}, updated_at = CURRENT_TIMESTAMP \
         WHERE public_key = {source_key}"
    )
    .update()
    .await;
}

async fn delete_generation(source_id: u64, generation: &str) -> Result<(), laravel::Error> {
    db::query!("DELETE FROM offers WHERE source_id = {source_id} AND generation = {generation}")
        .update()
        .await?;
    Ok(())
}

fn validated_state(verification_json: &str) -> Option<(u64, String)> {
    let value: Value = serde_json::from_str(verification_json).ok()?;
    Some((
        value.get("validated_sequence")?.as_u64()?,
        value.get("validated_digest")?.as_str()?.to_owned(),
    ))
}

fn with_validated_state(verification_json: &str, verified: &sources::VerifiedIndex) -> String {
    let mut value: Value = serde_json::from_str(verification_json).unwrap_or_default();
    value["validated_sequence"] = json!(verified.sequence);
    value["validated_digest"] = json!(verified.payload_digest);
    value["validated_at"] = json!(laravel::now().to_string());
    value["expires_at"] = json!(verified.expires_at.to_string());
    value["entry_count"] = json!(verified.entry_count);
    value.to_string()
}

fn tuple_hash(fields: &[&str]) -> String {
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
