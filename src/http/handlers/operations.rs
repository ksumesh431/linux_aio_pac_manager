use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::models::{Operation, OperationEvent};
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
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationDetail {
    #[serde(flatten)]
    pub row: OperationRow,
    pub review: Option<Review>,
    pub choices: Vec<String>,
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
        })
    } else {
        None
    };
    let choices = plan.map(|plan| plan.choices).unwrap_or_default();

    let detail = OperationDetail {
        row: OperationRow::from(operation),
        review,
        choices,
        events: events.into_iter().map(OperationEventRow::from).collect(),
    };

    Ok(inertia::render("Activity/Show", props! { operation => detail }))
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
