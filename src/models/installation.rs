use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::services::library::{generate_key, sha256_hex};
use crate::services::observed::RECORD_ONLY;

#[model]
pub struct Installation {
    pub id: u64,
    pub public_key: String,
    pub ownership_key: String,
    pub app_key: String,
    pub provider: String,
    pub profile: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub display_name: String,
    pub state: String,
    pub revision: i64,
    pub source_key: Option<String>,
    pub source_revision: Option<i64>,
    pub origin_json: String,
    pub artifact_pin: String,
    pub created_by_operation_key: String,
    pub locator_json: Option<String>,
    pub receipt_json: Option<String>,
    pub receipt_digest: Option<String>,
    pub update_binding_json: Option<String>,
    pub installed_at: Option<Timestamp>,
    pub removed_at: Option<Timestamp>,
    pub last_observed_at: Option<Timestamp>,
    pub problem_code: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Installation {
    /// The removal the user can start now: `remove`, `missing_entry`, `forget` or none.
    pub fn removal_mode(&self) -> Option<&'static str> {
        let problem = self.problem_code.as_deref().unwrap_or_default();
        let package_manager_app = matches!(self.provider.as_str(), "native" | "flatpak");
        match self.state.as_str() {
            "installed" => Some("remove"),
            "needs_repair" if package_manager_app && RECORD_ONLY.contains(&problem) => Some("forget"),
            "needs_repair" if package_manager_app => Some("remove"),
            "needs_repair" if problem == "missing_entry" => Some("missing_entry"),
            _ => None,
        }
    }
}

#[factory(Installation)]
pub struct InstallationFactory;

impl InstallationFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Installation> {
        let key = generate_key();
        create!(Installation {
            public_key: key.clone(),
            ownership_key: sha256_hex(format!("ownership:{key}")),
            app_key: sha256_hex(format!("app:{key}")),
            provider: "appimage".to_owned(),
            profile: "portable".to_owned(),
            native_id: format!("org.example.{}", fake.word()),
            version: "1.0.0".to_owned(),
            arch: "x86_64".to_owned(),
            channel: "local".to_owned(),
            display_name: fake.word(),
            state: "installed".to_owned(),
            revision: 1,
            source_key: None,
            source_revision: None,
            origin_json: r#"{"kind":"file","label":"Fixture"}"#.to_owned(),
            artifact_pin: sha256_hex(format!("pin:{key}")),
            created_by_operation_key: generate_key(),
            locator_json: None,
            receipt_json: None,
            receipt_digest: None,
            update_binding_json: None,
            installed_at: Some(laravel::now()),
            removed_at: None,
            last_observed_at: None,
            problem_code: None,
        })
    }

    pub fn named(self, name: &'static str) -> Self {
        self.state(move |installation, _| installation.display_name(name.to_owned()))
    }

    pub fn pending(self) -> Self {
        self.state(|installation, _| installation.state("pending".to_owned()).installed_at(None::<Timestamp>))
    }

    pub fn removed(self) -> Self {
        self.state(|installation, _| {
            installation
                .state("removed".to_owned())
                .removed_at(Some(laravel::now()))
        })
    }
}
