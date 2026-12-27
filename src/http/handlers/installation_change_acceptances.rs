use laravel::prelude::*;

use crate::models::Installation;
use crate::services::operations::{self, Intent, KIND_CHECK};

use super::operations::OperationKey;

#[laravel::input]
#[validate(anyone)]
pub struct ChangeAcceptanceInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, min_value(1))]
    pub revision: i64,
}

pub async fn store(
    Params(key): Params<OperationKey>,
    Valid(input): Valid<ChangeAcceptanceInput>,
) -> laravel::Result<Redirect> {
    let Some(installation) = Installation::query()
        .filter(Installation::public_key.eq(&key.key))
        .first()
        .await?
    else {
        laravel::abort!(404);
    };
    if installation.revision != input.revision {
        return Ok(Redirect::back().with("status", "The installation changed; reload it."));
    }
    if !installation.can_accept_changes() {
        return Ok(Redirect::back().with("status", "This application has no changes to accept."));
    }
    // An open review of a plain check must not be shown in place of the changes.
    if let Some(existing) = operations::supersede_pending_plan(&installation.public_key, "acceptance").await? {
        return Ok(Redirect::to(format!("/activity/{}", existing.public_key)));
    }

    let intent = Intent {
        marker: "check".to_owned(),
        installation_key: Some(installation.public_key.clone()),
        expected_revision: Some(installation.revision),
        mode: Some("accept".to_owned()),
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_CHECK, &installation.display_name, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
