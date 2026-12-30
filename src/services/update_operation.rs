//! One update of one installed copy: plan, review, apply, observe and recover.
//!
//! The provider only changes its own app. This file owns the installation row,
//! the receipt and the journal, so every provider recovers in the same way.

use laravel::db;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::models::{Installation, InstallationUpdate, Operation, Source};
use crate::services::library::{
    AppLock, DesktopPaths, LibraryError, Locator, Receipt, ReceiptExport, app_lock, parse_receipt, read_receipt_in,
    receipt_bytes, receipt_digest, replace_receipt_in, sha256_hex,
};
use crate::services::operations::{
    self, Failure, Intent, OperationError, OperationProvider, Plan, STATE_APPLYING, STATE_CANCELLED, STATE_FAILED,
    STATE_NEEDS_REPAIR, STATE_PUBLISHING, STATE_RECONCILING, STATE_SUCCEEDED, STATE_VERIFYING,
};
use crate::services::updates;

/// What a provider needs to plan an update. It must not change anything.
pub struct UpdateRequest {
    pub operation_key: String,
    pub installation: Installation,
    pub receipt: Receipt,
    pub candidate: InstallationUpdate,
}

/// What the provider adds to the review.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateDetails {
    pub permission_changes: Vec<String>,
    pub dependency_changes: Vec<String>,
    pub download_bytes: Option<u64>,
    pub disk_bytes: Option<u64>,
    pub required_acknowledgements: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePlan {
    pub installation_key: String,
    pub operation_key: String,
    pub revision: i64,
    pub receipt_digest: String,
    pub candidate_digest: String,
    pub display_name: String,
    pub provider: String,
    pub profile: String,
    pub source_label: String,
    pub source_revision: Option<i64>,
    pub offer_key: Option<String>,
    pub current_version: String,
    pub candidate_version: String,
    pub current_pin: String,
    pub candidate_pin: String,
    pub retained_data_label: String,
    pub details: UpdateDetails,
    pub effects: Vec<String>,
    pub warnings: Vec<String>,
}

/// The facts of the new version, read back from the provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatedCopy {
    pub locator: Locator,
    pub inventory_digest: Option<String>,
    pub exports: Vec<ReceiptExport>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateObservation {
    /// The old version is installed and no change is still running.
    Old,
    /// Exactly the reviewed version is installed.
    New(UpdatedCopy),
    /// The provider answered, and it is neither: another version, another app or nothing.
    Changed(&'static str),
    /// The provider did not answer, or a change may still be running.
    Unavailable(&'static str),
}

/// The last step known to be complete. Written before the next one starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Step {
    /// The row is `updating`. Nothing else changed.
    Marked,
    /// The new version is prepared privately.
    Prepared,
    /// The provider may have changed the app.
    Effect,
    /// The row and the receipt describe the new version.
    Committed,
}

impl Step {
    fn event(self) -> &'static str {
        match self {
            Self::Marked => "update_marked",
            Self::Prepared => "update_prepared",
            Self::Effect => "update_effect_started",
            Self::Committed => "update_committed",
        }
    }
}

/// Build the review. Changes nothing.
pub(crate) async fn plan<P: OperationProvider>(
    operation_key: &str,
    intent: &Intent,
    provider: &P,
) -> Result<UpdatePlan, (String, String)> {
    let refuse = |code: &str, message: &str| (code.to_owned(), message.to_owned());
    let database = |error: laravel::Error| ("database".to_owned(), error.to_string());
    let key = intent.installation_key.as_deref().unwrap_or_default();
    let installation = Installation::query()
        .filter(Installation::public_key.eq(key))
        .first()
        .await
        .map_err(database)?
        .ok_or_else(|| refuse("unknown_installation", "the installation does not exist"))?;
    if installation.state == "updating" {
        return Err(refuse("busy", "this app is already being updated"));
    }
    if installation.state != "installed" {
        return Err(refuse("not_installed", "check this app before updating it"));
    }
    if Some(installation.revision) != intent.expected_revision {
        return Err(refuse("changed", "the installation changed; reload it"));
    }
    let receipt = stored_receipt(&installation).map_err(|code| refuse(code, "the installation receipt is damaged"))?;
    let candidate = current_candidate(&installation, intent.candidate_digest.as_deref())
        .await
        .map_err(|error| ("database".to_owned(), error.to_string()))?
        .ok_or_else(|| refuse("candidate_changed", "check for updates again before updating"))?;
    let (Some(candidate_version), Some(candidate_pin), Some(candidate_digest)) = (
        candidate.candidate_version.clone(),
        candidate.artifact_pin.clone(),
        candidate.decision_digest.clone(),
    ) else {
        return Err(refuse("candidate_changed", "check for updates again before updating"));
    };
    let request = UpdateRequest {
        operation_key: operation_key.to_owned(),
        installation,
        receipt,
        candidate,
    };
    let details = provider.plan_update(&request).await.map_err(|failure| match failure {
        Failure::Known(code) | Failure::Unknown(code) => (code.clone(), code),
    })?;
    let UpdateRequest {
        installation,
        receipt,
        candidate,
        ..
    } = request;
    Ok(UpdatePlan {
        effects: vec![
            format!(
                "Replace version {} with {candidate_version} in this copy only",
                installation.version
            ),
            "Keep the app's data and its menu entry".to_owned(),
        ],
        warnings: details.warnings.clone(),
        installation_key: installation.public_key,
        operation_key: operation_key.to_owned(),
        revision: installation.revision,
        receipt_digest: installation.receipt_digest.unwrap_or_default(),
        candidate_digest,
        display_name: installation.display_name,
        provider: installation.provider,
        profile: installation.profile,
        source_label: receipt.origin.label,
        source_revision: candidate.source_revision,
        offer_key: candidate.offer_key,
        current_version: installation.version,
        candidate_version,
        current_pin: installation.artifact_pin,
        candidate_pin,
        retained_data_label: "App data is kept".to_owned(),
        details,
    })
}

pub(crate) async fn apply<P: OperationProvider>(
    operation: &Operation,
    plan: &Plan,
    provider: &P,
) -> Result<(), OperationError> {
    let update = update_plan(plan)?;
    let Some(paths) = provider.workspace().map(DesktopPaths::from_data_dir) else {
        return fail(operation, "provider_unavailable").await;
    };
    let _lock = match lock(&paths, update) {
        Ok(lock) => lock,
        Err(code) => return fail(operation, code).await,
    };
    let run = Run {
        operation,
        update,
        provider,
        paths: &paths,
    };
    if operation
        .expires_at
        .is_none_or(|expires| expires <= laravel::now().timestamp())
    {
        return fail(operation, "plan_expired").await;
    }
    let installation = run.row().await?;
    let unchanged = installation.as_ref().is_some_and(|row| {
        row.state == "installed"
            && row.revision == update.revision
            && row.receipt_digest.as_deref() == Some(update.receipt_digest.as_str())
    });
    let (Some(installation), true) = (
        installation,
        unchanged && run.receipt_on_disk_is(&update.receipt_digest),
    ) else {
        return fail(operation, "changed").await;
    };
    if current_candidate(&installation, Some(&update.candidate_digest))
        .await?
        .is_none()
    {
        return fail(operation, "candidate_changed").await;
    }
    if !run.mark(&installation).await? {
        return fail(operation, "changed").await;
    }

    if let Err(failure) = provider.prepare_update(update).await {
        return run.undo(STATE_FAILED, Some(code_of(&failure))).await;
    }
    run.step(Step::Prepared, json!({})).await?;
    if operations::load(&operation.public_key).await?.cancel_requested {
        return run.undo(STATE_CANCELLED, None).await;
    }
    // Look again right before the change: another tool may have been faster.
    let still_ours = run.receipt_on_disk_is(&update.receipt_digest);
    match provider.observe_update(update).await {
        UpdateObservation::Old if still_ours => {}
        UpdateObservation::Unavailable(code) => return run.undo(STATE_FAILED, Some(code)).await,
        _ => return run.undo(STATE_FAILED, Some("changed")).await,
    }
    if current_candidate(&installation, Some(&update.candidate_digest))
        .await?
        .is_none()
    {
        return run.undo(STATE_FAILED, Some("candidate_changed")).await;
    }

    run.step(Step::Effect, json!({})).await?;
    let reported = match provider.apply_update(update).await {
        Ok(()) => "update_had_no_effect".to_owned(),
        Err(Failure::Known(code)) => code,
        Err(Failure::Unknown(reason)) => return run.needs_repair("provider_uncertain", &reason).await,
    };
    run.settle(&reported).await
}

/// Finish or undo an interrupted update from what is installed now.
/// Never starts the provider's change again.
pub(crate) async fn reconcile<P: OperationProvider>(
    operation: &Operation,
    plan: &Plan,
    provider: &P,
) -> Result<(), OperationError> {
    let update = update_plan(plan)?;
    let Some(paths) = provider.workspace().map(DesktopPaths::from_data_dir) else {
        return repair(operation, "reconcile_unresolved", "provider_unavailable").await;
    };
    let _lock = match lock(&paths, update) {
        Ok(lock) => lock,
        Err(code) => return repair(operation, "reconcile_unresolved", code).await,
    };
    let run = Run {
        operation,
        update,
        provider,
        paths: &paths,
    };
    // Something else, such as a restored backup, already took the row back.
    if !run.row().await?.is_some_and(|row| row.state == "updating") {
        return fail(operation, "interrupted_update").await;
    }
    match recorded_step(operation) {
        None | Some(Step::Marked | Step::Prepared) => run.undo(STATE_FAILED, Some("interrupted_update")).await,
        Some(Step::Effect) => run.settle("interrupted_update").await,
        Some(Step::Committed) => match provider.observe_update(update).await {
            UpdateObservation::New(_) => run.finish().await,
            UpdateObservation::Unavailable(code) => run.needs_repair("reconcile_unresolved", code).await,
            UpdateObservation::Changed(code) => run.release(code).await,
            UpdateObservation::Old => run.release("changed_outside").await,
        },
    }
}

struct Run<'a, P> {
    operation: &'a Operation,
    update: &'a UpdatePlan,
    provider: &'a P,
    paths: &'a DesktopPaths,
}

impl<P: OperationProvider> Run<'_, P> {
    /// Decide from what is installed after the provider's change.
    async fn settle(&self, reported: &str) -> Result<(), OperationError> {
        match self.provider.observe_update(self.update).await {
            UpdateObservation::New(copy) => {
                self.advance(STATE_APPLYING, STATE_VERIFYING, "provider_returned")
                    .await?;
                self.advance(STATE_VERIFYING, STATE_PUBLISHING, "verified").await?;
                match self.commit(&copy).await {
                    Ok(()) => self.finish().await,
                    Err(reason) => self.needs_repair("publication_failed", &reason).await,
                }
            }
            UpdateObservation::Old => self.undo(STATE_FAILED, Some(reported)).await,
            UpdateObservation::Changed(code) => {
                if let Err(failure) = self.provider.discard_update(self.update).await {
                    return self.needs_repair("discard_failed", code_of(&failure)).await;
                }
                self.release(code).await
            }
            UpdateObservation::Unavailable(code) => self.needs_repair("observation_unavailable", code).await,
        }
    }

    async fn mark(&self, installation: &Installation) -> Result<bool, OperationError> {
        let key = &self.update.installation_key;
        let revision = self.update.revision;
        let before = installation.receipt_json.clone();
        Ok(db::transaction(async |_| {
            let updated = db::query!(
                "UPDATE installations SET state = 'updating', revision = revision + 1, updated_at = CURRENT_TIMESTAMP
                 WHERE public_key = {key} AND state = 'installed' AND revision = {revision}"
            )
            .update()
            .await?;
            if updated > 0 {
                self.step(Step::Marked, json!({ "beforeReceipt": before })).await?;
            }
            Ok::<bool, laravel::Error>(updated > 0)
        })
        .await?)
    }

    /// Write the receipt file first and the row second. The old receipt stays
    /// in the row until then, so a stop between the two can go either way.
    async fn commit(&self, copy: &UpdatedCopy) -> Result<(), String> {
        let row = self
            .row()
            .await
            .map_err(|error| error.to_string())?
            .ok_or("unknown_installation")?;
        let mut receipt = stored_receipt(&row)?;
        receipt.generation += 1;
        receipt.identity.version.clone_from(&self.update.candidate_version);
        receipt.artifact_pin.clone_from(&self.update.candidate_pin);
        receipt.locator = copy.locator.clone();
        receipt.inventory_digest.clone_from(&copy.inventory_digest);
        receipt.exports.clone_from(&copy.exports);
        let bytes = receipt_bytes(&receipt).map_err(|error| error.to_string())?;
        let digest = sha256_hex(&bytes);
        if !self.receipt_on_disk_is(&digest) {
            replace_receipt_in(&self.paths.app_dir(&row.public_key), &receipt).map_err(|error| error.to_string())?;
        }
        let receipt_json = String::from_utf8(bytes).map_err(|error| error.to_string())?;
        let locator_json = serde_json::to_string(&receipt.locator).map_err(|error| error.to_string())?;
        let key = &row.public_key;
        let version = &self.update.candidate_version;
        let pin = &self.update.candidate_pin;
        let source_revision = self.update.source_revision.or(row.source_revision);
        let binding = updates::binding_after_update(&row, self.update);
        db::transaction(async |_| {
            let updated = db::query!(
                "UPDATE installations SET version = {version}, artifact_pin = {pin}, locator_json = {locator_json},
                 receipt_json = {receipt_json}, receipt_digest = {digest}, update_binding_json = {binding},
                 source_revision = {source_revision}, revision = revision + 1, updated_at = CURRENT_TIMESTAMP
                 WHERE public_key = {key} AND state = 'updating'"
            )
            .update()
            .await?;
            if updated == 0 {
                return Err(laravel::Error::msg("the installation is no longer being updated"));
            }
            self.step(Step::Committed, json!({})).await?;
            Ok(())
        })
        .await
        .map_err(|error| error.to_string())
    }

    /// Clean up the old version, then open the app for use again.
    async fn finish(&self) -> Result<(), OperationError> {
        if let Err(failure) = self.provider.retire_update(self.update).await {
            return self.needs_repair("cleanup_failed", code_of(&failure)).await;
        }
        let key = &self.update.installation_key;
        db::transaction(async |_| {
            db::query!(
                "UPDATE installations SET state = 'installed', problem_code = NULL, revision = revision + 1,
                 last_observed_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP
                 WHERE public_key = {key} AND state = 'updating'"
            )
            .update()
            .await?;
            db::query!("DELETE FROM installation_updates WHERE installation_key = {key}")
                .delete()
                .await?;
            self.end(STATE_SUCCEEDED, None, Some(1000)).await
        })
        .await?;
        Ok(())
    }

    /// Nothing changed: drop the prepared version and open the old one again.
    async fn undo(&self, state: &str, code: Option<&str>) -> Result<(), OperationError> {
        if let Err(failure) = self.provider.discard_update(self.update).await {
            return self.needs_repair("discard_failed", code_of(&failure)).await;
        }
        self.reopen("installed", None, state, code).await
    }

    /// Something else is installed now. Check on the Installed page takes over.
    async fn release(&self, problem: &str) -> Result<(), OperationError> {
        self.reopen(
            "needs_repair",
            Some(problem),
            STATE_FAILED,
            Some("changed_during_update"),
        )
        .await
    }

    async fn reopen(
        &self,
        row_state: &str,
        problem: Option<&str>,
        state: &str,
        code: Option<&str>,
    ) -> Result<(), OperationError> {
        if let Some(row) = self.row().await?
            && let Ok(receipt) = stored_receipt(&row)
            && !self.receipt_on_disk_is(row.receipt_digest.as_deref().unwrap_or_default())
            && let Err(error) = replace_receipt_in(&self.paths.app_dir(&row.public_key), &receipt)
        {
            return self.needs_repair("restore_failed", &error.to_string()).await;
        }
        let key = &self.update.installation_key;
        db::transaction(async |_| {
            db::query!(
                "UPDATE installations SET state = {row_state}, problem_code = {problem}, revision = revision + 1,
                 updated_at = CURRENT_TIMESTAMP WHERE public_key = {key} AND state = 'updating'"
            )
            .update()
            .await?;
            self.end(state, code, None).await
        })
        .await?;
        Ok(())
    }

    async fn end(&self, state: &str, code: Option<&str>, progress: Option<i64>) -> laravel::Result<()> {
        let operation = operations::load(&self.operation.public_key).await.map_err(database)?;
        let checkpoint = json!({ "failure": code });
        operations::finish_now(&operation, state, code, progress, &checkpoint).await
    }

    async fn row(&self) -> Result<Option<Installation>, OperationError> {
        Ok(Installation::query()
            .filter(Installation::public_key.eq(&self.update.installation_key))
            .first()
            .await?)
    }

    fn receipt_on_disk_is(&self, digest: &str) -> bool {
        read_receipt_in(&self.paths.app_dir(&self.update.installation_key))
            .is_ok_and(|(bytes, _)| sha256_hex(&bytes) == digest)
    }

    /// Record a completed step. `extra` is kept for the whole operation.
    async fn step(&self, step: Step, extra: Value) -> laravel::Result<()> {
        let operation = operations::load(&self.operation.public_key).await.map_err(database)?;
        let mut checkpoint = checkpoint_of(&operation);
        if let (Value::Object(kept), Value::Object(extra)) = (&mut checkpoint, extra) {
            kept.extend(extra);
        }
        checkpoint["updateStep"] = json!(step);
        let checkpoint = checkpoint.to_string();
        let key = &operation.public_key;
        db::query!(
            "UPDATE operations SET checkpoint_json = {checkpoint}, updated_at = CURRENT_TIMESTAMP WHERE public_key = {key}"
        )
        .update()
        .await?;
        operations::append_event(
            operation.id,
            step.event(),
            &operation.state,
            operation.phase.as_deref(),
            json!({}),
        )
        .await
        .map_err(database)
    }

    /// Move on even when the user pressed Cancel meanwhile, which changes the revision.
    /// While reconciling, the operation keeps that state until it ends.
    async fn advance(&self, from: &str, to: &str, event: &str) -> Result<(), OperationError> {
        for _ in 0..5 {
            let operation = operations::load(&self.operation.public_key).await?;
            if operation.state == STATE_RECONCILING
                || operations::transition(&operation, from, to, Some("publish"), event, json!({})).await?
            {
                return Ok(());
            }
        }
        Err(OperationError::Conflict("the operation changed".to_owned()))
    }

    async fn needs_repair(&self, event: &str, reason: &str) -> Result<(), OperationError> {
        repair(self.operation, event, reason).await
    }
}

/// The candidate of the latest check, only while it is fresh and unchanged.
async fn current_candidate(
    installation: &Installation,
    digest: Option<&str>,
) -> Result<Option<InstallationUpdate>, laravel::Error> {
    let Some(row) = InstallationUpdate::query()
        .filter(InstallationUpdate::installation_key.eq(&installation.public_key))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let source = match row.source_key.as_deref() {
        Some(key) => Source::query().filter(Source::public_key.eq(key)).first().await?,
        None => None,
    };
    let view = updates::view_for(installation, Some(&row), source.as_ref());
    let usable = digest.is_some()
        && row.decision_digest.as_deref() == digest
        && view.status == updates::STATUS_AVAILABLE
        && view.freshness == updates::FRESHNESS_FRESH;
    Ok(usable.then_some(row))
}

fn stored_receipt(installation: &Installation) -> Result<Receipt, &'static str> {
    let stored = installation.receipt_json.as_deref().ok_or("invalid_receipt")?;
    let receipt = parse_receipt(stored.as_bytes()).map_err(|_| "invalid_receipt")?;
    let digest = receipt_digest(&receipt).map_err(|_| "invalid_receipt")?;
    if receipt.installation_key != installation.public_key || installation.receipt_digest.as_ref() != Some(&digest) {
        return Err("invalid_receipt");
    }
    Ok(receipt)
}

fn lock(paths: &DesktopPaths, update: &UpdatePlan) -> Result<AppLock, &'static str> {
    app_lock(paths, &update.installation_key, true, false).map_err(|error| match error {
        LibraryError::InUse => "in_use",
        _ => "lock_failed",
    })
}

fn update_plan(plan: &Plan) -> Result<&UpdatePlan, OperationError> {
    plan.update
        .as_ref()
        .ok_or_else(|| OperationError::Invalid("the update plan is missing".to_owned()))
}

fn checkpoint_of(operation: &Operation) -> Value {
    operation
        .checkpoint_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Value>(json).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn recorded_step(operation: &Operation) -> Option<Step> {
    serde_json::from_value(checkpoint_of(operation)["updateStep"].clone()).ok()
}

fn code_of(failure: &Failure) -> &str {
    match failure {
        Failure::Known(code) | Failure::Unknown(code) => code,
    }
}

fn database(error: OperationError) -> laravel::Error {
    laravel::Error::msg(error.to_string())
}

async fn fail(operation: &Operation, code: &str) -> Result<(), OperationError> {
    operations::finish(operation, STATE_FAILED, Some(code), None, json!({ "failure": code })).await
}

async fn repair(operation: &Operation, event: &str, reason: &str) -> Result<(), OperationError> {
    for _ in 0..5 {
        let current = operations::load(&operation.public_key).await?;
        let from = current.state.clone();
        if operations::transition(
            &current,
            &from,
            STATE_NEEDS_REPAIR,
            Some("reconcile"),
            event,
            json!({ "reason": reason }),
        )
        .await?
        {
            return Ok(());
        }
    }
    Err(OperationError::Conflict("the operation changed".to_owned()))
}
