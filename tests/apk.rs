//! Alpine apk parser and lab coverage.
//!
//! The real-fixture tests are ignored in normal runs; they need the signed
//! Alpine fixture produced by `tests/fixtures/alpine/build-fixture.sh` and the
//! Alpine test image.

use std::path::PathBuf;

use app::services::packages::apk;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/aio-s17/out/{name}"))
}

const ALPINE_BASE: &str = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/8fbe6c120e1cebd68d4406c98885b1bc96d9bbf5/clean/";
const ALPINE_BAD: &str =
    "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/8fbe6c120e1cebd68d4406c98885b1bc96d9bbf5/bad/";

fn fixture_source(base: &str) -> apk::NormalizedApkSource {
    let key = std::fs::read_to_string(fixture("alpine-public.pem")).expect("the fixture key exists");
    let key_id = std::fs::read_to_string(fixture("alpine-key.id")).expect("the fixture key id exists");
    let source = apk::ApkSource {
        kind: "apk".to_owned(),
        profile: "alpine".to_owned(),
        label: "Alpine fixture".to_owned(),
        enabled: true,
        base_url: base.to_owned(),
        verification: apk::ApkVerification {
            scheme: "pinned".to_owned(),
            key_id: key_id.trim().to_owned(),
            public_key: key,
        },
        options: apk::ApkOptions {
            branch: "v3.22".to_owned(),
            component: "main".to_owned(),
            architectures: vec!["x86_64".to_owned()],
        },
    };
    apk::normalize(&source).expect("the fixture source normalizes")
}

#[ignore = "lab: needs the signed Alpine fixture"]
#[test]
fn a_binary_alpine_package_exposes_pkginfo_files_and_the_desktop_entry() {
    let package =
        apk::inspect(&fixture("clean/v3.22/main/x86_64/desk-clock-1.2.3-r0.apk")).expect("the fixture package parses");
    assert_eq!(package.name, "desk-clock");
    assert_eq!(package.version, "1.2.3-r0");
    assert_eq!(package.arch, "x86_64");
    assert_eq!(package.full_version(), "1.2.3-r0");
    assert_eq!(package.package_name(), "desk-clock-1.2.3-r0");
    assert!(package.signature_present);
    assert_eq!(
        package.signature_key.as_deref(),
        Some(std::fs::read_to_string(fixture("alpine-key.id")).unwrap().trim())
    );
    assert!(package.files.contains(&"/usr/bin/desk-clock".to_owned()));
    assert_eq!(
        package.desktop_entry.as_deref(),
        Some("/usr/share/applications/desk-clock.desktop")
    );
    assert_eq!(package.entry_command, Some(vec!["desk-clock".to_owned()]));
    assert_eq!(package.display_name.as_deref(), Some("Alpine desk-clock"));
    assert!(package.depends.iter().any(|depend| depend == "zenity"));
    assert!(package.checksum.starts_with("Q1"));
    assert_eq!(
        package.checksum,
        apk::package_checksum(&std::fs::read(fixture("clean/v3.22/main/x86_64/desk-clock-1.2.3-r0.apk")).unwrap())
    );
}

#[ignore = "lab: needs the signed Alpine fixture"]
#[laravel::test]
async fn checked_index_offers_match_the_package_identity_and_signature(_app: laravel::Application) {
    let source = fixture_source(ALPINE_BASE);
    let bytes = std::fs::read(fixture("clean/v3.22/main/x86_64/APKINDEX.tar.gz")).unwrap();
    apk::verify_index(&bytes, &source)
        .await
        .expect("the signed index verifies");
    let offers = apk::parse_index(&bytes, &source).expect("the signed index parses");
    let offer = offers
        .iter()
        .find(|offer| offer.name == "desk-clock")
        .expect("the fixture offer is present");
    assert_eq!(offer.version, "1.2.3-r0");
    assert_eq!(offer.arch, "x86_64");
    assert_eq!(offer.filename, "desk-clock-1.2.3-r0.apk");
    assert_eq!(offer.component, "main");
    assert!(offer.depends.iter().any(|depend| depend == "zenity"));
    assert!(apk::checksum_matches(
        &offer.checksum,
        &std::fs::read(fixture("clean/v3.22/main/x86_64/desk-clock-1.2.3-r0.apk")).unwrap()
    ));

    let package = apk::inspect(&fixture("clean/v3.22/main/x86_64/desk-clock-1.2.3-r0.apk")).unwrap();
    let key = std::fs::read_to_string(fixture("alpine-public.pem")).unwrap();
    let key_id = std::fs::read_to_string(fixture("alpine-key.id")).unwrap();
    let verified = apk::verify_package_with_key(
        &key,
        &std::fs::read(fixture("clean/v3.22/main/x86_64/desk-clock-1.2.3-r0.apk")).unwrap(),
        key_id.trim(),
    )
    .await
    .expect("the package signature verifies");
    assert_eq!(verified, key_id.trim());
    assert_eq!(package.signature_key.as_deref(), Some(key_id.trim()));
}

#[ignore = "lab: needs the signed Alpine fixture"]
#[test]
fn noarch_foreign_abi_and_malformed_packages_are_distinct() {
    let noarch = apk::inspect(&fixture("clean/v3.22/main/x86_64/desk-clock-noarch-1.0-r0.apk"))
        .expect("a noarch package parses");
    assert_eq!(noarch.arch, "noarch");
    assert!(noarch.compatible_with("x86_64"));

    let arm = apk::inspect(&fixture("package-files/desk-clock-arm-1.0-r0.apk")).expect("the foreign package parses");
    assert_eq!(arm.arch, "aarch64");
    assert!(!arm.compatible_with("x86_64"));

    let truncated = apk::inspect(&fixture("package-files/desk-clock-truncated.apk")).unwrap_err();
    assert!(matches!(truncated.code, "invalid_package" | "invalid_size"));

    let android = apk::inspect(&fixture("package-files/desk-clock-android.apk")).unwrap_err();
    assert_eq!(android.code, "android_archive");
}

#[ignore = "lab: needs rootless Podman, the Alpine test image and the fixture"]
#[laravel::test]
async fn a_local_alpine_package_moves_through_plan_apply_observe_and_remove(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations::{Intent, Observation, OperationProvider, Plan};

    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let source_path = fixture("local/desk-clock-2.0.0-r0.apk");
    let digest = app::services::library::sha256_file(&source_path).unwrap();
    let intake = generate_key();
    let directory = data.path().join("staging").join(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(&source_path, directory.join("input")).unwrap();
    let operation = generate_key();
    let intent = Intent {
        marker: "apk".to_owned(),
        provider: Some("apk".to_owned()),
        intake_key: Some(intake),
        source_name: Some("desk-clock-2.0.0-r0.apk".to_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let plan = installations::plan_apk_install(&paths, &operation, &intent)
        .await
        .expect("the local Alpine plan builds");
    assert_eq!(plan.target_id, "alpine:3.22:x86_64");
    assert_eq!(plan.native_id, "desk-clock");
    assert_eq!(plan.version, "2.0.0-r0");
    assert_eq!(plan.package_name, "desk-clock-2.0.0-r0");
    assert_eq!(plan.trust, "local_origin");
    assert_eq!(plan.arch, "x86_64");
    assert!(plan.executable.contains(&"/usr/bin/desk-clock".to_owned()));
    assert!(
        plan.resolved
            .iter()
            .any(|target| target.name == "desk-clock" && target.version == "2.0.0-r0")
    );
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
        apk: Some(Box::new(plan.clone())),
        xbps: None,
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    let provider = AppImageProvider::new(data.path(), applications.path());
    assert_eq!(
        provider.apply(&install_plan).await.expect("the Alpine install applies"),
        Observation::Exact
    );
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the installation row exists");
    assert_eq!(installation.profile, "alpine-322-apk-test");
    assert_eq!(installation.version, "2.0.0-r0");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["identity"]["channel"], "alpine:3.22:x86_64");
    assert_eq!(receipt["locator"]["packageIdentity"], "apk:desk-clock-2.0.0-r0-x86_64");
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let observed = apk::observe_image(&image_id, "desk-clock").await.unwrap();
    assert_eq!(observed.version, "2.0.0-r0");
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
        provider.apply(&removal).await.expect("the Alpine removal applies"),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

fn alpine_definition(base: &str) -> app::services::sources::SourceDefinition {
    use app::services::sources::{PortableOptions, SourceDefinition, VerificationInput};
    let key = std::fs::read_to_string(fixture("alpine-public.pem")).expect("the fixture key exists");
    let key_id = std::fs::read_to_string(fixture("alpine-key.id")).expect("the fixture key id exists");
    SourceDefinition {
        kind: "apk".to_owned(),
        profile: "alpine".to_owned(),
        label: "Alpine fixture".to_owned(),
        enabled: true,
        base_url: base.to_owned(),
        verification: VerificationInput {
            scheme: "pinned".to_owned(),
            key_id: key_id.trim().to_owned(),
            public_key: key,
        },
        options: PortableOptions {
            index_path: String::new(),
            suite: String::new(),
            components: Vec::new(),
            architectures: vec!["x86_64".to_owned()],
            release: "v3.22".to_owned(),
            repo_id: "main".to_owned(),
            repodata: String::new(),
        },
    }
}

async fn add_alpine_source(base: &str) -> app::models::Source {
    use app::services::operations::Intent;
    use app::services::sources;
    let add = Intent {
        mode: Some("add".to_owned()),
        source_definition: Some(alpine_definition(base)),
        ..Intent::default()
    };
    let change = sources::plan_change(&add).await.expect("the Alpine source plan builds");
    let source_key = change.source_key.clone().expect("the Alpine source key exists");
    sources::apply_change(&change)
        .await
        .expect("the Alpine source verifies and saves");
    app::models::Source::query()
        .filter(app::models::Source::public_key.eq(&source_key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn sync_alpine_offers(source: &app::models::Source) -> Vec<app::services::catalog::OfferRow> {
    use app::services::operations::Intent;
    let sync = app::services::catalog::plan_sync(&Intent {
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    })
    .await
    .expect("the Alpine sync plan builds");
    app::services::catalog::apply_sync(&sync)
        .await
        .expect("the Alpine offers publish");
    app::services::catalog::visible_offers(1, 200).await.unwrap()
}

async fn prepare_alpine_offer(
    paths: &app::services::library::DesktopPaths,
    source: &app::models::Source,
    offers: &[app::services::catalog::OfferRow],
    name: &str,
) -> (app::services::operations::Intent, app::services::catalog::PreparedOffer) {
    use app::services::library::generate_key;
    use app::services::operations::Intent;
    let offer = offers
        .iter()
        .find(|offer| offer.name == name)
        .expect("the requested Alpine offer exists")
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
        .expect("the Alpine offer downloads");
    let intent = Intent {
        marker: "offer".to_owned(),
        mode: Some("exact".to_owned()),
        provider: Some("apk".to_owned()),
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
    };
    (intent, prepared)
}

#[ignore = "lab: needs rootless Podman, the Alpine image, network and the fixture"]
#[laravel::test]
async fn a_signed_alpine_source_syncs_and_installs_an_exact_package(_app: laravel::Application) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations::{Intent, Observation, OperationProvider, Plan};

    let source = add_alpine_source(ALPINE_BASE).await;
    let offers = sync_alpine_offers(&source).await;
    let offer = offers
        .iter()
        .find(|offer| offer.provider == "apk" && offer.name == "desk-clock" && offer.version == "1.2.3-r0")
        .expect("the exact Alpine offer is visible")
        .clone();
    assert_eq!(offer.arch, "x86_64");
    assert_eq!(offer.channel, "alpine:3.22:x86_64");
    assert!(
        offers
            .iter()
            .any(|offer| offer.name == "desk-clock-noarch" && offer.version == "1.0-r0")
    );

    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let provider = AppImageProvider::new(data.path(), applications.path());
    let (intent, prepared) = prepare_alpine_offer(&paths, &source, &offers, "desk-clock").await;
    let operation = generate_key();
    let plan = installations::plan_apk_install(&paths, &operation, &intent)
        .await
        .expect("the signed Alpine offer plan builds");
    assert_eq!(plan.target_id, "alpine:3.22:x86_64");
    assert_eq!(plan.trust, "signed_repository");
    assert_eq!(plan.metadata_trust, "signed_index");
    assert_eq!(plan.version, "1.2.3-r0");
    assert!(!plan.snapshot_digest.is_empty());
    assert!(plan.resolved.iter().any(|target| target.name == "desk-clock"));
    assert_eq!(prepared.source_sha256, plan.source_sha256);

    let source_key = source.public_key.clone();
    laravel::db::query!("UPDATE sources SET revision = revision + 1 WHERE public_key = {source_key}")
        .update()
        .await?;
    match installations::apply_apk_install(&paths, &plan).await {
        Err(app::services::operations::Failure::Known(code)) => assert_eq!(code, "stale"),
        _ => panic!("a changed Alpine source revision still applied"),
    }
    let refreshed = app::models::Source::query()
        .filter(app::models::Source::public_key.eq(&source.public_key))
        .first()
        .await?
        .expect("the Alpine source still exists");
    let intent = Intent {
        source_revision: Some(refreshed.revision),
        installation_key: Some(plan.installation_key.clone()),
        ..intent
    };
    let plan = installations::plan_apk_install(&paths, &operation, &intent)
        .await
        .expect("the refreshed Alpine offer plan builds");

    let mut stale = plan.clone();
    stale.snapshot_digest = "0".repeat(64);
    match installations::apply_apk_install(&paths, &stale).await {
        Err(app::services::operations::Failure::Known(code)) => assert_eq!(code, "stale_snapshot"),
        _ => panic!("a changed Alpine index still applied"),
    }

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
        apk: Some(Box::new(plan.clone())),
        xbps: None,
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    assert_eq!(
        provider.apply(&install_plan).await.expect("the Alpine offer installs"),
        Observation::Exact
    );
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the Alpine installation exists");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["identity"]["channel"], "alpine:3.22:x86_64");
    assert_eq!(receipt["origin"]["sourceKey"], source.public_key);
    assert_eq!(receipt["locator"]["packageIdentity"], "apk:desk-clock-1.2.3-r0-x86_64");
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
    assert!(String::from_utf8_lossy(&os.stdout).contains("Alpine Linux"));
    let observed = apk::observe_image(&image_id, "desk-clock").await.unwrap();
    assert_eq!(observed.version, "1.2.3-r0");
    assert!(observed.files.contains(&"/usr/bin/desk-clock".to_owned()));

    let remove = installations::plan_remove(
        &paths,
        applications.path(),
        &plan.installation_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the Alpine removal plan builds");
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
        provider.apply(&removal).await.expect("the Alpine removal applies"),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Alpine image, network and the fixture"]
#[laravel::test]
async fn alpine_negative_cases_reject_wrong_key_missing_dependency_conflict_and_foreign_abi(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::services::installations;
    use app::services::library::generate_key;
    use app::services::operations::Intent;

    let bad = add_alpine_source(ALPINE_BAD).await;
    let offers = sync_alpine_offers(&bad).await;
    let data = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let (intent, _) = prepare_alpine_offer(&paths, &bad, &offers, "desk-clock").await;
    let failure = installations::plan_apk_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a package signed by another key is rejected");
    assert_eq!(failure.code, "untrusted_key");

    let source = add_alpine_source(ALPINE_BASE).await;
    let offers = sync_alpine_offers(&source).await;
    let (intent, _) = prepare_alpine_offer(&paths, &source, &offers, "desk-clock-missing").await;
    let failure = installations::plan_apk_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a missing dependency is rejected");
    assert_eq!(failure.code, "resolve_failed");

    let (intent, _) = prepare_alpine_offer(&paths, &source, &offers, "desk-clock-conflict").await;
    let failure = installations::plan_apk_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a conflicting package is rejected");
    assert_eq!(failure.code, "resolve_failed");

    let conflict_local = fixture("package-files/desk-clock-conflict-1.0-r0.apk");
    let digest = app::services::library::sha256_file(&conflict_local).unwrap();
    let intake = generate_key();
    let directory = paths.staging_root(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(&conflict_local, directory.join("input")).unwrap();
    let local_intent = Intent {
        marker: "apk".to_owned(),
        provider: Some("apk".to_owned()),
        intake_key: Some(intake),
        source_name: Some("desk-clock-conflict-1.0-r0.apk".to_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let failure = installations::plan_apk_install(&paths, &generate_key(), &local_intent)
        .await
        .expect_err("a local package that conflicts with an installed package is rejected");
    assert_eq!(failure.code, "resolve_failed");

    let registry = app::services::intake::IntakeRegistry::default();
    let intake_root = data.path().join("intake");
    let arm = app::services::intake::accept_paths(
        &registry,
        &intake_root,
        vec![fixture("package-files/desk-clock-arm-1.0-r0.apk")],
    )
    .await
    .unwrap();
    assert_eq!(arm.items[0].family, "apk");
    assert_eq!(arm.items[0].reason_code, Some("incompatible_arch"));

    let android = app::services::intake::accept_paths(
        &registry,
        &intake_root,
        vec![fixture("package-files/desk-clock-android.apk")],
    )
    .await
    .unwrap();
    assert_eq!(android.items[0].family, "apk");
    assert_eq!(android.items[0].reason_code, Some("android_archive"));
    assert!(!android.items[0].provider_available);
    Ok(())
}

async fn install_local_alpine(
    paths: &app::services::library::DesktopPaths,
    provider: &app::services::installations::AppImageProvider,
    data: &std::path::Path,
    file: &std::path::Path,
) -> (app::services::installations::ApkInstallPlan, app::models::Installation) {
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
        marker: "apk".to_owned(),
        provider: Some("apk".to_owned()),
        intake_key: Some(intake),
        source_name: file.file_name().map(|name| name.to_string_lossy().into_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let plan = installations::plan_apk_install(paths, &operation, &intent)
        .await
        .expect("the local Alpine plan builds");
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
        apk: Some(Box::new(plan.clone())),
        xbps: None,
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    assert_eq!(
        provider.apply(&install_plan).await.expect("the Alpine install applies"),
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

#[ignore = "lab: needs rootless Podman, the Alpine image, a display and the fixture"]
#[laravel::test]
async fn paired_alpine_gtk_qt_and_noarch_images_launch_and_remove_independently(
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

    let (gtk, gtk_installation) = install_local_alpine(
        &paths,
        &provider,
        data.path(),
        &fixture("clean/v3.22/main/x86_64/desk-clock-1.2.3-r0.apk"),
    )
    .await;
    let (qt, qt_installation) = install_local_alpine(
        &paths,
        &provider,
        data.path(),
        &fixture("clean/v3.22/main/x86_64/desk-clock-qt-1.0-r0.apk"),
    )
    .await;
    let (noarch, noarch_installation) = install_local_alpine(
        &paths,
        &provider,
        data.path(),
        &fixture("clean/v3.22/main/x86_64/desk-clock-noarch-1.0-r0.apk"),
    )
    .await;
    assert_eq!(noarch.arch, "noarch");
    assert_eq!(noarch.version, "1.0-r0");
    let receipt: serde_json::Value =
        serde_json::from_str(noarch_installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "apk:desk-clock-noarch-1.0-r0-noarch"
    );

    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some() {
        let mut gtk_launch = launch::launch_with(
            &paths,
            applications.path(),
            &LaunchRecord::from(gtk_installation.clone()),
            true,
        )
        .expect("the GTK Alpine entry launches");
        let mut qt_launch = launch::launch_with(
            &paths,
            applications.path(),
            &LaunchRecord::from(qt_installation.clone()),
            true,
        )
        .expect("the Qt Alpine entry launches");
        std::thread::sleep(std::time::Duration::from_secs(4));
        assert!(
            gtk_launch.child.try_wait().unwrap().is_none(),
            "the GTK Alpine entry exited"
        );
        assert!(
            qt_launch.child.try_wait().unwrap().is_none(),
            "the Qt Alpine entry exited"
        );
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
