use laravel::prelude::*;
use laravel_rust_tauri::Tauri;

use crate::services::support;

/// User-initiated, read-only, redacted support summary.
pub async fn show(tauri: Inject<Tauri>) -> laravel::Result<String> {
    let data_dir = tauri.data_dir()?;
    Ok(serde_json::to_string_pretty(&support::diagnostics(&data_dir)).unwrap_or_else(|_| "{}".to_owned()))
}
