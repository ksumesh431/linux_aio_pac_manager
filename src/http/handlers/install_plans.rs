use laravel::prelude::*;
use laravel_rust_tauri::Tauri;

use crate::models::Installation;
use crate::services::catalog;
use crate::services::library::generate_key;
use crate::services::operations::{self, Intent, KIND_INSTALL};
use crate::services::selection::{self, SelectionContext, SelectionOutcome, SelectionState};

#[laravel::input]
#[validate(anyone)]
pub struct InstallPlanInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(max_length(64))]
    pub offer_key: Option<String>,
    #[validate(max_length(64))]
    pub recipe_key: Option<String>,
    #[validate(max_length(64))]
    pub generation: Option<String>,
    #[validate(min_value(1))]
    pub source_revision: Option<i64>,
    #[validate(max_length(32))]
    pub policy: Option<String>,
    #[validate(max_length(64))]
    pub app_key: Option<String>,
    #[validate(min_value(1))]
    pub catalog_revision: Option<i64>,
}

fn is_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

pub async fn store(
    tauri: Inject<Tauri>,
    selection_state: Inject<SelectionState>,
    Valid(input): Valid<InstallPlanInput>,
) -> laravel::Result<Redirect> {
    let policy = input.policy.as_deref().unwrap_or("exact");
    match policy {
        "exact" => {
            if input.catalog_revision.is_some() {
                return Ok(Redirect::back().with("status", "Do not combine exact selection with automatic fields."));
            }
            store_exact(input).await
        }
        "auto" => {
            if input.offer_key.is_some()
                || input.recipe_key.is_some()
                || input.generation.is_some()
                || input.source_revision.is_some()
            {
                return Ok(Redirect::back().with("status", "Do not combine automatic selection with an exact offer."));
            }
            store_auto(input, tauri, selection_state).await
        }
        _ => Ok(Redirect::back().with("status", "Only exact offer and automatic selection are available.")),
    }
}

async fn store_exact(input: InstallPlanInput) -> laravel::Result<Redirect> {
    let Some(generation) = input.generation.as_deref() else {
        return Ok(Redirect::back().with("status", "Choose a recipe or an exact offer."));
    };
    let Some(source_revision) = input.source_revision else {
        return Ok(Redirect::back().with("status", "Choose a recipe or an exact offer."));
    };
    if let Some(recipe_key) = input.recipe_key.as_deref() {
        let Some(recipe) = catalog::visible_recipe(recipe_key, generation).await? else {
            return Ok(Redirect::back().with("status", "This recipe is no longer available; refresh the recipes."));
        };
        if recipe.source_revision != source_revision {
            return Ok(Redirect::back().with("status", "The source changed; refresh the recipes."));
        }
        let intent = Intent {
            marker: "recipe".to_owned(),
            mode: Some("exact".to_owned()),
            source_key: Some(recipe.source_key.clone()),
            source_revision: Some(recipe.source_revision),
            recipe_key: Some(recipe.recipe_key.clone()),
            generation: Some(recipe.generation.clone()),
            installation_key: Some(generate_key()),
            ..Intent::default()
        };
        return match operations::submit(&input.request_key, KIND_INSTALL, &recipe.pkgbase, intent).await {
            Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
            Err(error) => super::operations::conflict(error),
        };
    }
    let Some(offer_key) = input.offer_key.as_deref() else {
        return Ok(Redirect::back().with("status", "Choose a recipe or an exact offer."));
    };
    let Some(offer) = catalog::visible_offer(offer_key, generation).await? else {
        return Ok(Redirect::back().with("status", "This offer is no longer available; refresh the catalog."));
    };
    if let Some(app_key) = &input.app_key
        && app_key != &offer.app_key
    {
        return Ok(Redirect::back().with("status", "The offer does not belong to this application."));
    }
    if offer.source_revision != source_revision {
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

async fn store_auto(
    input: InstallPlanInput,
    tauri: Inject<Tauri>,
    selection_state: Inject<SelectionState>,
) -> laravel::Result<Redirect> {
    let Some(app_key) = input.app_key.as_deref().filter(|value| is_hash(value)) else {
        return Ok(Redirect::back().with("status", "Choose a valid application before automatic selection."));
    };
    let Some(catalog_revision) = input.catalog_revision else {
        return Ok(Redirect::back().with("status", "Reload the catalog before installing."));
    };
    let current_revision = catalog::catalog_revision().await?;
    if current_revision != catalog_revision {
        return Ok(Redirect::back().with("status", "The catalog changed; reload it before installing."));
    }
    if Installation::query()
        .filter(Installation::app_key.eq(app_key))
        .filter(Installation::state.ne("removed"))
        .first()
        .await?
        .is_some()
    {
        return Ok(Redirect::back().with(
            "status",
            "An installed copy already exists; open it or choose another source.",
        ));
    }
    let data_dir = tauri.data_dir()?;
    let candidates = selection::load_candidates(app_key, Some(&data_dir)).await?;
    if candidates.is_empty() {
        return Ok(Redirect::back().with(
            "status",
            "This application is no longer available; refresh the catalog.",
        ));
    }
    let policy = selection_state.policy();
    let context = SelectionContext {
        connection: policy.connection,
        measurement_enabled: policy.measurement_enabled,
        network_epoch: format!("action-{}", generate_key()),
        catalog_revision,
    };
    match selection::choose(&candidates, &context, &selection_state).await {
        SelectionOutcome::Chosen { identity, evidence } => {
            let intent = Intent {
                marker: identity.display_name.clone(),
                mode: Some("auto".to_owned()),
                source_key: Some(identity.source_key.clone()),
                source_revision: Some(identity.source_revision),
                offer_key: Some(identity.offer_key.clone()),
                generation: Some(identity.generation.clone()),
                installation_key: Some(generate_key()),
                selection: Some(evidence),
                ..Intent::default()
            };
            match operations::submit(&input.request_key, KIND_INSTALL, &identity.display_name, intent).await {
                Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
                Err(error) => super::operations::conflict(error),
            }
        }
        SelectionOutcome::ConnectionRequired { code: _, message } => Ok(Redirect::back().with("status", message)),
        SelectionOutcome::ManualChoice { code: _, message } => Ok(Redirect::back().with("status", message)),
    }
}
