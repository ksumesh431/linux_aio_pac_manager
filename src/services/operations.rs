use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use laravel::container::Inject;
use laravel::db;
use laravel::model::create;
use laravel::prelude::*;
use laravel::task;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::models::Operation;
use crate::services::library::{DesktopPaths, generate_key, require_public_key, sha256_hex};
use crate::services::update_operation::{self, UpdateDetails, UpdateObservation, UpdatePlan, UpdateRequest};

pub const KIND_INSTALL: &str = "install";
pub const KIND_REMOVE: &str = "remove";
pub const KIND_CHECK: &str = "check";
pub const KIND_SOURCE_CHANGE: &str = "source_change";
pub const KIND_DIRECTORY_SYNC: &str = "directory_sync";
pub const KIND_CATALOG_SYNC: &str = "catalog_sync";
pub const KIND_UPDATE_CHECK: &str = "update_check";
pub const KIND_UPDATE: &str = "update";

pub const STATE_QUEUED_PLAN: &str = "queued_plan";
pub const STATE_PLANNING: &str = "planning";
pub const STATE_AWAITING_CHOICE: &str = "awaiting_choice";
pub const STATE_AWAITING_REVIEW: &str = "awaiting_review";
pub const STATE_QUEUED_APPLY: &str = "queued_apply";
pub const STATE_APPLYING: &str = "applying";
pub const STATE_VERIFYING: &str = "verifying";
pub const STATE_PUBLISHING: &str = "publishing";
pub const STATE_NEEDS_REPAIR: &str = "needs_repair";
pub const STATE_QUEUED_RECONCILE: &str = "queued_reconcile";
pub const STATE_RECONCILING: &str = "reconciling";
pub const STATE_SUCCEEDED: &str = "succeeded";
pub const STATE_FAILED: &str = "failed";
pub const STATE_CANCELLED: &str = "cancelled";

#[derive(Debug, thiserror::Error)]
pub enum OperationError {
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Invalid(String),
    #[error("database error: {0}")]
    Database(String),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl From<laravel::Error> for OperationError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error.to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Intent {
    pub marker: String,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub choice: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub source_key: Option<String>,
    #[serde(default)]
    pub source_definition: Option<crate::services::sources::SourceDefinition>,
    #[serde(default)]
    pub offer_key: Option<String>,
    #[serde(default)]
    pub offer_native_id: Option<String>,
    #[serde(default)]
    pub offer_channel: Option<String>,
    #[serde(default)]
    pub offer_version: Option<String>,
    #[serde(default)]
    pub generation: Option<String>,
    #[serde(default)]
    pub source_revision: Option<i64>,
    #[serde(default)]
    pub flatpak_remote: Option<String>,
    #[serde(default)]
    pub flatpak_ref: Option<String>,
    #[serde(default)]
    pub intake_key: Option<String>,
    #[serde(default)]
    pub source_name: Option<String>,
    #[serde(default)]
    pub source_sha256: Option<String>,
    #[serde(default)]
    pub installation_key: Option<String>,
    #[serde(default)]
    pub expected_revision: Option<i64>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub recipe_key: Option<String>,
    #[serde(default)]
    pub preset_id: Option<String>,
    #[serde(default)]
    pub preset_sequence: Option<u64>,
    #[serde(default)]
    pub preset_digest: Option<String>,
    #[serde(default)]
    pub auto_confirm: Option<bool>,
    #[serde(default)]
    pub selection: Option<crate::services::selection::SelectionEvidence>,
    #[serde(default)]
    pub update_targets: Vec<crate::services::updates::UpdateTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_digest: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub operation_key: String,
    pub kind: String,
    pub marker: String,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub choice: Option<String>,
    #[serde(default)]
    pub required_acknowledgements: Vec<String>,
    #[serde(default)]
    pub install: Option<crate::services::installations::InstallPlan>,
    #[serde(default)]
    pub tar: Option<crate::services::installations::TarPlan>,
    #[serde(default)]
    pub removal: Option<crate::services::installations::RemovePlan>,
    #[serde(default)]
    pub check: Option<crate::services::installations::CheckPlan>,
    #[serde(default)]
    pub source: Option<crate::services::sources::SourceChangePlan>,
    #[serde(default)]
    pub catalog: Option<crate::services::catalog::CatalogSyncPlan>,
    #[serde(default)]
    pub directory: Option<crate::services::directory::DirectorySyncPlan>,
    #[serde(default)]
    pub flatpak: Option<crate::services::installations::FlatpakInstallPlan>,
    #[serde(default)]
    pub deb: Option<crate::services::installations::DebInstallPlan>,
    #[serde(default)]
    pub dnf: Option<crate::services::installations::RpmInstallPlan>,
    #[serde(default)]
    pub pacman: Option<crate::services::installations::PacmanInstallPlan>,
    #[serde(default)]
    pub apk: Option<Box<crate::services::installations::ApkInstallPlan>>,
    #[serde(default)]
    pub xbps: Option<Box<crate::services::installations::XbpsInstallPlan>>,
    #[serde(default)]
    pub slackware: Option<Box<crate::services::installations::SlackInstallPlan>>,
    #[serde(default)]
    pub recipe: Option<crate::services::installations::RecipePlan>,
    #[serde(default)]
    pub selection: Option<crate::services::selection::SelectionEvidence>,
    #[serde(default)]
    pub update_check: Option<crate::services::updates::UpdateCheckPlan>,
    #[serde(default)]
    pub update: Option<UpdatePlan>,
}

impl Plan {
    /// The installation this plan creates, changes, checks or removes.
    pub fn installation_key(&self) -> Option<&str> {
        let install = self.install.as_ref().map(|plan| plan.installation_key.as_str());
        install
            .or_else(|| self.tar.as_ref().map(|plan| plan.installation_key.as_str()))
            .or_else(|| self.flatpak.as_ref().map(|plan| plan.installation_key.as_str()))
            .or_else(|| self.deb.as_ref().map(|plan| plan.installation_key.as_str()))
            .or_else(|| self.dnf.as_ref().map(|plan| plan.installation_key.as_str()))
            .or_else(|| self.pacman.as_ref().map(|plan| plan.installation_key.as_str()))
            .or_else(|| self.apk.as_ref().map(|plan| plan.installation_key.as_str()))
            .or_else(|| self.xbps.as_ref().map(|plan| plan.installation_key.as_str()))
            .or_else(|| self.slackware.as_ref().map(|plan| plan.installation_key.as_str()))
            .or_else(|| self.recipe.as_ref().map(|plan| plan.installation_key.as_str()))
            .or_else(|| self.removal.as_ref().map(|plan| plan.installation_key.as_str()))
            .or_else(|| self.check.as_ref().map(|plan| plan.installation_key.as_str()))
            .or_else(|| self.update.as_ref().map(|plan| plan.installation_key.as_str()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observation {
    Absent,
    Exact,
    Different,
    Unknown,
}

impl Observation {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Exact => "exact",
            Self::Different => "different",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Failure {
    Known(String),
    Unknown(String),
}

pub trait OperationProvider {
    fn apply(&self, plan: &Plan) -> impl std::future::Future<Output = Result<Observation, Failure>> + Send;
    fn observe(&self, plan: &Plan) -> impl std::future::Future<Output = Observation> + Send;

    fn apply_source(&self, _plan: &Plan) -> impl std::future::Future<Output = Result<Observation, Failure>> + Send {
        async { Err(Failure::Known("unsupported_operation".to_owned())) }
    }

    fn observe_source(&self, _plan: &Plan) -> impl std::future::Future<Output = Observation> + Send {
        async { Observation::Unknown }
    }

    fn apply_catalog(&self, _plan: &Plan) -> impl std::future::Future<Output = Result<Observation, Failure>> + Send {
        async { Err(Failure::Known("unsupported_operation".to_owned())) }
    }

    fn observe_catalog(&self, _plan: &Plan) -> impl std::future::Future<Output = Observation> + Send {
        async { Observation::Unknown }
    }

    fn apply_directory(&self, _plan: &Plan) -> impl std::future::Future<Output = Result<Observation, Failure>> + Send {
        async { Err(Failure::Known("unsupported_operation".to_owned())) }
    }

    fn observe_directory(&self, _plan: &Plan) -> impl std::future::Future<Output = Observation> + Send {
        async { Observation::Unknown }
    }

    /// Commit the manager-owned publication after an exact observation.
    fn complete(&self, _plan: &Plan) -> impl std::future::Future<Output = Result<(), Failure>> + Send {
        async { Ok(()) }
    }

    /// Restore an interrupted change when the effect provably did not take place.
    fn restore(&self, _plan: &Plan) -> impl std::future::Future<Output = Result<(), Failure>> + Send {
        async { Ok(()) }
    }

    /// Build the update review. Changes nothing.
    fn plan_update(
        &self,
        _request: &UpdateRequest,
    ) -> impl std::future::Future<Output = Result<UpdateDetails, Failure>> + Send {
        async { Err(Failure::Known("provider_not_wired".to_owned())) }
    }

    /// Get the new version ready without touching the installed one.
    fn prepare_update(&self, _plan: &UpdatePlan) -> impl std::future::Future<Output = Result<(), Failure>> + Send {
        async { Err(Failure::Known("provider_not_wired".to_owned())) }
    }

    /// Change the app. Called at most once for an operation.
    fn apply_update(&self, _plan: &UpdatePlan) -> impl std::future::Future<Output = Result<(), Failure>> + Send {
        async { Err(Failure::Known("provider_not_wired".to_owned())) }
    }

    /// Read what is installed now. Changes nothing.
    fn observe_update(&self, _plan: &UpdatePlan) -> impl std::future::Future<Output = UpdateObservation> + Send {
        async { UpdateObservation::Unavailable("provider_not_wired") }
    }

    /// Delete what `prepare_update` made. Must also succeed when nothing is there.
    fn discard_update(&self, _plan: &UpdatePlan) -> impl std::future::Future<Output = Result<(), Failure>> + Send {
        async { Err(Failure::Known("provider_not_wired".to_owned())) }
    }

    /// Delete what is left of the old version. Must also succeed when nothing is there.
    fn retire_update(&self, _plan: &UpdatePlan) -> impl std::future::Future<Output = Result<(), Failure>> + Send {
        async { Err(Failure::Known("provider_not_wired".to_owned())) }
    }

    /// The private workspace this provider plans staged local files from.
    fn workspace(&self) -> Option<&std::path::Path> {
        None
    }

    /// The user's exported application entries, when the provider owns one.
    fn applications(&self) -> Option<&std::path::Path> {
        None
    }
}

/// Used by the desktop shell until a real package provider lands.
pub struct UnavailableProvider;

impl OperationProvider for UnavailableProvider {
    async fn apply(&self, _plan: &Plan) -> Result<Observation, Failure> {
        Err(Failure::Known("provider_unavailable".to_owned()))
    }

    async fn observe(&self, _plan: &Plan) -> Observation {
        Observation::Unknown
    }
}

/// Per-application executor state and the wake/shutdown channel.
pub struct OperationsState {
    ready: AtomicBool,
    repair: AtomicBool,
    stopping: AtomicBool,
    wake: Notify,
}

impl Default for OperationsState {
    fn default() -> Self {
        Self {
            ready: AtomicBool::new(true),
            repair: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            wake: Notify::new(),
        }
    }
}

impl OperationsState {
    pub fn readiness(&self) -> &'static str {
        if self.repair.load(Ordering::Acquire) {
            "repair"
        } else if self.ready.load(Ordering::Acquire) {
            "ready"
        } else {
            "initializing"
        }
    }

    pub fn begin(&self) {
        self.ready.store(false, Ordering::Release);
    }

    pub fn finish(&self, ok: bool) {
        self.repair.store(!ok, Ordering::Release);
        self.ready.store(true, Ordering::Release);
    }

    pub fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
        self.wake.notify_waiters();
    }

    pub fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::Acquire)
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }

    pub async fn wait(&self) {
        self.wake.notified().await;
    }
}

pub async fn submit(request_key: &str, kind: &str, label: &str, intent: Intent) -> Result<Operation, OperationError> {
    validate_key("requestKey", request_key)?;
    if !matches!(
        kind,
        KIND_INSTALL
            | KIND_REMOVE
            | KIND_CHECK
            | KIND_SOURCE_CHANGE
            | KIND_CATALOG_SYNC
            | KIND_DIRECTORY_SYNC
            | KIND_UPDATE_CHECK
            | KIND_UPDATE
    ) {
        return Err(OperationError::Invalid("unsupported operation kind".to_owned()));
    }
    validate_label(label)?;
    validate_marker(&intent.marker)?;

    let intent_json = serde_json::to_string(&intent)?;
    let request_digest = sha256_hex(intent_json.as_bytes());

    if let Some(existing) = Operation::query()
        .filter(Operation::request_key.eq(request_key))
        .first()
        .await?
    {
        if existing.request_digest == request_digest {
            return Ok(existing);
        }
        return Err(OperationError::Conflict(
            "this request key belongs to a different operation".to_owned(),
        ));
    }

    let operation = db::transaction(async |_| {
        let operation = create!(Operation {
            public_key: generate_key(),
            request_key: request_key.to_owned(),
            request_digest: request_digest.clone(),
            kind: kind.to_owned(),
            state: STATE_QUEUED_PLAN.to_owned(),
            revision: 1,
            phase: None,
            cancel_requested: false,
            installation_key: None,
            source_key: None,
            display_label: label.to_owned(),
            intent_json,
            plan_json: None,
            plan_digest: None,
            expires_at: None,
            confirmed_at: None,
            checkpoint_json: None,
            progress_permille: None,
            error_code: None,
            error_detail_json: None,
            started_at: None,
            finished_at: None,
        })
        .await?;

        append_event(
            operation.id,
            "accepted",
            STATE_QUEUED_PLAN,
            None,
            json!({ "kind": kind }),
        )
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
        Ok::<Operation, laravel::Error>(operation)
    })
    .await?;
    wake_executor().await;
    Ok(operation)
}

pub async fn confirm(
    public_key: &str,
    revision: i64,
    plan_digest: &str,
    acknowledgements: &[String],
) -> Result<Operation, OperationError> {
    let operation = load(public_key).await?;
    if operation.state != STATE_AWAITING_REVIEW {
        return Err(OperationError::Conflict(
            "this operation is not awaiting review".to_owned(),
        ));
    }
    if operation.revision != revision {
        return Err(OperationError::Conflict("the operation changed; reload it".to_owned()));
    }
    if operation.plan_digest.as_deref() != Some(plan_digest) {
        return Err(OperationError::Conflict(
            "the reviewed plan changed; review it again".to_owned(),
        ));
    }
    if operation
        .expires_at
        .is_some_and(|expires| expires < laravel::now().timestamp())
    {
        return Err(OperationError::Conflict("this plan expired; plan it again".to_owned()));
    }
    let plan = plan_for(&operation)?;
    let required: std::collections::BTreeSet<&str> =
        plan.required_acknowledgements.iter().map(String::as_str).collect();
    let provided: std::collections::BTreeSet<&str> = acknowledgements.iter().map(String::as_str).collect();
    if required != provided {
        return Err(OperationError::Invalid(
            "review and acknowledge the required plan items".to_owned(),
        ));
    }

    let updated = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE operations SET state = 'queued_apply', confirmed_at = CURRENT_TIMESTAMP, revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {public_key} AND state = 'awaiting_review' AND revision = {revision}"
        )
        .update()
        .await?;
        if updated > 0 {
            append_event(operation.id, "confirmed", STATE_QUEUED_APPLY, None, json!({})).await?;
        }
        Ok::<u64, laravel::Error>(updated)
    })
    .await?;
    if updated == 0 {
        return Err(OperationError::Conflict("the operation changed; reload it".to_owned()));
    }
    wake_executor().await;
    load(public_key).await
}

pub async fn choose(public_key: &str, revision: i64, choice_id: &str) -> Result<Operation, OperationError> {
    let operation = load(public_key).await?;
    if operation.state != STATE_AWAITING_CHOICE {
        return Err(OperationError::Conflict(
            "this operation is not awaiting a choice".to_owned(),
        ));
    }
    if operation.revision != revision {
        return Err(OperationError::Conflict("the operation changed; reload it".to_owned()));
    }
    let plan: Plan = serde_json::from_str(
        operation
            .plan_json
            .as_deref()
            .ok_or_else(|| OperationError::Invalid("the operation has no choices".to_owned()))?,
    )?;
    if !plan.choices.iter().any(|choice| choice == choice_id) {
        return Err(OperationError::Invalid("unknown choice".to_owned()));
    }

    let checkpoint = serde_json::to_string(&json!({ "choice": choice_id }))?;
    let updated = db::query!(
        "UPDATE operations SET state = 'queued_plan', plan_json = NULL, plan_digest = NULL, expires_at = NULL, checkpoint_json = {checkpoint}, revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
         WHERE public_key = {public_key} AND state = 'awaiting_choice' AND revision = {revision}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(OperationError::Conflict("the operation changed; reload it".to_owned()));
    }
    append_event(
        operation.id,
        "choice_selected",
        STATE_QUEUED_PLAN,
        None,
        json!({ "choice": choice_id }),
    )
    .await?;
    wake_executor().await;
    load(public_key).await
}

pub async fn cancel(public_key: &str, revision: i64, workspace: Option<&Path>) -> Result<Operation, OperationError> {
    let operation = load(public_key).await?;
    if is_terminal(&operation.state) {
        return Err(OperationError::Conflict("this operation already finished".to_owned()));
    }
    if operation.revision != revision {
        return Err(OperationError::Conflict("the operation changed; reload it".to_owned()));
    }
    if matches!(operation.state.as_str(), STATE_NEEDS_REPAIR | STATE_QUEUED_RECONCILE) {
        return Err(OperationError::Conflict(
            "check the uncertain operation before proceeding".to_owned(),
        ));
    }

    if matches!(
        operation.state.as_str(),
        STATE_APPLYING | STATE_VERIFYING | STATE_PUBLISHING | STATE_RECONCILING
    ) {
        db::query!("UPDATE operations SET cancel_requested = TRUE, revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE public_key = {public_key}")
            .update()
            .await?;
        append_event(
            operation.id,
            "cancel_requested",
            &operation.state,
            operation.phase.as_deref(),
            json!({}),
        )
        .await?;
        return load(public_key).await;
    }

    let updated = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE operations SET state = 'cancelled', phase = NULL, finished_at = CURRENT_TIMESTAMP, revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {public_key} AND revision = {revision} AND state NOT IN ('succeeded','failed','cancelled')"
        )
        .update()
        .await?;
        if updated > 0 {
            append_event(operation.id, "cancelled", STATE_CANCELLED, None, json!({})).await?;
        }
        Ok::<u64, laravel::Error>(updated)
    })
    .await?;
    if updated == 0 {
        return Err(OperationError::Conflict("the operation changed; reload it".to_owned()));
    }
    // A planner can still be writing its stage; the executor will clean it when it returns.
    if operation.state != STATE_PLANNING
        && let Some(workspace) = workspace
    {
        discard_offer_staging(workspace, &operation).await;
    }
    wake_executor().await;
    load(public_key).await
}

pub async fn reconcile(public_key: &str, revision: i64) -> Result<Operation, OperationError> {
    let operation = load(public_key).await?;
    if operation.state != STATE_NEEDS_REPAIR {
        return Err(OperationError::Conflict(
            "this operation does not need a check".to_owned(),
        ));
    }
    if operation.revision != revision {
        return Err(OperationError::Conflict("the operation changed; reload it".to_owned()));
    }

    let updated = db::query!(
        "UPDATE operations SET state = 'queued_reconcile', revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
         WHERE public_key = {public_key} AND state = 'needs_repair' AND revision = {revision}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(OperationError::Conflict("the operation changed; reload it".to_owned()));
    }
    append_event(
        operation.id,
        "reconcile_requested",
        STATE_QUEUED_RECONCILE,
        Some("reconcile"),
        json!({}),
    )
    .await?;
    wake_executor().await;
    load(public_key).await
}

pub async fn run_until_idle<P: OperationProvider>(provider: &P, max_steps: usize) -> Result<bool, OperationError> {
    let mut worked = false;
    for _ in 0..max_steps {
        if !run_once(provider).await? {
            break;
        }
        worked = true;
    }
    Ok(worked)
}

pub async fn run_once<P: OperationProvider>(provider: &P) -> Result<bool, OperationError> {
    let workspace = provider.workspace();
    for state in [STATE_QUEUED_APPLY, STATE_QUEUED_RECONCILE, STATE_QUEUED_PLAN] {
        let Some(operation) = first_in_state(state).await? else {
            continue;
        };
        let key = operation.public_key.clone();
        let owns_offer_stage = has_offer_staging(&operation);
        match state {
            STATE_QUEUED_APPLY => Box::pin(apply_operation(operation, provider)).await?,
            STATE_QUEUED_RECONCILE => Box::pin(reconcile_operation(operation, provider)).await?,
            _ => Box::pin(plan_operation(operation, provider)).await?,
        }
        if owns_offer_stage && let Some(workspace) = workspace {
            let operation = load(&key).await?;
            if is_terminal(&operation.state) {
                discard_offer_staging(workspace, &operation).await;
            }
        }
        return Ok(true);
    }
    Ok(false)
}

pub fn spawn<P: OperationProvider + Send + Sync + 'static>(
    state: Inject<OperationsState>,
    provider: P,
) -> laravel::Result<()> {
    task::background(async move {
        loop {
            if state.is_stopping() {
                break;
            }
            let notified = state.wake.notified();
            tokio::pin!(notified);
            let worked = run_until_idle(&provider, 16).await.unwrap_or(false);
            if !worked {
                notified.await;
            }
        }
        Ok(())
    })
}

pub async fn recover_pending(workspace: Option<&Path>) -> Result<(), OperationError> {
    for operation in Operation::query()
        .filter(Operation::state.eq(STATE_PLANNING))
        .get()
        .await?
    {
        transition(
            &operation,
            STATE_PLANNING,
            STATE_QUEUED_PLAN,
            None,
            "recovered_before_effect",
            json!({}),
        )
        .await?;
    }

    for operation in Operation::query()
        .filter(Operation::state.eq(STATE_QUEUED_APPLY))
        .get()
        .await?
    {
        let public_key = operation.public_key.clone();
        let updated = db::query!(
            "UPDATE operations SET state = 'queued_plan', plan_json = NULL, plan_digest = NULL, expires_at = NULL, confirmed_at = NULL, phase = NULL, revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {public_key} AND state = 'queued_apply'"
        )
        .update()
        .await?;
        if updated > 0 {
            if let Some(workspace) = workspace {
                discard_offer_staging(workspace, &operation).await;
            }
            append_event(
                operation.id,
                "approval_cleared",
                STATE_QUEUED_PLAN,
                None,
                json!({ "reason": "restart" }),
            )
            .await?;
        }
    }

    for state in [STATE_APPLYING, STATE_VERIFYING, STATE_PUBLISHING, STATE_RECONCILING] {
        for operation in Operation::query().filter(Operation::state.eq(state)).get().await? {
            if operation.kind == KIND_UPDATE_CHECK {
                finish(
                    &operation,
                    STATE_FAILED,
                    Some("interrupted_check"),
                    None,
                    json!({ "from": state }),
                )
                .await?;
                continue;
            }
            transition(
                &operation,
                state,
                STATE_NEEDS_REPAIR,
                Some("reconcile"),
                "recovered_uncertain",
                json!({ "from": state }),
            )
            .await?;
        }
    }

    // An app without a running update must never stay closed as "updating".
    db::query!(
        "UPDATE installations SET state = 'needs_repair', problem_code = 'interrupted_update', revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
         WHERE state = 'updating' AND NOT EXISTS (SELECT 1 FROM operations WHERE operations.installation_key = installations.public_key \
         AND operations.kind = 'update' AND operations.state NOT IN ('succeeded', 'failed', 'cancelled'))"
    )
    .update()
    .await?;

    db::query!(
        "DELETE FROM installation_slot_reservations WHERE NOT EXISTS (SELECT 1 FROM operations \
         WHERE operations.public_key = installation_slot_reservations.operation_key \
         AND operations.state NOT IN ('succeeded', 'failed', 'cancelled'))"
    )
    .delete()
    .await?;

    if let Some(workspace) = workspace {
        recover_terminal_offer_staging(workspace).await?;
    }

    Ok(())
}

fn has_offer_staging(operation: &Operation) -> bool {
    let Ok(intent) = serde_json::from_str::<Intent>(&operation.intent_json) else {
        return false;
    };
    match operation.kind.as_str() {
        KIND_INSTALL => intent.offer_key.is_some() && intent.intake_key.is_none() && intent.flatpak_ref.is_none(),
        KIND_UPDATE => intent.intake_key.is_none(),
        _ => false,
    }
}

async fn discard_offer_staging(workspace: &Path, operation: &Operation) {
    if !has_offer_staging(operation) {
        return;
    }
    let paths = DesktopPaths::from_data_dir(workspace);
    if require_public_key(&operation.public_key).is_ok() {
        remove_staging(&paths.staging_root(&operation.public_key), &operation.public_key).await;
    }
    if let Ok(plan) = plan_for(operation)
        && plan.operation_key == operation.public_key
    {
        // Older reviewed plans recorded a separate key for each downloaded offer.
        let legacy_key = [
            plan.install.as_ref().map(|plan| plan.intake_key.as_str()),
            plan.tar.as_ref().map(|plan| plan.intake_key.as_str()),
            plan.deb.as_ref().map(|plan| plan.intake_key.as_str()),
            plan.dnf.as_ref().map(|plan| plan.intake_key.as_str()),
            plan.pacman.as_ref().map(|plan| plan.intake_key.as_str()),
            plan.apk.as_ref().map(|plan| plan.intake_key.as_str()),
            plan.xbps.as_ref().map(|plan| plan.intake_key.as_str()),
            plan.slackware.as_ref().map(|plan| plan.intake_key.as_str()),
        ]
        .into_iter()
        .flatten()
        .next();
        if let Some(key) = legacy_key
            && key != operation.public_key
            && require_public_key(key).is_ok()
        {
            remove_staging(&paths.staging_root(key), &operation.public_key).await;
        }
    }
}

// A guest image build can briefly keep the staging tree busy; retry so a
// terminal operation does not leave a per-cycle staging directory behind.
async fn remove_staging(path: &Path, operation: &str) {
    for attempt in 0..10 {
        match std::fs::remove_dir_all(path) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) if attempt == 9 => {
                tracing::warn!(operation, kind = ?error.kind(), "offer staging cleanup failed");
            }
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(200)).await,
        }
    }
}

async fn recover_terminal_offer_staging(workspace: &Path) -> Result<(), OperationError> {
    let staging = DesktopPaths::from_data_dir(workspace).staging;
    let mut entries = match std::fs::read_dir(staging) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(OperationError::Invalid(format!("cannot read offer staging: {error}"))),
    };
    if entries.next().is_none() {
        return Ok(());
    }
    // The worker has not started. Only the journal can distinguish older offer stages from previews.
    let mut last_id = 0;
    loop {
        let rows = Operation::query()
            .filter(Operation::kind.is_in([KIND_INSTALL, KIND_UPDATE].map(str::to_owned).to_vec()))
            .filter(
                Operation::state.is_in(
                    [STATE_SUCCEEDED, STATE_FAILED, STATE_CANCELLED]
                        .map(str::to_owned)
                        .to_vec(),
                ),
            )
            .filter(Operation::id.gt(last_id))
            .order_by(Operation::id.asc())
            .limit(64)
            .get()
            .await?;
        if rows.is_empty() {
            break;
        }
        for operation in rows {
            last_id = operation.id;
            discard_offer_staging(workspace, &operation).await;
        }
    }
    Ok(())
}

fn nonterminal_states() -> Vec<String> {
    [
        STATE_QUEUED_PLAN,
        STATE_PLANNING,
        STATE_AWAITING_CHOICE,
        STATE_AWAITING_REVIEW,
        STATE_QUEUED_APPLY,
        STATE_APPLYING,
        STATE_VERIFYING,
        STATE_PUBLISHING,
        STATE_NEEDS_REPAIR,
        STATE_QUEUED_RECONCILE,
        STATE_RECONCILING,
    ]
    .map(str::to_owned)
    .to_vec()
}

fn collect_intake_keys(value: &Value, keys: &mut HashSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if key == "intakeKey"
                    && let Some(text) = value.as_str()
                    && require_public_key(text).is_ok()
                {
                    keys.insert(text.to_owned());
                }
                collect_intake_keys(value, keys);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_intake_keys(item, keys);
            }
        }
        _ => {}
    }
}

/// Drop staging directories left by abandoned previews or terminal operations
/// on startup; keep only directories referenced by non-terminal operations.
pub async fn prune_stale_staging(workspace: &Path) -> Result<(), OperationError> {
    let staging = DesktopPaths::from_data_dir(workspace).staging;
    let entries = match std::fs::read_dir(&staging) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(OperationError::Invalid(format!("cannot read staging: {error}"))),
    };
    let mut keep: HashSet<String> = HashSet::new();
    for operation in Operation::query()
        .filter(Operation::state.is_in(nonterminal_states()))
        .get()
        .await?
    {
        keep.insert(operation.public_key.clone());
        if let Ok(intent) = serde_json::from_str::<Intent>(&operation.intent_json)
            && let Some(key) = intent.intake_key
        {
            keep.insert(key);
        }
        if let Some(plan_json) = operation.plan_json.as_deref()
            && let Ok(value) = serde_json::from_str::<Value>(plan_json)
        {
            collect_intake_keys(&value, &mut keep);
        }
    }
    let mut stale = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) && !keep.contains(&name) {
            stale.push(entry.path());
        }
    }
    for path in stale {
        let label = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("staging")
            .to_owned();
        remove_staging(&path, &label).await;
    }
    Ok(())
}

async fn finish_choice(operation: &Operation, plan: &Plan) -> Result<(), OperationError> {
    let plan_json = serde_json::to_string(plan)?;
    let public_key = operation.public_key.clone();
    let updated = db::query!(
        "UPDATE operations SET state = 'awaiting_choice', plan_json = {plan_json}, plan_digest = NULL, expires_at = NULL, revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
         WHERE public_key = {public_key} AND state = 'planning'"
    )
    .update()
    .await?;
    if updated > 0 {
        append_event(
            operation.id,
            "choice_required",
            STATE_AWAITING_CHOICE,
            Some("inspect"),
            json!({}),
        )
        .await?;
    }
    Ok(())
}

async fn plan_deb_branch(
    operation: &Operation,
    plan: &mut Plan,
    workspace: &std::path::Path,
    intent: &Intent,
    selected: Option<&str>,
) -> Result<bool, OperationError> {
    use crate::services::installations::DebPlanOutcome;
    let mut effective = intent.clone();
    if effective.target.is_none() {
        effective.target = selected.map(str::to_owned);
    }
    let outcome = crate::services::installations::plan_deb_install(
        &crate::services::installations::paths_for(workspace),
        &operation.public_key,
        &effective,
    )
    .await;
    match outcome {
        Ok(DebPlanOutcome::Ready(deb)) => {
            plan.marker = deb.display_name.clone();
            plan.deb = Some(*deb);
            Ok(false)
        }
        Ok(DebPlanOutcome::Choice { marker, targets }) => {
            plan.marker = marker;
            plan.choices = targets.iter().map(|target| target.revision.clone()).collect();
            finish_choice(operation, plan).await?;
            Ok(true)
        }
        Err(failure) => {
            finish(
                operation,
                STATE_FAILED,
                Some(failure.code),
                None,
                json!({ "reason": failure.message }),
            )
            .await?;
            Ok(true)
        }
    }
}

async fn plan_rpm_branch(
    operation: &Operation,
    plan: &mut Plan,
    workspace: &std::path::Path,
    intent: &Intent,
) -> Result<bool, OperationError> {
    let outcome = crate::services::installations::plan_rpm_install(
        &crate::services::installations::paths_for(workspace),
        &operation.public_key,
        intent,
    )
    .await;
    match outcome {
        Ok(rpm) => {
            plan.marker = rpm.display_name.clone();
            plan.dnf = Some(rpm);
            Ok(false)
        }
        Err(failure) => {
            finish(
                operation,
                STATE_FAILED,
                Some(failure.code),
                None,
                json!({ "reason": failure.message }),
            )
            .await?;
            Ok(true)
        }
    }
}

async fn plan_pacman_branch(
    operation: &Operation,
    plan: &mut Plan,
    workspace: &std::path::Path,
    intent: &Intent,
) -> Result<bool, OperationError> {
    let outcome = crate::services::installations::plan_pacman_install(
        &crate::services::installations::paths_for(workspace),
        &operation.public_key,
        intent,
    )
    .await;
    match outcome {
        Ok(arch) => {
            plan.marker = arch.display_name.clone();
            plan.pacman = Some(arch);
            Ok(false)
        }
        Err(failure) => {
            finish(
                operation,
                STATE_FAILED,
                Some(failure.code),
                None,
                json!({ "reason": failure.message }),
            )
            .await?;
            Ok(true)
        }
    }
}

async fn plan_apk_branch(
    operation: &Operation,
    plan: &mut Plan,
    workspace: &std::path::Path,
    intent: &Intent,
) -> Result<bool, OperationError> {
    let outcome = crate::services::installations::plan_apk_install(
        &crate::services::installations::paths_for(workspace),
        &operation.public_key,
        intent,
    )
    .await;
    match outcome {
        Ok(alpine) => {
            plan.marker = alpine.display_name.clone();
            plan.apk = Some(Box::new(alpine));
            Ok(false)
        }
        Err(failure) => {
            finish(
                operation,
                STATE_FAILED,
                Some(failure.code),
                None,
                json!({ "reason": failure.message }),
            )
            .await?;
            Ok(true)
        }
    }
}

async fn plan_slackware_branch(
    operation: &Operation,
    plan: &mut Plan,
    workspace: &std::path::Path,
    intent: &Intent,
) -> Result<bool, OperationError> {
    let outcome = crate::services::installations::plan_slackware_install(
        &crate::services::installations::paths_for(workspace),
        &operation.public_key,
        intent,
    )
    .await;
    match outcome {
        Ok(pkg) => {
            plan.marker = pkg.display_name.clone();
            plan.slackware = Some(Box::new(pkg));
            Ok(false)
        }
        Err(failure) => {
            finish(
                operation,
                STATE_FAILED,
                Some(failure.code),
                None,
                json!({ "reason": failure.message }),
            )
            .await?;
            Ok(true)
        }
    }
}

async fn plan_xbps_branch(
    operation: &Operation,
    plan: &mut Plan,
    workspace: &std::path::Path,
    intent: &Intent,
) -> Result<bool, OperationError> {
    let outcome = crate::services::installations::plan_xbps_install(
        &crate::services::installations::paths_for(workspace),
        &operation.public_key,
        intent,
    )
    .await;
    match outcome {
        Ok(void) => {
            plan.marker = void.display_name.clone();
            plan.xbps = Some(Box::new(void));
            Ok(false)
        }
        Err(failure) => {
            finish(
                operation,
                STATE_FAILED,
                Some(failure.code),
                None,
                json!({ "reason": failure.message }),
            )
            .await?;
            Ok(true)
        }
    }
}

async fn plan_recipe_branch(
    operation: &Operation,
    plan: &mut Plan,
    workspace: &std::path::Path,
    intent: &Intent,
    selected: Option<&str>,
) -> Result<bool, OperationError> {
    let mut effective = intent.clone();
    if effective.choice.is_none() {
        effective.choice = selected.map(str::to_owned);
    }
    let outcome = crate::services::installations::plan_recipe_install(
        &crate::services::installations::paths_for(workspace),
        &operation.public_key,
        &effective,
    )
    .await;
    match outcome {
        Ok(recipe) => {
            plan.marker = recipe.selected_output.clone().unwrap_or_else(|| recipe.pkgbase.clone());
            if recipe.selected_output.is_none() && recipe.outputs.len() > 1 {
                plan.choices = recipe.outputs.clone();
                plan.recipe = Some(recipe);
                finish_choice(operation, plan).await?;
                return Ok(true);
            }
            plan.required_acknowledgements = vec![crate::services::packages::aur::ACK_REVIEWED_RECIPE.to_owned()];
            plan.recipe = Some(recipe);
            Ok(false)
        }
        Err(failure) => {
            finish(
                operation,
                STATE_FAILED,
                Some(failure.code),
                None,
                json!({ "reason": failure.message }),
            )
            .await?;
            Ok(true)
        }
    }
}

async fn plan_operation<P: OperationProvider>(operation: Operation, provider: &P) -> Result<(), OperationError> {
    let workspace = provider.workspace();
    let applications = provider.applications();
    if !transition(
        &operation,
        STATE_QUEUED_PLAN,
        STATE_PLANNING,
        Some("inspect"),
        "planning",
        json!({}),
    )
    .await?
    {
        return Ok(());
    }
    let operation = load(&operation.public_key).await?;
    let intent: Intent = serde_json::from_str(&operation.intent_json)?;
    let selected = operation
        .checkpoint_json
        .as_deref()
        .and_then(|checkpoint| serde_json::from_str::<Value>(checkpoint).ok())
        .and_then(|checkpoint| {
            checkpoint
                .get("choice")
                .and_then(|choice| choice.as_str())
                .map(str::to_owned)
        });

    if !intent.choices.is_empty() && selected.is_none() {
        let plan = Plan {
            operation_key: operation.public_key.clone(),
            kind: operation.kind.clone(),
            marker: intent.marker,
            choices: intent.choices,
            choice: None,
            required_acknowledgements: Vec::new(),
            install: None,
            tar: None,
            removal: None,
            check: None,
            source: None,
            catalog: None,
            directory: None,
            flatpak: None,
            deb: None,
            dnf: None,
            pacman: None,
            apk: None,
            xbps: None,
            slackware: None,
            recipe: None,
            selection: None,
            update_check: None,
            update: None,
        };
        finish_choice(&operation, &plan).await?;
        return Ok(());
    }

    let mut plan = Plan {
        operation_key: operation.public_key.clone(),
        kind: operation.kind.clone(),
        marker: intent.marker.clone(),
        choices: intent.choices.clone(),
        choice: selected.clone(),
        required_acknowledgements: Vec::new(),
        install: None,
        tar: None,
        removal: None,
        check: None,
        source: None,
        catalog: None,
        directory: None,
        flatpak: None,
        deb: None,
        dnf: None,
        pacman: None,
        apk: None,
        xbps: None,
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    plan.selection = intent.selection.clone();

    if operation.kind == KIND_INSTALL
        && (intent.recipe_key.is_some() || intent.provider.as_deref() == Some(crate::services::packages::aur::KIND_AUR))
    {
        let Some(workspace) = workspace else {
            finish(
                &operation,
                STATE_FAILED,
                Some("provider_unavailable"),
                None,
                json!({ "reason": "no provider can inspect the AUR recipe" }),
            )
            .await?;
            return Ok(());
        };
        if plan_recipe_branch(&operation, &mut plan, workspace, &intent, selected.as_deref()).await? {
            return Ok(());
        }
    } else if operation.kind == KIND_INSTALL
        && (intent.flatpak_ref.is_some() || intent.mode.as_deref() == Some("bundle") && intent.intake_key.is_some())
    {
        let Some(workspace) = workspace else {
            finish(
                &operation,
                STATE_FAILED,
                Some("provider_unavailable"),
                None,
                json!({ "reason": "no provider can resolve the Flatpak ref" }),
            )
            .await?;
            return Ok(());
        };
        match crate::services::installations::plan_flatpak_install(
            &crate::services::installations::paths_for(workspace),
            &operation.public_key,
            &intent,
        )
        .await
        {
            Ok(flatpak) => {
                plan.marker = flatpak.display_name.clone();
                plan.flatpak = Some(flatpak);
            }
            Err(failure) => {
                finish(
                    &operation,
                    STATE_FAILED,
                    Some(failure.code),
                    None,
                    json!({ "reason": failure.message }),
                )
                .await?;
                return Ok(());
            }
        }
    } else if operation.kind == KIND_INSTALL && intent.offer_key.is_some() && intent.intake_key.is_none() {
        let Some(workspace) = workspace else {
            finish(
                &operation,
                STATE_FAILED,
                Some("provider_unavailable"),
                None,
                json!({ "reason": "no provider can fetch the offer" }),
            )
            .await?;
            return Ok(());
        };
        match crate::services::catalog::prepare_offer(
            &DesktopPaths::from_data_dir(workspace),
            &operation.public_key,
            &intent,
        )
        .await
        {
            Ok(prepared) => {
                let is_tar = prepared.provider == "tar";
                let is_apt = prepared.provider == "apt";
                let is_dnf = prepared.provider == "dnf";
                let is_pacman = prepared.provider == "pacman";
                let is_apk = prepared.provider == "apk";
                let is_xbps = prepared.provider == "xbps";
                let is_slackware = prepared.provider == "slackware";
                let mut inner = intent.clone();
                inner.intake_key = Some(prepared.intake_key);
                inner.source_name = Some(prepared.source_name);
                inner.source_sha256 = Some(prepared.source_sha256);
                inner.provider = Some(prepared.provider);
                inner.source_key = Some(prepared.source_key);
                inner.source_revision = Some(prepared.source_revision);
                inner.offer_key = Some(prepared.offer_key);
                inner.offer_native_id = Some(prepared.native_id);
                inner.offer_channel = Some(prepared.channel);
                inner.offer_version = Some(prepared.version);
                inner.target = prepared.target.clone();
                let result = if is_apt {
                    if plan_deb_branch(&operation, &mut plan, workspace, &inner, selected.as_deref()).await? {
                        return Ok(());
                    }
                    Ok(())
                } else if is_dnf {
                    if plan_rpm_branch(&operation, &mut plan, workspace, &inner).await? {
                        return Ok(());
                    }
                    Ok(())
                } else if is_pacman {
                    if plan_pacman_branch(&operation, &mut plan, workspace, &inner).await? {
                        return Ok(());
                    }
                    Ok(())
                } else if is_apk {
                    if plan_apk_branch(&operation, &mut plan, workspace, &inner).await? {
                        return Ok(());
                    }
                    Ok(())
                } else if is_xbps {
                    if plan_xbps_branch(&operation, &mut plan, workspace, &inner).await? {
                        return Ok(());
                    }
                    Ok(())
                } else if is_slackware {
                    if plan_slackware_branch(&operation, &mut plan, workspace, &inner).await? {
                        return Ok(());
                    }
                    Ok(())
                } else if is_tar {
                    crate::services::installations::plan_tar_install(
                        &crate::services::installations::paths_for(workspace),
                        &operation.public_key,
                        &inner,
                        selected.as_deref(),
                    )
                    .await
                    .map(|tar| {
                        plan.marker = tar.display_name.clone();
                        plan.choices = if tar.entry.is_none() {
                            tar.choices.clone()
                        } else {
                            Vec::new()
                        };
                        plan.tar = Some(tar);
                    })
                } else {
                    crate::services::installations::plan_install(
                        &crate::services::installations::paths_for(workspace),
                        &operation.public_key,
                        &inner,
                    )
                    .await
                    .map(|install| {
                        plan.marker = install.display_name.clone();
                        plan.install = Some(install);
                    })
                };
                if let Err(failure) = result {
                    finish(
                        &operation,
                        STATE_FAILED,
                        Some(failure.code),
                        None,
                        json!({ "reason": failure.message }),
                    )
                    .await?;
                    return Ok(());
                }
            }
            Err(failure) => {
                finish(
                    &operation,
                    STATE_FAILED,
                    Some(failure.code),
                    None,
                    json!({ "reason": failure.message }),
                )
                .await?;
                return Ok(());
            }
        }
    } else if operation.kind == KIND_INSTALL && intent.intake_key.is_some() {
        let Some(workspace) = workspace else {
            finish(
                &operation,
                STATE_FAILED,
                Some("provider_unavailable"),
                None,
                json!({ "reason": "no provider can read the staged file" }),
            )
            .await?;
            return Ok(());
        };
        let result = if intent.provider.as_deref() == Some("deb") {
            if plan_deb_branch(&operation, &mut plan, workspace, &intent, selected.as_deref()).await? {
                return Ok(());
            }
            Ok(())
        } else if intent.provider.as_deref() == Some("dnf") {
            if plan_rpm_branch(&operation, &mut plan, workspace, &intent).await? {
                return Ok(());
            }
            Ok(())
        } else if intent.provider.as_deref() == Some("pacman") {
            if plan_pacman_branch(&operation, &mut plan, workspace, &intent).await? {
                return Ok(());
            }
            Ok(())
        } else if intent.provider.as_deref() == Some("apk") {
            if plan_apk_branch(&operation, &mut plan, workspace, &intent).await? {
                return Ok(());
            }
            Ok(())
        } else if intent.provider.as_deref() == Some("xbps") {
            if plan_xbps_branch(&operation, &mut plan, workspace, &intent).await? {
                return Ok(());
            }
            Ok(())
        } else if intent.provider.as_deref() == Some("slackware") {
            if plan_slackware_branch(&operation, &mut plan, workspace, &intent).await? {
                return Ok(());
            }
            Ok(())
        } else if intent.provider.as_deref() == Some("tar") {
            crate::services::installations::plan_tar_install(
                &crate::services::installations::paths_for(workspace),
                &operation.public_key,
                &intent,
                selected.as_deref(),
            )
            .await
            .map(|tar| {
                plan.marker = tar.display_name.clone();
                plan.choices = if tar.entry.is_none() {
                    tar.choices.clone()
                } else {
                    Vec::new()
                };
                plan.tar = Some(tar);
            })
        } else {
            crate::services::installations::plan_install(
                &crate::services::installations::paths_for(workspace),
                &operation.public_key,
                &intent,
            )
            .await
            .map(|install| {
                plan.marker = install.display_name.clone();
                plan.install = Some(install);
            })
        };
        if let Err(failure) = result {
            finish(
                &operation,
                STATE_FAILED,
                Some(failure.code),
                None,
                json!({ "reason": failure.message }),
            )
            .await?;
            return Ok(());
        }
    } else if operation.kind == KIND_REMOVE && intent.installation_key.is_some() {
        let (Some(workspace), Some(applications)) = (workspace, applications) else {
            finish(
                &operation,
                STATE_FAILED,
                Some("provider_unavailable"),
                None,
                json!({ "reason": "no provider can verify the installed copy" }),
            )
            .await?;
            return Ok(());
        };
        let revision = intent.expected_revision.unwrap_or(0);
        tracing::info!(operation = %operation.public_key, "planning removal");
        match crate::services::installations::plan_remove(
            &crate::services::installations::paths_for(workspace),
            applications,
            intent.installation_key.as_deref().unwrap_or_default(),
            &operation.public_key,
            revision,
            intent.mode.as_deref().unwrap_or("remove"),
        )
        .await
        {
            Ok(removal) => {
                tracing::info!(operation = %operation.public_key, "removal plan built");
                plan.marker = removal.display_name.clone();
                plan.required_acknowledgements = removal.required_acknowledgements.clone();
                plan.removal = Some(removal);
            }
            Err(failure) => {
                finish(
                    &operation,
                    STATE_FAILED,
                    Some(failure.code),
                    None,
                    json!({ "reason": failure.message }),
                )
                .await?;
                return Ok(());
            }
        }
    } else if operation.kind == KIND_CHECK && intent.installation_key.is_some() {
        let (Some(workspace), Some(applications)) = (workspace, applications) else {
            finish(
                &operation,
                STATE_FAILED,
                Some("provider_unavailable"),
                None,
                json!({ "reason": "no provider can observe the installed copy" }),
            )
            .await?;
            return Ok(());
        };
        let paths = crate::services::installations::paths_for(workspace);
        let installation_key = intent.installation_key.as_deref().unwrap_or_default();
        let revision = intent.expected_revision.unwrap_or(0);
        let planned = if intent.mode.as_deref() == Some("accept") {
            crate::services::installations::plan_accept(&paths, installation_key, revision).await
        } else {
            crate::services::installations::plan_check(&paths, applications, installation_key, revision).await
        };
        match planned {
            Ok(check) => {
                plan.marker = check.display_name.clone();
                plan.required_acknowledgements = check.required_acknowledgements.clone();
                plan.check = Some(check);
            }
            Err(failure) => {
                finish(
                    &operation,
                    STATE_FAILED,
                    Some(failure.code),
                    None,
                    json!({ "reason": failure.message }),
                )
                .await?;
                return Ok(());
            }
        }
    }

    if plan.tar.as_ref().is_some_and(|tar| tar.entry.is_none()) && !plan.choices.is_empty() {
        let planned_key = plan.tar.as_ref().map(|tar| tar.installation_key.clone());
        let plan_json = serde_json::to_string(&plan)?;
        let public_key = operation.public_key.clone();
        let updated = db::query!(
            "UPDATE operations SET state = 'awaiting_choice', plan_json = {plan_json}, plan_digest = NULL, expires_at = NULL, installation_key = {planned_key}, phase = NULL, revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {public_key} AND state = 'planning'"
        )
        .update()
        .await?;
        if updated > 0 {
            append_event(
                operation.id,
                "choice_required",
                STATE_AWAITING_CHOICE,
                Some("inspect"),
                json!({}),
            )
            .await?;
        }
        return Ok(());
    }

    if operation.kind == KIND_UPDATE_CHECK {
        if intent.update_targets.is_empty() || intent.update_targets.len() > 50 {
            finish(
                &operation,
                STATE_FAILED,
                Some("invalid_targets"),
                None,
                json!({ "reason": "select between one and fifty installed applications" }),
            )
            .await?;
            return Ok(());
        }
        match crate::services::updates::plan_check(&intent.update_targets).await {
            Ok(check) => {
                plan.update_check = Some(check);
            }
            Err(Failure::Known(code)) => {
                finish(&operation, STATE_FAILED, Some(&code), None, json!({ "reason": code })).await?;
                return Ok(());
            }
            Err(Failure::Unknown(reason)) => {
                finish(
                    &operation,
                    STATE_FAILED,
                    Some("database"),
                    None,
                    json!({ "reason": reason }),
                )
                .await?;
                return Ok(());
            }
        }
    }

    if operation.kind == KIND_UPDATE {
        match update_operation::plan(&operation.public_key, &intent, provider).await {
            Ok(update) => {
                plan.marker = update.display_name.clone();
                plan.required_acknowledgements = update.details.required_acknowledgements.clone();
                plan.update = Some(update);
            }
            Err((code, message)) => {
                finish(
                    &operation,
                    STATE_FAILED,
                    Some(&code),
                    None,
                    json!({ "reason": message }),
                )
                .await?;
                return Ok(());
            }
        }
    }

    if operation.kind == KIND_CATALOG_SYNC {
        match Box::pin(crate::services::catalog::plan_sync(&intent)).await {
            Ok(catalog) => {
                plan.marker = catalog.label.clone();
                plan.catalog = Some(catalog);
            }
            Err(failure) => {
                finish(
                    &operation,
                    STATE_FAILED,
                    Some(failure.code),
                    None,
                    json!({ "reason": failure.message }),
                )
                .await?;
                return Ok(());
            }
        }
    }

    if operation.kind == KIND_DIRECTORY_SYNC {
        match Box::pin(crate::services::directory::plan_sync()).await {
            Ok(directory) => {
                plan.marker = "popular".to_owned();
                plan.directory = Some(directory);
            }
            Err(failure) => {
                finish(
                    &operation,
                    STATE_FAILED,
                    Some(failure.code),
                    None,
                    json!({ "reason": failure.message }),
                )
                .await?;
                return Ok(());
            }
        }
    }

    if operation.kind == KIND_SOURCE_CHANGE {
        match Box::pin(crate::services::sources::plan_change(&intent)).await {
            Ok(source) => {
                plan.marker = source.label.clone();
                plan.source = Some(source);
            }
            Err(failure) => {
                finish(
                    &operation,
                    STATE_FAILED,
                    Some(failure.code),
                    None,
                    json!({ "reason": failure.message }),
                )
                .await?;
                return Ok(());
            }
        }
    }

    let planned_source_key = plan
        .source
        .as_ref()
        .and_then(|source| source.source_key.clone())
        .or_else(|| plan.catalog.as_ref().map(|catalog| catalog.source_key.clone()));
    let planned_installation_key = plan
        .installation_key()
        .map(str::to_owned)
        .or_else(|| operation.installation_key.clone());
    let auto_confirm = intent.auto_confirm.unwrap_or(false)
        && plan.required_acknowledgements.is_empty()
        && (operation.kind == KIND_DIRECTORY_SYNC
            || (operation.kind == KIND_SOURCE_CHANGE
                && plan
                    .source
                    .as_ref()
                    .is_some_and(|source| source.preset.is_some() && source.action == "add")));
    let next_state = if auto_confirm {
        STATE_QUEUED_APPLY
    } else {
        STATE_AWAITING_REVIEW
    };
    let plan_json = serde_json::to_string(&plan)?;
    let digest = sha256_hex(plan_json.as_bytes());
    let expires = laravel::now().plus(15.minutes()).timestamp();
    let public_key = operation.public_key.clone();
    let updated = db::query!(
        "UPDATE operations SET state = {next_state}, plan_json = {plan_json}, plan_digest = {digest}, expires_at = {expires}, \
         installation_key = {planned_installation_key}, source_key = {planned_source_key}, phase = NULL, \
         confirmed_at = CASE WHEN {auto_confirm} THEN CURRENT_TIMESTAMP ELSE confirmed_at END, \
         revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
         WHERE public_key = {public_key} AND state = 'planning'"
    )
    .update()
    .await?;
    if updated > 0 {
        append_event(
            operation.id,
            "planned",
            next_state,
            None,
            json!({ "digest": digest, "autoConfirmed": auto_confirm }),
        )
        .await?;
        if auto_confirm {
            append_event(operation.id, "confirmed", STATE_QUEUED_APPLY, None, json!({})).await?;
        }
    }
    Ok(())
}

async fn apply_operation<P: OperationProvider>(operation: Operation, provider: &P) -> Result<(), OperationError> {
    if let Ok(plan) = plan_for(&operation)
        && plan.selection.is_some()
        && let Err(code) = crate::services::selection::recheck_plan(&plan).await
    {
        finish(
            &operation,
            STATE_FAILED,
            Some(&code),
            None,
            json!({ "reason": "the selected source changed; choose a source again" }),
        )
        .await?;
        return Ok(());
    }
    if !transition(
        &operation,
        STATE_QUEUED_APPLY,
        STATE_APPLYING,
        Some("provider"),
        "applying",
        json!({}),
    )
    .await?
    {
        return Ok(());
    }
    let operation = load(&operation.public_key).await?;
    if operation.cancel_requested {
        finish(
            &operation,
            STATE_CANCELLED,
            None,
            None,
            json!({ "reason": "cancelled_before_effect" }),
        )
        .await?;
        return Ok(());
    }
    let plan = plan_for(&operation)?;

    if operation.kind == KIND_UPDATE {
        return update_operation::apply(&operation, &plan, provider).await;
    }

    if operation.kind == KIND_UPDATE_CHECK {
        let (Some(workspace), Some(applications)) = (provider.workspace(), provider.applications()) else {
            finish(
                &operation,
                STATE_FAILED,
                Some("provider_unavailable"),
                None,
                json!({ "reason": "no provider can inspect the installed copies" }),
            )
            .await?;
            return Ok(());
        };
        let check = plan
            .update_check
            .as_ref()
            .ok_or_else(|| OperationError::Invalid("the update check plan is missing".to_owned()))?;
        let paths = DesktopPaths::from_data_dir(workspace);
        match crate::services::updates::run_check(&paths, applications, check).await {
            Ok(results) => {
                if !transition(
                    &operation,
                    STATE_APPLYING,
                    STATE_VERIFYING,
                    Some("verify"),
                    "update_checked",
                    json!({ "targetCount": results.len() }),
                )
                .await?
                {
                    return Ok(());
                }
                let operation = load(&operation.public_key).await?;
                if !transition(
                    &operation,
                    STATE_VERIFYING,
                    STATE_PUBLISHING,
                    Some("publish"),
                    "verified",
                    json!({ "targetCount": results.len() }),
                )
                .await?
                {
                    return Ok(());
                }
                let operation = load(&operation.public_key).await?;
                finish(
                    &operation,
                    STATE_SUCCEEDED,
                    None,
                    Some(1000),
                    json!({ "observation": "exact", "updateResults": results }),
                )
                .await?;
            }
            Err(Failure::Known(code)) => {
                finish(&operation, STATE_FAILED, Some(&code), None, json!({ "failure": code })).await?;
            }
            Err(Failure::Unknown(reason)) => {
                transition(
                    &operation,
                    STATE_APPLYING,
                    STATE_NEEDS_REPAIR,
                    Some("reconcile"),
                    "provider_uncertain",
                    json!({ "reason": reason }),
                )
                .await?;
            }
        }
        return Ok(());
    }

    let applied = if operation.kind == KIND_SOURCE_CHANGE {
        provider.apply_source(&plan).await
    } else if operation.kind == KIND_CATALOG_SYNC {
        provider.apply_catalog(&plan).await
    } else if operation.kind == KIND_DIRECTORY_SYNC {
        provider.apply_directory(&plan).await
    } else {
        provider.apply(&plan).await
    };
    // Pressing Cancel meanwhile changes the revision.
    let operation = load(&operation.public_key).await?;
    match applied {
        Ok(observation) => {
            if !transition(
                &operation,
                STATE_APPLYING,
                STATE_VERIFYING,
                Some("verify"),
                "provider_returned",
                json!({ "observation": observation.as_str() }),
            )
            .await?
            {
                return Ok(());
            }
            let operation = load(&operation.public_key).await?;
            let observed = if operation.kind == KIND_SOURCE_CHANGE {
                provider.observe_source(&plan).await
            } else if operation.kind == KIND_CATALOG_SYNC {
                provider.observe_catalog(&plan).await
            } else if operation.kind == KIND_DIRECTORY_SYNC {
                provider.observe_directory(&plan).await
            } else {
                provider.observe(&plan).await
            };
            if agrees(&operation.kind, observation) && agrees(&operation.kind, observed) {
                transition(
                    &operation,
                    STATE_VERIFYING,
                    STATE_PUBLISHING,
                    Some("publish"),
                    "verified",
                    json!({ "observation": observed.as_str() }),
                )
                .await?;
                let operation = load(&operation.public_key).await?;
                match provider.complete(&plan).await {
                    Ok(()) => {
                        finish(
                            &operation,
                            STATE_SUCCEEDED,
                            None,
                            Some(1000),
                            json!({ "observation": observed.as_str() }),
                        )
                        .await?;
                    }
                    Err(Failure::Known(code)) => {
                        transition(
                            &operation,
                            STATE_PUBLISHING,
                            STATE_NEEDS_REPAIR,
                            Some("reconcile"),
                            "publication_failed",
                            json!({ "reason": code }),
                        )
                        .await?;
                    }
                    Err(Failure::Unknown(reason)) => {
                        transition(
                            &operation,
                            STATE_PUBLISHING,
                            STATE_NEEDS_REPAIR,
                            Some("reconcile"),
                            "publication_uncertain",
                            json!({ "reason": reason }),
                        )
                        .await?;
                    }
                }
            } else {
                transition(
                    &operation,
                    STATE_VERIFYING,
                    STATE_NEEDS_REPAIR,
                    Some("reconcile"),
                    "observation_mismatch",
                    json!({ "observation": observed.as_str() }),
                )
                .await?;
            }
        }
        Err(Failure::Known(code)) => {
            finish(&operation, STATE_FAILED, Some(&code), None, json!({ "failure": code })).await?;
        }
        Err(Failure::Unknown(reason)) => {
            transition(
                &operation,
                STATE_APPLYING,
                STATE_NEEDS_REPAIR,
                Some("reconcile"),
                "provider_uncertain",
                json!({ "reason": reason }),
            )
            .await?;
        }
    }
    Ok(())
}

async fn reconcile_operation<P: OperationProvider>(operation: Operation, provider: &P) -> Result<(), OperationError> {
    if !transition(
        &operation,
        STATE_QUEUED_RECONCILE,
        STATE_RECONCILING,
        Some("reconcile"),
        "reconciling",
        json!({}),
    )
    .await?
    {
        return Ok(());
    }
    let operation = load(&operation.public_key).await?;
    let plan = plan_for(&operation)?;
    if operation.kind == KIND_UPDATE {
        return update_operation::reconcile(&operation, &plan, provider).await;
    }
    let observed = if operation.kind == KIND_SOURCE_CHANGE {
        provider.observe_source(&plan).await
    } else if operation.kind == KIND_CATALOG_SYNC {
        provider.observe_catalog(&plan).await
    } else if operation.kind == KIND_DIRECTORY_SYNC {
        provider.observe_directory(&plan).await
    } else {
        provider.observe(&plan).await
    };
    // Only an acceptance of changed files can be observed as absent here.
    let undo = match operation.kind.as_str() {
        KIND_REMOVE if observed == Observation::Exact => Some("interrupted_removal"),
        KIND_CHECK if observed == Observation::Absent => Some("interrupted_acceptance"),
        _ => None,
    };
    if undo.is_none() && agrees(&operation.kind, observed) {
        match provider.complete(&plan).await {
            Ok(()) => {
                finish(
                    &operation,
                    STATE_SUCCEEDED,
                    None,
                    Some(1000),
                    json!({ "observation": observed.as_str(), "reconciled": true }),
                )
                .await?;
            }
            Err(Failure::Known(code)) => {
                transition(
                    &operation,
                    STATE_RECONCILING,
                    STATE_NEEDS_REPAIR,
                    Some("reconcile"),
                    "publication_failed",
                    json!({ "reason": code }),
                )
                .await?;
            }
            Err(Failure::Unknown(reason)) => {
                transition(
                    &operation,
                    STATE_RECONCILING,
                    STATE_NEEDS_REPAIR,
                    Some("reconcile"),
                    "publication_uncertain",
                    json!({ "reason": reason }),
                )
                .await?;
            }
        }
    } else if undo.is_some() {
        match provider.restore(&plan).await {
            Ok(()) => {
                finish(
                    &operation,
                    STATE_FAILED,
                    undo,
                    None,
                    json!({ "observation": observed.as_str(), "restored": true }),
                )
                .await?;
            }
            Err(Failure::Known(code)) => {
                transition(
                    &operation,
                    STATE_RECONCILING,
                    STATE_NEEDS_REPAIR,
                    Some("reconcile"),
                    "restore_failed",
                    json!({ "reason": code }),
                )
                .await?;
            }
            Err(Failure::Unknown(reason)) => {
                transition(
                    &operation,
                    STATE_RECONCILING,
                    STATE_NEEDS_REPAIR,
                    Some("reconcile"),
                    "restore_uncertain",
                    json!({ "reason": reason }),
                )
                .await?;
            }
        }
    } else if observed == Observation::Absent && operation.kind == KIND_INSTALL {
        let _ = provider.restore(&plan).await;
        finish(
            &operation,
            STATE_FAILED,
            Some("provider_reported_absent"),
            None,
            json!({ "observation": observed.as_str() }),
        )
        .await?;
    } else {
        transition(
            &operation,
            STATE_RECONCILING,
            STATE_NEEDS_REPAIR,
            Some("reconcile"),
            "reconcile_unresolved",
            json!({ "observation": observed.as_str() }),
        )
        .await?;
    }
    Ok(())
}

fn agrees(kind: &str, observation: Observation) -> bool {
    match kind {
        KIND_INSTALL => observation == Observation::Exact,
        KIND_REMOVE => observation == Observation::Absent,
        KIND_CHECK => true,
        KIND_SOURCE_CHANGE | KIND_CATALOG_SYNC | KIND_DIRECTORY_SYNC | KIND_UPDATE_CHECK => {
            observation == Observation::Exact
        }
        _ => false,
    }
}

pub(crate) async fn finish(
    operation: &Operation,
    state: &str,
    error: Option<&str>,
    progress: Option<i64>,
    checkpoint: Value,
) -> Result<(), OperationError> {
    db::transaction(async |_| finish_now(operation, state, error, progress, &checkpoint).await).await?;
    Ok(())
}

/// End an operation inside the caller's transaction.
pub(crate) async fn finish_now(
    operation: &Operation,
    state: &str,
    error: Option<&str>,
    progress: Option<i64>,
    checkpoint: &Value,
) -> laravel::Result<()> {
    let public_key = operation.public_key.clone();
    let previous_state = &operation.state;
    let checkpoint = checkpoint.to_string();
    let updated = db::query!(
        "UPDATE operations SET state = {state}, phase = NULL, error_code = {error}, progress_permille = {progress}, checkpoint_json = {checkpoint}, finished_at = CURRENT_TIMESTAMP, revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
         WHERE public_key = {public_key} AND state = {previous_state}"
    )
    .update()
    .await?;
    if updated > 0 {
        append_event(operation.id, state, state, None, json!({}))
            .await
            .map_err(|error| laravel::Error::msg(error.to_string()))?;
    }
    Ok(())
}

pub(crate) async fn transition(
    operation: &Operation,
    from: &str,
    to: &str,
    phase: Option<&str>,
    event: &str,
    data: Value,
) -> Result<bool, OperationError> {
    let public_key = operation.public_key.clone();
    let revision = operation.revision;
    let phase = phase.map(str::to_owned);
    let updated = db::transaction(async |_| {
        let updated = db::query!(
            "UPDATE operations SET state = {to}, phase = {phase}, revision = revision + 1, updated_at = CURRENT_TIMESTAMP \
             WHERE public_key = {public_key} AND state = {from} AND revision = {revision}"
        )
        .update()
        .await?;
        if updated > 0 {
            append_event(operation.id, event, to, phase.as_deref(), data).await?;
        }
        Ok::<u64, laravel::Error>(updated)
    })
    .await?;
    Ok(updated > 0)
}

pub(crate) async fn append_event(
    operation_id: u64,
    event: &str,
    state: &str,
    phase: Option<&str>,
    data: Value,
) -> Result<(), OperationError> {
    let data_json = serde_json::to_string(&data)?;
    let phase = phase.map(str::to_owned);
    let recorded_at = laravel::now();
    db::query!(
        "INSERT INTO operation_events (operation_id, seq, event, state, phase, data_json, recorded_at) \
         SELECT {operation_id}, COALESCE(MAX(seq), 0) + 1, {event}, {state}, {phase}, {data_json}, {recorded_at} \
         FROM operation_events WHERE operation_id = {operation_id}"
    )
    .insert()
    .await?;
    Ok(())
}

async fn first_in_state(state: &str) -> Result<Option<Operation>, OperationError> {
    Ok(Operation::query()
        .filter(Operation::state.eq(state))
        .order_by(Operation::created_at.asc())
        .order_by(Operation::id.asc())
        .first()
        .await?)
}

pub(crate) async fn load(public_key: &str) -> Result<Operation, OperationError> {
    Operation::query()
        .filter(Operation::public_key.eq(public_key))
        .first()
        .await?
        .ok_or_else(|| OperationError::Invalid("unknown operation".to_owned()))
}

fn plan_for(operation: &Operation) -> Result<Plan, OperationError> {
    let plan_json = operation
        .plan_json
        .as_deref()
        .ok_or_else(|| OperationError::Invalid("the operation has no plan".to_owned()))?;
    Ok(serde_json::from_str(plan_json)?)
}

fn is_terminal(state: &str) -> bool {
    matches!(state, STATE_SUCCEEDED | STATE_FAILED | STATE_CANCELLED)
}

fn validate_key(name: &str, value: &str) -> Result<(), OperationError> {
    if value.len() != 32
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(OperationError::Invalid(format!(
            "{name} must be a 32-character lowercase key"
        )));
    }
    Ok(())
}

fn validate_label(value: &str) -> Result<(), OperationError> {
    if value.trim().is_empty() || value.chars().count() > 96 || value.chars().any(char::is_control) {
        return Err(OperationError::Invalid(
            "the operation label is empty or too long".to_owned(),
        ));
    }
    Ok(())
}

fn validate_marker(value: &str) -> Result<(), OperationError> {
    if value.is_empty()
        || value.len() > 64
        || !value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'))
    {
        return Err(OperationError::Invalid(
            "the marker must be a simple file name".to_owned(),
        ));
    }
    Ok(())
}

async fn wake_executor() {
    if let Ok(state) = laravel::resolve::<OperationsState>().await {
        state.wake();
    }
}

/// The unresolved refresh operation for one source, if any.
pub async fn unresolved_catalog_sync(source_key: &str) -> Result<Option<Operation>, OperationError> {
    Ok(Operation::query()
        .filter(Operation::source_key.eq(source_key))
        .filter(Operation::kind.eq(KIND_CATALOG_SYNC))
        .filter(
            Operation::state.is_in(
                [
                    STATE_QUEUED_PLAN,
                    STATE_PLANNING,
                    STATE_AWAITING_REVIEW,
                    STATE_QUEUED_APPLY,
                    STATE_APPLYING,
                    STATE_VERIFYING,
                    STATE_PUBLISHING,
                    STATE_NEEDS_REPAIR,
                    STATE_QUEUED_RECONCILE,
                    STATE_RECONCILING,
                ]
                .map(str::to_owned)
                .to_vec(),
            ),
        )
        .order_by(Operation::id.desc())
        .first()
        .await?)
}

/// The unresolved operation that currently owns one installation slot, if any.
pub async fn unresolved_for_installation(installation_key: &str) -> Result<Option<Operation>, OperationError> {
    Ok(Operation::query()
        .filter(Operation::installation_key.eq(installation_key))
        .filter(
            Operation::state.is_in(
                [
                    STATE_QUEUED_PLAN,
                    STATE_PLANNING,
                    STATE_AWAITING_CHOICE,
                    STATE_AWAITING_REVIEW,
                    STATE_QUEUED_APPLY,
                    STATE_APPLYING,
                    STATE_VERIFYING,
                    STATE_PUBLISHING,
                    STATE_NEEDS_REPAIR,
                    STATE_QUEUED_RECONCILE,
                    STATE_RECONCILING,
                ]
                .map(str::to_owned)
                .to_vec(),
            ),
        )
        .order_by(Operation::id.desc())
        .first()
        .await?)
}

/// The open update operation of each given installation.
pub async fn open_updates(
    installation_keys: Vec<String>,
) -> Result<std::collections::HashMap<String, String>, OperationError> {
    if installation_keys.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    Ok(Operation::query()
        .filter(Operation::kind.eq(KIND_UPDATE))
        .filter(Operation::installation_key.is_in(installation_keys))
        .filter(Operation::state.is_in(nonterminal_states()))
        .get()
        .await?
        .into_iter()
        .filter_map(|operation| Some((operation.installation_key?, operation.public_key)))
        .collect())
}

/// Cancel an unapplied pending plan for this installation so a new action can
/// replace it; an operation already applying or uncertain is returned instead.
pub async fn supersede_pending_plan(
    installation_key: &str,
    desired_kind: &str,
) -> Result<Option<Operation>, OperationError> {
    let Some(existing) = unresolved_for_installation(installation_key).await? else {
        return Ok(None);
    };
    if existing.kind == desired_kind {
        return Ok(Some(existing));
    }
    if matches!(
        existing.state.as_str(),
        STATE_QUEUED_PLAN | STATE_PLANNING | STATE_AWAITING_CHOICE | STATE_AWAITING_REVIEW
    ) {
        let _ = cancel(&existing.public_key, existing.revision, None).await;
        return Ok(None);
    }
    Ok(Some(existing))
}

pub async fn visible_counts() -> Result<(u64, u64), OperationError> {
    let active = Operation::query()
        .filter(
            Operation::state.is_in(
                [
                    STATE_QUEUED_PLAN,
                    STATE_PLANNING,
                    STATE_AWAITING_CHOICE,
                    STATE_AWAITING_REVIEW,
                    STATE_QUEUED_APPLY,
                    STATE_APPLYING,
                    STATE_VERIFYING,
                    STATE_PUBLISHING,
                    STATE_QUEUED_RECONCILE,
                    STATE_RECONCILING,
                ]
                .map(str::to_owned)
                .to_vec(),
            ),
        )
        .count()
        .await?;
    let attention = Operation::query()
        .filter(Operation::state.eq(STATE_NEEDS_REPAIR))
        .count()
        .await?;
    Ok((active, attention))
}

#[cfg(all(test, unix))]
mod staging_cleanup_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn staging_removal_retries_a_transient_permission_error() {
        let root = std::env::temp_dir().join(format!("aio-staging-retry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("guest")).unwrap();
        std::fs::write(root.join("guest").join("input"), b"payload").unwrap();
        let mut permissions = std::fs::metadata(&root).unwrap().permissions();
        permissions.set_mode(0o500);
        std::fs::set_permissions(&root, permissions).unwrap();
        let unlock = root.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(350));
            let mut permissions = std::fs::metadata(&unlock).unwrap().permissions();
            permissions.set_mode(0o700);
            std::fs::set_permissions(&unlock, permissions).unwrap();
        });
        remove_staging(&root, "test").await;
        assert!(!root.exists());
    }
}
