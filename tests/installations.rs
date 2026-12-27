mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use app::models::{Installation, Operation};
use app::services::installations::paths_for;
use app::services::installations::{self, AppImageProvider, ENTRY};
use app::services::intake::{IntakeRegistry, accept_paths};
use app::services::launch::LaunchRecord;
use app::services::library::{app_lock, generate_key, parse_receipt, sha256_file};
use app::services::operations::{self, Intent, KIND_CHECK, KIND_INSTALL, KIND_REMOVE, OperationProvider};
use laravel::testing::prelude::*;
use tempfile::tempdir;

async fn find(key: &str) -> Operation {
    Operation::query()
        .filter(Operation::public_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

/// Build the lab application against a persistent XDG root so the desktop shell can see it.
fn lab_app() -> laravel::Application {
    let root = std::env::var("AIO_S05_LAB_ROOT").expect("AIO_S05_LAB_ROOT");
    let data_dir = std::path::Path::new(&root).join("data/com.kp.aiopacmanager");
    fs::create_dir_all(&data_dir).unwrap();
    let database = data_dir.join("aio-pac-manager.sqlite");
    app::testing::configure()
        .with_env("DATABASE_URL", format!("sqlite://{}?mode=rwc", database.display()))
        .create()
}

async fn find_installation(key: &str) -> Installation {
    Installation::query()
        .filter(Installation::public_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn stage(data_dir: &Path, source: &Path) -> app::services::intake::Preview {
    let registry = IntakeRegistry::default();
    let batch = accept_paths(&registry, data_dir, vec![source.to_path_buf()])
        .await
        .unwrap();
    batch.items.into_iter().next().unwrap()
}

fn install_intent(item: &app::services::intake::Preview) -> Intent {
    Intent {
        marker: "install".to_owned(),
        intake_key: Some(item.intake_key.clone()),
        source_name: Some(item.safe_name.clone()),
        source_sha256: Some(item.sha256.clone()),
        installation_key: Some(generate_key()),
        ..Intent::default()
    }
}

async fn reviewed_install(provider: &AppImageProvider, intent: Intent) -> Operation {
    let operation = operations::submit(&generate_key(), KIND_INSTALL, "Clock", intent)
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find(&operation.public_key).await
}

async fn install(provider: &AppImageProvider, intent: Intent) -> Operation {
    let operation = reviewed_install(provider, intent).await;
    assert_eq!(operation.state, operations::STATE_AWAITING_REVIEW);
    let digest = operation.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, operation.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find(&operation.public_key).await
}

#[laravel::test]
async fn an_appimage_installs_verifies_and_launches_from_the_managed_copy(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let source = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    fs::set_permissions(&source, fs::Permissions::from_mode(0o644)).unwrap();
    let item = stage(&data, &source).await;
    let provider = AppImageProvider::new(&data, &applications);

    let operation = reviewed_install(&provider, install_intent(&item)).await;
    assert_eq!(operation.state, operations::STATE_AWAITING_REVIEW);
    let plan = operation.plan_json.as_deref().unwrap();
    assert!(plan.contains("\"install\""));
    assert!(!data.join("apps").exists() || fs::read_dir(data.join("apps")).unwrap().next().is_none());
    assert!(
        !Path::new("launch-probe-ran").exists(),
        "the preview must not execute the image"
    );

    let digest = operation.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, operation.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let finished = find(&operation.public_key).await;
    assert_eq!(
        finished.state,
        operations::STATE_SUCCEEDED,
        "code={:?} detail={:?}",
        finished.error_code,
        finished.error_detail_json
    );

    let installation = Installation::query().first().await?.unwrap();
    let key = installation.public_key.clone();
    let app_dir = data.join("apps").join(&key);
    let payload = app_dir.join(ENTRY);
    assert_eq!(installation.state, "installed");
    assert!(installation.installed_at.is_some());

    let receipt = parse_receipt(&fs::read(app_dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(receipt.installation_key, key);
    assert_eq!(receipt.artifact_pin, sha256_file(&source).unwrap());
    assert_eq!(sha256_file(&payload).unwrap(), receipt.artifact_pin);
    assert_eq!(fs::metadata(&payload).unwrap().permissions().mode() & 0o777, 0o500);
    assert_eq!(
        fs::metadata(&source).unwrap().permissions().mode() & 0o777,
        0o644,
        "the original must keep its mode"
    );

    let export = applications.join(&receipt.exports[0].name);
    assert!(export.is_file());
    let validation = Command::new("desktop-file-validate")
        .arg(&export)
        .output()
        .expect("desktop-file-validate runs");
    assert!(
        validation.status.success(),
        "{}",
        String::from_utf8_lossy(&validation.stderr)
    );

    assert!(!app_dir.join("launch-probe-ran").exists());
    let record = LaunchRecord::from(find_installation(&key).await);
    let launched = app::services::launch::launch_with(&paths_for(&data), &applications, &record, true).unwrap();
    let status = launched.wait().unwrap();
    assert!(status.success(), "status={status:?}");
    assert!(
        app_dir.join("launch-probe-ran").is_file(),
        "the installed copy must run"
    );

    let missing_runtime = app::services::launch::launch_with(&paths_for(&data), &applications, &record, false);
    assert_eq!(missing_runtime.unwrap_err().code, "missing_runtime");
    Ok(())
}

#[laravel::test]
async fn a_type_one_iso_metadata_installs_and_launches(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let source = common::appimage_type1(&temp.path().join("Clock.AppImage"), true);
    let item = stage(&data, &source).await;
    let provider = AppImageProvider::new(&data, &applications);
    let operation = install(&provider, install_intent(&item)).await;
    assert_eq!(
        operation.state,
        operations::STATE_SUCCEEDED,
        "code={:?}",
        operation.error_code
    );
    let plan = operation.plan_json.as_deref().unwrap();
    assert!(plan.contains("\"imageKind\":\"type1\""));
    assert!(plan.contains("\"metadataSource\":\"desktop\""));

    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(installation.display_name, "Clock Probe");
    assert_eq!(installation.version, "1.2.3");
    assert_eq!(installation.native_id, "org.example.ClockProbe");
    let app_dir = data.join("apps").join(&installation.public_key);
    assert!(app_dir.join("icon.png").is_file());
    let record = LaunchRecord::from(find_installation(&installation.public_key).await);
    assert!(
        app::services::launch::launch_with(&paths_for(&data), &applications, &record, true)
            .unwrap()
            .wait()
            .unwrap()
            .success()
    );
    assert!(app_dir.join("launch-probe-ran").is_file());
    fs::remove_file(app_dir.join("launch-probe-ran")).unwrap();

    let removal = operations::submit(
        &generate_key(),
        KIND_REMOVE,
        "Clock Probe",
        Intent {
            marker: "remove".to_owned(),
            installation_key: Some(installation.public_key.clone()),
            expected_revision: Some(find_installation(&installation.public_key).await.revision),
            mode: Some("remove".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&removal.public_key).await;
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&planned.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&removal.public_key).await.state, operations::STATE_SUCCEEDED);
    assert!(!app_dir.exists());
    assert!(fs::read_dir(&applications).unwrap().next().is_none());
    Ok(())
}

#[laravel::test]
async fn a_second_install_of_the_same_app_is_rejected(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let source = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    let item = stage(&data, &source).await;
    let provider = AppImageProvider::new(&data, &applications);
    let first = install(&provider, install_intent(&item)).await;
    assert_ne!(first.state, operations::STATE_FAILED, "code={:?}", first.error_code);

    let second = reviewed_install(&provider, install_intent(&item)).await;
    assert_eq!(second.state, operations::STATE_FAILED);
    assert_eq!(second.error_code.as_deref(), Some("already_installed"));
    Ok(())
}

#[laravel::test]
async fn changed_staged_bytes_fail_before_publication(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let source = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    let item = stage(&data, &source).await;
    let provider = AppImageProvider::new(&data, &applications);
    let operation = reviewed_install(&provider, install_intent(&item)).await;
    let digest = operation.plan_digest.clone().unwrap();

    let staged = data.join("staging").join(&item.intake_key).join("input");
    let mut bytes = fs::read(&staged).unwrap();
    bytes.push(1);
    fs::write(&staged, bytes).unwrap();

    operations::confirm(&operation.public_key, operation.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let failed = find(&operation.public_key).await;
    assert_eq!(failed.state, operations::STATE_FAILED);
    assert_eq!(failed.error_code.as_deref(), Some("input_changed"));
    assert!(!data.join("apps").exists() || fs::read_dir(data.join("apps")).unwrap().next().is_none());
    Ok(())
}

#[laravel::test]
async fn removal_withdraws_only_the_owned_copy_and_is_idempotent(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let source = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    let original_bytes = fs::read(&source).unwrap();
    let item = stage(&data, &source).await;
    let provider = AppImageProvider::new(&data, &applications);
    let installed = install(&provider, install_intent(&item)).await;
    assert_ne!(
        installed.state,
        operations::STATE_FAILED,
        "code={:?} detail={:?}",
        installed.error_code,
        installed.error_detail_json
    );

    let installation = Installation::query().first().await?.unwrap();
    let key = installation.public_key.clone();
    let app_dir = data.join("apps").join(&key);
    let receipt = parse_receipt(&fs::read(app_dir.join("manifest.json")).unwrap()).unwrap();
    let export = applications.join(&receipt.exports[0].name);
    let user_data = data.join("user-data").join(&key);
    fs::create_dir_all(&user_data).unwrap();
    fs::write(user_data.join("settings.ini"), b"keep").unwrap();

    let intent = Intent {
        marker: "remove".to_owned(),
        installation_key: Some(key.clone()),
        expected_revision: Some(installation.revision),
        mode: Some("remove".to_owned()),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_REMOVE, "Clock", intent)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    assert_eq!(planned.state, operations::STATE_AWAITING_REVIEW);
    assert!(app_dir.exists(), "planning must not remove anything");
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&planned.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();

    assert_eq!(find(&operation.public_key).await.state, operations::STATE_SUCCEEDED);
    let removed = find_installation(&key).await;
    assert_eq!(removed.state, "removed");
    assert!(removed.removed_at.is_some());
    assert!(!app_dir.exists());
    assert!(!export.exists());
    assert_eq!(
        fs::read(&source).unwrap(),
        original_bytes,
        "the original stays untouched"
    );
    assert_eq!(fs::read(user_data.join("settings.ini")).unwrap(), b"keep");

    let record = LaunchRecord::from(removed);
    assert_eq!(
        app::services::launch::launch_with(&paths_for(&data), &applications, &record, true)
            .unwrap_err()
            .code,
        "not_installed"
    );

    let again = installations::plan_remove(&paths_for(&data), &applications, &key, &generate_key(), 99, "remove").await;
    assert_eq!(again.unwrap_err().code, "already_removed");
    Ok(())
}

#[laravel::test]
async fn removal_refuses_an_in_use_copy_and_asks_before_deleting_changed_files(
    _app: Application,
) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let source = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    let item = stage(&data, &source).await;
    let provider = AppImageProvider::new(&data, &applications);
    let installed = install(&provider, install_intent(&item)).await;
    assert_ne!(
        installed.state,
        operations::STATE_FAILED,
        "code={:?} detail={:?}",
        installed.error_code,
        installed.error_detail_json
    );

    let installation = Installation::query().first().await?.unwrap();
    let key = installation.public_key.clone();
    let payload = data.join("apps").join(&key).join(ENTRY);

    let plan = installations::plan_remove(
        &paths_for(&data),
        &applications,
        &key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .unwrap();
    let hold = app_lock(&paths_for(&data), &key, false, false).unwrap();
    let failure = provider
        .apply(&operations::Plan {
            operation_key: generate_key(),
            kind: KIND_REMOVE.to_owned(),
            marker: "remove".to_owned(),
            removal: Some(plan),
            ..operations::Plan::default()
        })
        .await
        .unwrap_err();
    assert!(matches!(failure, operations::Failure::Known(code) if code == "in_use"));
    drop(hold);

    fs::set_permissions(&payload, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(&payload, b"tampered").unwrap();
    fs::set_permissions(&payload, fs::Permissions::from_mode(0o500)).unwrap();
    let record = LaunchRecord::from(find_installation(&key).await);
    assert_eq!(
        app::services::launch::launch_with(&paths_for(&data), &applications, &record, true)
            .unwrap_err()
            .code,
        "changed_payload"
    );
    let plan = installations::plan_remove(
        &paths_for(&data),
        &applications,
        &key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .unwrap();
    assert_eq!(plan.required_acknowledgements, ["delete_changed_files"]);
    assert!(plan.warnings[0].contains("payload/app.AppImage"), "{:?}", plan.warnings);

    // Another change after the review must stop the removal.
    fs::write(data.join("apps").join(&key).join("notes.txt"), b"new").unwrap();
    let failure = provider
        .apply(&operations::Plan {
            operation_key: plan.operation_key.clone(),
            kind: KIND_REMOVE.to_owned(),
            removal: Some(plan),
            ..operations::Plan::default()
        })
        .await
        .unwrap_err();
    assert!(matches!(failure, operations::Failure::Known(code) if code == "changed"));
    assert_eq!(find_installation(&key).await.state, "installed");
    Ok(())
}

/// Lab-only: install a real appimagetool-built image into a persistent XDG root,
/// then launch it once. Run with AIO_S05_LAB_ROOT and AIO_S05_LAB_APPIMAGE set.
#[ignore = "lab provider evidence; needs a real AppImage and a persistent XDG root"]
#[laravel::test(app = lab_app)]
async fn lab_real_appimage_installs_and_launches(_app: Application) -> laravel::Result<()> {
    let root = std::env::var("AIO_S05_LAB_ROOT").unwrap();
    let data = std::path::Path::new(&root).join("data/com.kp.aiopacmanager");
    let applications = std::path::Path::new(&root).join("data/applications");
    let source = std::path::PathBuf::from(std::env::var("AIO_S05_LAB_APPIMAGE").unwrap());
    let info = app::services::packages::appimage::inspect(&source).unwrap();
    assert_eq!(info.kind, app::services::packages::appimage::ImageKind::Type2);
    let item = stage(&data, &source).await;
    assert!(item.provider_available, "{:?} {}", item.reason_code, item.message);

    let provider = AppImageProvider::new(&data, &applications);
    let finished = install(&provider, install_intent(&item)).await;
    assert_eq!(
        finished.state,
        operations::STATE_SUCCEEDED,
        "code={:?}",
        finished.error_code
    );

    let installation = Installation::query().first().await?.unwrap();
    let key = installation.public_key.clone();
    let record = LaunchRecord::from(installation);
    let launched = app::services::launch::launch_with(&paths_for(&data), &applications, &record, true).unwrap();
    let status = launched.wait().unwrap();
    println!("installed {key} at apps/{key}/ and launched with {status}");
    assert!(data.join("apps").join(&key).join("gtk-launch-ran.txt").is_file());
    Ok(())
}

#[laravel::test]
async fn an_extra_payload_file_halts_launch_and_is_kept_on_removal(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let source = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    let item = stage(&data, &source).await;
    let provider = AppImageProvider::new(&data, &applications);
    assert_ne!(
        install(&provider, install_intent(&item)).await.state,
        operations::STATE_FAILED
    );

    let installation = Installation::query().first().await?.unwrap();
    let payload_dir = data.join("apps").join(&installation.public_key).join("payload");
    fs::write(payload_dir.join("extra.txt"), b"unknown").unwrap();

    let record = LaunchRecord::from(find_installation(&installation.public_key).await);
    let refused = app::services::launch::launch_with(&paths_for(&data), &applications, &record, true).unwrap_err();
    assert_eq!(refused.code, "inventory_changed");
    assert_eq!(
        refused.message,
        "this app's files changed after it was installed; check it on the Installed page"
    );
    let removed = remove_installed(&provider, &installation.public_key).await;
    assert_eq!(removed.state, operations::STATE_SUCCEEDED, "{:?}", removed.error_code);
    assert!(!data.join("apps").join(&installation.public_key).exists());
    let kept = data.join("user-data").join(&installation.public_key).join("kept-files");
    assert_eq!(fs::read(kept.join("extra.txt")).unwrap(), b"unknown");
    Ok(())
}

#[laravel::test]
async fn a_pending_publication_reconciles_to_installed(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let source = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    let item = stage(&data, &source).await;
    let provider = AppImageProvider::new(&data, &applications);
    let installed = install(&provider, install_intent(&item)).await;
    assert_ne!(
        installed.state,
        operations::STATE_FAILED,
        "code={:?} detail={:?}",
        installed.error_code,
        installed.error_detail_json
    );

    let installation = Installation::query().first().await?.unwrap();
    let plan = operations::Plan {
        operation_key: installation.created_by_operation_key.clone(),
        kind: KIND_INSTALL.to_owned(),
        marker: "install".to_owned(),
        install: Some(installations::InstallPlan {
            installation_key: installation.public_key.clone(),
            operation_key: installation.created_by_operation_key.clone(),
            intake_key: item.intake_key.clone(),
            provider: "appimage".to_owned(),
            profile: "portable".to_owned(),
            native_id: installation.native_id.clone(),
            version: installation.version.clone(),
            arch: installation.arch.clone(),
            channel: "local".to_owned(),
            display_name: installation.display_name.clone(),
            source_label: "Clock.AppImage".to_owned(),
            source_sha256: installation.artifact_pin.clone(),
            source_size: 0,
            source_key: None,
            source_revision: None,
            offer_key: None,
            offer_native_id: None,
            offer_channel: None,
            image_kind: "type2".to_owned(),
            metadata_source: "fallback".to_owned(),
            has_icon: false,
            location_label: format!("apps/{}/", installation.public_key),
            effects: Vec::new(),
            warnings: Vec::new(),
        }),
        ..operations::Plan::default()
    };

    let installation_key = installation.public_key.clone();
    let updated = laravel::db::query!(
        "UPDATE installations SET state = 'pending', receipt_json = NULL, receipt_digest = NULL, installed_at = NULL WHERE public_key = {installation_key}"
    )
    .update()
    .await?;
    assert_eq!(updated, 1);
    let pending = find_installation(&installation.public_key).await;
    assert_eq!(
        provider.observe(&plan).await,
        operations::Observation::Exact,
        "the published entry is provably complete"
    );

    provider.complete(&plan).await.unwrap();
    let finished = find_installation(&installation.public_key).await;
    assert_eq!(finished.state, "installed");
    assert!(finished.receipt_digest.is_some());
    assert!(pending.receipt_digest.is_none());
    Ok(())
}

async fn install_named(
    provider: &AppImageProvider,
    data: &Path,
    temp: &Path,
    name: &str,
    suffix: &[u8],
) -> Installation {
    let directory = temp.join(name).join(format!("case-{}", grep_suffix(suffix)));
    fs::create_dir_all(&directory).unwrap();
    let source = common::appimage_type2(&directory.join("Clock.AppImage"));
    if !suffix.is_empty() {
        let mut bytes = fs::read(&source).unwrap();
        bytes.extend_from_slice(suffix);
        fs::write(&source, bytes).unwrap();
    }
    let item = stage(data, &source).await;
    let operation = install(provider, install_intent(&item)).await;
    assert_eq!(
        operation.state,
        operations::STATE_SUCCEEDED,
        "code={:?}",
        operation.error_code
    );
    find_installation(&operation.installation_key.clone().unwrap_or_default()).await
}

fn grep_suffix(suffix: &[u8]) -> String {
    suffix.iter().map(|byte| format!("{byte:02x}")).collect()
}

async fn run_check(provider: &AppImageProvider, key: &str) -> Operation {
    let installation = find_installation(key).await;
    let operation = operations::submit(
        &generate_key(),
        KIND_CHECK,
        "Clock",
        Intent {
            marker: "check".to_owned(),
            installation_key: Some(key.to_owned()),
            expected_revision: Some(installation.revision),
            mode: Some("check".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    assert_eq!(planned.state, operations::STATE_AWAITING_REVIEW);
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&planned.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find(&operation.public_key).await
}

#[laravel::test]
async fn two_same_name_copies_remove_only_the_selected_key(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let first = install_named(&provider, &data, temp.path(), "one", b"").await;
    let second = install_named(&provider, &data, temp.path(), "two", b"second").await;
    assert_eq!(first.display_name, "Clock");
    assert_eq!(second.display_name, "Clock");
    assert_ne!(first.public_key, second.public_key);

    let lookalike = data.join("apps").join("f".repeat(32));
    fs::create_dir_all(&lookalike).unwrap();
    fs::write(lookalike.join("sentinel.txt"), b"unowned").unwrap();
    let second_export = {
        let receipt =
            parse_receipt(&fs::read(data.join("apps").join(&second.public_key).join("manifest.json")).unwrap())
                .unwrap();
        applications.join(&receipt.exports[0].name)
    };
    let user_data = data.join("user-data").join(&second.public_key);
    fs::create_dir_all(&user_data).unwrap();
    fs::write(user_data.join("settings.ini"), b"keep").unwrap();

    let intent = Intent {
        marker: "remove".to_owned(),
        installation_key: Some(first.public_key.clone()),
        expected_revision: Some(first.revision),
        mode: Some("remove".to_owned()),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_REMOVE, "Clock", intent)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&planned.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&operation.public_key).await.state, operations::STATE_SUCCEEDED);

    assert_eq!(find_installation(&first.public_key).await.state, "removed");
    assert_eq!(find_installation(&second.public_key).await.state, "installed");
    assert!(!data.join("apps").join(&first.public_key).exists());
    assert!(data.join("apps").join(&second.public_key).join(ENTRY).is_file());
    assert!(second_export.is_file());
    assert_eq!(fs::read(lookalike.join("sentinel.txt")).unwrap(), b"unowned");
    assert_eq!(fs::read(user_data.join("settings.ini")).unwrap(), b"keep");

    let old = installations::plan_remove(
        &paths_for(&data),
        &applications,
        &first.public_key,
        &generate_key(),
        first.revision,
        "remove",
    )
    .await;
    assert_eq!(old.unwrap_err().code, "already_removed");
    Ok(())
}

#[laravel::test]
async fn a_check_observes_exactly_and_repairs_only_a_missing_export(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let installation = install_named(&provider, &data, temp.path(), "check", b"").await;
    let key = installation.public_key.clone();

    let exact = installations::plan_check(&paths_for(&data), &applications, &key, installation.revision)
        .await
        .unwrap();
    assert_eq!(exact.status, "exact");
    let operation = run_check(&provider, &key).await;
    assert_eq!(operation.state, operations::STATE_SUCCEEDED);
    let observed = find_installation(&key).await;
    assert_eq!(observed.state, "installed");
    assert!(observed.problem_code.is_none());

    let app_dir = data.join("apps").join(&key);
    let receipt = parse_receipt(&fs::read(app_dir.join("manifest.json")).unwrap()).unwrap();
    let export = applications.join(&receipt.exports[0].name);
    fs::remove_file(&export).unwrap();
    let missing = installations::plan_check(&paths_for(&data), &applications, &key, observed.revision)
        .await
        .unwrap();
    assert_eq!(missing.status, "missing_export");
    assert_eq!(missing.missing_exports.len(), 1);
    let repaired = run_check(&provider, &key).await;
    assert_eq!(repaired.state, operations::STATE_SUCCEEDED);
    assert!(export.is_file());
    assert_eq!(sha256_file(&export).unwrap(), receipt.exports[0].digest);
    assert_eq!(find_installation(&key).await.problem_code, None);
    Ok(())
}

#[laravel::test]
async fn an_edited_menu_entry_is_no_problem_and_is_kept_on_removal(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let installation = install_named(&provider, &data, temp.path(), "drift", b"").await;
    let key = installation.public_key.clone();
    let app_dir = data.join("apps").join(&key);
    let receipt = parse_receipt(&fs::read(app_dir.join("manifest.json")).unwrap()).unwrap();
    let export = applications.join(&receipt.exports[0].name);
    fs::write(&export, b"user changed this\n").unwrap();

    let plan = installations::plan_check(&paths_for(&data), &applications, &key, installation.revision)
        .await
        .unwrap();
    assert_eq!(plan.status, "exact");
    let launched = app::services::launch::launch_with(
        &paths_for(&data),
        &applications,
        &LaunchRecord::from(find_installation(&key).await),
        true,
    );
    assert!(launched.is_ok(), "an edited menu entry must not block Open");
    drop(launched.unwrap().wait());

    let removed = remove_installed(&provider, &key).await;
    assert_eq!(removed.state, operations::STATE_SUCCEEDED, "{:?}", removed.error_code);
    assert!(!export.exists());
    let kept = data.join("user-data").join(&key).join("kept-files");
    assert_eq!(
        fs::read(kept.join(export.file_name().unwrap())).unwrap(),
        b"user changed this\n"
    );
    Ok(())
}

#[laravel::test]
async fn a_proved_missing_copy_gets_metadata_only_cleanup_and_keeps_data(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let installation = install_named(&provider, &data, temp.path(), "missing", b"").await;
    let key = installation.public_key.clone();
    let app_dir = data.join("apps").join(&key);
    let receipt = parse_receipt(&fs::read(app_dir.join("manifest.json")).unwrap()).unwrap();
    let export = applications.join(&receipt.exports[0].name);
    let user_data = data.join("user-data").join(&key);
    fs::create_dir_all(&user_data).unwrap();
    fs::write(user_data.join("settings.ini"), b"keep").unwrap();
    let sentinel = temp.path().join("outside.txt");
    fs::write(&sentinel, b"unrelated").unwrap();

    fs::remove_dir_all(&app_dir).unwrap();
    let plan = installations::plan_check(&paths_for(&data), &applications, &key, installation.revision)
        .await
        .unwrap();
    assert_eq!(plan.status, "absent");
    assert_eq!(plan.problem_code.as_deref(), Some("missing_entry"));
    let operation = run_check(&provider, &key).await;
    assert_eq!(operation.state, operations::STATE_SUCCEEDED);
    let missing = find_installation(&key).await;
    assert_eq!(missing.state, "needs_repair");
    assert_eq!(missing.problem_code.as_deref(), Some("missing_entry"));

    let cleanup_plan = installations::plan_remove(
        &paths_for(&data),
        &applications,
        &key,
        &generate_key(),
        missing.revision,
        "missing_entry",
    )
    .await
    .unwrap();
    assert_eq!(cleanup_plan.mode, "missing_entry");
    let operation = operations::submit(
        &generate_key(),
        KIND_REMOVE,
        "Clock",
        Intent {
            marker: "remove".to_owned(),
            installation_key: Some(key.clone()),
            expected_revision: Some(missing.revision),
            mode: Some("missing_entry".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&planned.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&operation.public_key).await.state, operations::STATE_SUCCEEDED);
    assert_eq!(find_installation(&key).await.state, "removed");
    assert!(!export.exists());
    assert_eq!(fs::read(user_data.join("settings.ini")).unwrap(), b"keep");
    assert_eq!(fs::read(&sentinel).unwrap(), b"unrelated");
    Ok(())
}

#[laravel::test]
async fn an_unavailable_provider_or_busy_copy_is_not_cleaned_up(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);

    let foreign = Installation::factory()
        .state(|installation, _| installation.provider("flatpak").state("needs_repair"))
        .create()
        .await?;
    let plan = installations::plan_check(&paths_for(&data), &applications, &foreign.public_key, foreign.revision)
        .await
        .unwrap();
    assert_eq!(plan.status, "unavailable");
    assert_eq!(plan.problem_code.as_deref(), Some("provider_unavailable"));

    let installation = install_named(&provider, &data, temp.path(), "busy", b"").await;
    let check = installations::plan_check(
        &paths_for(&data),
        &applications,
        &installation.public_key,
        installation.revision,
    )
    .await
    .unwrap();
    let hold = app_lock(&paths_for(&data), &installation.public_key, false, false).unwrap();
    let failure = provider
        .apply(&operations::Plan {
            operation_key: generate_key(),
            kind: KIND_CHECK.to_owned(),
            check: Some(check),
            ..operations::Plan::default()
        })
        .await
        .unwrap_err();
    assert!(matches!(failure, operations::Failure::Known(code) if code == "in_use"));
    drop(hold);
    Ok(())
}

#[laravel::test]
async fn interrupted_removal_restores_or_finishes_from_the_observed_side(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);

    let restore = install_named(&provider, &data, temp.path(), "restore", b"").await;
    let plan = installations::plan_remove(
        &paths_for(&data),
        &applications,
        &restore.public_key,
        &generate_key(),
        restore.revision,
        "remove",
    )
    .await
    .unwrap();
    let key = restore.public_key.clone();
    laravel::db::query!(
        "UPDATE installations SET state = 'removing', revision = revision + 1 WHERE public_key = {key}"
    )
    .update()
    .await?;
    provider
        .restore(&operations::Plan {
            operation_key: generate_key(),
            kind: KIND_REMOVE.to_owned(),
            removal: Some(plan),
            ..operations::Plan::default()
        })
        .await
        .unwrap();
    let restored = find_installation(&key).await;
    assert_eq!(restored.state, "installed");
    assert_eq!(restored.problem_code.as_deref(), Some("interrupted_removal"));

    let finish = install_named(&provider, &data, temp.path(), "finish", b"finish").await;
    let plan = installations::plan_remove(
        &paths_for(&data),
        &applications,
        &finish.public_key,
        &generate_key(),
        finish.revision,
        "remove",
    )
    .await
    .unwrap();
    let key = finish.public_key.clone();
    let app_dir = data.join("apps").join(&key);
    let receipt = parse_receipt(&fs::read(app_dir.join("manifest.json")).unwrap()).unwrap();
    let export = applications.join(&receipt.exports[0].name);
    fs::remove_dir_all(&app_dir).unwrap();
    fs::remove_file(&export).unwrap();
    laravel::db::query!(
        "UPDATE installations SET state = 'removing', revision = revision + 1 WHERE public_key = {key}"
    )
    .update()
    .await?;
    provider
        .complete(&operations::Plan {
            operation_key: plan.operation_key.clone(),
            kind: KIND_REMOVE.to_owned(),
            removal: Some(plan),
            ..operations::Plan::default()
        })
        .await
        .unwrap();
    assert_eq!(find_installation(&key).await.state, "removed");
    Ok(())
}

#[laravel::test]
async fn an_old_key_cannot_remove_a_later_reinstall(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let directory = temp.path().join("reinstall");
    fs::create_dir_all(&directory).unwrap();
    let source = common::appimage_type2(&directory.join("Clock.AppImage"));
    let item = stage(&data, &source).await;
    let first = install(&provider, install_intent(&item)).await;
    assert_eq!(first.state, operations::STATE_SUCCEEDED);
    let first_key = first.installation_key.clone().unwrap();
    let first_row = find_installation(&first_key).await;
    let old_plan = installations::plan_remove(
        &paths_for(&data),
        &applications,
        &first_key,
        &generate_key(),
        first_row.revision,
        "remove",
    )
    .await
    .unwrap();
    let removal = operations::submit(
        &generate_key(),
        KIND_REMOVE,
        "Clock",
        Intent {
            marker: "remove".to_owned(),
            installation_key: Some(first_key.clone()),
            expected_revision: Some(first_row.revision),
            mode: Some("remove".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&removal.public_key).await;
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&planned.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&removal.public_key).await.state, operations::STATE_SUCCEEDED);

    let second = install(&provider, install_intent(&item)).await;
    assert_eq!(second.state, operations::STATE_SUCCEEDED);
    let second_key = second.installation_key.clone().unwrap();
    assert_ne!(first_key, second_key);

    let failure = provider
        .apply(&operations::Plan {
            operation_key: generate_key(),
            kind: KIND_REMOVE.to_owned(),
            removal: Some(old_plan),
            ..operations::Plan::default()
        })
        .await
        .unwrap_err();
    assert!(matches!(failure, operations::Failure::Known(code) if code == "already_removed"));
    assert_eq!(find_installation(&second_key).await.state, "installed");
    assert!(data.join("apps").join(&second_key).join(ENTRY).is_file());
    Ok(())
}

use app::services::packages::archive::Compression;

async fn remove_installed(provider: &AppImageProvider, key: &str) -> Operation {
    remove_as(provider, key, "remove").await
}

async fn remove_as(provider: &AppImageProvider, key: &str, mode: &str) -> Operation {
    let installation = find_installation(key).await;
    let operation = operations::submit(
        &generate_key(),
        KIND_REMOVE,
        "Clock Tar",
        Intent {
            marker: "remove".to_owned(),
            installation_key: Some(key.to_owned()),
            expected_revision: Some(installation.revision),
            mode: Some(mode.to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&planned.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find(&operation.public_key).await
}

#[laravel::test]
async fn every_tar_decoder_installs_launches_and_removes(_app: Application) -> laravel::Result<()> {
    for compression in [
        Compression::Tar,
        Compression::Gzip,
        Compression::Xz,
        Compression::Zstd,
        Compression::Bzip2,
    ] {
        let temp = tempdir().unwrap();
        let data = temp.path().join("data");
        let applications = temp.path().join("applications");
        let source = common::tar_clock(&temp.path().join("Clock.tar"), compression, None);
        let item = stage(&data, &source).await;
        assert_eq!(item.family, "tar", "{:?}", compression);
        assert!(item.provider_available, "{:?}: {:?}", compression, item.reason_code);
        let provider = AppImageProvider::new(&data, &applications);
        let mut intent = install_intent(&item);
        intent.provider = Some("tar".to_owned());
        let operation = install(&provider, intent).await;
        assert_eq!(
            operation.state,
            operations::STATE_SUCCEEDED,
            "{compression:?} code={:?}",
            operation.error_code
        );
        let plan: operations::Plan = serde_json::from_str(operation.plan_json.as_deref().unwrap()).unwrap();
        let tar = plan.tar.unwrap();
        assert_eq!(tar.entry.as_deref(), Some("AppRun"));
        assert_eq!(tar.display_name, "Clock Tar");
        assert_eq!(tar.version, "2.0.0");
        let installation = Installation::query().first().await?.unwrap();
        assert_eq!(installation.provider, "tar");
        let app_dir = data.join("apps").join(&installation.public_key);
        assert!(app_dir.join("payload/AppRun").is_file());
        assert!(app_dir.join("icon.png").is_file());
        let record = LaunchRecord::from(find_installation(&installation.public_key).await);
        assert!(
            app::services::launch::launch_with(&paths_for(&data), &applications, &record, true)
                .unwrap()
                .wait()
                .unwrap()
                .success()
        );
        assert!(app_dir.join("payload/launch-probe-ran").is_file());
        fs::remove_file(app_dir.join("payload/launch-probe-ran")).unwrap();
        let removed = remove_installed(&provider, &installation.public_key).await;
        assert_eq!(removed.state, operations::STATE_SUCCEEDED, "{compression:?}");
        assert!(!app_dir.exists());
        assert!(fs::read_dir(&applications).unwrap().next().is_none());
        Installation::query().delete().await?;
    }
    Ok(())
}

#[laravel::test]
async fn a_multi_entry_archive_persists_choice_and_installs_the_selected_binary(
    _app: Application,
) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let source = common::tar_multi(&temp.path().join("multi.tar.zst"), Compression::Zstd);
    let item = stage(&data, &source).await;
    let provider = AppImageProvider::new(&data, &applications);
    let mut intent = install_intent(&item);
    intent.provider = Some("tar".to_owned());
    let operation = operations::submit(&generate_key(), KIND_INSTALL, "Multi", intent)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let choosing = find(&operation.public_key).await;
    assert_eq!(choosing.state, operations::STATE_AWAITING_CHOICE);
    let plan: operations::Plan = serde_json::from_str(choosing.plan_json.as_deref().unwrap()).unwrap();
    assert_eq!(plan.choices, vec!["bin/clock".to_owned(), "bin/helper".to_owned()]);

    let invalid = operations::choose(&choosing.public_key, choosing.revision, "../bin/clock").await;
    assert!(matches!(invalid, Err(operations::OperationError::Invalid(_))));
    operations::choose(&choosing.public_key, choosing.revision, "bin/helper")
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let reviewed = find(&operation.public_key).await;
    assert_eq!(
        reviewed.state,
        operations::STATE_AWAITING_REVIEW,
        "code={:?}",
        reviewed.error_code
    );
    let plan: operations::Plan = serde_json::from_str(reviewed.plan_json.as_deref().unwrap()).unwrap();
    assert_eq!(plan.tar.as_ref().unwrap().entry.as_deref(), Some("bin/helper"));
    let digest = reviewed.plan_digest.clone().unwrap();
    operations::confirm(&reviewed.public_key, reviewed.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let finished = find(&operation.public_key).await;
    assert_eq!(
        finished.state,
        operations::STATE_SUCCEEDED,
        "code={:?} detail={:?}",
        finished.error_code,
        finished.error_detail_json
    );

    let installation = Installation::query().first().await?.unwrap();
    let receipt =
        parse_receipt(&fs::read(data.join("apps").join(&installation.public_key).join("manifest.json")).unwrap())
            .unwrap();
    match &receipt.locator {
        app::services::library::Locator::Portable { entry, working_dir } => {
            assert_eq!(entry, "payload/bin/helper");
            assert_eq!(working_dir.as_deref(), Some("payload/bin"));
        }
        _ => panic!("portable locator expected"),
    }
    let record = LaunchRecord::from(installation);
    assert!(
        app::services::launch::launch_with(&paths_for(&data), &applications, &record, true)
            .unwrap()
            .wait()
            .unwrap()
            .success()
    );
    assert!(
        data.join("apps")
            .join(&record.installation_key)
            .join("payload/bin/launch-probe-ran")
            .is_file()
    );
    Ok(())
}

#[laravel::test]
async fn a_wrapped_tar_uses_one_root_and_fails_source_only_or_changed_input(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);

    let wrapped = common::tar_clock(
        &temp.path().join("wrapped.tar.gz"),
        Compression::Gzip,
        Some("Clock-1.2"),
    );
    let item = stage(&data, &wrapped).await;
    let mut intent = install_intent(&item);
    intent.provider = Some("tar".to_owned());
    let operation = install(&provider, intent).await;
    assert_eq!(
        operation.state,
        operations::STATE_SUCCEEDED,
        "code={:?}",
        operation.error_code
    );
    let plan: operations::Plan = serde_json::from_str(operation.plan_json.as_deref().unwrap()).unwrap();
    assert_eq!(plan.tar.as_ref().unwrap().wrapper.as_deref(), Some("Clock-1.2"));
    assert_eq!(plan.tar.as_ref().unwrap().entry.as_deref(), Some("AppRun"));

    let source_only = common::tar_data(&temp.path().join("data.tar"));
    let item = stage(&data, &source_only).await;
    assert_eq!(item.family, "tar");
    assert_eq!(item.reason_code, Some("no_entrypoint"));
    let mut intent = install_intent(&item);
    intent.provider = Some("tar".to_owned());
    let failed = operations::submit(&generate_key(), KIND_INSTALL, "Data", intent)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&failed.public_key).await.state, operations::STATE_FAILED);
    assert_eq!(
        find(&failed.public_key).await.error_code.as_deref(),
        Some("no_entrypoint")
    );

    let changed = common::tar_clock(&temp.path().join("changed.tar"), Compression::Tar, None);
    let item = stage(&data, &changed).await;
    let mut intent = install_intent(&item);
    intent.provider = Some("tar".to_owned());
    let operation = reviewed_install(&provider, intent).await;
    let digest = operation.plan_digest.clone().unwrap();
    let staged = data.join("staging").join(&item.intake_key).join("input");
    let mut bytes = fs::read(&staged).unwrap();
    bytes.push(0);
    fs::write(&staged, bytes).unwrap();
    operations::confirm(&operation.public_key, operation.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(
        find(&operation.public_key).await.error_code.as_deref(),
        Some("input_changed")
    );
    Ok(())
}

#[laravel::test]
async fn a_changed_tar_app_is_removed_after_an_acknowledgement(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let source = common::tar_clock(&temp.path().join("Clock.tar"), Compression::Tar, None);
    let item = stage(&data, &source).await;
    let provider = AppImageProvider::new(&data, &applications);
    let mut intent = install_intent(&item);
    intent.provider = Some("tar".to_owned());
    assert_eq!(install(&provider, intent).await.state, operations::STATE_SUCCEEDED);
    let installation = Installation::query().first().await?.unwrap();
    let app_dir = data.join("apps").join(&installation.public_key);
    // The app updated itself: one original changed, one file added.
    fs::write(app_dir.join("payload/data.txt"), b"newer data").unwrap();
    fs::write(app_dir.join("payload/extra.txt"), b"unknown").unwrap();

    run_check(&provider, &installation.public_key).await;
    let changed = find_installation(&installation.public_key).await;
    assert_eq!(changed.state, "needs_repair");
    assert_eq!(changed.problem_code.as_deref(), Some("inventory_changed"));
    assert_eq!(changed.removal_mode(), Some("remove"));

    let operation = operations::submit(
        &generate_key(),
        KIND_REMOVE,
        "Clock",
        Intent {
            marker: "remove".to_owned(),
            installation_key: Some(changed.public_key.clone()),
            expected_revision: Some(changed.revision),
            mode: Some("remove".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    let digest = planned.plan_digest.clone().unwrap();
    assert!(
        operations::confirm(&planned.public_key, planned.revision, &digest, &[])
            .await
            .is_err(),
        "deleting changed files needs the checkbox"
    );
    let acknowledged = ["delete_changed_files".to_owned()];
    operations::confirm(&planned.public_key, planned.revision, &digest, &acknowledged)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&operation.public_key).await.state, operations::STATE_SUCCEEDED);
    assert!(!app_dir.exists());
    let kept = data.join("user-data").join(&changed.public_key).join("kept-files");
    assert_eq!(fs::read(kept.join("extra.txt")).unwrap(), b"unknown");
    assert!(!kept.join("data.txt").exists());
    Ok(())
}

#[laravel::test]
async fn a_damaged_record_can_be_removed_and_its_files_are_kept(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let key = install_named(&provider, &data, temp.path(), "damaged", b"")
        .await
        .public_key;
    laravel::db::query!("UPDATE installations SET receipt_json = 'broken' WHERE public_key = {key}")
        .update()
        .await?;

    run_check(&provider, &key).await;
    let damaged = find_installation(&key).await;
    assert_eq!(damaged.problem_code.as_deref(), Some("invalid_receipt"));
    assert_eq!(damaged.removal_mode(), Some("forget"));
    let removed = remove_as(&provider, &key, "forget").await;
    assert_eq!(removed.state, operations::STATE_SUCCEEDED, "{:?}", removed.error_code);
    assert_eq!(find_installation(&key).await.state, "removed");
    assert!(!data.join("apps").join(&key).exists());
    let kept = data.join("user-data").join(&key).join("kept-files");
    assert!(kept.join(ENTRY).is_file(), "the app file is kept, not deleted");
    assert_eq!(
        fs::read_dir(&applications).unwrap().count(),
        0,
        "no dead menu entry stays behind"
    );
    Ok(())
}

#[laravel::test]
async fn an_interrupted_portable_removal_resolves_through_reconcile(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    for (name, folder_withdrawn, expected) in [("kept", false, "installed"), ("gone", true, "removed")] {
        let installation = install_named(&provider, &data, temp.path(), name, name.as_bytes()).await;
        let key = installation.public_key.clone();
        let operation = operations::submit(
            &generate_key(),
            KIND_REMOVE,
            "Clock",
            Intent {
                marker: "remove".to_owned(),
                installation_key: Some(key.clone()),
                expected_revision: Some(installation.revision),
                mode: Some("remove".to_owned()),
                ..Intent::default()
            },
        )
        .await
        .unwrap();
        operations::run_until_idle(&provider, 8).await.unwrap();
        let operation_key = operation.public_key.clone();
        // The manager stopped while it was removing the app.
        laravel::db::query!("UPDATE operations SET state = 'needs_repair' WHERE public_key = {operation_key}")
            .update()
            .await?;
        laravel::db::query!("UPDATE installations SET state = 'removing' WHERE public_key = {key}")
            .update()
            .await?;
        let app_dir = data.join("apps").join(&key);
        if folder_withdrawn {
            fs::create_dir_all(data.join("retired")).unwrap();
            fs::rename(&app_dir, data.join("retired").join(&operation_key)).unwrap();
        }
        let stopped = find(&operation_key).await;
        operations::reconcile(&operation_key, stopped.revision).await.unwrap();
        operations::run_until_idle(&provider, 8).await.unwrap();
        assert_ne!(find(&operation_key).await.state, operations::STATE_NEEDS_REPAIR);
        assert_eq!(find_installation(&key).await.state, expected);
        assert_eq!(app_dir.exists(), !folder_withdrawn);
        assert!(!data.join("retired").join(&operation_key).exists());
    }
    Ok(())
}

#[laravel::test]
async fn f09_portable_aliases_share_a_slot_for_identical_bytes(_app: Application) -> laravel::Result<()> {
    for (fixture, duplicate_name) in [("portable.tgz", "copy.tar.gz"), ("portable.txz", "copy.tar.xz")] {
        let temp = tempdir().unwrap();
        let data = temp.path().join("data");
        let applications = temp.path().join("applications");
        let source = temp.path().join("source").join(fixture).to_path_buf();
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/f09")
                .join(fixture),
            &source,
        )
        .unwrap();
        let item = stage(&data, &source).await;
        assert_eq!(item.family, "tar");
        assert!(item.provider_available);
        let provider = AppImageProvider::new(&data, &applications);
        let mut intent = install_intent(&item);
        intent.provider = Some("tar".to_owned());
        let operation = install(&provider, intent).await;
        assert_eq!(
            operation.state,
            operations::STATE_SUCCEEDED,
            "{fixture} code={:?}",
            operation.error_code
        );
        let installation = Installation::query().first().await?.unwrap();
        let app_dir = data.join("apps").join(&installation.public_key);
        let marker = app_dir.join("payload/launch-probe-ran");
        let record = LaunchRecord::from(find_installation(&installation.public_key).await);
        assert!(
            app::services::launch::launch_with(&paths_for(&data), &applications, &record, true)
                .unwrap()
                .wait()
                .unwrap()
                .success()
        );
        assert!(marker.is_file());
        fs::remove_file(&marker).unwrap();

        let duplicate = temp.path().join(duplicate_name);
        fs::copy(&source, &duplicate).unwrap();
        let duplicate_item = stage(&data, &duplicate).await;
        let mut duplicate_intent = install_intent(&duplicate_item);
        duplicate_intent.provider = Some("tar".to_owned());
        let failed = operations::submit(&generate_key(), KIND_INSTALL, "Clock", duplicate_intent)
            .await
            .unwrap();
        operations::run_until_idle(&provider, 8).await.unwrap();
        let failed = find(&failed.public_key).await;
        assert_eq!(failed.state, operations::STATE_FAILED, "{duplicate_name}");
        assert_eq!(
            failed.error_code.as_deref(),
            Some("already_installed"),
            "{duplicate_name}"
        );
        assert_eq!(Installation::query().count().await?, 1);

        let removed = remove_installed(&provider, &installation.public_key).await;
        assert_eq!(removed.state, operations::STATE_SUCCEEDED, "{fixture}");
        Installation::query().delete().await?;
    }
    Ok(())
}

#[laravel::test]
async fn a_stale_or_direct_package_request_never_reserves_a_portable_slot(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    for (fixture, name, code) in [
        ("clock.xbps", "portable.tar.gz", "package_archive"),
        ("desk-clock-1.2-x86_64-2.txz", "portable.tar.gz", "ambiguous_archive"),
        ("late-marker.tgz", "portable.tar.gz", "package_archive"),
        ("mixed.tar.gz", "portable.tar.gz", "ambiguous_archive"),
        ("wrong-codec.tgz", "portable.tgz", "format_mismatch"),
        ("half-plist.tgz", "portable.tar.gz", "ambiguous_archive"),
    ] {
        let source = temp.path().join("source").join(fixture);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/f09")
                .join(fixture),
            &source,
        )
        .unwrap();
        let item = stage(&data, &source).await;
        let intent = Intent {
            marker: "install".to_owned(),
            provider: Some("tar".to_owned()),
            intake_key: Some(item.intake_key.clone()),
            source_name: Some(name.to_owned()),
            source_sha256: Some(item.sha256.clone()),
            installation_key: Some(generate_key()),
            ..Intent::default()
        };
        let operation = operations::submit(&generate_key(), KIND_INSTALL, name, intent)
            .await
            .unwrap();
        operations::run_until_idle(&provider, 8).await.unwrap();
        let failed = find(&operation.public_key).await;
        assert_eq!(failed.state, operations::STATE_FAILED, "{fixture}");
        assert_eq!(failed.error_code.as_deref(), Some(code), "{fixture}");
        assert_eq!(Installation::query().count().await?, 0, "{fixture}");
        assert!(!data.join("apps").exists() || fs::read_dir(data.join("apps")).unwrap().next().is_none());
    }
    Ok(())
}

/// Lab-only: install, launch and remove the real GTK fixture through all five decoders.
/// Set AIO_S07_LAB_APPDIR to the prepared ClockProbe-2.0 directory.
#[ignore = "lab provider evidence; launches the real GTK fixture five times"]
#[laravel::test]
async fn lab_all_tar_decoders_install_launch_and_remove(_app: Application) -> laravel::Result<()> {
    let appdir = std::path::PathBuf::from(std::env::var("AIO_S07_LAB_APPDIR").expect("AIO_S07_LAB_APPDIR"));
    for compression in [
        Compression::Tar,
        Compression::Gzip,
        Compression::Xz,
        Compression::Zstd,
        Compression::Bzip2,
    ] {
        let temp = tempdir().unwrap();
        let data = temp.path().join("data");
        let applications = temp.path().join("applications");
        let archive = common::real_tar_archive(&temp.path().join("ClockProbe-2.0.tar"), compression, &appdir);
        let renamed = temp.path().join(format!("ClockProbe-2.0-{:?}", compression));
        fs::rename(archive, &renamed).unwrap();
        let item = stage(&data, &renamed).await;
        assert!(item.provider_available, "{compression:?}");
        let provider = AppImageProvider::new(&data, &applications);
        let mut intent = install_intent(&item);
        intent.provider = Some("tar".to_owned());
        let operation = install(&provider, intent).await;
        assert_eq!(
            operation.state,
            operations::STATE_SUCCEEDED,
            "{compression:?} code={:?}",
            operation.error_code
        );
        let installation = Installation::query().first().await?.unwrap();
        let app_dir = data.join("apps").join(&installation.public_key);
        let marker = app_dir.join("payload/gtk-launch-ran.txt");
        let record = LaunchRecord::from(find_installation(&installation.public_key).await);
        assert!(
            app::services::launch::launch_with(&paths_for(&data), &applications, &record, true)
                .unwrap()
                .wait()
                .unwrap()
                .success(),
            "{compression:?}"
        );
        assert!(marker.is_file(), "{compression:?}");
        fs::remove_file(&marker).unwrap();
        let removed = remove_installed(&provider, &installation.public_key).await;
        assert_eq!(removed.state, operations::STATE_SUCCEEDED, "{compression:?}");
        assert!(!app_dir.exists());
        Installation::query().delete().await?;
    }
    Ok(())
}

async fn accept_changes(provider: &AppImageProvider, key: &str) -> Operation {
    let installation = find_installation(key).await;
    let operation = operations::submit(
        &generate_key(),
        KIND_CHECK,
        "Clock",
        Intent {
            marker: "check".to_owned(),
            installation_key: Some(key.to_owned()),
            expected_revision: Some(installation.revision),
            mode: Some("accept".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find(&operation.public_key).await
}

async fn confirm_accept(provider: &AppImageProvider, planned: &Operation) -> Operation {
    let digest = planned.plan_digest.clone().unwrap();
    let acknowledged = ["accept_changed_files".to_owned()];
    operations::confirm(&planned.public_key, planned.revision, &digest, &acknowledged)
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find(&planned.public_key).await
}

async fn changed_tar(provider: &AppImageProvider, data: &Path, temp: &Path) -> (String, PathBuf) {
    let source = common::tar_clock(&temp.join("Clock.tar"), Compression::Tar, None);
    let item = stage(data, &source).await;
    let mut intent = install_intent(&item);
    intent.provider = Some("tar".to_owned());
    assert_eq!(install(provider, intent).await.state, operations::STATE_SUCCEEDED);
    let key = Installation::query().first().await.unwrap().unwrap().public_key;
    let app_dir = data.join("apps").join(&key);
    fs::write(app_dir.join("payload/data.txt"), b"newer data").unwrap();
    fs::write(app_dir.join("payload/extra.txt"), b"mine").unwrap();
    run_check(provider, &key).await;
    (key, app_dir)
}

async fn open_code(data: &Path, applications: &Path, key: &str) -> Option<&'static str> {
    let record = LaunchRecord::from(find_installation(key).await);
    match app::services::launch::launch_with(&paths_for(data), applications, &record, true) {
        Ok(launched) => {
            launched.wait().unwrap();
            None
        }
        Err(refused) => Some(refused.code),
    }
}

#[laravel::test]
async fn accepted_changes_open_again_and_still_belong_to_the_user(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let (key, app_dir) = changed_tar(&provider, &data, temp.path()).await;
    let before = find_installation(&key).await;
    assert!(before.can_accept_changes());

    let planned = accept_changes(&provider, &key).await;
    assert_eq!(
        planned.state,
        operations::STATE_AWAITING_REVIEW,
        "{:?}",
        planned.error_code
    );
    let digest = planned.plan_digest.clone().unwrap();
    assert!(
        operations::confirm(&planned.public_key, planned.revision, &digest, &[])
            .await
            .is_err(),
        "accepting needs the checkbox"
    );
    let plan = planned.plan_json.clone().unwrap();
    assert!(
        plan.contains("Changed: data.txt") && plan.contains("Added: extra.txt"),
        "{plan}"
    );
    assert_eq!(
        confirm_accept(&provider, &planned).await.state,
        operations::STATE_SUCCEEDED
    );

    let accepted = find_installation(&key).await;
    assert_eq!(
        (accepted.state.as_str(), accepted.problem_code.as_deref()),
        ("installed", None)
    );
    assert_eq!(accepted.artifact_pin, before.artifact_pin);
    let receipt: app::services::library::Receipt =
        serde_json::from_str(accepted.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt.generation, 2);
    assert_eq!(open_code(&data, &applications, &key).await, None);

    fs::write(app_dir.join("payload/extra.txt"), b"mine again").unwrap();
    assert_eq!(open_code(&data, &applications, &key).await, Some("inventory_changed"));
    run_check(&provider, &key).await;
    let planned = accept_changes(&provider, &key).await;
    assert_eq!(
        confirm_accept(&provider, &planned).await.state,
        operations::STATE_SUCCEEDED
    );
    assert_eq!(open_code(&data, &applications, &key).await, None);

    let installation = find_installation(&key).await;
    let plan = installations::plan_remove(
        &paths_for(&data),
        &applications,
        &key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .unwrap();
    assert_eq!(plan.required_acknowledgements, ["delete_changed_files"]);
    provider
        .apply(&operations::Plan {
            operation_key: plan.operation_key.clone(),
            kind: KIND_REMOVE.to_owned(),
            removal: Some(plan),
            ..operations::Plan::default()
        })
        .await
        .unwrap();
    let kept = data.join("user-data").join(&key).join("kept-files/extra.txt");
    assert_eq!(fs::read(kept).unwrap(), b"mine again");
    Ok(())
}

#[laravel::test]
async fn only_the_reviewed_changes_are_accepted(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let (key, app_dir) = changed_tar(&provider, &data, temp.path()).await;
    let receipt = fs::read(app_dir.join("manifest.json")).unwrap();

    let planned = accept_changes(&provider, &key).await;
    // Same name and same size as in the review, other content.
    fs::write(app_dir.join("payload/extra.txt"), b"evil").unwrap();
    let failed = confirm_accept(&provider, &planned).await;
    assert_eq!(failed.state, operations::STATE_FAILED);
    assert_eq!(failed.error_code.as_deref(), Some("changed"));
    assert_eq!(fs::read(app_dir.join("manifest.json")).unwrap(), receipt);
    assert!(!app_dir.join("inventory.next.json").exists());
    assert!(find_installation(&key).await.can_accept_changes());

    std::os::unix::fs::symlink("/etc/hostname", app_dir.join("payload/link")).unwrap();
    let refused = accept_changes(&provider, &key).await;
    assert_eq!(refused.error_code.as_deref(), Some("unsupported_files"));
    fs::remove_file(app_dir.join("payload/link")).unwrap();

    fs::remove_file(app_dir.join("payload/AppRun")).unwrap();
    let refused = accept_changes(&provider, &key).await;
    assert_eq!(refused.error_code.as_deref(), Some("missing_payload"));
    Ok(())
}

#[laravel::test]
async fn an_interrupted_acceptance_is_finished_or_undone(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let (key, app_dir) = changed_tar(&provider, &data, temp.path()).await;
    let inventory = app_dir.join("inventory.json");
    let next = app_dir.join("inventory.next.json");
    let old_inventory = fs::read(&inventory).unwrap();
    let old = find_installation(&key).await;
    let planned = accept_changes(&provider, &key).await;
    let operation_key = planned.public_key.clone();
    assert_eq!(
        confirm_accept(&provider, &planned).await.state,
        operations::STATE_SUCCEEDED
    );

    let interrupt = async || {
        laravel::db::query!("UPDATE operations SET state = 'needs_repair' WHERE public_key = {operation_key}")
            .update()
            .await
            .unwrap();
        let stopped = find(&operation_key).await;
        operations::reconcile(&stopped.public_key, stopped.revision)
            .await
            .unwrap();
        operations::run_until_idle(&provider, 8).await.unwrap();
        find(&operation_key).await
    };

    // Stopped after the SQL write, before the rename.
    fs::rename(&inventory, &next).unwrap();
    fs::write(&inventory, &old_inventory).unwrap();
    assert_eq!(interrupt().await.state, operations::STATE_SUCCEEDED);
    assert!(!next.exists());
    assert_eq!(open_code(&data, &applications, &key).await, None);

    // Stopped after the receipt file, before the SQL write.
    fs::rename(&inventory, &next).unwrap();
    fs::write(&inventory, &old_inventory).unwrap();
    let (receipt_json, receipt_digest) = (old.receipt_json.clone(), old.receipt_digest.clone());
    laravel::db::query!(
        "UPDATE installations SET state = 'needs_repair', problem_code = 'inventory_changed',
         receipt_json = {receipt_json}, receipt_digest = {receipt_digest} WHERE public_key = {key}"
    )
    .update()
    .await?;
    let undone = interrupt().await;
    assert_eq!(undone.state, operations::STATE_FAILED);
    assert_eq!(undone.error_code.as_deref(), Some("interrupted_acceptance"));
    assert!(!next.exists());
    assert_eq!(
        Some(sha256_file(&app_dir.join("manifest.json")).unwrap()),
        old.receipt_digest
    );
    let again = accept_changes(&provider, &key).await;
    assert_eq!(
        confirm_accept(&provider, &again).await.state,
        operations::STATE_SUCCEEDED
    );
    assert_eq!(open_code(&data, &applications, &key).await, None);
    Ok(())
}
