use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Deserialize;

use crate::services::intake::IntakeRegistry;

#[derive(Debug, Deserialize)]
pub struct BatchKey {
    pub key: String,
}

pub async fn show(Params(key): Params<BatchKey>, registry: Inject<IntakeRegistry>) -> laravel::Result<Page> {
    let Some(batch) = registry.find(&key.key) else {
        laravel::abort!(404);
    };

    Ok(inertia::render("Intake/Preview", props! { batch }))
}

pub async fn error() -> Page {
    inertia::render("Intake/Error", props! {})
}

pub async fn preparing() -> Page {
    inertia::render("Intake/Preparing", props! {})
}
