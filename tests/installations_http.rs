mod common;

use std::fs;

use app::models::{Installation, Operation};
use app::services::installations::AppImageProvider;
use app::services::library::generate_key;
use app::services::operations::{OperationProvider, Plan};
use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;
use tempfile::tempdir;

async fn find_operation(key: &str) -> Operation {
    Operation::query()
        .filter(Operation::public_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

#[laravel::test]
async fn the_preview_install_button_starts_one_reviewed_operation(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let source = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    fake.script_open_files(Some(vec![source]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect location").to_owned();
    let batch_key = location.trim_start_matches("/intake/").to_owned();

    let page = app.get(&location).await;
    page.assert_ok().assert_inertia().component("Intake/Preview");
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("an intake key")
        .to_owned();

    let response = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", generate_key()), ("intake_key", intake_key.clone())])
        .await;
    response.assert_redirect();
    let location = response.header("location").expect("activity location").to_owned();
    let operation_key = location.trim_start_matches("/activity/").to_owned();
    let operation = find_operation(&operation_key).await;
    assert_eq!(operation.kind, "install");
    assert!(operation.state == "queued_plan" || operation.state == "planning");

    let provider = AppImageProvider::new(&data, &applications);
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let reviewed = find_operation(&operation_key).await;
    assert_eq!(reviewed.state, "awaiting_review");
    let digest = reviewed.plan_digest.clone().unwrap();

    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([("revision", reviewed.revision.to_string()), ("plan_digest", digest)])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_operation(&operation_key).await.state, "succeeded");
    assert_eq!(Installation::query().count().await?, 1);

    let installation = Installation::query().first().await?.unwrap();
    let second = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    second.assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let duplicate = Operation::query()
        .order_by(Operation::id.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!(duplicate.state, "failed");
    assert_eq!(duplicate.error_code.as_deref(), Some("already_installed"));

    let removal = app
        .post("/removal-plans")
        .form([
            ("request_key", generate_key()),
            ("installation_key", installation.public_key.clone()),
            ("revision", installation.revision.to_string()),
            ("mode", "remove".to_owned()),
        ])
        .await;
    removal.assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let removal_operation = Operation::query()
        .filter(Operation::kind.eq("remove"))
        .first()
        .await?
        .unwrap();
    assert_eq!(removal_operation.state, "awaiting_review");
    let digest = removal_operation.plan_digest.clone().unwrap();
    app.post(format!("/activity/{}/confirmations", removal_operation.public_key))
        .form([
            ("revision", removal_operation.revision.to_string()),
            ("plan_digest", digest),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(Installation::query().first().await?.unwrap().state, "removed");
    assert!(!data.join("apps").join(&installation.public_key).exists());
    assert!(fs::read_dir(&applications).unwrap().next().is_none());
    Ok(())
}

#[laravel::test]
async fn preview_mode_cannot_start_install_launch_reveal_or_removal(app: Application) {
    app.post("/intake/00000000000000000000000000000000/installations")
        .form([("request_key", generate_key()), ("intake_key", generate_key())])
        .await
        .assert_not_found();
    app.post("/installations/00000000000000000000000000000000/launches")
        .form([("revision", "1".to_owned())])
        .await
        .assert_not_found();
    app.post("/installations/00000000000000000000000000000000/reveals")
        .form([("revision", "1".to_owned())])
        .await
        .assert_not_found();
    app.post("/removal-plans")
        .form([
            ("request_key", generate_key()),
            ("installation_key", generate_key()),
            ("revision", "1".to_owned()),
            ("mode", "remove".to_owned()),
        ])
        .await
        .assert_not_found();
}

#[laravel::test]
async fn desktop_checks_reach_review_and_missing_entry_cleanup_is_guarded(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let source = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    let item = {
        let registry = app::services::intake::IntakeRegistry::default();
        app::services::intake::accept_paths(&registry, &data, vec![source])
            .await
            .unwrap()
            .items
            .into_iter()
            .next()
            .unwrap()
    };
    let provider = AppImageProvider::new(&data, &applications);
    let intent = app::services::operations::Intent {
        marker: "install".to_owned(),
        intake_key: Some(item.intake_key),
        source_name: Some(item.safe_name),
        source_sha256: Some(item.sha256),
        installation_key: Some(generate_key()),
        ..app::services::operations::Intent::default()
    };
    let install = app::services::operations::submit(&generate_key(), "install", "Clock", intent)
        .await
        .unwrap();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_operation(&install.public_key).await;
    app::services::operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let installed = Installation::query().first().await?.unwrap();
    let key = installed.public_key.clone();

    let invalid = app
        .post("/removal-plans")
        .form([
            ("request_key", generate_key()),
            ("installation_key", key.clone()),
            ("revision", installed.revision.to_string()),
            ("mode", "missing_entry".to_owned()),
        ])
        .await;
    invalid.assert_redirect();
    assert!(Operation::query().filter(Operation::kind.eq("remove")).count().await? == 0);

    let response = app
        .post(format!("/installations/{key}/checks"))
        .form([
            ("request_key", generate_key()),
            ("revision", installed.revision.to_string()),
        ])
        .await;
    response.assert_redirect();
    let location = response.header("location").expect("activity location").to_owned();
    let check_key = location.trim_start_matches("/activity/").to_owned();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let reviewed = find_operation(&check_key).await;
    assert_eq!(reviewed.kind, "check");
    assert_eq!(reviewed.state, "awaiting_review");
    let active = app
        .post(format!("/installations/{key}/checks"))
        .form([
            ("request_key", generate_key()),
            ("revision", installed.revision.to_string()),
        ])
        .await;
    active.assert_redirect();
    assert_eq!(
        active.header("location"),
        Some(format!("/activity/{check_key}").as_str())
    );

    let accept = async |revision: i64| {
        app.post(format!("/installations/{key}/change-acceptances"))
            .form([("request_key", generate_key()), ("revision", revision.to_string())])
            .await
    };
    accept(installed.revision).await.assert_redirect();
    assert_eq!(
        find_operation(&check_key).await.state,
        "awaiting_review",
        "nothing to accept"
    );

    let payload = data.join("apps").join(&key).join("payload");
    std::fs::write(payload.join("settings.ini"), b"saved").unwrap();
    laravel::db::query!(
        "UPDATE installations SET state = 'needs_repair', problem_code = 'inventory_changed' WHERE public_key = {key}"
    )
    .update()
    .await?;
    let response = accept(installed.revision).await;
    let location = response.header("location").expect("activity location").to_owned();
    assert_ne!(location, format!("/activity/{check_key}"));
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_operation(&check_key).await.state, "cancelled");
    let page = app.get(location.as_str()).await;
    page.assert_ok();
    page.assert_see("accept_changed_files");
    page.assert_see("Added: settings.ini");
    Ok(())
}

#[laravel::test]
async fn preview_mode_cannot_run_an_installation_check(app: Application) {
    app.post("/installations/00000000000000000000000000000000/checks")
        .form([("request_key", generate_key()), ("revision", "1".to_owned())])
        .await
        .assert_not_found();
    app.post("/installations/00000000000000000000000000000000/change-acceptances")
        .form([("request_key", generate_key()), ("revision", "1".to_owned())])
        .await
        .assert_not_found();
}

#[laravel::test]
async fn a_tar_preview_choice_reaches_review_and_installs(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let source = common::tar_multi(
        &temp.path().join("multi.tar.zst"),
        app::services::packages::archive::Compression::Zstd,
    );
    fake.script_open_files(Some(vec![source]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect location").to_owned();
    let batch_key = location.trim_start_matches("/intake/").to_owned();
    let page = app.get(&location).await;
    page.assert_ok()
        .assert_inertia()
        .component("Intake/Preview")
        .equals("batch.items.0.family", "tar")
        .equals("batch.items.0.providerAvailable", true);
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("intake key")
        .to_owned();

    let response = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let provider = AppImageProvider::new(&data, &applications);
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let choosing = find_operation(&operation_key).await;
    assert_eq!(choosing.state, "awaiting_choice");
    assert_eq!(
        choosing
            .plan_json
            .as_deref()
            .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
            .and_then(|value| value.get("choices").cloned())
            .unwrap(),
        serde_json::json!(["bin/clock", "bin/helper"])
    );

    app.post(format!("/activity/{operation_key}/choices"))
        .form([
            ("revision", choosing.revision.to_string()),
            ("choice_id", "bin/helper".to_owned()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let reviewed = find_operation(&operation_key).await;
    assert_eq!(reviewed.state, "awaiting_review");
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([
            ("revision", reviewed.revision.to_string()),
            ("plan_digest", reviewed.plan_digest.clone().unwrap()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(installation.provider, "tar");
    assert_eq!(find_operation(&operation_key).await.state, "succeeded");
    assert!(
        data.join("apps")
            .join(&installation.public_key)
            .join("payload/bin/helper")
            .is_file()
    );
    Ok(())
}

#[laravel::test]
async fn f09_preview_shows_package_families_without_install_actions(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/f09");
    fake.script_open_files(Some(vec![
        fixtures.join("portable.tgz"),
        fixtures.join("clock.xbps"),
        fixtures.join("desk-clock-1.2-x86_64-2.txz"),
        fixtures.join("mixed.tar.gz"),
    ]));
    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect location").to_owned();
    let page = app.get(&location).await;
    page.assert_ok()
        .assert_inertia()
        .component("Intake/Preview")
        .equals("batch.items.0.family", "tar")
        .equals("batch.items.0.providerAvailable", true)
        .equals("batch.items.1.family", "xbps")
        .equals("batch.items.1.providerAvailable", false)
        .equals("batch.items.1.reasonCode", "invalid_package")
        .equals("batch.items.2.family", "slackware")
        .equals("batch.items.2.providerAvailable", false)
        .equals("batch.items.3.family", "ambiguous")
        .equals("batch.items.3.providerAvailable", false)
        .equals("batch.items.3.reasonCode", "ambiguous_archive");

    let batch_key = location.trim_start_matches("/intake/").to_owned();
    let xbps_key = page
        .assert_inertia()
        .prop("batch.items.1.intakeKey")
        .and_then(|value| value.as_str())
        .expect("xbps intake key")
        .to_owned();
    let operations = Operation::query().count().await?;
    let response = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", generate_key()), ("intake_key", xbps_key)])
        .await;
    response.assert_redirect();
    assert_eq!(Operation::query().count().await?, operations);
    Ok(())
}

#[ignore = "lab: needs rootless Podman and both pinned APT test images"]
#[laravel::test]
async fn a_deb_target_choice_renders_and_persists_through_the_review_pages(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let deb = std::env::var("AIO_S13_DEB").unwrap_or_else(|_| {
        "/tmp/aio-s13/ubuntu/repo/pool/main/d/desk-clock/desk-clock_2.4.0-1ubuntu1_amd64.deb".to_owned()
    });
    fake.script_open_files(Some(vec![std::path::PathBuf::from(deb)]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect location").to_owned();
    let batch_key = location.trim_start_matches("/intake/").to_owned();
    let page = app.get(&location).await;
    page.assert_ok()
        .assert_inertia()
        .component("Intake/Preview")
        .equals("batch.items.0.family", "deb")
        .equals("batch.items.0.providerAvailable", true);
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("intake key")
        .to_owned();
    let message = page
        .assert_inertia()
        .prop("batch.items.0.message")
        .and_then(|value| value.as_str())
        .expect("intake message")
        .to_owned();
    assert!(message.contains("debian:trixie:amd64"), "{message}");
    assert!(message.contains("ubuntu:noble:amd64"), "{message}");

    let response = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let provider = AppImageProvider::new(&data, &applications);
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let choosing = find_operation(&operation_key).await;
    assert_eq!(choosing.state, "awaiting_choice");

    let page = app.get(format!("/activity/{operation_key}")).await;
    page.assert_ok().assert_inertia().component("Activity/Show");
    let choices = page
        .assert_inertia()
        .prop("operation.review.choices")
        .and_then(|value| value.as_array())
        .cloned()
        .expect("the target choices are rendered");
    assert_eq!(choices.len(), 2);
    let ubuntu = choices
        .iter()
        .filter_map(|choice| choice.as_str())
        .find(|choice| choice.starts_with("ubuntu:noble:amd64@sha256:"))
        .expect("the Ubuntu target is rendered")
        .to_owned();

    app.post(format!("/activity/{operation_key}/choices"))
        .form([
            ("revision", choosing.revision.to_string()),
            ("choice_id", ubuntu.clone()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let reviewed = find_operation(&operation_key).await;
    assert_eq!(reviewed.state, "awaiting_review");
    let page = app.get(format!("/activity/{operation_key}")).await;
    page.assert_ok()
        .assert_inertia()
        .equals("operation.review.deb.targetId", "ubuntu:noble:amd64")
        .equals("operation.review.deb.profile", "ubuntu-noble-apt-test")
        .equals("operation.review.deb.targetRevision", ubuntu);
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([
            ("revision", reviewed.revision.to_string()),
            ("plan_digest", reviewed.plan_digest.clone().unwrap()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_operation(&operation_key).await.state, "succeeded");
    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(installation.profile, "ubuntu-noble-apt-test");
    assert_eq!(installation.channel, "ubuntu:noble:amd64");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap())?;
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let remove = app::services::installations::plan_remove(
        &app::services::installations::paths_for(&data),
        &applications,
        &installation.public_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the removal plan builds");
    let remove_key = remove.operation_key.clone();
    let removed = provider
        .apply(&Plan {
            operation_key: remove_key,
            kind: "remove".to_owned(),
            marker: installation.display_name,
            choices: Vec::new(),
            choice: None,
            required_acknowledgements: Vec::new(),
            install: None,
            tar: None,
            removal: Some(remove),
            check: None,
            source: None,
            catalog: None,
            directory: None,
            flatpak: None,
            deb: None,
            dnf: None,
            pacman: None,
            apk: None,
            xbps: None,
            slackware: None,
            recipe: None,
            selection: None,
            update_check: None,
            update: None,
        })
        .await
        .expect("the Ubuntu installation removes");
    assert_eq!(removed, app::services::operations::Observation::Absent);
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman and the Fedora RPM test image"]
#[laravel::test]
async fn a_local_rpm_reaches_review_and_installs_through_the_queue(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let rpm = std::env::var("AIO_S14_RPM")
        .unwrap_or_else(|_| "/tmp/aio-s14/out/repo/desk-clock-2.0.0-1.fc43.x86_64.rpm".to_owned());
    fake.script_open_files(Some(vec![std::path::PathBuf::from(rpm)]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect location").to_owned();
    let batch_key = location.trim_start_matches("/intake/").to_owned();
    let page = app.get(&location).await;
    page.assert_ok()
        .assert_inertia()
        .component("Intake/Preview")
        .equals("batch.items.0.family", "rpm")
        .equals("batch.items.0.providerAvailable", true);
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("intake key")
        .to_owned();
    let message = page
        .assert_inertia()
        .prop("batch.items.0.message")
        .and_then(|value| value.as_str())
        .expect("intake message")
        .to_owned();
    assert!(message.contains("fedora:43:x86_64"), "{message}");

    let response = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let provider = AppImageProvider::new(&data, &applications);
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_operation(&operation_key).await;
    assert_eq!(planned.state, "awaiting_review");
    let page = app.get(format!("/activity/{operation_key}")).await;
    page.assert_ok()
        .assert_inertia()
        .component("Activity/Show")
        .equals("operation.review.dnf.targetId", "fedora:43:x86_64")
        .equals("operation.review.dnf.profile", "fedora-43-rpm-test")
        .equals("operation.review.dnf.version", "2:2.0.0-1.fc43");
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([
            ("revision", planned.revision.to_string()),
            ("plan_digest", planned.plan_digest.clone().unwrap()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_operation(&operation_key).await.state, "succeeded");
    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(installation.profile, "fedora-43-rpm-test");
    assert_eq!(installation.channel, "fedora:43:x86_64");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap())?;
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let remove = app::services::installations::plan_remove(
        &app::services::installations::paths_for(&data),
        &applications,
        &installation.public_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the Fedora removal plan builds");
    let remove_key = remove.operation_key.clone();
    provider
        .apply(&Plan {
            operation_key: remove_key,
            kind: "remove".to_owned(),
            marker: installation.display_name,
            choices: Vec::new(),
            choice: None,
            required_acknowledgements: Vec::new(),
            install: None,
            tar: None,
            removal: Some(remove),
            check: None,
            source: None,
            catalog: None,
            directory: None,
            flatpak: None,
            deb: None,
            dnf: None,
            pacman: None,
            apk: None,
            xbps: None,
            slackware: None,
            recipe: None,
            selection: None,
            update_check: None,
            update: None,
        })
        .await
        .expect("the Fedora removal applies");
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Arch image and the fixture"]
#[laravel::test]
async fn a_local_arch_package_reaches_review_and_installs_through_the_queue(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let package = std::env::var("AIO_S15_PACKAGE")
        .unwrap_or_else(|_| "/tmp/aio-s15/out/local/desk-clock-2:2.0.0-1-x86_64.pkg.tar.zst".to_owned());
    fake.script_open_files(Some(vec![std::path::PathBuf::from(package)]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect location").to_owned();
    let batch_key = location.trim_start_matches("/intake/").to_owned();
    let page = app.get(&location).await;
    page.assert_ok()
        .assert_inertia()
        .component("Intake/Preview")
        .equals("batch.items.0.family", "pacman")
        .equals("batch.items.0.providerAvailable", true);
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("intake key")
        .to_owned();
    let message = page
        .assert_inertia()
        .prop("batch.items.0.message")
        .and_then(|value| value.as_str())
        .expect("intake message")
        .to_owned();
    assert!(message.contains("arch:rolling:x86_64"), "{message}");

    let response = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let provider = AppImageProvider::new(&data, &applications);
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_operation(&operation_key).await;
    assert_eq!(planned.state, "awaiting_review");
    let page = app.get(format!("/activity/{operation_key}")).await;
    page.assert_ok()
        .assert_inertia()
        .component("Activity/Show")
        .equals("operation.review.pacman.targetId", "arch:rolling:x86_64")
        .equals("operation.review.pacman.profile", "arch-rolling-pacman-test")
        .equals("operation.review.pacman.version", "2:2.0.0-1");
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([
            ("revision", planned.revision.to_string()),
            ("plan_digest", planned.plan_digest.clone().unwrap()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_operation(&operation_key).await.state, "succeeded");
    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(installation.profile, "arch-rolling-pacman-test");
    assert_eq!(installation.channel, "arch:rolling:x86_64");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap())?;
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "pacman:desk-clock-2:2.0.0-1-x86_64"
    );
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let remove = app::services::installations::plan_remove(
        &app::services::installations::paths_for(&data),
        &applications,
        &installation.public_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the Arch removal plan builds");
    let remove_key = remove.operation_key.clone();
    provider
        .apply(&Plan {
            operation_key: remove_key,
            kind: "remove".to_owned(),
            marker: installation.display_name,
            choices: Vec::new(),
            choice: None,
            required_acknowledgements: Vec::new(),
            install: None,
            tar: None,
            removal: Some(remove),
            check: None,
            source: None,
            catalog: None,
            directory: None,
            flatpak: None,
            deb: None,
            dnf: None,
            pacman: None,
            apk: None,
            xbps: None,
            slackware: None,
            recipe: None,
            selection: None,
            update_check: None,
            update: None,
        })
        .await
        .expect("the Arch removal applies");
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Alpine image and the fixture"]
#[laravel::test]
async fn a_local_alpine_package_reaches_review_and_installs_through_the_queue(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let package = std::env::var("AIO_S17_PACKAGE")
        .unwrap_or_else(|_| "/tmp/aio-s17/out/local/desk-clock-2.0.0-r0.apk".to_owned());
    fake.script_open_files(Some(vec![std::path::PathBuf::from(package)]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect location").to_owned();
    let batch_key = location.trim_start_matches("/intake/").to_owned();
    let page = app.get(&location).await;
    page.assert_ok()
        .assert_inertia()
        .component("Intake/Preview")
        .equals("batch.items.0.family", "apk")
        .equals("batch.items.0.providerAvailable", true);
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("intake key")
        .to_owned();
    let message = page
        .assert_inertia()
        .prop("batch.items.0.message")
        .and_then(|value| value.as_str())
        .expect("intake message")
        .to_owned();
    assert!(message.contains("alpine:3.22:x86_64"), "{message}");

    let response = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let provider = AppImageProvider::new(&data, &applications);
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_operation(&operation_key).await;
    assert_eq!(planned.state, "awaiting_review");
    let page = app.get(format!("/activity/{operation_key}")).await;
    page.assert_ok()
        .assert_inertia()
        .component("Activity/Show")
        .equals("operation.review.apk.targetId", "alpine:3.22:x86_64")
        .equals("operation.review.apk.profile", "alpine-322-apk-test")
        .equals("operation.review.apk.version", "2.0.0-r0")
        .equals("operation.review.apk.trust", "local_origin");
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([
            ("revision", planned.revision.to_string()),
            ("plan_digest", planned.plan_digest.clone().unwrap()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_operation(&operation_key).await.state, "succeeded");
    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(installation.profile, "alpine-322-apk-test");
    assert_eq!(installation.channel, "alpine:3.22:x86_64");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap())?;
    assert_eq!(receipt["locator"]["packageIdentity"], "apk:desk-clock-2.0.0-r0-x86_64");
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let remove = app::services::installations::plan_remove(
        &app::services::installations::paths_for(&data),
        &applications,
        &installation.public_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the Alpine removal plan builds");
    let remove_key = remove.operation_key.clone();
    provider
        .apply(&Plan {
            operation_key: remove_key,
            kind: "remove".to_owned(),
            marker: installation.display_name,
            choices: Vec::new(),
            choice: None,
            required_acknowledgements: Vec::new(),
            install: None,
            tar: None,
            removal: Some(remove),
            check: None,
            source: None,
            catalog: None,
            directory: None,
            flatpak: None,
            deb: None,
            dnf: None,
            pacman: None,
            apk: None,
            xbps: None,
            slackware: None,
            recipe: None,
            selection: None,
            update_check: None,
            update: None,
        })
        .await
        .expect("the Alpine removal applies");
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Void image and the fixture"]
#[laravel::test]
async fn a_local_void_package_reaches_review_and_installs_through_the_queue(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let package = std::env::var("AIO_S17A_PACKAGE")
        .unwrap_or_else(|_| "/tmp/aio-s17a/out/local/desk-clock-1.2_3.x86_64.xbps".to_owned());
    fake.script_open_files(Some(vec![std::path::PathBuf::from(package)]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect location").to_owned();
    let batch_key = location.trim_start_matches("/intake/").to_owned();
    let page = app.get(&location).await;
    page.assert_ok()
        .assert_inertia()
        .component("Intake/Preview")
        .equals("batch.items.0.family", "xbps")
        .equals("batch.items.0.providerAvailable", true);
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("intake key")
        .to_owned();
    let message = page
        .assert_inertia()
        .prop("batch.items.0.message")
        .and_then(|value| value.as_str())
        .expect("intake message")
        .to_owned();
    assert!(message.contains("void:rolling:x86_64"), "{message}");

    let response = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let provider = AppImageProvider::new(&data, &applications);
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_operation(&operation_key).await;
    assert_eq!(planned.state, "awaiting_review");
    let page = app.get(format!("/activity/{operation_key}")).await;
    page.assert_ok()
        .assert_inertia()
        .component("Activity/Show")
        .equals("operation.review.xbps.targetId", "void:rolling:x86_64")
        .equals("operation.review.xbps.profile", "void-rolling-xbps-test")
        .equals("operation.review.xbps.version", "1.2_3")
        .equals("operation.review.xbps.trust", "local_origin");
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([
            ("revision", planned.revision.to_string()),
            ("plan_digest", planned.plan_digest.clone().unwrap()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_operation(&operation_key).await.state, "succeeded");
    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(installation.profile, "void-rolling-xbps-test");
    assert_eq!(installation.channel, "void:rolling:x86_64");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap())?;
    assert_eq!(receipt["locator"]["packageIdentity"], "xbps:desk-clock-1.2_3-x86_64");
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let remove = app::services::installations::plan_remove(
        &app::services::installations::paths_for(&data),
        &applications,
        &installation.public_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the Void removal plan builds");
    let remove_key = remove.operation_key.clone();
    provider
        .apply(&Plan {
            operation_key: remove_key,
            kind: "remove".to_owned(),
            marker: installation.display_name,
            choices: Vec::new(),
            choice: None,
            required_acknowledgements: Vec::new(),
            install: None,
            tar: None,
            removal: Some(remove),
            check: None,
            source: None,
            catalog: None,
            directory: None,
            flatpak: None,
            deb: None,
            dnf: None,
            pacman: None,
            apk: None,
            xbps: None,
            slackware: None,
            recipe: None,
            selection: None,
            update_check: None,
            update: None,
        })
        .await
        .expect("the Void removal applies");
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Slackware image and the fixture"]
#[laravel::test]
async fn a_local_slackware_package_reaches_review_and_installs_through_the_queue(
    app: Application,
) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let package = std::env::var("AIO_S17B_PACKAGE")
        .unwrap_or_else(|_| "/tmp/aio-s17b/out/local/desk-clock-1.2-x86_64-2.txz".to_owned());
    fake.script_open_files(Some(vec![std::path::PathBuf::from(package)]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect location").to_owned();
    let batch_key = location.trim_start_matches("/intake/").to_owned();
    let page = app.get(&location).await;
    page.assert_ok()
        .assert_inertia()
        .component("Intake/Preview")
        .equals("batch.items.0.family", "slackware")
        .equals("batch.items.0.providerAvailable", true);
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("intake key")
        .to_owned();
    let message = page
        .assert_inertia()
        .prop("batch.items.0.message")
        .and_then(|value| value.as_str())
        .expect("intake message")
        .to_owned();
    assert!(message.contains("slackware:15.0:x86_64"), "{message}");

    let response = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let provider = AppImageProvider::new(&data, &applications);
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_operation(&operation_key).await;
    assert_eq!(planned.state, "awaiting_review");
    let page = app.get(format!("/activity/{operation_key}")).await;
    page.assert_ok()
        .assert_inertia()
        .component("Activity/Show")
        .equals("operation.review.slackware.targetId", "slackware:15.0:x86_64")
        .equals("operation.review.slackware.profile", "slackware-150-pkgtools-test")
        .equals("operation.review.slackware.version", "1.2")
        .equals("operation.review.slackware.build", "2")
        .equals("operation.review.slackware.trust", "local_origin");
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([
            ("revision", planned.revision.to_string()),
            ("plan_digest", planned.plan_digest.clone().unwrap()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_operation(&operation_key).await.state, "succeeded");
    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(installation.profile, "slackware-150-pkgtools-test");
    assert_eq!(installation.channel, "slackware:15.0:x86_64");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap())?;
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "slackware:desk-clock-1.2-x86_64-2"
    );
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let remove = app::services::installations::plan_remove(
        &app::services::installations::paths_for(&data),
        &applications,
        &installation.public_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the Slackware removal plan builds");
    provider
        .apply(&Plan {
            operation_key: remove.operation_key.clone(),
            kind: "remove".to_owned(),
            marker: installation.display_name,
            choices: Vec::new(),
            choice: None,
            required_acknowledgements: Vec::new(),
            install: None,
            tar: None,
            removal: Some(remove),
            check: None,
            source: None,
            catalog: None,
            directory: None,
            flatpak: None,
            deb: None,
            dnf: None,
            pacman: None,
            apk: None,
            xbps: None,
            slackware: None,
            recipe: None,
            selection: None,
            update_check: None,
            update: None,
        })
        .await
        .expect("the Slackware removal applies");
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Arch images and the AUR fixture"]
#[laravel::test]
async fn an_aur_snapshot_reaches_recipe_review_and_builds_after_acknowledgement(
    app: Application,
) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let snapshot = std::env::var("AIO_S16_SNAPSHOT")
        .unwrap_or_else(|_| "/tmp/aio-s16/out/snapshots/desk-clock-aur-1.0-1.tar.gz".to_owned());
    fake.script_open_files(Some(vec![std::path::PathBuf::from(snapshot)]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("redirect location").to_owned();
    let batch_key = location.trim_start_matches("/intake/").to_owned();
    let page = app.get(&location).await;
    page.assert_ok()
        .assert_inertia()
        .component("Intake/Preview")
        .equals("batch.items.0.family", "aur")
        .equals("batch.items.0.providerAvailable", true);
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("intake key")
        .to_owned();
    let response = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let provider = AppImageProvider::new(&data, &applications);
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let choice = find_operation(&operation_key).await;
    assert_eq!(choice.state, "awaiting_choice");
    assert!(choice.plan_json.as_deref().unwrap().contains("desk-clock-aur-extra"));
    app.post(format!("/activity/{operation_key}/choices"))
        .form([
            ("revision", choice.revision.to_string()),
            ("choice_id", "desk-clock-aur".to_owned()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_operation(&operation_key).await;
    assert_eq!(planned.state, "awaiting_review");
    let page = app.get(format!("/activity/{operation_key}")).await;
    page.assert_ok()
        .assert_inertia()
        .component("Activity/Show")
        .equals("operation.review.recipe.pkgbase", "desk-clock-aur")
        .equals("operation.review.recipe.selectedOutput", "desk-clock-aur")
        .equals("operation.review.requiredAcknowledgements.0", "reviewed_recipe");
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([
            ("revision", planned.revision.to_string()),
            ("plan_digest", planned.plan_digest.clone().unwrap()),
        ])
        .await
        .assert_redirect();
    assert_eq!(find_operation(&operation_key).await.state, "awaiting_review");
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([
            ("revision", planned.revision.to_string()),
            ("plan_digest", planned.plan_digest.clone().unwrap()),
            ("acknowledgements[]", "reviewed_recipe".to_owned()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_operation(&operation_key).await.state, "succeeded");
    let installation = Installation::query().first().await?.unwrap();
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap())?;
    assert_eq!(receipt["origin"]["kind"], "recipe");
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "pacman:desk-clock-aur-1.0-1-x86_64"
    );
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let remove = app::services::installations::plan_remove(
        &app::services::installations::paths_for(&data),
        &applications,
        &installation.public_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the AUR removal plan builds");
    let remove_key = remove.operation_key.clone();
    provider
        .apply(&Plan {
            operation_key: remove_key,
            kind: "remove".to_owned(),
            marker: installation.display_name,
            choices: Vec::new(),
            choice: None,
            required_acknowledgements: Vec::new(),
            install: None,
            tar: None,
            removal: Some(remove),
            check: None,
            source: None,
            catalog: None,
            directory: None,
            flatpak: None,
            deb: None,
            dnf: None,
            pacman: None,
            apk: None,
            xbps: None,
            slackware: None,
            recipe: None,
            selection: None,
            update_check: None,
            update: None,
        })
        .await
        .expect("the AUR removal applies");
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[laravel::test]
async fn selecting_the_same_file_again_after_removal_starts_a_new_operation(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let source = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    fake.script_open_files(Some(vec![source.clone()]));
    let provider = AppImageProvider::new(&data, &applications);

    let first_batch = app.post("/file-selections").await;
    first_batch.assert_redirect();
    let first_location = first_batch.header("location").unwrap().to_owned();
    let batch_key = first_location.trim_start_matches("/intake/").to_owned();
    let page = app.get(&first_location).await;
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("an intake key")
        .to_owned();
    let first = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", batch_key.clone()), ("intake_key", intake_key.clone())])
        .await;
    first.assert_redirect();
    let first_key = first
        .header("location")
        .unwrap()
        .trim_start_matches("/activity/")
        .to_owned();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let reviewed = find_operation(&first_key).await;
    app.post(format!("/activity/{first_key}/confirmations"))
        .form([
            ("revision", reviewed.revision.to_string()),
            ("plan_digest", reviewed.plan_digest.unwrap()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let installation = Installation::query().first().await?.unwrap();
    app.post("/removal-plans")
        .form([
            ("request_key", generate_key()),
            ("installation_key", installation.public_key.clone()),
            ("revision", installation.revision.to_string()),
            ("mode", "remove".to_owned()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let removal = Operation::query()
        .filter(Operation::kind.eq("remove"))
        .order_by(Operation::id.desc())
        .first()
        .await?
        .unwrap();
    app.post(format!("/activity/{}/confirmations", removal.public_key))
        .form([
            ("revision", removal.revision.to_string()),
            ("plan_digest", removal.plan_digest.clone().unwrap()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(Installation::query().first().await?.unwrap().state, "removed");

    fake.script_open_files(Some(vec![source]));
    let second_open = app.post("/file-selections").await;
    second_open.assert_redirect();
    assert_eq!(second_open.header("location").unwrap(), first_location);
    let second = app
        .post(format!("/intake/{batch_key}/installations"))
        .form([("request_key", batch_key.clone()), ("intake_key", intake_key)])
        .await;
    second.assert_redirect();
    let second_key = second
        .header("location")
        .unwrap()
        .trim_start_matches("/activity/")
        .to_owned();
    assert_ne!(second_key, first_key, "a new operation replaces the finished one");
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let second_operation = find_operation(&second_key).await;
    assert_eq!(second_operation.state, "awaiting_review");
    Ok(())
}
