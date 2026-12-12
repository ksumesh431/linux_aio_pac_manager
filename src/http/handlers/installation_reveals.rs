use laravel::prelude::*;
use laravel_rust_tauri::Tauri;

use crate::models::Installation;
use crate::services::installations::{self, paths_for};
use crate::services::launch::{self, LaunchRecord};

use super::operations::OperationKey;

#[laravel::input]
#[validate(anyone)]
pub struct RevealInput {
    #[validate(required, min_value(1))]
    pub revision: i64,
}

pub async fn store(
    Params(key): Params<OperationKey>,
    tauri: Inject<Tauri>,
    Valid(input): Valid<RevealInput>,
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
    let record = LaunchRecord::from(installation);
    let paths = paths_for(tauri.data_dir()?);
    let applications = installations::applications_dir().map_err(|error| laravel::Error::msg(error.to_string()))?;
    match launch::reveal_record(&paths, &applications, &record) {
        Ok(()) => Ok(Redirect::back().with("status", "Opened the application folder.")),
        Err(error) => Ok(Redirect::back().with("status", error.message)),
    }
}
