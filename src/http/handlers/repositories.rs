use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::models::Source;
use crate::services::library::generate_key;
use crate::services::operations::{self, Intent, KIND_CATALOG_SYNC, KIND_SOURCE_CHANGE};
use crate::services::sources::{PortableOptions, SourceDefinition, VerificationInput, summary_from_row};

#[derive(Debug, Deserialize)]
pub struct SourceKey {
    pub key: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceRow {
    pub public_key: String,
    pub revision: i64,
    pub label: String,
    pub kind: String,
    pub profile: String,
    pub enabled: bool,
    pub managed: bool,
    pub endpoint_label: String,
    pub fingerprint: String,
    pub trust: String,
    pub last_error_code: Option<String>,
    pub definition: SourceDefinition,
}

#[laravel::input]
#[validate(anyone)]
pub struct SourceInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, max_length(32))]
    pub kind: String,
    #[validate(required, max_length(32))]
    pub profile: String,
    #[validate(required, max_length(96))]
    pub label: String,
    #[validate(required, max_length(512))]
    pub base_url: String,
    #[validate(max_length(1024))]
    pub index_path: Option<String>,
    #[validate(max_length(32))]
    pub scheme: Option<String>,
    #[validate(max_length(64))]
    pub suite: Option<String>,
    #[validate(max_length(16))]
    pub release: Option<String>,
    #[validate(max_length(64))]
    pub repo_id: Option<String>,
    #[validate(max_length(512))]
    pub components: Option<String>,
    #[validate(max_length(128))]
    pub architectures: Option<String>,
    #[validate(max_length(128))]
    pub key_id: Option<String>,
    #[validate(max_length(128))]
    pub repodata: Option<String>,
    #[validate(max_length(1048576))]
    pub public_key: Option<String>,
    #[validate(max_length(8))]
    pub enabled: Option<String>,
    #[validate(min_value(1))]
    pub revision: Option<i64>,
}

impl SourceInput {
    fn definition(&self) -> SourceDefinition {
        SourceDefinition {
            kind: self.kind.clone(),
            profile: self.profile.clone(),
            label: self.label.clone(),
            enabled: matches!(self.enabled.as_deref(), Some("on" | "1" | "true")),
            base_url: self.base_url.clone(),
            verification: VerificationInput {
                scheme: if self.kind == "aur" {
                    "recipe"
                } else if self.kind == "apt"
                    || self.kind == "dnf"
                    || self.kind == "pacman"
                    || self.kind == "apk"
                    || self.kind == "xbps"
                    || self.kind == "slackware"
                {
                    match self.scheme.as_deref() {
                        Some("pinned") => "pinned",
                        _ => "profile",
                    }
                } else {
                    "ed25519"
                }
                .to_owned(),
                key_id: self.key_id.as_deref().unwrap_or_default().trim().to_owned(),
                public_key: self.public_key.as_deref().unwrap_or_default().trim().to_owned(),
            },
            options: PortableOptions {
                index_path: self.index_path.as_deref().unwrap_or_default().trim().to_owned(),
                suite: self.suite.as_deref().unwrap_or_default().trim().to_owned(),
                release: self.release.as_deref().unwrap_or_default().trim().to_owned(),
                repo_id: self.repo_id.as_deref().unwrap_or_default().trim().to_owned(),
                repodata: self.repodata.as_deref().unwrap_or_default().trim().to_owned(),
                components: self
                    .components
                    .as_deref()
                    .unwrap_or_default()
                    .split([',', ' '])
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned)
                    .collect(),
                architectures: self
                    .architectures
                    .as_deref()
                    .unwrap_or_default()
                    .split([',', ' '])
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned)
                    .collect(),
            },
        }
    }
}

pub async fn index() -> laravel::Result<Page> {
    let sources = Source::query()
        .filter(Source::retired_at.is_null())
        .order_by(Source::label.asc())
        .order_by(Source::public_key.asc())
        .get()
        .await?
        .into_iter()
        .map(|source| {
            let summary = summary_from_row(&source);
            SourceRow {
                definition: crate::services::sources::definition_from_row(&source),
                public_key: summary.public_key,
                revision: summary.revision,
                label: summary.label,
                kind: summary.kind,
                profile: summary.profile,
                enabled: summary.enabled,
                managed: summary.managed,
                endpoint_label: summary.endpoint_label,
                fingerprint: summary.fingerprint,
                trust: summary.trust,
                last_error_code: summary.last_error_code,
            }
        })
        .collect::<Vec<_>>();

    Ok(inertia::render("Repositories/Index", props! { sources }))
}

pub async fn store(Valid(input): Valid<SourceInput>) -> laravel::Result<Redirect> {
    let definition = input.definition();
    let source_key = generate_key();
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some("add".to_owned()),
        source_key: Some(source_key),
        source_definition: Some(definition),
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_SOURCE_CHANGE, &input.label, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}

pub async fn update(Params(key): Params<SourceKey>, Valid(input): Valid<SourceInput>) -> laravel::Result<Redirect> {
    let revision = input.revision.unwrap_or(0);
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some("edit".to_owned()),
        source_key: Some(key.key),
        expected_revision: Some(revision),
        source_definition: Some(input.definition()),
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_SOURCE_CHANGE, &input.label, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct RefreshInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, min_value(1))]
    pub revision: i64,
}

pub async fn refresh(Params(key): Params<SourceKey>, Valid(input): Valid<RefreshInput>) -> laravel::Result<Redirect> {
    let Some(source) = Source::query().filter(Source::public_key.eq(&key.key)).first().await? else {
        laravel::abort!(404);
    };
    if !source.enabled || source.retired_at.is_some() {
        return Ok(Redirect::back().with("status", "Enable this source before refreshing."));
    }
    if source.revision != input.revision {
        return Ok(Redirect::back().with("status", "The source changed; reload it."));
    }
    if let Some(existing) = operations::unresolved_catalog_sync(&source.public_key).await? {
        return Ok(Redirect::to(format!("/activity/{}", existing.public_key)));
    }
    let intent = Intent {
        marker: "catalog".to_owned(),
        mode: Some("catalog_sync".to_owned()),
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    };
    match operations::submit(&input.request_key, KIND_CATALOG_SYNC, &source.label, intent).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct RetireInput {
    #[validate(required, max_length(64))]
    pub request_key: String,
    #[validate(required, min_value(1))]
    pub revision: i64,
    #[validate(max_length(96))]
    pub label: Option<String>,
}

pub async fn destroy(Params(key): Params<SourceKey>, Valid(input): Valid<RetireInput>) -> laravel::Result<Redirect> {
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some("retire".to_owned()),
        source_key: Some(key.key),
        expected_revision: Some(input.revision),
        ..Intent::default()
    };
    match operations::submit(
        &input.request_key,
        KIND_SOURCE_CHANGE,
        input.label.as_deref().unwrap_or("Source"),
        intent,
    )
    .await
    {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
