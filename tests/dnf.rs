//! Fedora RPM parser and DNF5 lab coverage.
//!
//! The real-fixture tests are ignored in normal runs; they need the signed RPM
//! fixture produced by `tests/fixtures/rpm/build-fixture.sh` and the Fedora
//! test image.

use std::path::PathBuf;

use app::services::packages::dnf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/aio-s14/out/repo/{name}"))
}

#[ignore = "lab: needs the signed RPM fixture"]
#[test]
fn a_binary_rpm_exposes_nevra_files_and_the_desktop_entry() {
    let package = dnf::inspect(&fixture("desk-clock-2.0.0-1.fc43.x86_64.rpm")).expect("the fixture RPM parses");
    assert_eq!(package.name, "desk-clock");
    assert_eq!(package.epoch, Some(2));
    assert_eq!(package.version, "2.0.0");
    assert_eq!(package.release, "1.fc43");
    assert_eq!(package.arch, "x86_64");
    assert_eq!(package.nevra(), "desk-clock-2:2.0.0-1.fc43.x86_64");
    assert!(package.signature_present);
    assert!(package.files.contains(&"/usr/bin/desk-clock".to_owned()));
    assert_eq!(
        package.desktop_entry.as_deref(),
        Some("/usr/share/applications/desk-clock.desktop")
    );
    assert_eq!(package.entry_command, Some(vec!["desk-clock".to_owned()]));
    assert_eq!(package.display_name.as_deref(), Some("Fedora desk-clock"));
    assert!(package.requires.iter().any(|require| require.starts_with("zenity")));
}

#[ignore = "lab: needs the signed RPM fixture"]
#[test]
fn noarch_epoch_zero_and_source_rpms_are_distinct() {
    let noarch = dnf::inspect(&fixture("desk-clock-noarch-1.0-1.fc43.noarch.rpm")).expect("noarch parses");
    assert_eq!(noarch.arch, "noarch");
    assert_eq!(noarch.epoch, None);
    assert_eq!(noarch.full_version(), "1.0-1.fc43");
    assert!(noarch.compatible_with("x86_64"));

    let source = dnf::inspect(&fixture("desk-clock-2.0.0-1.fc43.src.rpm")).unwrap_err();
    assert_eq!(source.code, "source_rpm");

    let bad = dnf::inspect(&fixture("repodata/repomd.xml")).unwrap_err();
    assert_eq!(bad.code, "invalid_rpm");
}

#[ignore = "lab: needs the signed RPM fixture"]
#[test]
fn missing_dependency_and_conflicting_packages_are_visible_in_metadata() {
    let missing = dnf::inspect(&fixture("desk-clock-missing-1.0-1.fc43.x86_64.rpm")).unwrap();
    assert!(
        missing
            .requires
            .iter()
            .any(|require| require.contains("missing-fixture-lib"))
    );
    let conflict = dnf::inspect(&fixture("desk-clock-conflict-1.0-1.fc43.x86_64.rpm")).unwrap();
    assert_eq!(conflict.name, "desk-clock-conflict");
}

#[ignore = "lab: needs rootless Podman, the Fedora test image and the RPM fixture"]
#[laravel::test]
async fn a_local_rpm_moves_through_plan_apply_observe_and_remove(_app: laravel::Application) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations::{Intent, Observation, OperationProvider, Plan};

    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let source_path = fixture("desk-clock-2.0.0-1.fc43.x86_64.rpm");
    let digest = app::services::library::sha256_file(&source_path).unwrap();
    let intake = generate_key();
    let directory = data.path().join("staging").join(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(&source_path, directory.join("input")).unwrap();
    let operation = generate_key();
    let intent = Intent {
        marker: "rpm".to_owned(),
        provider: Some("dnf".to_owned()),
        intake_key: Some(intake),
        source_name: Some("desk-clock-2.0.0-1.fc43.x86_64.rpm".to_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let plan = installations::plan_rpm_install(&paths, &operation, &intent)
        .await
        .expect("the local RPM plan builds");
    assert_eq!(plan.target_id, "fedora:43:x86_64");
    assert_eq!(plan.native_id, "desk-clock");
    assert_eq!(plan.version, "2:2.0.0-1.fc43");
    assert_eq!(plan.nevra, "desk-clock-2:2.0.0-1.fc43.x86_64");
    assert_eq!(plan.trust, "local_origin");
    assert_eq!(plan.arch, "x86_64");
    assert!(plan.executable.contains(&"/usr/bin/desk-clock".to_owned()));
    assert!(plan.resolved.iter().any(|nevra| nevra.contains("desk-clock-2:2.0.0")));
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
        deb: None,
        dnf: Some(plan.clone()),
        pacman: None,
        apk: None,
        xbps: None,
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    let provider = AppImageProvider::new(data.path(), applications.path());
    assert_eq!(
        provider.apply(&install_plan).await.expect("the RPM install applies"),
        Observation::Exact
    );
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the installation row exists");
    assert_eq!(installation.profile, "fedora-43-rpm-test");
    assert_eq!(installation.version, "2:2.0.0-1.fc43");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["identity"]["channel"], "fedora:43:x86_64");
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "rpm:desk-clock-2:2.0.0-1.fc43.x86_64"
    );
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let observed = dnf::observe_image(&image_id, "desk-clock").await.unwrap();
    assert_eq!(observed.epoch, Some(2));
    assert_eq!(observed.release, "1.fc43");
    assert!(
        observed
            .executable_owner
            .as_deref()
            .unwrap_or_default()
            .contains("desk-clock")
    );
    let remove = installations::plan_remove(
        &paths,
        applications.path(),
        &plan.installation_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the removal plan builds");
    let remove_operation = remove.operation_key.clone();
    let removal = Plan {
        operation_key: remove_operation,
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
    };
    assert_eq!(
        provider.apply(&removal).await.expect("the RPM removal applies"),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

const FEDORA_BASE: &str = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/fedora-fixture/repo/";

fn fedora_definition(key: String) -> app::services::sources::SourceDefinition {
    use app::services::sources::{PortableOptions, SourceDefinition, VerificationInput};
    SourceDefinition {
        kind: "dnf".to_owned(),
        profile: "fedora".to_owned(),
        label: "Fedora fixture".to_owned(),
        enabled: true,
        base_url: FEDORA_BASE.to_owned(),
        verification: VerificationInput {
            scheme: "pinned".to_owned(),
            key_id: "fedora-fixture".to_owned(),
            public_key: key,
        },
        options: PortableOptions {
            index_path: String::new(),
            suite: String::new(),
            components: Vec::new(),
            architectures: vec!["x86_64".to_owned()],
            release: "43".to_owned(),
            repo_id: "fixture".to_owned(),
            repodata: String::new(),
        },
    }
}

async fn add_fedora_source(key: String) -> app::models::Source {
    use app::services::operations::Intent;
    use app::services::sources;
    let add = Intent {
        mode: Some("add".to_owned()),
        source_definition: Some(fedora_definition(key)),
        ..Intent::default()
    };
    let change = sources::plan_change(&add).await.expect("the Fedora source plan builds");
    sources::apply_change(&change)
        .await
        .expect("the Fedora source verifies and saves");
    app::models::Source::query().first().await.unwrap().unwrap()
}

#[ignore = "lab: needs rootless Podman, the Fedora image, network and the RPM fixture"]
#[laravel::test]
async fn a_signed_fedora_source_syncs_and_installs_exact_rpms(_app: laravel::Application) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations::{Intent, Observation, OperationProvider, Plan};

    let key = std::fs::read_to_string("/tmp/aio-s14/out/fedora-public.asc").expect("the fixture key exists");
    let source = add_fedora_source(key).await;
    let sync = app::services::catalog::plan_sync(&Intent {
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    })
    .await
    .expect("the Fedora sync plan builds");
    app::services::catalog::apply_sync(&sync)
        .await
        .expect("the Fedora offers publish");
    let offers = app::services::catalog::visible_offers(1, 200).await?;
    let offer = offers
        .iter()
        .find(|offer| offer.provider == "dnf" && offer.name == "desk-clock" && offer.version == "2:2.0.0-1.fc43")
        .expect("the epoch-2 Fedora offer is visible");
    assert_eq!(offer.arch, "x86_64");
    assert_eq!(offer.channel, "fedora:43:x86_64");
    assert!(
        offers
            .iter()
            .any(|offer| offer.name == "desk-clock-noarch" && offer.arch == "noarch")
    );

    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let provider = AppImageProvider::new(data.path(), applications.path());
    let prepare = Intent {
        marker: "offer".to_owned(),
        mode: Some("exact".to_owned()),
        source_key: Some(source.public_key.clone()),
        source_revision: Some(source.revision),
        offer_key: Some(offer.offer_key.clone()),
        generation: Some(offer.generation.clone()),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let prepared = app::services::catalog::prepare_offer(&paths, &generate_key(), &prepare)
        .await
        .expect("the Fedora offer downloads");
    let operation = generate_key();
    let intent = Intent {
        marker: "offer".to_owned(),
        mode: Some("exact".to_owned()),
        provider: Some("dnf".to_owned()),
        intake_key: Some(prepared.intake_key.clone()),
        source_name: Some(prepared.source_name.clone()),
        source_sha256: Some(prepared.source_sha256.clone()),
        source_key: Some(source.public_key.clone()),
        source_revision: Some(source.revision),
        offer_key: Some(offer.offer_key.clone()),
        installation_key: Some(generate_key()),
        target: prepared.target.clone(),
        ..Intent::default()
    };
    let plan = installations::plan_rpm_install(&paths, &operation, &intent)
        .await
        .expect("the signed Fedora offer plan builds");
    let source_key = source.public_key.clone();
    laravel::db::query!("UPDATE sources SET revision = revision + 1 WHERE public_key = {source_key}")
        .update()
        .await?;
    match installations::apply_rpm_install(&paths, &plan).await {
        Err(app::services::operations::Failure::Known(code)) => assert_eq!(code, "stale"),
        _ => panic!("a changed Fedora source revision still applied"),
    }
    let refreshed = app::models::Source::query()
        .filter(app::models::Source::public_key.eq(&source.public_key))
        .first()
        .await?
        .expect("the Fedora source still exists");
    let intent = Intent {
        source_revision: Some(refreshed.revision),
        installation_key: Some(plan.installation_key.clone()),
        ..intent
    };
    let plan = installations::plan_rpm_install(&paths, &operation, &intent)
        .await
        .expect("the refreshed Fedora offer plan builds");
    assert_eq!(plan.target_id, "fedora:43:x86_64");
    assert_eq!(plan.trust, "package_signed");
    assert_eq!(plan.version, "2:2.0.0-1.fc43");
    assert!(plan.resolved.iter().any(|nevra| nevra.contains("desk-clock-2:2.0.0")));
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
        deb: None,
        dnf: Some(plan.clone()),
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
        provider.apply(&install_plan).await.expect("the Fedora offer installs"),
        Observation::Exact
    );
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the Fedora installation exists");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["identity"]["channel"], "fedora:43:x86_64");
    assert_eq!(receipt["origin"]["sourceKey"], source.public_key);
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "rpm:desk-clock-2:2.0.0-1.fc43.x86_64"
    );
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let os = std::process::Command::new("podman")
        .args([
            "run",
            "--rm",
            "--network=none",
            image_id.as_str(),
            "cat",
            "/etc/os-release",
        ])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&os.stdout).contains("Fedora Linux"));
    let observed = dnf::observe_image(&image_id, "desk-clock").await.unwrap();
    assert_eq!(observed.epoch, Some(2));
    assert!(observed.files.contains(&"/usr/bin/desk-clock".to_owned()));
    assert!(
        observed
            .executable_owner
            .as_deref()
            .unwrap_or_default()
            .contains("desk-clock")
    );

    let remove = installations::plan_remove(
        &paths,
        applications.path(),
        &plan.installation_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the Fedora removal plan builds");
    let remove_operation = remove.operation_key.clone();
    let removal = Plan {
        operation_key: remove_operation,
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
    };
    assert_eq!(
        provider.apply(&removal).await.expect("the Fedora removal applies"),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Fedora image, network and the RPM fixture"]
#[laravel::test]
async fn fedora_negative_cases_reject_bad_keys_missing_deps_conflicts_and_src(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations::Intent;

    let wrong = std::fs::read_to_string("/tmp/aio-s13/ubuntu/ubuntu-public.asc")
        .or_else(|_| std::fs::read_to_string("/tmp/aio-s14/wrong-public.asc"))
        .expect("a wrong but valid armored key is available");
    let source = add_fedora_source(wrong).await;
    let sync = app::services::catalog::plan_sync(&Intent {
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    })
    .await
    .expect("the Fedora sync plan builds");
    app::services::catalog::apply_sync(&sync)
        .await
        .expect("the metadata still loads");
    let offers = app::services::catalog::visible_offers(1, 200).await?;
    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let provider = AppImageProvider::new(data.path(), applications.path());
    let _ = provider;

    let mut results = Vec::new();
    for (name, allowed) in [
        (
            "desk-clock",
            vec!["signature_invalid", "resolve_failed", "install_failed"],
        ),
        ("desk-clock-missing", vec!["resolve_failed", "unapproved_transaction"]),
        ("desk-clock-conflict", vec!["resolve_failed", "unapproved_transaction"]),
    ] {
        let offer = offers
            .iter()
            .find(|offer| offer.name == name)
            .expect("the requested offer exists")
            .clone();
        let prepare = Intent {
            marker: "offer".to_owned(),
            mode: Some("exact".to_owned()),
            source_key: Some(source.public_key.clone()),
            source_revision: Some(source.revision),
            offer_key: Some(offer.offer_key.clone()),
            generation: Some(offer.generation.clone()),
            installation_key: Some(generate_key()),
            ..Intent::default()
        };
        let prepared = app::services::catalog::prepare_offer(&paths, &generate_key(), &prepare)
            .await
            .expect("the offer downloads");
        let intent = Intent {
            marker: "offer".to_owned(),
            mode: Some("exact".to_owned()),
            provider: Some("dnf".to_owned()),
            intake_key: Some(prepared.intake_key.clone()),
            source_name: Some(prepared.source_name.clone()),
            source_sha256: Some(prepared.source_sha256.clone()),
            source_key: Some(source.public_key.clone()),
            source_revision: Some(source.revision),
            offer_key: Some(offer.offer_key.clone()),
            installation_key: Some(generate_key()),
            target: prepared.target.clone(),
            ..Intent::default()
        };
        let operation = generate_key();
        let failure = app::services::installations::plan_rpm_install(&paths, &operation, &intent)
            .await
            .expect_err("the negative case is rejected");
        assert!(allowed.contains(&failure.code), "unexpected {name} result: {failure:?}");
        results.push(failure.code);
    }
    let _ = provider;
    let source_rpm = fixture("desk-clock-2.0.0-1.fc43.src.rpm");
    let intake_root = data.path().join("intake");
    let registry = app::services::intake::IntakeRegistry::default();
    let batch = app::services::intake::accept_paths(&registry, &intake_root, vec![source_rpm])
        .await
        .unwrap();
    assert_eq!(batch.items[0].family, "rpm");
    assert!(!batch.items[0].provider_available);
    assert_eq!(batch.items[0].reason_code, Some("source_rpm"));
    Ok(())
}

async fn install_local_rpm(
    paths: &app::services::library::DesktopPaths,
    provider: &app::services::installations::AppImageProvider,
    data: &std::path::Path,
    file: &std::path::Path,
) -> (app::services::installations::RpmInstallPlan, app::models::Installation) {
    use app::services::installations;
    use app::services::library::generate_key;
    use app::services::operations::{Intent, Observation, OperationProvider, Plan};
    let digest = app::services::library::sha256_file(file).unwrap();
    let intake = generate_key();
    let directory = data.join("staging").join(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(file, directory.join("input")).unwrap();
    let operation = generate_key();
    let intent = Intent {
        marker: "rpm".to_owned(),
        provider: Some("dnf".to_owned()),
        intake_key: Some(intake),
        source_name: file.file_name().map(|name| name.to_string_lossy().into_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let plan = installations::plan_rpm_install(paths, &operation, &intent)
        .await
        .expect("the local RPM plan builds");
    let install_plan = Plan {
        operation_key: operation,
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
        deb: None,
        dnf: Some(plan.clone()),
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
        provider.apply(&install_plan).await.expect("the RPM install applies"),
        Observation::Exact
    );
    let installation = app::models::Installation::query()
        .filter(app::models::Installation::public_key.eq(&plan.installation_key))
        .first()
        .await
        .unwrap()
        .unwrap();
    (plan, installation)
}

#[ignore = "lab: needs rootless Podman, the Fedora image, a display and the RPM fixture"]
#[laravel::test]
async fn paired_gtk_qt_and_noarch_images_launch_and_remove_independently(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::launch::{self, LaunchRecord};
    use app::services::library::generate_key;
    use app::services::operations::{Observation, OperationProvider};
    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let provider = AppImageProvider::new(data.path(), applications.path());

    let (gtk, gtk_installation) = install_local_rpm(
        &paths,
        &provider,
        data.path(),
        &fixture("desk-clock-1.2.3-1.fc43.x86_64.rpm"),
    )
    .await;
    let (qt, qt_installation) = install_local_rpm(
        &paths,
        &provider,
        data.path(),
        &fixture("desk-clock-qt-1.0-1.fc43.x86_64.rpm"),
    )
    .await;
    let (noarch, noarch_installation) = install_local_rpm(
        &paths,
        &provider,
        data.path(),
        &fixture("desk-clock-noarch-1.0-1.fc43.noarch.rpm"),
    )
    .await;
    assert_eq!(noarch.arch, "noarch");
    assert_eq!(noarch.version, "1.0-1.fc43");
    let noarch_receipt: serde_json::Value =
        serde_json::from_str(noarch_installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(
        noarch_receipt["locator"]["packageIdentity"],
        "rpm:desk-clock-noarch-1.0-1.fc43.noarch"
    );
    assert_eq!(gtk.version, "1:1.2.3-1.fc43");
    assert_eq!(qt.version, "1.0-1.fc43");

    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some() {
        let mut gtk_launch = launch::launch_with(
            &paths,
            applications.path(),
            &LaunchRecord::from(gtk_installation.clone()),
            true,
        )
        .expect("the GTK RPM entry launches");
        let mut qt_launch = launch::launch_with(
            &paths,
            applications.path(),
            &LaunchRecord::from(qt_installation.clone()),
            true,
        )
        .expect("the Qt RPM entry launches");
        std::thread::sleep(std::time::Duration::from_secs(4));
        assert!(
            gtk_launch.child.try_wait().unwrap().is_none(),
            "the GTK RPM entry exited"
        );
        assert!(qt_launch.child.try_wait().unwrap().is_none(), "the Qt RPM entry exited");
        let _ = gtk_launch.child.kill();
        let _ = gtk_launch.child.wait();
        let _ = qt_launch.child.kill();
        let _ = qt_launch.child.wait();
        let running = std::process::Command::new("podman")
            .args([
                "ps",
                "--filter",
                "label=io.aiopac.manager=aio-pac-manager",
                "--format",
                "{{.Names}}",
            ])
            .output()
            .unwrap();
        for name in String::from_utf8_lossy(&running.stdout).lines() {
            app::services::packages::guest::stop_instance(name).await.unwrap();
        }
    }

    for (plan, installation) in [(&gtk, gtk_installation), (&noarch, noarch_installation)] {
        let remove = installations::plan_remove(
            &paths,
            applications.path(),
            &plan.installation_key,
            &generate_key(),
            installation.revision,
            "remove",
        )
        .await
        .expect("the removal plan builds");
        let remove_operation = remove.operation_key.clone();
        let removal = app::services::operations::Plan {
            operation_key: remove_operation,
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
        };
        assert_eq!(provider.apply(&removal).await.unwrap(), Observation::Absent);
    }
    let qt_row = Installation::query()
        .filter(Installation::public_key.eq(&qt.installation_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(qt_row.state, "installed");
    let remove = installations::plan_remove(
        &paths,
        applications.path(),
        &qt.installation_key,
        &generate_key(),
        qt_row.revision,
        "remove",
    )
    .await
    .expect("the Qt removal plan builds");
    let remove_operation = remove.operation_key.clone();
    let removal = app::services::operations::Plan {
        operation_key: remove_operation,
        kind: "remove".to_owned(),
        marker: qt_row.display_name,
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
    };
    assert_eq!(provider.apply(&removal).await.unwrap(), Observation::Absent);
    Ok(())
}
