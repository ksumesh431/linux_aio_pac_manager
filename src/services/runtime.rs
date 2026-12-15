//! Packaged runtime layout and production environment isolation for the desktop shell.

use std::path::{Path, PathBuf};

use laravel::config::Env;

pub const APP_NAME: &str = "AIO PAC Manager";
pub const RESOURCE_MANIFEST: &str = "public/build/manifest.json";
pub const RESOURCE_VIEW: &str = "resources/views/app.html";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RuntimeError {
    #[error("the desktop executable path is missing")]
    MissingExecutable,
    #[error("immutable application resources (public/build and resources/views) were not found")]
    MissingResources,
}

/// Find the immutable resource tree next to the installed executable or above a checkout binary.
///
/// Installed layout: `/usr/lib/aio-pac-manager/aio-pac-manager` with sibling `public/` and
/// `resources/`. Development and extracted-package checks: `target/<profile>/desktop` below a
/// tree that has the same two directories at its root. The result is canonical and independent
/// of the process working directory.
pub fn resolve_resource_base(executable: &Path) -> Result<PathBuf, RuntimeError> {
    let canonical = executable.canonicalize().map_err(|_| RuntimeError::MissingExecutable)?;
    let mut current = canonical.parent();
    while let Some(directory) = current {
        if directory.join(RESOURCE_MANIFEST).is_file() && directory.join(RESOURCE_VIEW).is_file() {
            return directory.canonicalize().map_err(|_| RuntimeError::MissingResources);
        }
        current = directory.parent();
    }
    Err(RuntimeError::MissingResources)
}

/// Build a production-only Laravel environment from the process environment and the persisted
/// per-user key, ignoring `.env` and desktop development overrides.
#[must_use]
pub fn production_env<I, K, V>(process: I, resource_base: &Path, app_key: &str) -> Env
where
    I: IntoIterator<Item = (K, V)>,
    K: Into<String>,
    V: Into<String>,
{
    let base = resource_base.to_string_lossy().into_owned();
    let overrides = [
        ("APP_NAME", APP_NAME.to_owned()),
        ("APP_ENV", "production".to_owned()),
        ("APP_DEBUG", "false".to_owned()),
        ("APP_BASE_PATH", base),
        ("APP_KEY", app_key.to_owned()),
        ("LOG_CHANNEL", "stderr,daily".to_owned()),
        ("LOG_DAILY_DAYS", "5".to_owned()),
        ("SESSION_DRIVER", "cookie".to_owned()),
        ("CACHE_STORE", "memory".to_owned()),
        ("QUEUE_CONNECTION", "sync".to_owned()),
        ("INERTIA_SSR", "false".to_owned()),
        ("BROADCAST_CONNECTION", "log".to_owned()),
        ("FILESYSTEM_DISK", "local".to_owned()),
    ];
    let reserved: Vec<&str> = overrides.iter().map(|(key, _)| *key).collect();
    let filtered = process
        .into_iter()
        .map(|(key, value)| (key.into(), value.into()))
        .filter(|(key, _)| !key.starts_with("TAURI_") && !reserved.contains(&key.as_str()))
        .filter(|(key, _)| {
            !matches!(
                key.as_str(),
                "DB_CONNECTION" | "DATABASE_URL" | "SESSION_SECURE_COOKIE" | "APP_URL"
            )
        });
    Env::from_iter(filtered.chain(overrides.into_iter().map(|(key, value)| (key.to_owned(), value))))
}
