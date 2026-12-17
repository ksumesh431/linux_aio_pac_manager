use std::collections::HashSet;

use laravel::prelude::*;
use laravel::validation::invalid;

use crate::models::Installation;
use crate::services::operations::{self, Intent, KIND_UPDATE_CHECK};
use crate::services::updates::UpdateTarget;

#[laravel::input]
#[validate(anyone)]
pub struct UpdateCheckInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, min_items(1), max_items(50))]
    pub targets: Vec<UpdateCheckTargetInput>,
}

#[laravel::input]
pub struct UpdateCheckTargetInput {
    #[validate(required, max_length(32))]
    pub installation_key: String,
    #[validate(required, min_value(1))]
    pub revision: i64,
}

pub async fn store(Valid(input): Valid<UpdateCheckInput>) -> laravel::Result<Redirect> {
    let mut seen = HashSet::new();
    for (index, target) in input.targets.iter().enumerate() {
        if !valid_key(&target.installation_key) {
            invalid!(
                format!("targets.{index}.installation_key") => "The installation key is invalid."
            );
        }
        if !seen.insert(target.installation_key.as_str()) {
            invalid!(
                format!("targets.{index}.installation_key") => "Each application may be selected only once."
            );
        }
    }
    let keys: Vec<String> = input
        .targets
        .iter()
        .map(|target| target.installation_key.clone())
        .collect();
    let installations = Installation::query()
        .filter(Installation::public_key.is_in(keys))
        .get()
        .await?;
    let by_key: std::collections::HashMap<String, Installation> = installations
        .into_iter()
        .map(|installation| (installation.public_key.clone(), installation))
        .collect();
    for (index, target) in input.targets.iter().enumerate() {
        if !by_key.contains_key(&target.installation_key) {
            invalid!(
                format!("targets.{index}.installation_key") => "This application no longer exists."
            );
        }
    }
    let targets: Vec<UpdateTarget> = input
        .targets
        .iter()
        .map(|target| UpdateTarget {
            installation_key: target.installation_key.clone(),
            revision: target.revision,
        })
        .collect();
    let label = if targets.len() == 1 {
        by_key
            .get(&targets[0].installation_key)
            .map(|installation| format!("Check for updates · {}", installation.display_name))
            .map(|label| label.chars().take(96).collect::<String>())
            .unwrap_or_else(|| "Check for updates".to_owned())
    } else {
        format!("Check for updates ({} apps)", targets.len())
    };
    let intent = Intent {
        marker: "update_check".to_owned(),
        update_targets: targets,
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_UPDATE_CHECK, &label, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}

fn valid_key(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}
