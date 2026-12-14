use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::services::library::{generate_key, sha256_hex};

#[model]
pub struct Source {
    pub id: u64,
    pub public_key: String,
    pub kind: String,
    pub profile: String,
    pub label: String,
    pub endpoint_key: String,
    pub config_json: String,
    pub revision: i64,
    pub enabled: bool,
    pub retired_at: Option<Timestamp>,
    pub trust: String,
    pub verification_json: String,
    pub managed: bool,
    pub preset_id: Option<String>,
    pub preset_sequence: Option<i64>,
    pub preset_digest: Option<String>,
    pub locally_edited: bool,
    pub active_generation: Option<String>,
    pub last_attempt_at: Option<Timestamp>,
    pub last_success_at: Option<Timestamp>,
    pub last_error_code: Option<String>,
    pub etag: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[factory(Source)]
pub struct SourceFactory;

impl SourceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Source> {
        let key = generate_key();
        create!(Source {
            public_key: key.clone(),
            kind: "portable".to_owned(),
            profile: "portable".to_owned(),
            label: fake.word(),
            endpoint_key: sha256_hex(format!("endpoint:{key}")),
            config_json: r#"{"schema":1,"base_url":"https://example.com/","options":{"index_path":"index.json"}}"#
                .to_owned(),
            revision: 1,
            enabled: true,
            retired_at: None,
            trust: "pinned".to_owned(),
            verification_json: r#"{"scheme":"ed25519","key_id":"fixture","public_key":""}"#.to_owned(),
            managed: true,
            preset_id: None,
            preset_sequence: None,
            preset_digest: None,
            locally_edited: false,
            active_generation: None,
            last_attempt_at: None,
            last_success_at: None,
            last_error_code: None,
            etag: None,
        })
    }

    pub fn disabled(self) -> Self {
        self.state(|source, _| source.enabled(false))
    }

    pub fn retired(self) -> Self {
        self.state(|source, _| source.enabled(false).retired_at(Some(laravel::now())))
    }

    pub fn unmanaged(self) -> Self {
        self.state(|source, _| source.managed(false))
    }
}
