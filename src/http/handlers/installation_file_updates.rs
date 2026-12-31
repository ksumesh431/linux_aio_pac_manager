use laravel::prelude::*;
use laravel_rust_tauri::Tauri;

use super::operations::OperationKey;
use crate::models::Installation;
use crate::services::intake::{self, IntakeError, IntakeRegistry};
use crate::services::operations::{self, Intent, KIND_UPDATE};

#[laravel::input]
#[validate(anyone)]
pub struct FileUpdateInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, min_value(1))]
    pub revision: i64,
}

/// Let the user choose a newer file for one installed app, and prepare its review.
pub async fn store(
    Params(key): Params<OperationKey>,
    tauri: Inject<Tauri>,
    registry: Inject<IntakeRegistry>,
    Valid(input): Valid<FileUpdateInput>,
) -> laravel::Result<Redirect> {
    let Some(installation) = Installation::query()
        .filter(Installation::public_key.eq(&key.key))
        .first()
        .await?
    else {
        laravel::abort!(404);
    };
    if installation.revision != input.revision || !installation.can_update_from_file() {
        return Ok(Redirect::back().with("status", "The installation changed; reload it."));
    }
    let Some(paths) = tauri.dialog().file().pick_files().await? else {
        return Ok(Redirect::back().with("status", "No file selected."));
    };
    if paths.len() != 1 {
        return Ok(Redirect::back().with("status", "Choose one file."));
    }
    let batch = match intake::accept_or_reuse(&registry, &tauri.data_dir()?, paths).await {
        Ok(batch) => batch,
        Err(IntakeError::Count) => return Ok(Redirect::back().with("status", "Choose one file.")),
        Err(error) => {
            return Err(laravel::Error::msg(format!(
                "The selection could not be inspected: {error}"
            )));
        }
    };
    let Some(item) = batch.items.first().filter(|item| !item.sha256.is_empty()) else {
        return Ok(Redirect::back().with("status", "This file could not be read."));
    };
    if let Some(existing) = operations::supersede_pending_plan(&installation.public_key, KIND_UPDATE).await? {
        return Ok(Redirect::to(format!("/activity/{}", existing.public_key)));
    }
    let intent = Intent {
        marker: "update".to_owned(),
        installation_key: Some(installation.public_key.clone()),
        expected_revision: Some(installation.revision),
        provider: Some(item.family.to_owned()),
        intake_key: Some(item.intake_key.clone()),
        source_name: Some(item.safe_name.clone()),
        source_sha256: Some(item.sha256.clone()),
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_UPDATE, &installation.display_name, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
