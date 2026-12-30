use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel_rust_tauri::Tauri;
use serde::{Deserialize, Serialize};

use crate::models::{Installation, Operation, OperationEvent};
use crate::services::operations::{self, Plan};

#[derive(Debug, Deserialize)]
pub struct OperationKey {
    pub key: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailureView {
    pub code: String,
    pub detail: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationRow {
    pub operation_key: String,
    pub revision: i64,
    pub kind: String,
    pub label: String,
    pub state: String,
    pub phase: Option<String>,
    pub progress_permille: Option<i64>,
    pub can_cancel: bool,
    pub can_reconcile: bool,
    pub updated_at: laravel::time::Timestamp,
    pub failure: Option<FailureView>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationStatus {
    pub state: String,
    pub phase: Option<String>,
    pub revision: i64,
    pub progress_permille: Option<i64>,
    pub failure: Option<FailureView>,
    pub can_cancel: bool,
    pub can_reconcile: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationEventRow {
    pub seq: i64,
    pub event: String,
    pub state: String,
    pub phase: Option<String>,
    pub recorded_at: laravel::time::Timestamp,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub plan_digest: String,
    pub expires_at: Option<laravel::time::Timestamp>,
    pub marker: String,
    pub kind: String,
    pub choice: Option<String>,
    pub choices: Vec<String>,
    pub required_acknowledgements: Vec<String>,
    pub install: Option<crate::services::installations::InstallPlan>,
    pub tar: Option<crate::services::installations::TarPlan>,
    pub flatpak: Option<crate::services::installations::FlatpakInstallPlan>,
    pub deb: Option<crate::services::installations::DebInstallPlan>,
    pub dnf: Option<crate::services::installations::RpmInstallPlan>,
    pub pacman: Option<crate::services::installations::PacmanInstallPlan>,
    pub apk: Option<crate::services::installations::ApkInstallPlan>,
    pub xbps: Option<crate::services::installations::XbpsInstallPlan>,
    pub slackware: Option<crate::services::installations::SlackInstallPlan>,
    pub recipe: Option<crate::services::installations::RecipePlan>,
    pub removal: Option<crate::services::installations::RemovePlan>,
    pub check: Option<crate::services::installations::CheckPlan>,
    pub source: Option<crate::services::sources::SourceChangePlan>,
    pub catalog: Option<crate::services::catalog::CatalogSyncPlan>,
    pub directory: Option<crate::services::directory::DirectorySyncPlan>,
    pub selection: Option<crate::services::selection::SelectionEvidence>,
    pub update_check: Option<crate::services::updates::UpdateCheckPlan>,
    pub update: Option<crate::services::update_operation::UpdatePlan>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationAction {
    pub installation_key: String,
    pub revision: i64,
    pub name: String,
    pub state: String,
    pub problem_code: Option<String>,
    pub can_open: bool,
    pub can_reveal: bool,
    pub can_remove: bool,
    pub can_check: bool,
    pub can_accept_changes: bool,
    pub can_remove_missing: bool,
    pub removal_mode: Option<&'static str>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationDetail {
    #[serde(flatten)]
    pub row: OperationRow,
    pub review: Option<Review>,
    pub choices: Vec<String>,
    pub install: Option<crate::services::installations::InstallPlan>,
    pub tar: Option<crate::services::installations::TarPlan>,
    pub flatpak: Option<crate::services::installations::FlatpakInstallPlan>,
    pub deb: Option<crate::services::installations::DebInstallPlan>,
    pub dnf: Option<crate::services::installations::RpmInstallPlan>,
    pub pacman: Option<crate::services::installations::PacmanInstallPlan>,
    pub apk: Option<crate::services::installations::ApkInstallPlan>,
    pub xbps: Option<crate::services::installations::XbpsInstallPlan>,
    pub slackware: Option<crate::services::installations::SlackInstallPlan>,
    pub recipe: Option<crate::services::installations::RecipePlan>,
    pub removal: Option<crate::services::installations::RemovePlan>,
    pub check: Option<crate::services::installations::CheckPlan>,
    pub source: Option<crate::services::sources::SourceChangePlan>,
    pub catalog: Option<crate::services::catalog::CatalogSyncPlan>,
    pub directory: Option<crate::services::directory::DirectorySyncPlan>,
    pub selection: Option<crate::services::selection::SelectionEvidence>,
    pub update_check: Option<crate::services::updates::UpdateCheckPlan>,
    pub update: Option<crate::services::update_operation::UpdatePlan>,
    pub update_results: Vec<crate::services::updates::UpdateCheckResult>,
    pub installation: Option<InstallationAction>,
    pub events: Vec<OperationEventRow>,
}

pub async fn index() -> laravel::Result<Page> {
    let operations = Operation::query()
        .order_by(Operation::created_at.desc())
        .order_by(Operation::id.desc())
        .paginate(30)
        .await?
        .map(OperationRow::from);

    Ok(inertia::render("Activity/Index", props! { operations }))
}

pub async fn show(Params(key): Params<OperationKey>) -> laravel::Result<Page> {
    let operation = Operation::query()
        .filter(Operation::public_key.eq(&key.key))
        .first_or_fail()
        .await?;
    let events = OperationEvent::query()
        .filter(OperationEvent::operation_id.eq(operation.id))
        .order_by(OperationEvent::seq.asc())
        .limit(50)
        .get()
        .await?;

    let plan = operation
        .plan_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<Plan>(json).ok());
    let review = if matches!(
        operation.state.as_str(),
        operations::STATE_AWAITING_REVIEW | operations::STATE_AWAITING_CHOICE
    ) {
        plan.as_ref().map(|plan| Review {
            plan_digest: operation.plan_digest.clone().unwrap_or_default(),
            expires_at: operation.expires_at,
            marker: plan.marker.clone(),
            kind: plan.kind.clone(),
            choice: plan.choice.clone(),
            choices: plan.choices.clone(),
            required_acknowledgements: plan.required_acknowledgements.clone(),
            install: plan.install.clone(),
            tar: plan.tar.clone(),
            flatpak: plan.flatpak.clone(),
            deb: plan.deb.clone(),
            dnf: plan.dnf.clone(),
            pacman: plan.pacman.clone(),
            apk: plan.apk.as_deref().cloned(),
            xbps: plan.xbps.as_deref().cloned(),
            slackware: plan.slackware.as_deref().cloned(),
            recipe: plan.recipe.clone(),
            removal: plan.removal.clone(),
            check: plan.check.clone(),
            source: plan.source.clone(),
            catalog: plan.catalog.clone(),
            directory: plan.directory.clone(),
            selection: plan.selection.clone(),
            update_check: plan.update_check.clone(),
            update: plan.update.clone(),
        })
    } else {
        None
    };
    let install = plan.as_ref().and_then(|plan| plan.install.clone());
    let tar = plan.as_ref().and_then(|plan| plan.tar.clone());
    let flatpak = plan.as_ref().and_then(|plan| plan.flatpak.clone());
    let deb = plan.as_ref().and_then(|plan| plan.deb.clone());
    let dnf = plan.as_ref().and_then(|plan| plan.dnf.clone());
    let pacman = plan.as_ref().and_then(|plan| plan.pacman.clone());
    let apk = plan.as_ref().and_then(|plan| plan.apk.as_deref().cloned());
    let xbps = plan.as_ref().and_then(|plan| plan.xbps.as_deref().cloned());
    let slackware = plan.as_ref().and_then(|plan| plan.slackware.as_deref().cloned());
    let recipe = plan.as_ref().and_then(|plan| plan.recipe.clone());
    let removal = plan.as_ref().and_then(|plan| plan.removal.clone());
    let check = plan.as_ref().and_then(|plan| plan.check.clone());
    let source = plan.as_ref().and_then(|plan| plan.source.clone());
    let catalog = plan.as_ref().and_then(|plan| plan.catalog.clone());
    let directory = plan.as_ref().and_then(|plan| plan.directory.clone());
    let selection = plan.as_ref().and_then(|plan| plan.selection.clone());
    let update_check = plan.as_ref().and_then(|plan| plan.update_check.clone());
    let update = plan.as_ref().and_then(|plan| plan.update.clone());
    let update_results = if operation.kind == operations::KIND_UPDATE_CHECK {
        operation
            .checkpoint_json
            .as_deref()
            .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
            .and_then(|value| value.get("updateResults").cloned())
            .and_then(|value| serde_json::from_value::<Vec<crate::services::updates::UpdateCheckResult>>(value).ok())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let choices = plan.map(|plan| plan.choices).unwrap_or_default();
    let installation_key = install
        .as_ref()
        .map(|plan| plan.installation_key.clone())
        .or_else(|| tar.as_ref().map(|plan| plan.installation_key.clone()))
        .or_else(|| flatpak.as_ref().map(|plan| plan.installation_key.clone()))
        .or_else(|| deb.as_ref().map(|plan| plan.installation_key.clone()))
        .or_else(|| dnf.as_ref().map(|plan| plan.installation_key.clone()))
        .or_else(|| pacman.as_ref().map(|plan| plan.installation_key.clone()))
        .or_else(|| apk.as_ref().map(|plan| plan.installation_key.clone()))
        .or_else(|| xbps.as_ref().map(|plan| plan.installation_key.clone()))
        .or_else(|| slackware.as_ref().map(|plan| plan.installation_key.clone()))
        .or_else(|| recipe.as_ref().map(|plan| plan.installation_key.clone()))
        .or_else(|| removal.as_ref().map(|plan| plan.installation_key.clone()))
        .or_else(|| check.as_ref().map(|plan| plan.installation_key.clone()))
        .or_else(|| update.as_ref().map(|plan| plan.installation_key.clone()));

    let installation = match installation_key {
        Some(key) => Installation::query()
            .filter(Installation::public_key.eq(&key))
            .first()
            .await?
            .map(|installation| InstallationAction {
                can_open: installation.state == "installed",
                can_reveal: installation.state == "installed",
                can_remove: installation.removal_mode() == Some("remove"),
                can_check: matches!(installation.state.as_str(), "installed" | "needs_repair"),
                can_accept_changes: installation.can_accept_changes(),
                can_remove_missing: matches!(installation.removal_mode(), Some("missing_entry" | "forget")),
                removal_mode: installation.removal_mode(),
                problem_code: installation.problem_code,
                installation_key: installation.public_key,
                revision: installation.revision,
                name: installation.display_name,
                state: installation.state,
            }),
        None => None,
    };

    let detail = OperationDetail {
        row: OperationRow::from(operation),
        review,
        choices,
        install,
        tar,
        flatpak,
        deb,
        dnf,
        pacman,
        apk,
        xbps,
        slackware,
        recipe,
        removal,
        check,
        source,
        catalog,
        directory,
        selection,
        update_check,
        update,
        update_results,
        installation,
        events: events.into_iter().map(OperationEventRow::from).collect(),
    };

    Ok(inertia::render("Activity/Show", props! { operation => detail }))
}

pub async fn log(Params(key): Params<OperationKey>, tauri: Inject<Tauri>) -> laravel::Result<String> {
    let _ = Operation::query()
        .filter(Operation::public_key.eq(&key.key))
        .first_or_fail()
        .await?;
    let data_dir = tauri.data_dir()?;
    Ok(crate::services::operation_log::read_tail(&data_dir, &key.key))
}

pub async fn status(Params(key): Params<OperationKey>) -> laravel::Result<Json<OperationStatus>> {
    let operation = Operation::query()
        .filter(Operation::public_key.eq(&key.key))
        .first_or_fail()
        .await?;
    let row = OperationRow::from(operation);
    Ok(Json(OperationStatus {
        state: row.state,
        phase: row.phase,
        revision: row.revision,
        progress_permille: row.progress_permille,
        failure: row.failure,
        can_cancel: row.can_cancel,
        can_reconcile: row.can_reconcile,
    }))
}

pub(crate) fn conflict(error: operations::OperationError) -> laravel::Result<Redirect> {
    match error {
        operations::OperationError::Conflict(message) | operations::OperationError::Invalid(message) => {
            Ok(Redirect::back().with("status", message))
        }
        other => Err(laravel::Error::msg(other.to_string())),
    }
}

impl From<Operation> for OperationRow {
    fn from(operation: Operation) -> Self {
        let failure = operation.error_code.map(|code| FailureView {
            code,
            detail: operation
                .error_detail_json
                .as_deref()
                .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
                .and_then(|detail| {
                    detail
                        .get("reason")
                        .or_else(|| detail.get("failure"))
                        .and_then(|value| value.as_str())
                        .map(str::to_owned)
                }),
        });
        let can_cancel = matches!(
            operation.state.as_str(),
            operations::STATE_QUEUED_PLAN
                | operations::STATE_PLANNING
                | operations::STATE_AWAITING_CHOICE
                | operations::STATE_AWAITING_REVIEW
                | operations::STATE_QUEUED_APPLY
                | operations::STATE_APPLYING
                | operations::STATE_VERIFYING
                | operations::STATE_PUBLISHING
        );
        let can_reconcile = operation.state == operations::STATE_NEEDS_REPAIR;

        Self {
            operation_key: operation.public_key,
            revision: operation.revision,
            kind: operation.kind,
            label: operation.display_label,
            state: operation.state,
            phase: operation.phase,
            progress_permille: operation.progress_permille,
            can_cancel,
            can_reconcile,
            updated_at: operation.updated_at,
            failure,
        }
    }
}

impl From<OperationEvent> for OperationEventRow {
    fn from(event: OperationEvent) -> Self {
        Self {
            seq: event.seq,
            event: event.event,
            state: event.state,
            phase: event.phase,
            recorded_at: event.recorded_at,
        }
    }
}
