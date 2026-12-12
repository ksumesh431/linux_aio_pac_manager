use laravel::prelude::*;

use crate::services::catalog;
use crate::services::library::generate_key;
use crate::services::operations::{self, Intent, KIND_INSTALL};

#[laravel::input]
#[validate(anyone)]
pub struct InstallPlanInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, max_length(64))]
    pub offer_key: String,
    #[validate(required, max_length(64))]
    pub generation: String,
    #[validate(required, min_value(1))]
    pub source_revision: i64,
    #[validate(max_length(32))]
    pub policy: Option<String>,
    #[validate(max_length(64))]
    pub app_key: Option<String>,
}

pub async fn store(Valid(input): Valid<InstallPlanInput>) -> laravel::Result<Redirect> {
    if input.policy.as_deref().is_some_and(|policy| policy != "exact") {
        return Ok(Redirect::back().with("status", "Only exact offer selection is available."));
    }
    let Some(offer) = catalog::visible_offer(&input.offer_key, &input.generation).await? else {
        return Ok(Redirect::back().with("status", "This offer is no longer available; refresh the catalog."));
    };
    if let Some(app_key) = &input.app_key
        && app_key != &offer.app_key
    {
        return Ok(Redirect::back().with("status", "The offer does not belong to this application."));
    }
    if offer.source_revision != input.source_revision {
        return Ok(Redirect::back().with("status", "The source changed; refresh the catalog."));
    }
    let intent = Intent {
        marker: "offer".to_owned(),
        mode: Some("exact".to_owned()),
        source_key: Some(offer.source_key.clone()),
        source_revision: Some(offer.source_revision),
        offer_key: Some(offer.offer_key.clone()),
        generation: Some(offer.generation.clone()),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_INSTALL, &offer.name, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
