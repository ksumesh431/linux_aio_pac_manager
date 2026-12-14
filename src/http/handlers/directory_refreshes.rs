use laravel::prelude::*;

use crate::services::directory;
use crate::services::operations::{self, Intent, KIND_DIRECTORY_SYNC};

#[laravel::input]
#[validate(anyone)]
pub struct RefreshInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(max_length(16))]
    pub return_to: Option<String>,
}

pub async fn store(Valid(input): Valid<RefreshInput>) -> laravel::Result<Redirect> {
    if let Err(error) = directory::config() {
        return Ok(Redirect::back().with("status", error.message));
    }
    let intent = Intent {
        marker: "popular".to_owned(),
        auto_confirm: Some(true),
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_DIRECTORY_SYNC, "Popular directory", intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
