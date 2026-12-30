//! Slackware pkgtools parser and lab coverage.
//!
//! The real-fixture tests are ignored in normal runs; they need the signed
//! Slackware fixture and the Slackware test image.

use std::path::PathBuf;

use app::services::packages::slackware;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/aio-s17b/out/{name}"))
}

#[ignore = "lab: needs the signed Slackware fixture"]
#[test]
fn a_binary_slackware_package_exposes_its_reserved_layout_and_tuple() {
    let package =
        slackware::inspect(&fixture("package-files/desk-clock-1.2-x86_64-2.txz")).expect("the fixture package parses");
    assert_eq!(package.name, "desk-clock");
    assert_eq!(package.version, "1.2");
    assert_eq!(package.arch, "x86_64");
    assert_eq!(package.build, "2");
    assert_eq!(package.tuple(), "desk-clock-1.2-x86_64-2");
    assert!(package.scripts.iter().any(|script| script.name == "install/doinst.sh"));
    assert!(package.files.contains(&"/usr/bin/desk-clock".to_owned()));
    assert_eq!(
        package.desktop_entry.as_deref(),
        Some("/usr/share/applications/desk-clock.desktop")
    );
    assert_eq!(package.entry_command, Some(vec!["desk-clock".to_owned()]));
    assert_eq!(package.display_name.as_deref(), Some("Slackware desk-clock"));

    let plain = slackware::inspect(&fixture("package-files/desk-clock-plain-1.0-x86_64-1.txz"))
        .expect("the plain package parses");
    assert!(plain.scripts.is_empty());
}

#[ignore = "lab: needs the signed Slackware fixture"]
#[test]
fn package_basename_layout_and_compression_are_checked() {
    let noarch = slackware::inspect(&fixture("package-files/desk-clock-noarch-1.0-noarch-1.tgz"))
        .expect("the noarch package parses");
    assert_eq!(noarch.arch, "noarch");
    assert!(noarch.compatible_with("x86_64"));

    let arm = slackware::inspect(&fixture("package-files/desk-clock-arm-1.0-aarch64-1.txz"))
        .expect("the foreign package parses");
    assert!(!arm.compatible_with("x86_64"));

    let wrong = slackware::inspect(&fixture("package-files/desk-clock-baddesc-1.0-x86_64-1.txz")).unwrap_err();
    assert_eq!(wrong.code, "description_mismatch");

    let script = slackware::inspect(&fixture("package-files/desk-clock-script-only-1.0-x86_64-1.txz")).unwrap_err();
    assert!(matches!(script.code, "invalid_package" | "missing_description"));
}

fn fixture_key() -> String {
    std::fs::read_to_string(fixture("slack-public.asc")).expect("the fixture key exists")
}

fn clean_pins() -> (String, String) {
    let checksums = std::fs::read_to_string(fixture("clean-checksums.sha256")).unwrap();
    let packages = std::fs::read_to_string(fixture("clean-packages.sha256")).unwrap();
    (checksums.trim().to_owned(), packages.trim().to_owned())
}

const SLACK_CLEAN: &str = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/958ad6b3c7b1a04818d0ae4459cfe9b2c3aea971/clean/";
const SLACK_BAD: &str =
    "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/958ad6b3c7b1a04818d0ae4459cfe9b2c3aea971/bad/";

fn slack_definition(base: &str, checksums: &str, packages: &str) -> app::services::sources::SourceDefinition {
    use app::services::sources::{PortableOptions, SourceDefinition, VerificationInput};
    SourceDefinition {
        kind: "slackware".to_owned(),
        profile: "slackware".to_owned(),
        label: "Slackware fixture".to_owned(),
        enabled: true,
        base_url: base.to_owned(),
        verification: VerificationInput {
            scheme: "pinned".to_owned(),
            key_id: "slackware-fixture".to_owned(),
            public_key: fixture_key(),
        },
        options: PortableOptions {
            index_path: packages.to_owned(),
            suite: String::new(),
            components: Vec::new(),
            architectures: vec!["x86_64".to_owned()],
            release: "slackware64-15.0".to_owned(),
            repo_id: String::new(),
            repodata: checksums.to_owned(),
        },
    }
}

async fn add_slack_source(base: &str, checksums: &str, packages: &str) -> app::models::Source {
    use app::services::operations::Intent;
    use app::services::sources;
    let add = Intent {
        mode: Some("add".to_owned()),
        source_definition: Some(slack_definition(base, checksums, packages)),
        ..Intent::default()
    };
    let change = sources::plan_change(&add).await.expect("the Slackware plan builds");
    let key = change.source_key.clone().expect("source key");
    sources::apply_change(&change)
        .await
        .expect("the Slackware source verifies and saves");
    app::models::Source::query()
        .filter(app::models::Source::public_key.eq(&key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn sync_slack_offers(source: &app::models::Source) -> Vec<app::services::catalog::OfferRow> {
    use app::services::operations::Intent;
    let sync = app::services::catalog::plan_sync(&Intent {
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    })
    .await
    .expect("the Slackware sync plan builds");
    app::services::catalog::apply_sync(&sync)
        .await
        .expect("the Slackware offers publish");
    app::services::catalog::visible_offers(1, 200).await.unwrap()
}

async fn prepare_slack_offer(
    paths: &app::services::library::DesktopPaths,
    source: &app::models::Source,
    offers: &[app::services::catalog::OfferRow],
    name: &str,
) -> app::services::operations::Intent {
    use app::services::library::generate_key;
    use app::services::operations::Intent;
    let offer = offers
        .iter()
        .find(|offer| offer.name == name && offer.source_key == source.public_key)
        .expect("the Slackware offer exists")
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
    let prepared = app::services::catalog::prepare_offer(paths, &generate_key(), &prepare)
        .await
        .expect("the Slackware offer downloads");
    Intent {
        marker: "offer".to_owned(),
        mode: Some("exact".to_owned()),
        provider: Some("slackware".to_owned()),
        intake_key: Some(prepared.intake_key.clone()),
        source_name: Some(prepared.source_name.clone()),
        source_sha256: Some(prepared.source_sha256.clone()),
        source_key: Some(source.public_key.clone()),
        source_revision: Some(source.revision),
        offer_key: Some(offer.offer_key.clone()),
        generation: Some(offer.generation.clone()),
        installation_key: Some(generate_key()),
        target: prepared.target.clone(),
        ..Intent::default()
    }
}

#[ignore = "lab: needs rootless Podman, the Slackware test image and the fixture"]
#[laravel::test]
async fn a_local_slackware_package_moves_through_plan_apply_observe_and_remove(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations::{Intent, Observation, OperationProvider, Plan};

    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let source_path = fixture("local/desk-clock-1.2-x86_64-2.txz");
    let digest = app::services::library::sha256_file(&source_path).unwrap();
    let intake = generate_key();
    let directory = paths.staging_root(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(&source_path, directory.join("input")).unwrap();
    let operation = generate_key();
    let intent = Intent {
        marker: "slackware".to_owned(),
        provider: Some("slackware".to_owned()),
        intake_key: Some(intake),
        source_name: Some("desk-clock-1.2-x86_64-2.txz".to_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let plan = installations::plan_slackware_install(&paths, &operation, &intent)
        .await
        .expect("the local Slackware plan builds");
    assert_eq!(plan.target_id, "slackware:15.0:x86_64");
    assert_eq!(plan.native_id, "desk-clock");
    assert_eq!(plan.version, "1.2");
    assert_eq!(plan.build, "2");
    assert_eq!(plan.package_name, "desk-clock-1.2-x86_64-2");
    assert_eq!(plan.trust, "local_origin");
    assert!(plan.scripts.iter().any(|script| script.name == "install/doinst.sh"));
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
        dnf: None,
        pacman: None,
        apk: None,
        xbps: None,
        slackware: Some(Box::new(plan.clone())),
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    let provider = AppImageProvider::new(data.path(), applications.path());
    assert_eq!(
        provider
            .apply(&install_plan)
            .await
            .expect("the Slackware install applies"),
        Observation::Exact
    );
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the installation row exists");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["identity"]["channel"], "slackware:15.0:x86_64");
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "slackware:desk-clock-1.2-x86_64-2"
    );
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let marker = std::process::Command::new("podman")
        .args([
            "run",
            "--rm",
            "--network=none",
            image_id.as_str(),
            "cat",
            "/var/log/aio-slackware-hook",
        ])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&marker.stdout).contains("aio-slackware-hook"));
    let observed = slackware::observe_image(&image_id, "desk-clock", "1.2", "x86_64", "2", &plan.files)
        .await
        .unwrap();
    assert_eq!(observed.package, "desk-clock-1.2-x86_64-2");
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
    let removal = Plan {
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
    };
    assert_eq!(
        provider.apply(&removal).await.expect("the Slackware removal applies"),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Slackware image, network and the fixture"]
#[laravel::test]
async fn a_signed_slackware_tree_syncs_and_installs_an_exact_package(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations::{Observation, OperationProvider, Plan};
    let (checksums, packages) = clean_pins();
    let source = add_slack_source(SLACK_CLEAN, &checksums, &packages).await;
    let offers = sync_slack_offers(&source).await;
    let offer = offers
        .iter()
        .find(|offer| offer.provider == "slackware" && offer.name == "desk-clock" && offer.version == "1.2-2")
        .expect("the exact Slackware offer is visible")
        .clone();
    assert_eq!(offer.channel, "slackware:15.0:x86_64");
    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let provider = AppImageProvider::new(data.path(), applications.path());
    let intent = prepare_slack_offer(&paths, &source, &offers, "desk-clock").await;
    let operation = generate_key();
    let plan = installations::plan_slackware_install(&paths, &operation, &intent)
        .await
        .expect("the signed Slackware plan builds");
    assert_eq!(plan.trust, "signed_release_tree");
    assert_eq!(plan.metadata_trust, "signed_checksums");
    assert_eq!(plan.version, "1.2");
    assert_eq!(plan.build, "2");
    assert!(!plan.snapshot_digest.is_empty());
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
        dnf: None,
        pacman: None,
        apk: None,
        xbps: None,
        slackware: Some(Box::new(plan.clone())),
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    assert_eq!(
        provider
            .apply(&install_plan)
            .await
            .expect("the signed Slackware install applies"),
        Observation::Exact
    );
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the Slackware installation exists");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["origin"]["sourceKey"], source.public_key);
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "slackware:desk-clock-1.2-x86_64-2"
    );
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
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
    let removal = Plan {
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
    };
    assert_eq!(
        provider.apply(&removal).await.expect("the Slackware removal applies"),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs the signed Slackware fixture"]
#[laravel::test]
async fn slackware_negative_cases_stop_before_any_installer(_app: laravel::Application) -> laravel::Result<()> {
    use app::services::installations;
    use app::services::library::generate_key;
    use app::services::operations::Intent;
    let (checksums, packages) = clean_pins();
    let source = add_slack_source(SLACK_CLEAN, &checksums, &packages).await;
    let offers = sync_slack_offers(&source).await;
    let data = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let intent = prepare_slack_offer(&paths, &source, &offers, "desk-clock-missing").await;
    let failure = installations::plan_slackware_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a missing prerequisite is rejected");
    assert_eq!(failure.code, "dependency_conflict");

    let intent = prepare_slack_offer(&paths, &source, &offers, "desk-clock-conflict").await;
    let failure = installations::plan_slackware_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a base-file collision is rejected");
    assert_eq!(failure.code, "dependency_conflict");

    let bad_checksums = std::fs::read_to_string(fixture("bad-checksums.sha256"))
        .unwrap()
        .trim()
        .to_owned();
    let bad_packages = std::fs::read_to_string(fixture("bad-packages.sha256"))
        .unwrap()
        .trim()
        .to_owned();
    let bad_source = add_slack_source(SLACK_BAD, &bad_checksums, &bad_packages).await;
    let bad_offers = sync_slack_offers(&bad_source).await;
    let intent = prepare_slack_offer(&paths, &bad_source, &bad_offers, "desk-clock").await;
    let failure = installations::plan_slackware_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a package signed by another key is rejected");
    assert_eq!(failure.code, "signature_invalid");

    let mut other = slack_definition(SLACK_CLEAN, &checksums, &packages);
    other.options.release = "current".to_owned();
    let failure = app::services::sources::plan_change(&Intent {
        mode: Some("add".to_owned()),
        source_definition: Some(other),
        ..Intent::default()
    })
    .await
    .expect_err("a non-pinned release is rejected");
    assert_eq!(failure.code, "invalid_release");
    Ok(())
}

async fn install_local_slack(
    paths: &app::services::library::DesktopPaths,
    provider: &app::services::installations::AppImageProvider,
    data: &std::path::Path,
    file: &std::path::Path,
) -> (
    app::services::installations::SlackInstallPlan,
    app::models::Installation,
) {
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
        marker: "slackware".to_owned(),
        provider: Some("slackware".to_owned()),
        intake_key: Some(intake),
        source_name: file.file_name().map(|name| name.to_string_lossy().into_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let plan = installations::plan_slackware_install(paths, &operation, &intent)
        .await
        .expect("the local Slackware plan builds");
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
        dnf: None,
        pacman: None,
        apk: None,
        xbps: None,
        slackware: Some(Box::new(plan.clone())),
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    assert_eq!(
        provider
            .apply(&install_plan)
            .await
            .expect("the Slackware install applies"),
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

#[ignore = "lab: needs rootless Podman, the Slackware image, a display and the fixture"]
#[laravel::test]
async fn paired_slackware_tgz_gtk_qt_and_noarch_images_launch_and_remove_independently(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::services::installations::{self, AppImageProvider};
    use app::services::launch::{self, LaunchRecord};
    use app::services::library::generate_key;
    use app::services::operations::{Observation, OperationProvider};
    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let provider = AppImageProvider::new(data.path(), applications.path());

    let (gtk, gtk_installation) = install_local_slack(
        &paths,
        &provider,
        data.path(),
        &fixture("package-files/desk-clock-1.2-x86_64-2.txz"),
    )
    .await;
    let (qt, qt_installation) = install_local_slack(
        &paths,
        &provider,
        data.path(),
        &fixture("package-files/desk-clock-qt-1.0-x86_64-1.txz"),
    )
    .await;
    let (noarch, noarch_installation) = install_local_slack(
        &paths,
        &provider,
        data.path(),
        &fixture("package-files/desk-clock-noarch-1.0-noarch-1.tgz"),
    )
    .await;
    assert_eq!(noarch.arch, "noarch");
    assert_eq!(noarch.package_name, "desk-clock-noarch-1.0-noarch-1");

    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some() {
        let mut gtk_launch = launch::launch_with(
            &paths,
            applications.path(),
            &LaunchRecord::from(gtk_installation.clone()),
            true,
        )
        .expect("the GTK Slackware entry launches");
        let mut qt_launch = launch::launch_with(
            &paths,
            applications.path(),
            &LaunchRecord::from(qt_installation.clone()),
            true,
        )
        .expect("the Qt Slackware entry launches");
        std::thread::sleep(std::time::Duration::from_secs(4));
        assert!(gtk_launch.child.try_wait().unwrap().is_none(), "GTK exited");
        assert!(qt_launch.child.try_wait().unwrap().is_none(), "Qt exited");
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
        let removal = app::services::operations::Plan {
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
        };
        assert_eq!(provider.apply(&removal).await.unwrap(), Observation::Absent);
    }
    let row = app::models::Installation::query()
        .filter(app::models::Installation::public_key.eq(&qt.installation_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(row.state, "installed");
    let remove = installations::plan_remove(
        &paths,
        applications.path(),
        &qt.installation_key,
        &generate_key(),
        row.revision,
        "remove",
    )
    .await
    .expect("the Qt removal plan builds");
    let removal = app::services::operations::Plan {
        operation_key: remove.operation_key.clone(),
        kind: "remove".to_owned(),
        marker: row.display_name,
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

#[ignore = "lab: needs the signed Slackware fixture"]
#[laravel::test]
async fn a_wrong_slackware_package_signature_is_rejected(_app: laravel::Application) {
    let key = fixture_key();
    let package = std::fs::read(fixture("bad/slackware64/a/desk-clock-1.2-x86_64-2.txz")).unwrap();
    let signature = std::fs::read(fixture("bad/slackware64/a/desk-clock-1.2-x86_64-2.txz.asc")).unwrap();
    let result = slackware::verify_package_signature(&key, &signature, &package).await;
    eprintln!("verify result: {result:?}");
    assert!(result.is_err());
}
