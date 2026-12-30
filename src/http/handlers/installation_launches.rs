use laravel::prelude::*;
use laravel_rust_tauri::Tauri;

use crate::models::Installation;
use crate::services::installations::{self, paths_for};
use crate::services::launch::{self, LaunchRecord};

use super::operations::OperationKey;

#[laravel::input]
#[validate(anyone)]
pub struct LaunchInput {
    #[validate(required, min_value(1))]
    pub revision: i64,
}

pub async fn store(
    Params(key): Params<OperationKey>,
    tauri: Inject<Tauri>,
    Valid(input): Valid<LaunchInput>,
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
    if installation.state == "updating" {
        return Ok(Redirect::back().with("status", "This application is being updated right now."));
    }
    if installation.state != "installed" {
        return Ok(Redirect::back().with("status", "This application is not installed."));
    }
    let record = LaunchRecord::from(installation);
    let paths = paths_for(tauri.data_dir()?);
    let applications = installations::applications_dir().map_err(|error| laravel::Error::msg(error.to_string()))?;
    match launch::launch_record(&paths, &applications, &record) {
        Ok(launched) => {
            tokio::task::spawn_blocking(move || {
                let _ = launched.wait();
            });
            Ok(Redirect::back().with("status", "The application is starting."))
        }
        Err(error) => Ok(Redirect::back().with("status", error.message)),
    }
}
