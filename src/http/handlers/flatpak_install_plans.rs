use laravel::prelude::*;

use crate::models::Source;
use crate::services::library::generate_key;
use crate::services::operations::{self, Intent, KIND_INSTALL};

#[laravel::input]
#[validate(anyone)]
pub struct FlatpakInstallPlanInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, max_length(64))]
    pub source_key: String,
    #[validate(required, min_value(1))]
    pub source_revision: i64,
    #[validate(required, max_length(255))]
    pub remote: String,
    #[validate(required, max_length(255))]
    pub reference: String,
}

pub async fn store(Valid(input): Valid<FlatpakInstallPlanInput>) -> laravel::Result<Redirect> {
    let Some(source) = Source::query()
        .filter(Source::public_key.eq(&input.source_key))
        .first()
        .await?
    else {
        return Ok(Redirect::back().with("status", "This Flatpak repository is no longer available."));
    };
    if source.kind != "flatpak" || !source.enabled || source.retired_at.is_some() {
        return Ok(Redirect::back().with("status", "This Flatpak repository is not enabled."));
    }
    if source.revision != input.source_revision {
        return Ok(Redirect::back().with("status", "The repository changed; refresh the catalog."));
    }
    let config: serde_json::Value = serde_json::from_str(&source.config_json).unwrap_or_default();
    if config.get("remote").and_then(|value| value.as_str()) != Some(input.remote.as_str()) {
        return Ok(Redirect::back().with("status", "The remote does not belong to this source."));
    }
    let parsed = match crate::services::packages::flatpak::FlatpakRef::parse(&input.reference) {
        Ok(parsed) if !parsed.runtime => parsed,
        _ => return Ok(Redirect::back().with("status", "This Flatpak reference is not installable.")),
    };
    let intent = Intent {
        marker: "remote".to_owned(),
        mode: Some("remote".to_owned()),
        source_key: Some(source.public_key.clone()),
        source_revision: Some(source.revision),
        flatpak_remote: Some(input.remote),
        flatpak_ref: Some(parsed.format()),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_INSTALL, &parsed.name, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
