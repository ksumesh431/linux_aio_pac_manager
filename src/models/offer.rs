use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::services::library::{generate_key, sha256_hex};

#[model]
pub struct Offer {
    pub id: u64,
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

#[factory(Offer)]
pub struct OfferFactory;

impl OfferFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Offer> {
        let key = generate_key();
        create!(Offer {
            source_id: 1,
            generation: generate_key(),
            offer_key: sha256_hex(format!("offer:{key}")),
            app_key: sha256_hex(format!("app:{key}")),
            provider: "appimage".to_owned(),
            profile: "portable".to_owned(),
            native_id: format!("org.example.{}", fake.word()),
            version: "1.0.0".to_owned(),
            arch: "x86_64".to_owned(),
            channel: "local".to_owned(),
            display_name: fake.word(),
            summary: None,
            group_name: None,
            group_summary: None,
            canonical_id: None,
            edition: None,
            release_line: None,
            auto_allowed: false,
            group_registry_version: 0,
            aliases_json: "[]".to_owned(),
            icon_digest: None,
            artifact_pin: sha256_hex(format!("artifact:{key}")),
            download_bytes: Some(1024),
            installed_bytes: None,
            metadata_json: r#"{"artifact_path":"clock.AppImage"}"#.to_owned(),
            created_at: laravel::now(),
        })
    }

    pub fn named(self, name: &'static str) -> Self {
        self.state(move |offer, _| offer.display_name(name.to_owned()))
    }
}
