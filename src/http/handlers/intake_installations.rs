use laravel::prelude::*;

use super::intake::BatchKey;
use crate::models::Operation;
use crate::services::intake::IntakeRegistry;
use crate::services::library::generate_key;
use crate::services::operations::{self, Intent};

#[laravel::input]
#[validate(anyone)]
pub struct InstallSelectionInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, max_length(64))]
    pub intake_key: String,
}

pub async fn store(
    Params(batch): Params<BatchKey>,
    registry: Inject<IntakeRegistry>,
    Valid(input): Valid<InstallSelectionInput>,
) -> laravel::Result<Redirect> {
    let Some(batch) = registry.find(&batch.key) else {
        laravel::abort!(404);
    };
    let Some(item) = batch.items.iter().find(|item| item.intake_key == input.intake_key) else {
        laravel::abort!(404);
    };
    let provider = match item.family {
        "appimage" => "appimage",
        "tar" => "tar",
        "deb" => "deb",
        "rpm" => "dnf",
        "pacman" => "pacman",
        "apk" => "apk",
        "xbps" => "xbps",
        "slackware" => "slackware",
        "aur" => "aur",
        _ => return Ok(Redirect::back().with("status", "This file has no available installer.")),
    };
    if item.sha256.is_empty() || !item.provider_available {
        return Ok(Redirect::back().with("status", "This file is not ready to install."));
    }

    let request_key = if input.request_key == batch.key {
        if let Some(existing) = Operation::query()
            .filter(Operation::request_key.eq(&batch.key))
            .first()
            .await?
        {
            if !matches!(existing.state.as_str(), "succeeded" | "failed" | "cancelled") {
                return Ok(Redirect::to(format!("/activity/{}", existing.public_key)));
            }
            generate_key()
        } else {
            batch.key.clone()
        }
    } else {
        input.request_key.clone()
    };
    let installation_key = if request_key == batch.key {
        batch.key.clone()
    } else {
        generate_key()
    };
    let intent = Intent {
        marker: "install".to_owned(),
        provider: Some(provider.to_owned()),
        intake_key: Some(item.intake_key.clone()),
        source_name: Some(item.safe_name.clone()),
        source_sha256: Some(item.sha256.clone()),
        installation_key: Some(installation_key),
        ..Intent::default()
    };
    match operations::submit(&request_key, operations::KIND_INSTALL, &item.safe_name, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
