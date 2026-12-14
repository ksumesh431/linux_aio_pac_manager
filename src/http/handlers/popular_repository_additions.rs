use laravel::prelude::*;
use serde::Deserialize;

use crate::services::directory::{self, PresetAuthorization};
use crate::services::library::generate_key;
use crate::services::operations::{self, Intent, KIND_SOURCE_CHANGE};

#[derive(Debug, Deserialize)]
pub struct PresetKey {
    pub preset: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct AdditionInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, min_value(1))]
    pub directory_sequence: u64,
    #[validate(required, min_length(64), max_length(64))]
    pub preset_digest: String,
}

pub async fn store(Params(preset): Params<PresetKey>, Valid(input): Valid<AdditionInput>) -> laravel::Result<Redirect> {
    match directory::authorize_add(&preset.preset, input.directory_sequence, &input.preset_digest).await {
        Ok(PresetAuthorization::Add {
            preset_id,
            sequence,
            digest,
            display_name,
            ..
        }) => {
            let intent = Intent {
                marker: "source".to_owned(),
                mode: Some("add".to_owned()),
                source_key: Some(generate_key()),
                preset_id: Some(preset_id),
                preset_sequence: Some(sequence),
                preset_digest: Some(digest),
                auto_confirm: Some(true),
                ..Intent::default()
            };
            match operations::submit(&input.request_key, KIND_SOURCE_CHANGE, &display_name, intent).await {
                Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
                Err(error) => super::operations::conflict(error),
            }
        }
        Ok(PresetAuthorization::AlreadyAdded { .. }) => {
            Ok(Redirect::back().with("status", "This preset is already configured."))
        }
        Ok(PresetAuthorization::Changed { .. }) => Ok(Redirect::back().with(
            "status",
            "The preset changed; use Edit first or review the available update.",
        )),
        Err(error) => Ok(Redirect::back().with("status", error.message)),
    }
}
