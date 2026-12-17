use laravel::prelude::*;
use laravel_rust_tauri::Tauri;

use crate::services::intake::{self, IntakeError, IntakeRegistry};

pub async fn store(tauri: Inject<Tauri>, registry: Inject<IntakeRegistry>) -> laravel::Result<Redirect> {
    let Some(paths) = tauri.dialog().file().pick_files().await? else {
        return Ok(Redirect::back().with("status", "No file selected."));
    };
    let data_dir = tauri.data_dir()?;

    match intake::accept_or_reuse(&registry, &data_dir, paths).await {
        Ok(batch) => Ok(Redirect::to(format!("/intake/{}", batch.key))),
        Err(IntakeError::Count) => Ok(Redirect::back().with("status", "Choose between 1 and 8 files.")),
        Err(error) => Err(laravel::Error::msg(format!(
            "The selection could not be inspected: {error}"
        ))),
    }
}
