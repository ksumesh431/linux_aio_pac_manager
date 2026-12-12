use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Dates, Timestamp, ToSpan};

use crate::services::library::{generate_key, sha256_hex};

#[model]
pub struct Operation {
    pub id: u64,
    pub public_key: String,
    pub request_key: String,
    pub request_digest: String,
    pub kind: String,
    pub state: String,
    pub revision: i64,
    pub phase: Option<String>,
    pub cancel_requested: bool,
    pub installation_key: Option<String>,
    pub source_key: Option<String>,
    pub display_label: String,
    pub intent_json: String,
    pub plan_json: Option<String>,
    pub plan_digest: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub confirmed_at: Option<Timestamp>,
    pub checkpoint_json: Option<String>,
    pub progress_permille: Option<i64>,
    pub error_code: Option<String>,
    pub error_detail_json: Option<String>,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct OperationEvent {
    pub id: u64,
    pub operation_id: u64,
    pub seq: i64,
    pub event: String,
    pub state: String,
    pub phase: Option<String>,
    pub data_json: Option<String>,
    pub recorded_at: Timestamp,
}

#[factory(Operation)]
pub struct OperationFactory;

impl OperationFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Operation> {
        let request = generate_key();
        create!(Operation {
            public_key: generate_key(),
            request_digest: sha256_hex(format!("intent:{request}")),
            request_key: request,
            kind: "install".to_owned(),
            state: "queued_plan".to_owned(),
            revision: 1,
            phase: None,
            cancel_requested: false,
            installation_key: None,
            source_key: None,
            display_label: fake.word(),
            intent_json: r#"{"marker":"fixture"}"#.to_owned(),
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
    }

    pub fn named(self, name: &'static str) -> Self {
        self.state(move |operation, _| operation.display_label(name.to_owned()))
    }

    pub fn review(self, plan_json: &str, digest: &str) -> Self {
        let plan_json = plan_json.to_owned();
        let digest = digest.to_owned();
        self.state(move |operation, _| {
            operation
                .state("awaiting_review".to_owned())
                .plan_json(plan_json.clone())
                .plan_digest(digest.clone())
                .expires_at(Some(laravel::now().plus(15.minutes()).timestamp()))
        })
    }

    pub fn applying(self, plan_json: &str) -> Self {
        let plan_json = plan_json.to_owned();
        self.state(move |operation, _| {
            operation
                .state("applying".to_owned())
                .plan_json(plan_json.clone())
                .started_at(Some(laravel::now()))
        })
    }

    pub fn needs_repair(self, plan_json: &str) -> Self {
        let plan_json = plan_json.to_owned();
        self.state(move |operation, _| {
            operation
                .state("needs_repair".to_owned())
                .plan_json(plan_json.clone())
                .started_at(Some(laravel::now()))
        })
    }
}
