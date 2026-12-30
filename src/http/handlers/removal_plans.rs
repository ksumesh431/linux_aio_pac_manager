use laravel::prelude::*;

use crate::models::Installation;
use crate::services::operations::{self, Intent, KIND_REMOVE};

#[laravel::input]
#[validate(anyone)]
pub struct RemovalPlanInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, max_length(64))]
    pub installation_key: String,
    #[validate(required, min_value(1))]
    pub revision: i64,
    #[validate(required, max_length(32))]
    pub mode: String,
}

pub async fn store(Valid(input): Valid<RemovalPlanInput>) -> laravel::Result<Redirect> {
    if !matches!(input.mode.as_str(), "remove" | "missing_entry" | "forget") {
        return Ok(Redirect::back().with("status", "This removal mode is not available yet."));
    }
    let Some(installation) = Installation::query()
        .filter(Installation::public_key.eq(&input.installation_key))
        .first()
        .await?
    else {
        laravel::abort!(404);
    };
    if installation.state == "removed" {
        return Ok(Redirect::back().with("status", "Already removed."));
    }
    if installation.revision != input.revision {
        return Ok(Redirect::back().with("status", "The installation changed; reload it."));
    }
    if installation.state == "updating" {
        return Ok(Redirect::back().with("status", "This application is being updated right now."));
    }
    if installation.removal_mode() != Some(input.mode.as_str()) {
        let message = if input.mode == "remove" {
            "This application is not installed."
        } else {
            "The missing copy has not been verified."
        };
        return Ok(Redirect::back().with("status", message));
    }
    if let Some(existing) =
        operations::supersede_pending_plan(&installation.public_key, operations::KIND_REMOVE).await?
    {
        return Ok(Redirect::to(format!("/activity/{}", existing.public_key)));
    }

    let intent = Intent {
        marker: "remove".to_owned(),
        installation_key: Some(installation.public_key.clone()),
        expected_revision: Some(installation.revision),
        mode: Some(input.mode),
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_REMOVE, &installation.display_name, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
