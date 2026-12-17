use laravel::prelude::*;

use crate::models::Installation;
use crate::services::operations::{self, Intent, KIND_CHECK};

use super::operations::OperationKey;

#[laravel::input]
#[validate(anyone)]
pub struct CheckInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, min_value(1))]
    pub revision: i64,
}

pub async fn store(Params(key): Params<OperationKey>, Valid(input): Valid<CheckInput>) -> laravel::Result<Redirect> {
    let Some(installation) = Installation::query()
        .filter(Installation::public_key.eq(&key.key))
        .first()
        .await?
    else {
        laravel::abort!(404);
    };
    if installation.state == "removed" {
        return Ok(Redirect::back().with("status", "This application was already removed."));
    }
    if !matches!(installation.state.as_str(), "installed" | "needs_repair") {
        return Ok(Redirect::back().with("status", "This installation is being changed right now."));
    }
    if installation.revision != input.revision {
        return Ok(Redirect::back().with("status", "The installation changed; reload it."));
    }
    if let Some(existing) = operations::supersede_pending_plan(&installation.public_key, operations::KIND_CHECK).await?
    {
        return Ok(Redirect::to(format!("/activity/{}", existing.public_key)));
    }

    let intent = Intent {
        marker: "check".to_owned(),
        installation_key: Some(installation.public_key.clone()),
        expected_revision: Some(installation.revision),
        mode: Some("check".to_owned()),
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_CHECK, &installation.display_name, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
