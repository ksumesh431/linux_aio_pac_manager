use std::collections::HashMap;

use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{Installation, InstallationUpdate, Source};
use crate::services::operations;
use crate::services::updates::{self, UpdateView};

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
    pub can_accept_changes: bool,
    pub can_update_check: bool,
    pub can_select_file: bool,
    pub can_remove_missing: bool,
    pub removal_mode: Option<&'static str>,
    pub open_update_key: Option<String>,
    pub update: UpdateView,
}

#[laravel::query]
pub struct InstalledQuery {
    pub updates: Option<String>,
}

pub async fn index(Query(query): Query<InstalledQuery>) -> laravel::Result<Page> {
    let update_filter = if query.updates.as_deref() == Some("available") {
        "available".to_owned()
    } else {
        "all".to_owned()
    };
    let available_keys: Vec<String> = db::query!(
        "SELECT u.installation_key FROM installation_updates u \
         JOIN installations i ON i.public_key = u.installation_key \
         LEFT JOIN sources s ON s.public_key = u.source_key \
         WHERE u.status = 'available' AND i.state IN ('installed', 'needs_repair') \
         AND u.receipt_digest IS i.receipt_digest \
         AND (u.source_key IS NULL OR (s.public_key IS NOT NULL AND s.enabled = TRUE AND s.retired_at IS NULL)) \
         ORDER BY u.installation_key ASC"
    )
    .select()
    .await?
    .iter()
    .filter_map(|row| row.try_get::<String>("installation_key").ok())
    .collect();
    let update_count = available_keys.len() as u64;
    let mut installations_query = Installation::query()
        .filter(Installation::state.is_in(["installed", "needs_repair", "updating"].map(str::to_owned).to_vec()));
    if update_filter == "available" {
        if available_keys.is_empty() {
            installations_query = installations_query.filter(Installation::public_key.eq("__none__"));
        } else {
            installations_query = installations_query.filter(Installation::public_key.is_in(available_keys));
        }
    }
    let page = installations_query
        .order_by(Installation::display_name.asc())
        .order_by(Installation::public_key.asc())
        .paginate(30)
        .await?;
    let page_keys: Vec<String> = page
        .items()
        .iter()
        .map(|installation| installation.public_key.clone())
        .collect();
    let updates_by_key: HashMap<String, InstallationUpdate> = if page_keys.is_empty() {
        HashMap::new()
    } else {
        InstallationUpdate::query()
            .filter(InstallationUpdate::installation_key.is_in(page_keys.clone()))
            .get()
            .await?
            .into_iter()
            .map(|row| (row.installation_key.clone(), row))
            .collect()
    };
    let source_keys: Vec<String> = updates_by_key
        .values()
        .filter_map(|row| row.source_key.clone())
        .collect();
    let sources_by_key: HashMap<String, Source> = if source_keys.is_empty() {
        HashMap::new()
    } else {
        Source::query()
            .filter(Source::public_key.is_in(source_keys))
            .get()
            .await?
            .into_iter()
            .map(|source| (source.public_key.clone(), source))
            .collect()
    };
    let updating: Vec<String> = page
        .items()
        .iter()
        .filter(|installation| installation.state == "updating")
        .map(|installation| installation.public_key.clone())
        .collect();
    let mut open_updates = operations::open_updates(updating)
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    let installations = page.map(|installation| {
        let row = updates_by_key.get(&installation.public_key);
        let source = row
            .and_then(|row| row.source_key.as_deref())
            .and_then(|key| sources_by_key.get(key));
        let view = updates::view_for(&installation, row, source);
        let open_update_key = open_updates.remove(&installation.public_key);
        InstallationRow::from_installation(installation, view, open_update_key)
    });

    Ok(inertia::render(
        "Installed/Index",
        props! { installations, updateFilter => update_filter, updateCount => update_count },
    ))
}

impl InstallationRow {
    fn from_installation(installation: Installation, update: UpdateView, open_update_key: Option<String>) -> Self {
        let removal_mode = installation.removal_mode();
        let can_accept_changes = installation.can_accept_changes();
        let can_select_file = installation.can_update_from_file();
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
            can_remove: removal_mode == Some("remove"),
            can_check: installed || needs_repair,
            can_accept_changes,
            can_update_check: installed,
            can_select_file,
            can_remove_missing: matches!(removal_mode, Some("missing_entry" | "forget")),
            removal_mode,
            open_update_key,
            update,
        }
    }
}
