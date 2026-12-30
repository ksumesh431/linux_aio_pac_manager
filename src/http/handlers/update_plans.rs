use laravel::prelude::*;

use crate::models::Installation;
use crate::services::operations::{self, Intent, KIND_UPDATE};

#[laravel::input]
#[validate(anyone)]
pub struct UpdatePlanInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, max_length(32))]
    pub installation_key: String,
    #[validate(required, min_value(1))]
    pub revision: i64,
    #[validate(required, min_length(64), max_length(64))]
    pub candidate_digest: String,
}

pub async fn store(Valid(input): Valid<UpdatePlanInput>) -> laravel::Result<Redirect> {
    let Some(installation) = Installation::query()
        .filter(Installation::public_key.eq(&input.installation_key))
        .first()
        .await?
    else {
        laravel::abort!(404);
    };
    if installation.state == "updating" {
        return Ok(Redirect::back().with("status", "This application is already being updated."));
    }
    if installation.state != "installed" {
        return Ok(Redirect::back().with("status", "Check this application before updating it."));
    }
    if installation.revision != input.revision {
        return Ok(Redirect::back().with("status", "The installation changed; reload it."));
    }
    if let Some(existing) = operations::supersede_pending_plan(&installation.public_key, KIND_UPDATE).await? {
        return Ok(Redirect::to(format!("/activity/{}", existing.public_key)));
    }

    let intent = Intent {
        marker: "update".to_owned(),
        installation_key: Some(installation.public_key.clone()),
        expected_revision: Some(installation.revision),
        candidate_digest: Some(input.candidate_digest),
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_UPDATE, &installation.display_name, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
