use laravel::prelude::*;

use super::intake::BatchKey;
use crate::models::Source;
use crate::services::intake::IntakeRegistry;
use crate::services::library::generate_key;
use crate::services::operations::{self, Intent, KIND_INSTALL, KIND_SOURCE_CHANGE};

#[laravel::input]
#[validate(anyone)]
pub struct FlatpakIntakeInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, max_length(64))]
    pub intake_key: String,
}

pub async fn store(
    Params(batch): Params<BatchKey>,
    registry: Inject<IntakeRegistry>,
    Valid(input): Valid<FlatpakIntakeInput>,
) -> laravel::Result<Redirect> {
    let Some(item) = registry
        .find(&batch.key)
        .and_then(|batch| batch.items.into_iter().find(|item| item.intake_key == input.intake_key))
    else {
        laravel::abort!(404);
    };
    let Some(staged) = registry.staged_file(&batch.key, &input.intake_key) else {
        laravel::abort!(404);
    };
    let bytes = std::fs::read(&staged).map_err(|error| laravel::Error::msg(error.to_string()))?;
    match item.family {
        "flatpak" => {
            let intent = Intent {
                marker: "bundle".to_owned(),
                mode: Some("bundle".to_owned()),
                provider: Some("flatpak".to_owned()),
                intake_key: Some(input.intake_key.clone()),
                source_name: Some(item.safe_name.clone()),
                installation_key: Some(generate_key()),
                ..Intent::default()
            };
            submit_install(&input.request_key, &item.safe_name, intent).await
        }
        "flatpakref" => {
            let parsed = crate::services::packages::flatpak::parse_flatpakref(&bytes)
                .map_err(|error| laravel::Error::msg(error.message))?;
            match known_source(&parsed.url).await? {
                Some((source_key, revision, remote)) => {
                    let reference = format!("app/{}/x86_64/{}", parsed.name, parsed.branch);
                    let intent = Intent {
                        marker: "remote".to_owned(),
                        mode: Some("remote".to_owned()),
                        source_key: Some(source_key),
                        source_revision: Some(revision),
                        flatpak_remote: Some(remote),
                        flatpak_ref: Some(reference),
                        installation_key: Some(generate_key()),
                        ..Intent::default()
                    };
                    submit_install(&input.request_key, &parsed.name, intent).await
                }
                None => {
                    let Some(key) = parsed.gpg_key.as_deref().filter(|key| !key.trim().is_empty()) else {
                        return Ok(Redirect::back().with(
                            "status",
                            "This reference names a new remote but has no signing key to review.",
                        ));
                    };
                    let definition = crate::services::sources::flatpak_definition_from_repo(
                        &crate::services::packages::flatpak::FlatpakRepoFile {
                            url: parsed.url,
                            gpg_key: Some(key.to_owned()),
                            title: Some(parsed.name),
                            comment: None,
                            default_branch: Some(parsed.branch),
                            runtime_repo: parsed.runtime_repo,
                        },
                        None,
                    );
                    submit_source(&input.request_key, definition, "add").await
                }
            }
        }
        "flatpakrepo" => {
            let parsed = crate::services::packages::flatpak::parse_flatpakrepo(&bytes)
                .map_err(|error| laravel::Error::msg(error.message))?;
            let definition = crate::services::sources::flatpak_definition_from_repo(&parsed, None);
            submit_source(&input.request_key, definition, "add").await
        }
        _ => Ok(Redirect::back().with("status", "This file is not a Flatpak input.")),
    }
}

async fn known_source(url: &str) -> laravel::Result<Option<(String, i64, String)>> {
    let sources = Source::query()
        .filter(Source::kind.eq("flatpak"))
        .filter(Source::enabled.eq(true))
        .filter(Source::retired_at.is_null())
        .get()
        .await?;
    for source in sources {
        let config: serde_json::Value = serde_json::from_str(&source.config_json).unwrap_or_default();
        let Some(base) = config.get("base_url").and_then(|value| value.as_str()) else {
            continue;
        };
        if base.trim_end_matches('/') == url.trim_end_matches('/') {
            let remote = config
                .get("remote")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_owned();
            return Ok(Some((source.public_key, source.revision, remote)));
        }
    }
    Ok(None)
}

async fn submit_install(request_key: &str, label: &str, intent: Intent) -> laravel::Result<Redirect> {
    match operations::submit(request_key, KIND_INSTALL, label, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}

async fn submit_source(
    request_key: &str,
    definition: crate::services::sources::SourceDefinition,
    action: &str,
) -> laravel::Result<Redirect> {
    let label = definition.label.clone();
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some(action.to_owned()),
        source_key: Some(generate_key()),
        source_definition: Some(definition),
        ..Intent::default()
    };
    match operations::submit(request_key, KIND_SOURCE_CHANGE, &label, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
