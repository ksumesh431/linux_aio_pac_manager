//! Arch pacman parser and lab coverage.
//!
//! The real-fixture tests are ignored in normal runs; they need the signed Arch
//! fixture produced by `tests/fixtures/arch/build-fixture.sh` and the Arch test
//! image.

use std::path::PathBuf;

use app::services::packages::pacman;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/aio-s15/out/{name}"))
}

const ARCH_BASE: &str = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/arch-fixture/clean/";
const ARCH_MISMATCH: &str = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/arch-fixture/mismatch/";
const ARCH_BAD: &str = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/arch-fixture/bad/";

#[ignore = "lab: needs the signed Arch fixture"]
#[test]
fn a_binary_arch_package_exposes_pkginfo_files_and_the_desktop_entry() {
    let package = pacman::inspect(&fixture(
        "clean/fixture/os/x86_64/desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst",
    ))
    .expect("the fixture package parses");
    assert_eq!(package.name, "desk-clock");
    assert_eq!(package.epoch, Some(1));
    assert_eq!(package.version, "1.2.3");
    assert_eq!(package.release, "1");
    assert_eq!(package.arch, "x86_64");
    assert_eq!(package.full_version(), "1:1.2.3-1");
    assert_eq!(package.package_name(), "desk-clock-1:1.2.3-1");
    assert!(package.signature_present);
    assert!(package.files.contains(&"/usr/bin/desk-clock".to_owned()));
    assert_eq!(
        package.desktop_entry.as_deref(),
        Some("/usr/share/applications/desk-clock.desktop")
    );
    assert_eq!(package.entry_command, Some(vec!["desk-clock".to_owned()]));
    assert_eq!(package.display_name.as_deref(), Some("Arch desk-clock"));
    assert!(package.depends.iter().any(|depend| depend == "zenity"));
}

#[ignore = "lab: needs the signed Arch fixture"]
#[test]
fn noarch_epoch_zero_and_invalid_packages_are_distinct() {
    let noarch = pacman::inspect(&fixture(
        "clean/fixture/os/x86_64/desk-clock-noarch-1.0-1-any.pkg.tar.zst",
    ))
    .expect("any package parses");
    assert_eq!(noarch.arch, "any");
    assert_eq!(noarch.epoch, None);
    assert_eq!(noarch.full_version(), "1.0-1");
    assert!(noarch.compatible_with("x86_64"));

    let epoch = pacman::inspect(&fixture(
        "clean/fixture/os/x86_64/desk-clock-epoch-2:2.0.0-1-x86_64.pkg.tar.zst",
    ))
    .expect("epoch package parses");
    assert_eq!(epoch.epoch, Some(2));
    assert_eq!(epoch.full_version(), "2:2.0.0-1");

    let arm = pacman::inspect(&fixture("package-files/desk-clock-arm-1.0-1-aarch64.pkg.tar.zst"))
        .expect("foreign arch package parses");
    assert_eq!(arm.arch, "aarch64");
    assert!(!arm.compatible_with("x86_64"));

    let truncated = pacman::inspect(&fixture("package-files/desk-clock-truncated.pkg.tar.zst")).unwrap_err();
    assert_eq!(truncated.code, "invalid_package");

    let mismatched = pacman::inspect(&fixture("package-files/desk-clock-9.9.9-1-x86_64.pkg.tar.zst")).unwrap_err();
    assert_eq!(mismatched.code, "pkginfo_mismatch");

    let archive = pacman::inspect(&fixture("aur/desk-clock-aur.tar.gz")).unwrap_err();
    assert_eq!(archive.code, "aur_recipe");
}

#[ignore = "lab: needs the signed Arch fixture"]
#[test]
fn every_claimed_arch_compression_suffix_is_read() {
    for suffix in ["zst", "xz", "gz", "bz2"] {
        let package = pacman::inspect(&fixture(&format!(
            "package-files/desk-clock-1:1.2.3-1-x86_64.pkg.tar.{suffix}"
        )))
        .expect("the compressed fixture parses");
        assert_eq!(package.name, "desk-clock");
        assert_eq!(package.full_version(), "1:1.2.3-1");
        assert_eq!(package.arch, "x86_64");
    }
}

#[ignore = "lab: needs rootless Podman, the Arch test image and the fixture"]
#[laravel::test]
async fn a_local_arch_package_moves_through_plan_apply_observe_and_remove(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations::{Intent, Observation, OperationProvider, Plan};

    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let source_path = fixture("local/desk-clock-2:2.0.0-1-x86_64.pkg.tar.zst");
    let digest = app::services::library::sha256_file(&source_path).unwrap();
    let intake = generate_key();
    let directory = data.path().join("staging").join(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(&source_path, directory.join("input")).unwrap();
    let operation = generate_key();
    let intent = Intent {
        marker: "pacman".to_owned(),
        provider: Some("pacman".to_owned()),
        intake_key: Some(intake),
        source_name: Some("desk-clock-2:2.0.0-1-x86_64.pkg.tar.zst".to_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let plan = installations::plan_pacman_install(&paths, &operation, &intent)
        .await
        .expect("the local Arch plan builds");
    assert_eq!(plan.target_id, "arch:rolling:x86_64");
    assert_eq!(plan.native_id, "desk-clock");
    assert_eq!(plan.version, "2:2.0.0-1");
    assert_eq!(plan.package_name, "desk-clock-2:2.0.0-1");
    assert_eq!(plan.trust, "official_repository");
    assert_eq!(plan.metadata_trust, "metadata_transport_only");
    assert_eq!(plan.source_label, "Official Arch repositories");
    assert!(!plan.snapshot_digest.is_empty());
    assert_eq!(plan.arch, "x86_64");
    assert!(plan.executable.contains(&"/usr/bin/desk-clock".to_owned()));
    assert!(
        plan.resolved
            .iter()
            .any(|target| target.name == "desk-clock" && target.version == "2:2.0.0-1")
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
        pacman: Some(plan.clone()),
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
        provider.apply(&install_plan).await.expect("the Arch install applies"),
        Observation::Exact
    );
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the installation row exists");
    assert_eq!(installation.profile, "arch-rolling-pacman-test");
    assert_eq!(installation.version, "2:2.0.0-1");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["identity"]["channel"], "arch:rolling:x86_64");
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "pacman:desk-clock-2:2.0.0-1-x86_64"
    );
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let observed = pacman::observe_image(&image_id, "desk-clock").await.unwrap();
    assert_eq!(observed.epoch, Some(2));
    assert_eq!(observed.release, "1");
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
        provider.apply(&removal).await.expect("the Arch removal applies"),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

fn arch_definition(base: &str, key: String) -> app::services::sources::SourceDefinition {
    use app::services::sources::{PortableOptions, SourceDefinition, VerificationInput};
    SourceDefinition {
        kind: "pacman".to_owned(),
        profile: "arch".to_owned(),
        label: "Arch fixture".to_owned(),
        enabled: true,
        base_url: base.to_owned(),
        verification: VerificationInput {
            scheme: "pinned".to_owned(),
            key_id: "arch-fixture".to_owned(),
            public_key: key,
        },
        options: PortableOptions {
            index_path: String::new(),
            suite: String::new(),
            components: Vec::new(),
            architectures: vec!["x86_64".to_owned()],
            release: "rolling".to_owned(),
            repo_id: "fixture".to_owned(),
            repodata: String::new(),
        },
    }
}

async fn add_arch_source(base: &str, key: String) -> app::models::Source {
    use app::services::operations::Intent;
    use app::services::sources;
    let add = Intent {
        mode: Some("add".to_owned()),
        source_definition: Some(arch_definition(base, key)),
        ..Intent::default()
    };
    let change = sources::plan_change(&add).await.expect("the Arch source plan builds");
    let source_key = change.source_key.clone().expect("the Arch source key exists");
    sources::apply_change(&change)
        .await
        .expect("the Arch source verifies and saves");
    app::models::Source::query()
        .filter(app::models::Source::public_key.eq(&source_key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn sync_offers(source: &app::models::Source) -> Vec<app::services::catalog::OfferRow> {
    use app::services::operations::Intent;
    let sync = app::services::catalog::plan_sync(&Intent {
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    })
    .await
    .expect("the Arch sync plan builds");
    app::services::catalog::apply_sync(&sync)
        .await
        .expect("the Arch offers publish");
    app::services::catalog::visible_offers(1, 200).await.unwrap()
}

#[ignore = "lab: needs rootless Podman, the Arch image, network and the fixture"]
#[laravel::test]
async fn a_signed_arch_source_syncs_and_installs_an_exact_package(_app: laravel::Application) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations::{Intent, Observation, OperationProvider, Plan};

    let key = std::fs::read_to_string("/tmp/aio-s15/out/arch-public.asc").expect("the fixture key exists");
    let source = add_arch_source(ARCH_BASE, key).await;
    let offers = sync_offers(&source).await;
    let offer = offers
        .iter()
        .find(|offer| offer.provider == "pacman" && offer.name == "desk-clock" && offer.version == "1:1.2.3-1")
        .expect("the epoch-1 Arch offer is visible")
        .clone();
    assert_eq!(offer.arch, "x86_64");
    assert_eq!(offer.channel, "arch:rolling:x86_64");
    assert!(
        offers
            .iter()
            .any(|offer| offer.name == "desk-clock-noarch" && offer.arch == "any")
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
        .expect("the Arch offer downloads");
    let operation = generate_key();
    let intent = Intent {
        marker: "offer".to_owned(),
        mode: Some("exact".to_owned()),
        provider: Some("pacman".to_owned()),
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
    let plan = installations::plan_pacman_install(&paths, &operation, &intent)
        .await
        .expect("the signed Arch offer plan builds");
    assert_eq!(plan.target_id, "arch:rolling:x86_64");
    assert_eq!(plan.trust, "custom_signed_repository");
    assert_eq!(plan.metadata_trust, "signed_database");
    assert_eq!(plan.version, "1:1.2.3-1");
    assert!(!plan.snapshot_digest.is_empty());
    assert!(plan.resolved.iter().any(|target| target.name == "desk-clock"));

    let source_key = source.public_key.clone();
    laravel::db::query!("UPDATE sources SET revision = revision + 1 WHERE public_key = {source_key}")
        .update()
        .await?;
    match installations::apply_pacman_install(&paths, &plan).await {
        Err(app::services::operations::Failure::Known(code)) => assert_eq!(code, "stale"),
        _ => panic!("a changed Arch source revision still applied"),
    }
    let refreshed = app::models::Source::query()
        .filter(app::models::Source::public_key.eq(&source.public_key))
        .first()
        .await?
        .expect("the Arch source still exists");
    let intent = Intent {
        source_revision: Some(refreshed.revision),
        installation_key: Some(plan.installation_key.clone()),
        ..intent
    };
    let plan = installations::plan_pacman_install(&paths, &operation, &intent)
        .await
        .expect("the refreshed Arch offer plan builds");

    let mut stale = plan.clone();
    stale.snapshot_digest = "0".repeat(64);
    match installations::apply_pacman_install(&paths, &stale).await {
        Err(app::services::operations::Failure::Known(code)) => assert_eq!(code, "stale_snapshot"),
        _ => panic!("a changed Arch snapshot still applied"),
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
        pacman: Some(plan.clone()),
        apk: None,
        xbps: None,
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    assert_eq!(
        provider.apply(&install_plan).await.expect("the Arch offer installs"),
        Observation::Exact
    );
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the Arch installation exists");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["identity"]["channel"], "arch:rolling:x86_64");
    assert_eq!(receipt["origin"]["sourceKey"], source.public_key);
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "pacman:desk-clock-1:1.2.3-1-x86_64"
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
    assert!(String::from_utf8_lossy(&os.stdout).contains("Arch Linux"));
    let observed = pacman::observe_image(&image_id, "desk-clock").await.unwrap();
    assert_eq!(observed.epoch, Some(1));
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
    .expect("the Arch removal plan builds");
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
        provider.apply(&removal).await.expect("the Arch removal applies"),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

async fn prepare_offer(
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
    let prepared = app::services::catalog::prepare_offer(paths, &generate_key(), &prepare)
        .await
        .expect("the offer downloads");
    let intent = Intent {
        marker: "offer".to_owned(),
        mode: Some("exact".to_owned()),
        provider: Some("pacman".to_owned()),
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

#[ignore = "lab: needs rootless Podman, the Arch image, network and the fixture"]
#[laravel::test]
async fn arch_negative_cases_reject_bad_signature_missing_dependency_conflict_and_foreign_arch(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::services::installations;
    use app::services::library::generate_key;
    use app::services::operations::Intent;

    let key = std::fs::read_to_string("/tmp/aio-s15/out/arch-public.asc").expect("the fixture key exists");
    let bad = add_arch_source(ARCH_BAD, key.clone()).await;
    let offers = sync_offers(&bad).await;
    let data = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let (intent, _) = prepare_offer(&paths, &bad, &offers, "desk-clock").await;
    let operation = generate_key();
    let failure = installations::plan_pacman_install(&paths, &operation, &intent)
        .await
        .expect_err("a package signed by another key is rejected");
    assert_eq!(failure.code, "signature_invalid");

    let source = add_arch_source(ARCH_BASE, key).await;
    let offers = sync_offers(&source).await;
    let (intent, _) = prepare_offer(&paths, &source, &offers, "desk-clock-missing").await;
    let failure = installations::plan_pacman_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a missing dependency is rejected");
    assert_eq!(failure.code, "resolve_failed");

    let (intent, _) = prepare_offer(&paths, &source, &offers, "desk-clock-conflict").await;
    let failure = installations::plan_pacman_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("an installed-package conflict is rejected");
    assert_eq!(failure.code, "dependency_conflict");

    let conflict_local = fixture("local/desk-clock-conflict-1.0-1-x86_64.pkg.tar.zst");
    let digest = app::services::library::sha256_file(&conflict_local).unwrap();
    let intake = generate_key();
    let directory = paths.staging_root(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(&conflict_local, directory.join("input")).unwrap();
    let local_intent = Intent {
        marker: "pacman".to_owned(),
        provider: Some("pacman".to_owned()),
        intake_key: Some(intake),
        source_name: Some("desk-clock-conflict-1.0-1-x86_64.pkg.tar.zst".to_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let failure = installations::plan_pacman_install(&paths, &generate_key(), &local_intent)
        .await
        .expect_err("a local package that conflicts with an installed package is rejected");
    assert_eq!(failure.code, "dependency_conflict");

    let registry = app::services::intake::IntakeRegistry::default();
    let intake_root = data.path().join("intake");
    let arm = app::services::intake::accept_paths(
        &registry,
        &intake_root,
        vec![fixture("package-files/desk-clock-arm-1.0-1-aarch64.pkg.tar.zst")],
    )
    .await
    .unwrap();
    assert_eq!(arm.items[0].family, "pacman");
    assert_eq!(arm.items[0].reason_code, Some("incompatible_arch"));

    for (path, family) in [
        (fixture("aur/desk-clock-aur.tar.gz"), "aur"),
        (fixture("aur/PKGBUILD"), "aur"),
    ] {
        let batch = app::services::intake::accept_paths(&registry, &intake_root, vec![path])
            .await
            .unwrap();
        assert_eq!(batch.items[0].family, family);
        assert!(!batch.items[0].provider_available);
        assert!(matches!(
            batch.items[0].reason_code,
            Some("invalid_snapshot" | "invalid_srcinfo")
        ));
    }
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Arch image, network and the fixture"]
#[laravel::test]
async fn a_mismatched_base_snapshot_requires_a_coherent_profile_refresh(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::services::installations;
    use app::services::library::generate_key;

    let key = std::fs::read_to_string("/tmp/aio-s15/out/arch-public.asc").expect("the fixture key exists");
    let source = add_arch_source(ARCH_MISMATCH, key).await;
    let offers = sync_offers(&source).await;
    let data = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let (intent, _) = prepare_offer(&paths, &source, &offers, "desk-clock").await;
    let failure = installations::plan_pacman_install(&paths, &generate_key(), &intent)
        .await
        .expect_err("a rolling snapshot ahead of the pinned base is rejected");
    assert_eq!(failure.code, "profile_refresh_required");
    Ok(())
}

async fn install_local_pacman(
    paths: &app::services::library::DesktopPaths,
    provider: &app::services::installations::AppImageProvider,
    data: &std::path::Path,
    file: &std::path::Path,
) -> (
    app::services::installations::PacmanInstallPlan,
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
        marker: "pacman".to_owned(),
        provider: Some("pacman".to_owned()),
        intake_key: Some(intake),
        source_name: file.file_name().map(|name| name.to_string_lossy().into_owned()),
        source_sha256: Some(digest),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let plan = installations::plan_pacman_install(paths, &operation, &intent)
        .await
        .expect("the local Arch plan builds");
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
        pacman: Some(plan.clone()),
        apk: None,
        xbps: None,
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    assert_eq!(
        provider.apply(&install_plan).await.expect("the Arch install applies"),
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

#[ignore = "lab: needs rootless Podman, the Arch image, a display and the fixture"]
#[laravel::test]
async fn paired_gtk_qt_and_any_images_launch_and_remove_independently(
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

    let (gtk, gtk_installation) = install_local_pacman(
        &paths,
        &provider,
        data.path(),
        &fixture("clean/fixture/os/x86_64/desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst"),
    )
    .await;
    let (qt, qt_installation) = install_local_pacman(
        &paths,
        &provider,
        data.path(),
        &fixture("clean/fixture/os/x86_64/desk-clock-qt-1.0-1-x86_64.pkg.tar.zst"),
    )
    .await;
    let (any, any_installation) = install_local_pacman(
        &paths,
        &provider,
        data.path(),
        &fixture("clean/fixture/os/x86_64/desk-clock-noarch-1.0-1-any.pkg.tar.zst"),
    )
    .await;
    assert_eq!(any.arch, "any");
    assert_eq!(any.version, "1.0-1");
    let any_receipt: serde_json::Value =
        serde_json::from_str(any_installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(
        any_receipt["locator"]["packageIdentity"],
        "pacman:desk-clock-noarch-1.0-1-any"
    );
    assert_eq!(gtk.version, "1:1.2.3-1");
    assert_eq!(qt.version, "1.0-1");

    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some() {
        let mut gtk_launch = launch::launch_with(
            &paths,
            applications.path(),
            &LaunchRecord::from(gtk_installation.clone()),
            true,
        )
        .expect("the GTK Arch entry launches");
        let mut qt_launch = launch::launch_with(
            &paths,
            applications.path(),
            &LaunchRecord::from(qt_installation.clone()),
            true,
        )
        .expect("the Qt Arch entry launches");
        std::thread::sleep(std::time::Duration::from_secs(4));
        assert!(
            gtk_launch.child.try_wait().unwrap().is_none(),
            "the GTK Arch entry exited"
        );
        assert!(
            qt_launch.child.try_wait().unwrap().is_none(),
            "the Qt Arch entry exited"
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

    for (plan, installation) in [(&gtk, gtk_installation), (&any, any_installation)] {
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
