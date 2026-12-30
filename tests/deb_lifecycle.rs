//! Real Debian guest lifecycle through the manager service layer.
//!
//! Ignored by default: needs rootless Podman, the pinned Debian test image and
//! the fixture package from `tests/fixtures/apt/build-fixture.sh`.

use std::path::{Path, PathBuf};

use app::models::Installation;
use app::services::installations::{self, AppImageProvider, DebInstallPlan};
use app::services::launch::{self, LaunchRecord};
use app::services::library::generate_key;
use app::services::operations::{Intent, Observation, OperationProvider, Plan};
use laravel::Application;

fn fixture_deb() -> PathBuf {
    std::env::var("AIO_S12_DEB")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/tmp/aio-s12/repo/pool/main/d/desk-clock/desk-clock_1.2.3-1_amd64.deb"))
}

fn stage(data_dir: &Path, source: &Path) -> String {
    let intake = generate_key();
    let directory = data_dir.join("staging").join(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(source, directory.join("input")).unwrap();
    intake
}

#[ignore = "lab: needs rootless Podman and the pinned Debian test image"]
#[laravel::test]
async fn a_local_deb_moves_through_plan_apply_launch_check_and_remove(_app: Application) -> laravel::Result<()> {
    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let operation = generate_key();
    let installation_key = generate_key();
    let source = fixture_deb();
    let digest = app::services::library::sha256_file(&source).unwrap();
    let intake = stage(data.path(), &source);
    let intent = Intent {
        marker: "deb".to_owned(),
        provider: Some("deb".to_owned()),
        intake_key: Some(intake.clone()),
        source_name: Some("desk-clock_1.2.3-1_amd64.deb".to_owned()),
        source_sha256: Some(digest.clone()),
        installation_key: Some(installation_key.clone()),
        target: Some(format!(
            "debian:trixie:amd64@sha256:{}",
            app::services::packages::apt::profile_digest()
        )),
        ..Intent::default()
    };
    let plan = match installations::plan_deb_install(&paths, &operation, &intent)
        .await
        .expect("the local Debian plan builds")
    {
        installations::DebPlanOutcome::Ready(plan) => *plan,
        installations::DebPlanOutcome::Choice { .. } => panic!("the Debian target was explicit"),
    };
    assert_eq!(plan.target_id, "debian:trixie:amd64");
    assert_eq!(plan.native_id, "desk-clock");
    assert_eq!(plan.version, "1:1.2.3-1");
    assert_eq!(plan.arch, "amd64");
    assert_eq!(plan.trust, "local_origin");
    assert_eq!(plan.resolved, vec!["desk-clock"]);
    assert_eq!(plan.executable, vec!["/usr/bin/desk-clock"]);
    assert!(plan.entry_id.ends_with("desk-clock.desktop"));

    let provider = AppImageProvider::new(data.path(), applications.path());
    let install_plan = Plan {
        operation_key: operation.clone(),
        kind: "install".to_owned(),
        marker: plan.display_name.clone(),
        choices: Vec::new(),
        choice: None,
        required_acknowledgements: Vec::new(),
        install: None,
        tar: None,
        removal: None,
        check: None,
        source: None,
        catalog: None,
        directory: None,
        flatpak: None,
        deb: Some(plan.clone()),
        dnf: None,
        pacman: None,
        apk: None,
        xbps: None,
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    let observed = provider.apply(&install_plan).await.expect("the Debian install applies");
    assert_eq!(observed, Observation::Exact);
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);

    // Simulate a process death after the image commit but before the receipt.
    let installation_key_sql = installation_key.clone();
    laravel::db::query!(
        "UPDATE installations SET state = 'pending', locator_json = NULL, receipt_json = NULL, receipt_digest = NULL, \
         installed_at = NULL WHERE public_key = {installation_key_sql}"
    )
    .update()
    .await?;
    let app_dir = paths.app_dir(&installation_key);
    let _ = std::fs::remove_file(app_dir.join("manifest.json"));
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    installations::complete_deb_install(&paths, &plan)
        .await
        .expect("the post-commit receipt is recovered");
    let recovered = Installation::query()
        .filter(Installation::public_key.eq(&installation_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(recovered.state, "installed");
    assert!(recovered.receipt_json.is_some());

    let installation = Installation::query()
        .filter(Installation::public_key.eq(&installation_key))
        .first()
        .await?
        .expect("the installation row is published");
    assert_eq!(installation.state, "installed");
    assert_eq!(installation.provider, "guest");
    assert_eq!(installation.profile, "debian-trixie-apt-test");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    assert!(image_id.starts_with("sha256:"));

    let remove_plan = installations::plan_remove(
        &paths,
        applications.path(),
        &installation_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the guest removal plan builds");
    assert_eq!(remove_plan.provider, "guest");
    let check_plan = installations::plan_check(&paths, applications.path(), &installation_key, installation.revision)
        .await
        .expect("the guest check plan builds");
    assert_eq!(check_plan.status, "exact");

    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some() {
        let record = LaunchRecord::from(installation.clone());
        let launched = launch::launch_with(&paths, applications.path(), &record, true).expect("the guest app launches");
        std::thread::sleep(std::time::Duration::from_secs(3));
        let mut launched = launched;
        assert!(launched.child.try_wait().unwrap().is_none(), "the GTK entry exited");
        let _ = launched.child.kill();
        let _ = launched.child.wait();
        let running = std::process::Command::new("podman")
            .args([
                "ps",
                "--filter",
                &format!("label=io.aiopac.installation={installation_key}"),
                "--format",
                "{{.Names}}",
            ])
            .output()
            .unwrap();
        for name in String::from_utf8_lossy(&running.stdout).lines() {
            app::services::packages::guest::stop_instance(name).await.unwrap();
        }
    }

    let remove_operation = remove_plan.operation_key.clone();
    let removal = Plan {
        operation_key: remove_operation,
        kind: "remove".to_owned(),
        marker: installation.display_name.clone(),
        choices: Vec::new(),
        choice: None,
        required_acknowledgements: Vec::new(),
        install: None,
        tar: None,
        removal: Some(remove_plan),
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
    };
    assert_eq!(
        provider.apply(&removal).await.expect("the guest removal applies"),
        Observation::Absent
    );
    let refreshed = Installation::query()
        .filter(Installation::public_key.eq(&installation_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(refreshed.state, "removed");
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    let containers = std::process::Command::new("podman")
        .args([
            "ps",
            "-a",
            "--filter",
            &format!("label=io.aiopac.installation={installation_key}"),
            "--format",
            "{{.Names}}",
        ])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&containers.stdout).trim(), "");
    Ok(())
}

#[allow(dead_code)]
fn unused(_: &DebInstallPlan) {}

async fn operation(public_key: &str) -> app::models::Operation {
    app::models::Operation::query()
        .filter(app::models::Operation::public_key.eq(public_key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

#[ignore = "lab: needs rootless Podman and the pinned Debian test image"]
#[laravel::test]
async fn a_deb_intake_operation_reaches_review_and_removes_through_the_queue(_app: Application) -> laravel::Result<()> {
    use app::services::operations::{self, KIND_INSTALL, KIND_REMOVE};

    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let provider = AppImageProvider::new(data.path(), applications.path());
    let source = fixture_deb();
    let digest = app::services::library::sha256_file(&source).unwrap();
    let intake = stage(data.path(), &source);
    let installation_key = generate_key();
    let intent = Intent {
        marker: "deb".to_owned(),
        provider: Some("deb".to_owned()),
        intake_key: Some(intake),
        source_name: Some("desk-clock_1.2.3-1_amd64.deb".to_owned()),
        source_sha256: Some(digest),
        installation_key: Some(installation_key.clone()),
        ..Intent::default()
    };
    let submitted = operations::submit(&generate_key(), KIND_INSTALL, "desk-clock", intent)
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = operation(&submitted.public_key).await;
    assert_eq!(planned.state, operations::STATE_AWAITING_CHOICE);
    let choices: serde_json::Value = serde_json::from_str(planned.plan_json.as_deref().unwrap()).unwrap();
    let choices = choices["choices"].as_array().unwrap();
    assert_eq!(choices.len(), 2);
    let ubuntu = choices
        .iter()
        .filter_map(|choice| choice.as_str())
        .find(|choice| choice.starts_with("ubuntu:noble:amd64@sha256:"))
        .expect("the Ubuntu target is offered");
    operations::choose(&planned.public_key, planned.revision, ubuntu)
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = operation(&submitted.public_key).await;
    assert_eq!(planned.state, operations::STATE_AWAITING_REVIEW);
    let plan: serde_json::Value = serde_json::from_str(planned.plan_json.as_deref().unwrap()).unwrap();
    assert_eq!(plan["deb"]["targetId"], "ubuntu:noble:amd64");
    assert_eq!(plan["deb"]["profile"], "ubuntu-noble-apt-test");
    assert_eq!(plan["deb"]["targetRevision"], ubuntu);
    assert_eq!(plan["deb"]["nativeId"], "desk-clock");
    operations::confirm(
        &planned.public_key,
        planned.revision,
        planned.plan_digest.as_deref().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let installed = operation(&planned.public_key).await;
    assert_eq!(installed.state, operations::STATE_SUCCEEDED);
    let row = Installation::query()
        .filter(Installation::public_key.eq(&installation_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(row.state, "installed");
    assert_eq!(row.profile, "ubuntu-noble-apt-test");
    assert_eq!(row.channel, "ubuntu:noble:amd64");

    let remove_intent = Intent {
        marker: "remove".to_owned(),
        installation_key: Some(installation_key.clone()),
        expected_revision: Some(row.revision),
        ..Intent::default()
    };
    let submitted = operations::submit(&generate_key(), KIND_REMOVE, "desk-clock", remove_intent)
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = operation(&submitted.public_key).await;
    assert_eq!(planned.state, operations::STATE_AWAITING_REVIEW);
    operations::confirm(
        &planned.public_key,
        planned.revision,
        planned.plan_digest.as_deref().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(operation(&planned.public_key).await.state, operations::STATE_SUCCEEDED);
    let removed = Installation::query()
        .filter(Installation::public_key.eq(&installation_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(removed.state, "removed");
    Ok(())
}
