use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::services::library::{generate_key, sha256_hex};

#[model]
pub struct InstallationUpdate {
    pub id: u64,
    pub installation_key: String,
    #[default]
    pub receipt_generation: i64,
    pub receipt_digest: Option<String>,
    pub stream_digest: Option<String>,
    pub checked_at: Option<Timestamp>,
    pub verified_at: Option<Timestamp>,
    pub valid_until: Option<Timestamp>,
    #[default]
    pub status: String,
    pub reason_code: Option<String>,
    pub last_error_code: Option<String>,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub generation: Option<String>,
    pub offer_key: Option<String>,
    pub candidate_version: Option<String>,
    pub artifact_pin: Option<String>,
    pub decision_digest: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[factory(InstallationUpdate)]
pub struct InstallationUpdateFactory;

impl InstallationUpdateFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<InstallationUpdate> {
        let key = generate_key();
        create!(InstallationUpdate {
            installation_key: key.clone(),
            receipt_generation: 1,
            receipt_digest: Some(sha256_hex(format!("receipt:{key}"))),
            stream_digest: Some(sha256_hex(format!("stream:{key}"))),
            checked_at: Some(laravel::now()),
            verified_at: Some(laravel::now()),
            valid_until: Some(laravel::now()),
            status: "not_checked".to_owned(),
            reason_code: None,
            last_error_code: None,
            source_key: None,
            source_revision: None,
            generation: None,
            offer_key: None,
            candidate_version: None,
            artifact_pin: None,
            decision_digest: None,
        })
    }
}
