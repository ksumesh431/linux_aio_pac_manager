use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use app::services::runtime::{RESOURCE_MANIFEST, RESOURCE_VIEW, RuntimeError, production_env, resolve_resource_base};
use tempfile::tempdir;

#[test]
fn installed_layout_resolves_from_the_executable_before_boot() {
    let temp = tempdir().unwrap();
    let prefix = temp.path().join("usr/lib/aio-pac-manager");
    fs::create_dir_all(prefix.join("public/build")).unwrap();
    fs::create_dir_all(prefix.join("resources/views")).unwrap();
    fs::write(prefix.join(RESOURCE_MANIFEST), b"{}").unwrap();
    fs::write(prefix.join(RESOURCE_VIEW), b"<html></html>").unwrap();
    let binary = prefix.join("aio-pac-manager");
    fs::write(&binary, b"binary").unwrap();
    let bin_dir = temp.path().join("usr/bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let link = bin_dir.join("aio-pac-manager");
    symlink(&binary, &link).unwrap();

    assert_eq!(resolve_resource_base(&link).unwrap(), prefix.canonicalize().unwrap());
}

#[test]
fn repository_profile_layout_resolves_upward_from_target_profile() {
    let temp = tempdir().unwrap();
    fs::create_dir_all(temp.path().join("public/build")).unwrap();
    fs::create_dir_all(temp.path().join("resources/views")).unwrap();
    fs::write(temp.path().join(RESOURCE_MANIFEST), b"{}").unwrap();
    fs::write(temp.path().join(RESOURCE_VIEW), b"<html></html>").unwrap();
    let binary_dir = temp.path().join("target/release");
    fs::create_dir_all(&binary_dir).unwrap();
    let binary = binary_dir.join("desktop");
    fs::write(&binary, b"binary").unwrap();

    assert_eq!(
        resolve_resource_base(&binary).unwrap(),
        temp.path().canonicalize().unwrap()
    );
}

#[test]
fn missing_immutable_resources_fail_before_laravel_boot() {
    let temp = tempdir().unwrap();
    let binary = temp.path().join("aio-pac-manager");
    fs::write(&binary, b"binary").unwrap();
    assert_eq!(resolve_resource_base(&binary), Err(RuntimeError::MissingResources));
    assert_eq!(
        resolve_resource_base(&temp.path().join("missing")),
        Err(RuntimeError::MissingExecutable)
    );
}

#[test]
fn production_environment_ignores_dotenv_and_development_overrides() {
    let temp = tempdir().unwrap();
    let base = temp.path().join("resources-root");
    fs::create_dir_all(&base).unwrap();
    let process = [
        ("TAURI_DEV_URL", "http://evil.example:9999".to_owned()),
        ("TAURI_OPEN_DEVTOOLS", "true".to_owned()),
        ("TAURI_AUTO_MIGRATE", "false".to_owned()),
        ("APP_DEBUG", "true".to_owned()),
        ("APP_ENV", "local".to_owned()),
        ("APP_BASE_PATH", "/tmp/attacker".to_owned()),
        ("APP_KEY", "base64:attacker-key".to_owned()),
        ("DATABASE_URL", "sqlite:///tmp/attacker.sqlite".to_owned()),
        ("LOG_CHANNEL", "daily".to_owned()),
        ("SESSION_DRIVER", "database".to_owned()),
        ("AIO_TRACE_MARKER", "kept".to_owned()),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()));
    let env = production_env(process, &base, "base64:persisted");
    assert_eq!(env.get::<String>("TAURI_DEV_URL"), None);
    assert_eq!(env.get::<bool>("TAURI_OPEN_DEVTOOLS"), None);
    assert_eq!(env.get::<String>("APP_ENV").as_deref(), Some("production"));
    assert_eq!(env.get::<bool>("APP_DEBUG"), Some(false));
    assert_eq!(env.get::<PathBuf>("APP_BASE_PATH"), Some(base.clone()));
    assert_eq!(env.get::<String>("APP_KEY").as_deref(), Some("base64:persisted"));
    assert_eq!(env.get::<String>("DATABASE_URL"), None);
    assert_eq!(env.get::<String>("LOG_CHANNEL").as_deref(), Some("stderr,daily"));
    assert_eq!(env.get::<String>("LOG_DAILY_DAYS").as_deref(), Some("5"));
    assert_eq!(env.get::<String>("SESSION_DRIVER").as_deref(), Some("cookie"));
    assert_eq!(env.get::<String>("AIO_TRACE_MARKER").as_deref(), Some("kept"));
}

#[test]
fn optional_guest_runtimes_show_versions_and_download_costs() {
    let runtimes = app::services::packages::guest::runtime_info();
    assert!(runtimes.len() >= 8);
    for runtime in &runtimes {
        assert_eq!(runtime.optional_tool, "Podman");
        assert!(runtime.base_download_bytes > 0, "{}", runtime.id);
        assert!(
            runtime.native_manager_version.is_some() || !runtime.manager_version_range.is_empty(),
            "{}",
            runtime.id
        );
    }
}
