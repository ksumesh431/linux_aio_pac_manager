//! Void XBPS parser and lab coverage.
//!
//! The real-fixture tests are ignored in normal runs; they need the signed Void
//! fixture produced by `tests/fixtures/xbps/build-fixture.sh` and the Void test
//! image.

use std::path::PathBuf;

use app::services::packages::xbps;

const XBPS_CLEAN: &str = concat!(
    "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/",
    "23d1f5eb3fb30be039f5f6d11c404789b780ecc1/clean/"
);
const XBPS_BAD: &str = concat!(
    "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/",
    "23d1f5eb3fb30be039f5f6d11c404789b780ecc1/bad/"
);

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/aio-s17a/out/{name}"))
}

fn fixture_key() -> String {
    std::fs::read_to_string(fixture("public.pem")).expect("the fixture key exists")
}

fn fixture_pin() -> String {
    std::fs::read_to_string(fixture("clean-repodata.sha256"))
        .expect("the fixture repodata pin exists")
        .trim()
        .to_owned()
}

fn fixture_source(base: &str, repodata: &str) -> xbps::NormalizedXbpsSource {
    let source = xbps::XbpsSource {
        kind: "xbps".to_owned(),
        profile: "void".to_owned(),
        label: "Void fixture".to_owned(),
        enabled: true,
        base_url: base.to_owned(),
        verification: xbps::XbpsVerification {
            scheme: "pinned".to_owned(),
            key_id: "void-fixture".to_owned(),
            public_key: fixture_key(),
        },
        options: xbps::XbpsOptions {
            release: "current".to_owned(),
            architectures: vec!["x86_64".to_owned()],
            repodata: repodata.to_owned(),
        },
    };
    xbps::normalize(&source).expect("the fixture source normalizes")
}

#[ignore = "lab: needs the signed Void fixture"]
#[test]
fn a_binary_void_package_exposes_props_files_and_the_desktop_entry() {
    let package =
        xbps::inspect(&fixture("package-files/desk-clock-1.2_3.x86_64.xbps")).expect("the fixture package parses");
    assert_eq!(package.name, "desk-clock");
    assert_eq!(package.version, "1.2_3");
    assert_eq!(package.arch, "x86_64");
    assert_eq!(package.full_version(), "1.2_3");
    assert_eq!(package.package_name(), "desk-clock-1.2_3");
    assert!(package.signature_present);
    assert!(package.files.contains(&"/usr/bin/desk-clock".to_owned()));
    assert_eq!(
        package.desktop_entry.as_deref(),
        Some("/usr/share/applications/desk-clock.desktop")
    );
    assert_eq!(package.entry_command, Some(vec!["desk-clock".to_owned()]));
    assert_eq!(package.display_name.as_deref(), Some("Void desk-clock"));
    assert!(package.depends.iter().any(|depend| depend == "zenity>=0"));

    let hooked =
        xbps::inspect(&fixture("package-files/desk-clock-1.2_4.x86_64.xbps")).expect("the hooked package parses");
    assert!(hooked.scripts.iter().any(|script| script == "INSTALL"));
}

#[ignore = "lab: needs the signed Void fixture"]
#[laravel::test]
async fn checked_repodata_offers_match_the_package_identity_and_signature(_app: laravel::Application) {
    let source = fixture_source(XBPS_CLEAN, &fixture_pin());
    let bytes = std::fs::read(fixture("clean/current/x86_64-repodata")).unwrap();
    let offers = xbps::inspect_repodata(&bytes, &source).expect("the pinned repodata parses");
    let offer = offers
        .iter()
        .find(|offer| offer.name == "desk-clock")
        .expect("the fixture offer is present");
    assert_eq!(offer.version, "1.2_4");
    assert_eq!(offer.arch, "x86_64");
    assert_eq!(offer.filename, "desk-clock-1.2_4.x86_64.xbps");
    assert!(offer.depends.iter().any(|depend| depend == "zenity>=0"));

    let package = std::fs::read(fixture("clean/current/desk-clock-1.2_4.x86_64.xbps")).unwrap();
    let signature = std::fs::read(fixture("clean/current/desk-clock-1.2_4.x86_64.xbps.sig2")).unwrap();
    let key = fixture_key();
    xbps::verify_package_signature(&key, &package, &signature)
        .await
        .expect("the package signature verifies");

    let wrong_key = std::fs::read_to_string(fixture("wrong-public.pem")).unwrap();
    assert!(
        xbps::verify_package_signature(&wrong_key, &package, &signature)
            .await
            .is_err()
    );
}

#[ignore = "lab: needs the signed Void fixture"]
#[test]
fn noarch_foreign_abi_and_malformed_packages_are_distinct() {
    let noarch =
        xbps::inspect(&fixture("package-files/desk-clock-noarch-1.0_1.noarch.xbps")).expect("a noarch package parses");
    assert_eq!(noarch.arch, "noarch");
    assert!(noarch.compatible_with("x86_64"));

    let arm =
        xbps::inspect(&fixture("package-files/desk-clock-arm-1.0_1.aarch64.xbps")).expect("the foreign package parses");
    assert_eq!(arm.arch, "aarch64");
    assert!(!arm.compatible_with("x86_64"));

    let original = std::fs::read(fixture("package-files/desk-clock-1.2_3.x86_64.xbps")).unwrap();
    let truncated = std::env::temp_dir().join(format!("aio-xbps-truncated-{}.xbps", std::process::id()));
    std::fs::write(&truncated, &original[..original.len() / 3]).unwrap();
    let error = xbps::inspect(&truncated).unwrap_err();
    assert!(matches!(error.code, "invalid_package" | "invalid_size" | "unreadable"));
    let _ = std::fs::remove_file(truncated);

    let renamed = std::env::temp_dir().join(format!("desk-clock-9.9_1.x86_64-{}.xbps", std::process::id()));
    std::fs::write(&renamed, &original).unwrap();
    let error = xbps::inspect(&renamed).unwrap_err();
    assert_eq!(error.code, "pkginfo_mismatch");
    let _ = std::fs::remove_file(renamed);
}

#[ignore = "lab: needs rootless Podman, the Void test image and the fixture"]
#[laravel::test]
async fn a_local_void_package_moves_through_plan_apply_observe_and_remove(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations::{Intent, Observation, OperationProvider, Plan};

    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let source_path = fixture("local/desk-clock-1.2_3.x86_64.xbps");
    let digest = app::services::library::sha256_file(&source_path).unwrap();
    let intake = generate_key();
    let directory = paths.staging_root(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(&source_path, directory.join("input")).unwrap();
    let operation = generate_key();
    let intent = Intent {
        marker: "xbps".to_owned(),
        provider: Some("xbps".to_owned()),
        intake_key: Some(intake),
        source_name: Some("desk-clock-1.2_3.x86_64.xbps".to_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let plan = installations::plan_xbps_install(&paths, &operation, &intent)
        .await
        .expect("the local Void plan builds");
    assert_eq!(plan.target_id, "void:rolling:x86_64");
    assert_eq!(plan.native_id, "desk-clock");
    assert_eq!(plan.version, "1.2_3");
    assert_eq!(plan.package_name, "desk-clock-1.2_3");
    assert_eq!(plan.trust, "local_origin");
    assert_eq!(plan.arch, "x86_64");
    assert!(plan.executable.contains(&"/usr/bin/desk-clock".to_owned()));
    assert!(
        plan.resolved
            .iter()
            .any(|target| target.name == "desk-clock" && target.version == "1.2_3")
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
        apk: None,
        xbps: Some(Box::new(plan.clone())),
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    let provider = AppImageProvider::new(data.path(), applications.path());
    assert_eq!(
        provider.apply(&install_plan).await.expect("the Void install applies"),
        Observation::Exact
    );
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the installation row exists");
    assert_eq!(installation.profile, "void-rolling-xbps-test");
    assert_eq!(installation.version, "1.2_3");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["identity"]["channel"], "void:rolling:x86_64");
    assert_eq!(receipt["locator"]["packageIdentity"], "xbps:desk-clock-1.2_3-x86_64");
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let observed = xbps::observe_image(&image_id, "desk-clock").await.unwrap();
    assert_eq!(observed.version, "1.2_3");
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
        provider.apply(&removal).await.expect("the Void removal applies"),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

fn xbps_definition(base: &str, repodata: &str) -> app::services::sources::SourceDefinition {
    use app::services::sources::{PortableOptions, SourceDefinition, VerificationInput};
    SourceDefinition {
        kind: "xbps".to_owned(),
        profile: "void".to_owned(),
        label: "Void fixture".to_owned(),
        enabled: true,
        base_url: base.to_owned(),
        verification: VerificationInput {
            scheme: "pinned".to_owned(),
            key_id: "void-fixture".to_owned(),
            public_key: fixture_key(),
        },
        options: PortableOptions {
            index_path: String::new(),
            suite: String::new(),
            components: Vec::new(),
            architectures: vec!["x86_64".to_owned()],
            release: "current".to_owned(),
            repo_id: String::new(),
            repodata: repodata.to_owned(),
        },
    }
}

async fn add_xbps_source(base: &str, repodata: &str) -> app::models::Source {
    use app::services::operations::Intent;
    use app::services::sources;
    let add = Intent {
        mode: Some("add".to_owned()),
        source_definition: Some(xbps_definition(base, repodata)),
        ..Intent::default()
    };
    let change = sources::plan_change(&add).await.expect("the Void source plan builds");
    let source_key = change.source_key.clone().expect("the Void source key exists");
    sources::apply_change(&change)
        .await
        .expect("the Void source verifies and saves");
    app::models::Source::query()
        .filter(app::models::Source::public_key.eq(&source_key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn sync_xbps_offers(source: &app::models::Source) -> Vec<app::services::catalog::OfferRow> {
    use app::services::operations::Intent;
    let sync = app::services::catalog::plan_sync(&Intent {
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    })
    .await
    .expect("the Void sync plan builds");
    app::services::catalog::apply_sync(&sync)
        .await
        .expect("the Void offers publish");
    app::services::catalog::visible_offers(1, 200).await.unwrap()
}

async fn prepare_xbps_offer(
    paths: &app::services::library::DesktopPaths,
    source: &app::models::Source,
    offers: &[app::services::catalog::OfferRow],
    name: &str,
) -> (app::services::operations::Intent, app::services::catalog::PreparedOffer) {
    use app::services::library::generate_key;
    use app::services::operations::Intent;
    let offer = offers
        .iter()
        .find(|offer| offer.name == name && offer.source_key == source.public_key)
        .expect("the requested Void offer exists")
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
        .expect("the Void offer downloads");
    let intent = Intent {
        marker: "offer".to_owned(),
        mode: Some("exact".to_owned()),
        provider: Some("xbps".to_owned()),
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

#[ignore = "lab: needs rootless Podman, the Void image, network and the fixture"]
#[laravel::test]
async fn a_signed_void_source_syncs_and_installs_an_exact_package(_app: laravel::Application) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations::{Intent, Observation, OperationProvider, Plan};

    let pin = fixture_pin();
    let source = add_xbps_source(XBPS_CLEAN, &pin).await;
    let offers = sync_xbps_offers(&source).await;
    let offer = offers
        .iter()
        .find(|offer| offer.provider == "xbps" && offer.name == "desk-clock" && offer.version == "1.2_4")
        .expect("the newer Void offer is visible")
        .clone();
    assert_eq!(offer.arch, "x86_64");
    assert_eq!(offer.channel, "void:rolling:x86_64");
    assert!(
        offers
            .iter()
            .any(|offer| offer.name == "desk-clock-noarch" && offer.version == "1.0_1")
    );

    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let provider = AppImageProvider::new(data.path(), applications.path());

    // A local older revision stays local even while the mirror carries _4.
    let local_path = fixture("local/desk-clock-1.2_3.x86_64.xbps");
    let local_digest = app::services::library::sha256_file(&local_path).unwrap();
    let local_intake = generate_key();
    let local_dir = paths.staging_root(&local_intake);
    std::fs::create_dir_all(&local_dir).unwrap();
    std::fs::copy(&local_path, local_dir.join("input")).unwrap();
    let local_intent = Intent {
        marker: "xbps".to_owned(),
        provider: Some("xbps".to_owned()),
        intake_key: Some(local_intake),
        source_name: Some("desk-clock-1.2_3.x86_64.xbps".to_owned()),
        source_sha256: Some(local_digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let local_plan = installations::plan_xbps_install(&paths, &generate_key(), &local_intent)
        .await
        .expect("the local older revision plans");
    assert_eq!(local_plan.version, "1.2_3");
    assert!(
        offers
            .iter()
            .any(|offer| offer.name == "desk-clock" && offer.version == "1.2_4")
    );

    let (intent, prepared) = prepare_xbps_offer(&paths, &source, &offers, "desk-clock").await;
    let operation = generate_key();
    let plan = installations::plan_xbps_install(&paths, &operation, &intent)
        .await
        .expect("the signed Void offer plan builds");
    assert_eq!(plan.target_id, "void:rolling:x86_64");
    assert_eq!(plan.trust, "signed_repository");
    assert_eq!(plan.metadata_trust, "pinned_repodata");
    assert_eq!(plan.version, "1.2_4");
    assert!(!plan.snapshot_digest.is_empty());
    assert!(plan.resolved.iter().any(|target| target.name == "desk-clock"));
    let _ = serde_json::to_string(&plan).expect("the Void plan serializes");
    {
        let clone = app::services::operations::Plan {
            operation_key: operation.clone(),
            kind: "install".to_owned(),
            marker: plan.display_name.clone(),
            xbps: Some(Box::new(plan.clone())),
            slackware: None,
            ..app::services::operations::Plan::default()
        };
        std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                let json = serde_json::to_string(&clone).unwrap();
                let _: app::services::operations::Plan = serde_json::from_str(&json).unwrap();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    assert_eq!(prepared.source_sha256, plan.source_sha256);

    let source_key = source.public_key.clone();
    laravel::db::query!("UPDATE sources SET revision = revision + 1 WHERE public_key = {source_key}")
        .update()
        .await?;
    match installations::apply_xbps_install(&paths, &plan).await {
        Err(app::services::operations::Failure::Known(code)) => assert_eq!(code, "stale"),
        _ => panic!("a changed Void source revision still applied"),
    }
    let refreshed = app::models::Source::query()
        .filter(app::models::Source::public_key.eq(&source.public_key))
        .first()
        .await?
        .expect("the Void source still exists");
    let intent = Intent {
        source_revision: Some(refreshed.revision),
        installation_key: Some(plan.installation_key.clone()),
        ..intent
    };
    let plan = installations::plan_xbps_install(&paths, &operation, &intent)
        .await
        .expect("the refreshed Void offer plan builds");
    let mut stale = plan.clone();
    stale.snapshot_digest = "0".repeat(64);
    match installations::apply_xbps_install(&paths, &stale).await {
        Err(app::services::operations::Failure::Known(code)) => assert_eq!(code, "stale_repodata"),
        _ => panic!("a changed Void repodata still applied"),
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
        apk: None,
        xbps: Some(Box::new(plan.clone())),
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    assert_eq!(
        provider.apply(&install_plan).await.expect("the Void offer installs"),
        Observation::Exact
    );
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the Void installation exists");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["identity"]["channel"], "void:rolling:x86_64");
    assert_eq!(receipt["origin"]["sourceKey"], source.public_key);
    assert_eq!(receipt["locator"]["packageIdentity"], "xbps:desk-clock-1.2_4-x86_64");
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
    assert!(String::from_utf8_lossy(&os.stdout).contains("Void"));
    let marker = std::process::Command::new("podman")
        .args([
            "run",
            "--rm",
            "--network=none",
            image_id.as_str(),
            "cat",
            "/var/log/aio-xbps-hook",
        ])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&marker.stdout).contains("aio-xbps-hook"));
    let observed = xbps::observe_image(&image_id, "desk-clock").await.unwrap();
    assert_eq!(observed.version, "1.2_4");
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
    .expect("the Void removal plan builds");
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
        provider.apply(&removal).await.expect("the Void removal applies"),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Void image, network and the fixture"]
#[laravel::test]
async fn void_negative_cases_reject_wrong_signature_missing_dependency_conflict_and_foreign_abi(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::services::installations;
    use app::services::library::generate_key;
    use app::services::operations::Intent;

    let bad_pin = std::fs::read_to_string(fixture("bad-repodata.sha256"))
        .unwrap()
        .trim()
        .to_owned();
    let bad = add_xbps_source(XBPS_BAD, &bad_pin).await;
    let offers = sync_xbps_offers(&bad).await;
    let data = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let (intent, _) = prepare_xbps_offer(&paths, &bad, &offers, "desk-clock").await;
    let failure = installations::plan_xbps_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a package signed by another key is rejected");
    assert_eq!(failure.code, "signature_invalid");

    let source = add_xbps_source(XBPS_CLEAN, &fixture_pin()).await;
    let offers = sync_xbps_offers(&source).await;
    let (intent, _) = prepare_xbps_offer(&paths, &source, &offers, "desk-clock-missing").await;
    let failure = installations::plan_xbps_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a missing dependency is rejected");
    assert_eq!(failure.code, "resolve_failed");

    let (intent, _) = prepare_xbps_offer(&paths, &source, &offers, "desk-clock-conflict").await;
    let failure = installations::plan_xbps_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a conflicting package is rejected");
    assert_eq!(failure.code, "resolve_failed");

    let conflict_local = fixture("package-files/desk-clock-conflict-1.0_1.x86_64.xbps");
    let digest = app::services::library::sha256_file(&conflict_local).unwrap();
    let intake = generate_key();
    let directory = paths.staging_root(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(&conflict_local, directory.join("input")).unwrap();
    let local_intent = Intent {
        marker: "xbps".to_owned(),
        provider: Some("xbps".to_owned()),
        intake_key: Some(intake),
        source_name: Some("desk-clock-conflict-1.0_1.x86_64.xbps".to_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let failure = installations::plan_xbps_install(&paths, &generate_key(), &local_intent)
        .await
        .expect_err("a local package that conflicts with an installed package is rejected");
    assert_eq!(failure.code, "resolve_failed");

    let registry = app::services::intake::IntakeRegistry::default();
    let intake_root = data.path().join("intake");
    let arm = app::services::intake::accept_paths(
        &registry,
        &intake_root,
        vec![fixture("package-files/desk-clock-arm-1.0_1.aarch64.xbps")],
    )
    .await
    .unwrap();
    assert_eq!(arm.items[0].family, "xbps");
    assert_eq!(arm.items[0].reason_code, Some("incompatible_arch"));
    assert!(!arm.items[0].provider_available);

    let source_key = source.public_key.clone();
    laravel::db::query!("UPDATE sources SET enabled = FALSE WHERE public_key = {source_key}")
        .update()
        .await?;
    let failure = installations::plan_xbps_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a disabled Void source is rejected");
    assert_eq!(failure.code, "source_disabled");
    Ok(())
}

async fn install_local_xbps(
    paths: &app::services::library::DesktopPaths,
    provider: &app::services::installations::AppImageProvider,
    data: &std::path::Path,
    file: &std::path::Path,
) -> (app::services::installations::XbpsInstallPlan, app::models::Installation) {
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
        marker: "xbps".to_owned(),
        provider: Some("xbps".to_owned()),
        intake_key: Some(intake),
        source_name: file.file_name().map(|name| name.to_string_lossy().into_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let plan = installations::plan_xbps_install(paths, &operation, &intent)
        .await
        .expect("the local Void plan builds");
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
        xbps: Some(Box::new(plan.clone())),
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    assert_eq!(
        provider.apply(&install_plan).await.expect("the Void install applies"),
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

#[ignore = "lab: needs rootless Podman, the Void image, a display and the fixture"]
#[laravel::test]
async fn paired_void_gtk_qt_and_noarch_images_launch_and_remove_independently(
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

    let (gtk, gtk_installation) = install_local_xbps(
        &paths,
        &provider,
        data.path(),
        &fixture("package-files/desk-clock-1.2_3.x86_64.xbps"),
    )
    .await;
    let (qt, qt_installation) = install_local_xbps(
        &paths,
        &provider,
        data.path(),
        &fixture("package-files/desk-clock-qt-1.0_1.x86_64.xbps"),
    )
    .await;
    let (noarch, noarch_installation) = install_local_xbps(
        &paths,
        &provider,
        data.path(),
        &fixture("package-files/desk-clock-noarch-1.0_1.noarch.xbps"),
    )
    .await;
    assert_eq!(noarch.arch, "noarch");
    assert_eq!(noarch.version, "1.0_1");
    let receipt: serde_json::Value =
        serde_json::from_str(noarch_installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "xbps:desk-clock-noarch-1.0_1-noarch"
    );

    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some() {
        let mut gtk_launch = launch::launch_with(
            &paths,
            applications.path(),
            &LaunchRecord::from(gtk_installation.clone()),
            true,
        )
        .expect("the GTK Void entry launches");
        let mut qt_launch = launch::launch_with(
            &paths,
            applications.path(),
            &LaunchRecord::from(qt_installation.clone()),
            true,
        )
        .expect("the Qt Void entry launches");
        std::thread::sleep(std::time::Duration::from_secs(4));
        assert!(
            gtk_launch.child.try_wait().unwrap().is_none(),
            "the GTK Void entry exited"
        );
        assert!(
            qt_launch.child.try_wait().unwrap().is_none(),
            "the Qt Void entry exited"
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
    assert_eq!(
        provider
            .observe(&app::services::operations::Plan {
                operation_key: qt.operation_key.clone(),
                kind: "install".to_owned(),
                marker: qt.display_name.clone(),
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
                xbps: Some(Box::new(qt.clone())),
                slackware: None,
                recipe: None,
                selection: None,
                update_check: None,
                update: None,
            })
            .await,
        Observation::Exact
    );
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
