use laravel::inertia::{self, Page, props};
use serde::Serialize;

use crate::models::Installation;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationRow {
    pub installation_key: String,
    pub revision: i64,
    pub app_key: String,
    pub name: String,
    pub provider: String,
    pub profile: String,
    pub version: String,
    pub source_label: String,
    pub state: String,
    pub location_label: String,
    pub provider_location: String,
    pub retained_data_label: String,
    pub icon_url: Option<String>,
    pub problem_code: Option<String>,
    pub can_open: bool,
    pub can_reveal: bool,
    pub can_remove: bool,
    pub can_check: bool,
    pub can_remove_missing: bool,
}

pub async fn index() -> laravel::Result<Page> {
    let installations = Installation::query()
        .filter(Installation::state.is_in(["installed".to_owned(), "needs_repair".to_owned()].to_vec()))
        .order_by(Installation::display_name.asc())
        .order_by(Installation::public_key.asc())
        .paginate(30)
        .await?
        .map(InstallationRow::from);

    Ok(inertia::render("Installed/Index", props! { installations }))
}

impl From<Installation> for InstallationRow {
    fn from(installation: Installation) -> Self {
        let Installation {
            public_key,
            revision,
            app_key,
            display_name,
            provider,
            profile,
            version,
            source_key,
            origin_json,
            state,
            problem_code,
            ..
        } = installation;

        let origin_label = serde_json::from_str::<serde_json::Value>(&origin_json)
            .ok()
            .and_then(|origin| origin.get("label").and_then(|label| label.as_str()).map(str::to_owned));
        let source_label = origin_label.unwrap_or_else(|| {
            if source_key.is_some() {
                "Repository".to_owned()
            } else {
                "Local file".to_owned()
            }
        });

        let installed = state == "installed";
        let needs_repair = state == "needs_repair";
        let missing_entry = needs_repair && problem_code.as_deref() == Some("missing_entry");
        Self {
            location_label: format!("apps/{public_key}/"),
            provider_location: format!("{provider} · {profile}"),
            installation_key: public_key,
            revision,
            app_key,
            name: display_name,
            provider,
            profile,
            version,
            source_label,
            state,
            retained_data_label: "Application data is kept on removal".to_owned(),
            icon_url: None,
            problem_code,
            can_open: installed,
            can_reveal: installed,
            can_remove: installed,
            can_check: installed || needs_repair,
            can_remove_missing: missing_entry,
        }
    }
}
