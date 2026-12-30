//! Writes a refreshed source as one hidden generation, then swaps it in.

use laravel::db;
use laravel::time::Timestamp;

use crate::models::Source;
use crate::services::catalog::{CatalogSyncPlan, delete_generation, record_error};
use crate::services::library::generate_key;
use crate::services::operations::Failure;

/// SQLite binds at most 32,766 values per statement; a row has 26.
const ROWS_PER_INSERT: usize = 500;

pub(super) struct NewOffer {
    pub source_id: u64,
    pub generation: String,
    pub offer_key: String,
    pub app_key: String,
    pub provider: String,
    pub profile: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub display_name: String,
    pub summary: Option<String>,
    pub group_name: Option<String>,
    pub group_summary: Option<String>,
    pub canonical_id: Option<String>,
    pub edition: Option<String>,
    pub release_line: Option<String>,
    pub auto_allowed: bool,
    pub group_registry_version: i64,
    pub aliases_json: String,
    pub icon_digest: Option<String>,
    pub artifact_pin: String,
    pub download_bytes: Option<u64>,
    pub installed_bytes: Option<u64>,
    pub metadata_json: String,
    pub created_at: Timestamp,
}

pub(super) struct Publication<'a> {
    plan: &'a CatalogSyncPlan,
    source_id: u64,
    pub(super) generation: String,
    pending: Vec<NewOffer>,
}

impl<'a> Publication<'a> {
    pub(super) fn new(source: &Source, plan: &'a CatalogSyncPlan) -> Self {
        Self {
            plan,
            source_id: source.id,
            generation: generate_key(),
            pending: Vec::with_capacity(ROWS_PER_INSERT),
        }
    }

    pub(super) async fn push(&mut self, offer: NewOffer) -> Result<(), Failure> {
        self.pending.push(offer);
        if self.pending.len() == ROWS_PER_INSERT {
            self.flush().await?;
        }
        Ok(())
    }

    async fn flush(&mut self) -> Result<(), Failure> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let rows = std::mem::replace(&mut self.pending, Vec::with_capacity(ROWS_PER_INSERT));
        let inserted = db::query!(
            "INSERT INTO offers (source_id, generation, offer_key, app_key, provider, profile, native_id, version, arch, channel, display_name, summary, group_name, group_summary, canonical_id, edition, release_line, auto_allowed, group_registry_version, aliases_json, icon_digest, artifact_pin, download_bytes, installed_bytes, metadata_json, created_at) VALUES {...rows(source_id, generation, offer_key, app_key, provider, profile, native_id, version, arch, channel, display_name, summary, group_name, group_summary, canonical_id, edition, release_line, auto_allowed, group_registry_version, aliases_json, icon_digest, artifact_pin, download_bytes, installed_bytes, metadata_json, created_at)}"
        )
        .insert()
        .await;
        if let Err(error) = inserted {
            self.abandon("offer_insert_failed").await;
            return Err(database(&error));
        }
        Ok(())
    }

    /// Make the new generation visible. `verification_json` also records the
    /// validated sequence of a signed index.
    pub(super) async fn publish(mut self, verification_json: Option<String>) -> Result<(), Failure> {
        self.flush().await?;
        let source_id = self.source_id;
        let source_key = self.plan.source_key.clone();
        let revision = self.plan.source_revision;
        let generation = self.generation.clone();
        let swapped = db::transaction(async |_| {
            let updated = db::query!(
                "UPDATE sources SET active_generation = {generation}, last_attempt_at = CURRENT_TIMESTAMP, \
                 last_success_at = CURRENT_TIMESTAMP, last_error_code = NULL, \
                 verification_json = COALESCE({verification_json}, verification_json), updated_at = CURRENT_TIMESTAMP \
                 WHERE public_key = {source_key} AND revision = {revision} AND enabled = TRUE AND retired_at IS NULL"
            )
            .update()
            .await?;
            if updated > 0 {
                db::query!(
                    "UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1"
                )
                .update()
                .await?;
                db::query!("DELETE FROM offers WHERE source_id = {source_id} AND generation <> {generation}")
                    .update()
                    .await?;
            }
            Ok::<u64, laravel::Error>(updated)
        })
        .await
        .map_err(|error| database(&error))?;
        if swapped == 0 {
            self.abandon("stale").await;
            return Err(Failure::Known("stale".to_owned()));
        }
        Ok(())
    }

    async fn abandon(&self, code: &str) {
        let _ = delete_generation(self.source_id, &self.generation).await;
        record_error(&self.plan.source_key, code).await;
    }
}

fn database(error: &laravel::Error) -> Failure {
    Failure::Known(format!("database:{error}"))
}
