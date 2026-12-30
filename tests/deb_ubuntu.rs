//! S13 Ubuntu profile lab: target choice, signed Ubuntu offers and isolation.
//!
//! Ignored by default: needs rootless Podman, both pinned test images, the
//! fixtures from `tests/fixtures/apt/build-fixture.sh` and
//! `build-ubuntu-fixture.sh`, and network access to the two fixture branches.

use std::io::Write;
use std::path::{Path, PathBuf};

use app::models::{Installation, Source};
use app::services::installations::{self, AppImageProvider};
use app::services::launch::{self, LaunchRecord};
use app::services::library::{generate_key, sha256_file};
use app::services::operations::{Intent, Observation, OperationProvider, Plan};
use app::services::sources::{self, PortableOptions, SourceDefinition, VerificationInput};
use laravel::Application;

const DEBIAN_BASE: &str = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/debian-fixture/repo/";
const UBUNTU_BASE: &str = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/ubuntu-fixture/repo/";

fn ubuntu_deb(name: &str, file: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/aio-s13/ubuntu/repo/pool/main/d/{name}/{file}"))
}

fn stage(data_dir: &Path, source: &Path) -> String {
    let intake = generate_key();
    let directory = data_dir.join("staging").join(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::copy(source, directory.join("input")).unwrap();
    intake
}

fn ar_member(name: &str, data: &[u8]) -> Vec<u8> {
    let mut header = vec![b' '; 60];
    let mut field = |offset: usize, len: usize, value: &str| {
        let bytes = value.as_bytes();
        header[offset..offset + bytes.len().min(len)].copy_from_slice(&bytes[..bytes.len().min(len)]);
    };
    field(0, 16, &format!("{name}/"));
    field(16, 12, "0");
    field(28, 6, "0");
    field(34, 6, "0");
    field(40, 8, "100644");
    field(48, 10, &data.len().to_string());
    header[58..60].copy_from_slice(b"`\n");
    let mut out = header;
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(b'\n');
    }
    out
}

fn tar_gz(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
    use flate2::Compression;
    use flate2::write::GzEncoder;
    let mut tar_bytes = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar_bytes);
        for (path, bytes, mode) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(*mode);
            header.set_cksum();
            builder.append_data(&mut header, path, *bytes).unwrap();
        }
        builder.finish().unwrap();
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&tar_bytes).unwrap();
    encoder.finish().unwrap()
}

fn write_arm_deb(path: &Path) {
    let control = "Package: desk-clock\nVersion: 1.0-1\nArchitecture: arm64\nMaintainer: Fixture <fixture@example.invalid>\nInstalled-Size: 4\nDescription: arm fixture\n A test package.\n";
    let control_tar = tar_gz(&[("./control", control.as_bytes(), 0o644)]);
    let data_tar = tar_gz(&[("./usr/bin/desk-clock", b"#!/bin/sh\nexit 0\n", 0o755)]);
    let mut bytes = b"!<arch>\n".to_vec();
    bytes.extend(ar_member("debian-binary", b"2.0\n"));
    bytes.extend(ar_member("control.tar.gz", &control_tar));
    bytes.extend(ar_member("data.tar.gz", &data_tar));
    std::fs::write(path, bytes).unwrap();
}

fn local_intent(data_dir: &Path, file: &Path, target: Option<String>) -> (Intent, String, String) {
    let digest = sha256_file(file).unwrap();
    let intake = stage(data_dir, file);
    let installation_key = generate_key();
    (
        Intent {
            marker: "deb".to_owned(),
            provider: Some("deb".to_owned()),
            intake_key: Some(intake),
            source_name: file.file_name().unwrap().to_str().map(str::to_owned),
            source_sha256: Some(digest),
            installation_key: Some(installation_key.clone()),
            target,
            ..Intent::default()
        },
        installation_key,
        generate_key(),
    )
}

async fn plan_ready(
    paths: &app::services::library::DesktopPaths,
    operation: &str,
    intent: &Intent,
) -> installations::DebInstallPlan {
    match installations::plan_deb_install(paths, operation, intent)
        .await
        .expect("the package plan builds")
    {
        installations::DebPlanOutcome::Ready(plan) => *plan,
        installations::DebPlanOutcome::Choice { .. } => panic!("the plan unexpectedly needs a choice"),
    }
}

async fn apply(
    provider: &AppImageProvider,
    plan: &installations::DebInstallPlan,
    operation: &str,
    kind: &str,
    removal: Option<installations::RemovePlan>,
) -> Observation {
    provider
        .apply(&Plan {
            operation_key: operation.to_owned(),
            kind: kind.to_owned(),
            marker: plan.display_name.clone(),
            choices: Vec::new(),
            choice: None,
            required_acknowledgements: Vec::new(),
            install: None,
            tar: None,
            removal,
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
        })
        .await
        .expect("the Debian operation applies")
}

fn image_os(image_id: &str) -> String {
    let output = std::process::Command::new("podman")
        .args(["run", "--rm", "--network=none", image_id, "cat", "/etc/os-release"])
        .output()
        .unwrap();
    assert!(output.status.success(), "the derived image did not run");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[ignore = "lab: needs rootless Podman, both pinned images and the APT fixtures"]
#[laravel::test]
async fn a_local_deb_with_two_profiles_requires_a_choice_and_installs_ubuntu(_app: Application) -> laravel::Result<()> {
    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let file = ubuntu_deb("desk-clock", "desk-clock_2.4.0-1ubuntu1_amd64.deb");
    let (intent, installation_key, operation) = local_intent(data.path(), &file, None);
    let outcome = installations::plan_deb_install(&paths, &operation, &intent)
        .await
        .expect("the target probe builds");
    let targets = match outcome {
        installations::DebPlanOutcome::Choice { targets, .. } => targets,
        installations::DebPlanOutcome::Ready(_) => panic!("two viable targets did not require a choice"),
    };
    assert_eq!(targets.len(), 2);
    let debian = targets.iter().find(|target| target.family == "debian").unwrap();
    let ubuntu = targets.iter().find(|target| target.family == "ubuntu").unwrap();
    assert_eq!(ubuntu.id, "ubuntu:noble:amd64");
    assert!(ubuntu.revision.starts_with("ubuntu:noble:amd64@sha256:"));
    assert_ne!(debian.revision, ubuntu.revision);
    assert!(ubuntu.viable && debian.viable);

    let selected = Intent {
        target: Some(ubuntu.revision.clone()),
        ..intent
    };
    let plan = plan_ready(&paths, &operation, &selected).await;
    assert_eq!(plan.target_id, "ubuntu:noble:amd64");
    assert_eq!(plan.target_revision, ubuntu.revision);
    assert_eq!(plan.profile, "ubuntu-noble-apt-test");
    assert_eq!(plan.trust, "local_origin");
    assert_eq!(plan.version, "2:2.4.0-1ubuntu1");
    assert!(
        plan.warnings
            .iter()
            .any(|warning| warning.contains("selected in review"))
    );

    let provider = AppImageProvider::new(data.path(), applications.path());
    assert_eq!(
        apply(&provider, &plan, &operation, "install", None).await,
        Observation::Exact
    );
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&installation_key))
        .first()
        .await?
        .expect("the installation row exists");
    assert_eq!(installation.profile, "ubuntu-noble-apt-test");
    assert_eq!(installation.version, "2:2.4.0-1ubuntu1");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["identity"]["channel"], "ubuntu:noble:amd64");
    assert_eq!(receipt["identity"]["version"], "2:2.4.0-1ubuntu1");
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    assert_ne!(
        image_id,
        app::services::packages::apt::profile().verified_test_image_digest
    );
    let os = image_os(&image_id);
    assert!(os.contains("Ubuntu 24.04"), "unexpected image OS: {os}");
    assert!(!os.contains("Debian GNU/Linux"));

    let remove = installations::plan_remove(
        &paths,
        applications.path(),
        &installation_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the removal plan builds");
    let remove_operation = remove.operation_key.clone();
    assert_eq!(
        apply(&provider, &plan, &remove_operation, "remove", Some(remove)).await,
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman, both pinned images and the APT fixtures"]
#[laravel::test]
async fn one_viable_target_is_explained_and_none_is_rejected(_app: Application) -> laravel::Result<()> {
    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let file = ubuntu_deb("desk-clock-noble", "desk-clock-noble_1.0-1_amd64.deb");
    let (intent, _, operation) = local_intent(data.path(), &file, None);
    let plan = plan_ready(&paths, &operation, &intent).await;
    assert_eq!(plan.target_id, "ubuntu:noble:amd64");
    assert!(
        plan.warnings
            .iter()
            .any(|warning| warning.contains("Only the ubuntu:noble:amd64 target is compatible"))
    );

    let arm = data.path().join("desk-clock_1.0-1_arm64.deb");
    write_arm_deb(&arm);
    let (intent, _, operation) = local_intent(data.path(), &arm, None);
    let failure = installations::plan_deb_install(&paths, &operation, &intent)
        .await
        .err()
        .expect("an unsupported architecture is rejected");
    assert_eq!(failure.code, "incompatible_arch");
    let _ = applications;
    Ok(())
}

async fn add_source(definition: SourceDefinition) {
    let add = Intent {
        mode: Some("add".to_owned()),
        source_definition: Some(definition),
        ..Intent::default()
    };
    let change = sources::plan_change(&add).await.expect("the APT source plan builds");
    sources::apply_change(&change)
        .await
        .expect("the APT source verifies and saves");
}

async fn sync(source: &Source) {
    let sync = app::services::catalog::plan_sync(&Intent {
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    })
    .await
    .expect("the sync plan builds");
    app::services::catalog::apply_sync(&sync)
        .await
        .expect("the signed offers publish");
}

fn apt_definition(profile: &str, label: &str, base: &str, suite: &str, key: String, key_id: &str) -> SourceDefinition {
    SourceDefinition {
        kind: "apt".to_owned(),
        profile: profile.to_owned(),
        label: label.to_owned(),
        enabled: true,
        base_url: base.to_owned(),
        verification: VerificationInput {
            scheme: "pinned".to_owned(),
            key_id: key_id.to_owned(),
            public_key: key,
        },
        options: PortableOptions {
            index_path: String::new(),
            suite: suite.to_owned(),
            components: vec!["main".to_owned()],
            architectures: vec!["amd64".to_owned()],
            release: String::new(),
            repo_id: String::new(),
            repodata: String::new(),
        },
    }
}

#[ignore = "lab: needs rootless Podman, both pinned images, network and the APT fixtures"]
#[laravel::test]
async fn two_sources_publish_one_name_and_ubuntu_installs_while_debian_stays_usable(
    _app: Application,
) -> laravel::Result<()> {
    let debian_key = std::fs::read_to_string(
        std::env::var("AIO_S13_DEBIAN_KEY").unwrap_or_else(|_| "/tmp/aio-s13/debian-branch-public.asc".to_owned()),
    )
    .expect("the Debian fixture branch key exists");
    let ubuntu_key = std::fs::read_to_string(
        std::env::var("AIO_S13_UBUNTU_KEY").unwrap_or_else(|_| "/tmp/aio-s13/ubuntu/ubuntu-public.asc".to_owned()),
    )
    .expect("the Ubuntu fixture key exists");
    add_source(apt_definition(
        "debian",
        "Debian fixture",
        DEBIAN_BASE,
        "trixie",
        debian_key,
        "fixture",
    ))
    .await;
    add_source(apt_definition(
        "ubuntu",
        "Ubuntu fixture",
        UBUNTU_BASE,
        "noble",
        ubuntu_key,
        "ubuntu-fixture",
    ))
    .await;
    let debian_source = Source::query()
        .filter(Source::profile.eq("debian"))
        .first()
        .await?
        .expect("the Debian source row exists");
    let ubuntu_source = Source::query()
        .filter(Source::profile.eq("ubuntu"))
        .first()
        .await?
        .expect("the Ubuntu source row exists");
    assert_ne!(debian_source.endpoint_key, ubuntu_source.endpoint_key);
    sync(&debian_source).await;
    sync(&ubuntu_source).await;

    let offers = app::services::catalog::visible_offers(1, 200).await?;
    let names: Vec<&str> = offers.iter().map(|offer| offer.name.as_str()).collect();
    assert_eq!(names.iter().filter(|name| **name == "desk-clock").count(), 2);
    let ubuntu_offer = offers
        .iter()
        .find(|offer| offer.name == "desk-clock" && offer.version == "2:2.4.0-1ubuntu1")
        .expect("the Ubuntu offer is visible");
    let debian_offer = offers
        .iter()
        .find(|offer| offer.name == "desk-clock" && offer.version == "1:1.2.3-1")
        .expect("the Debian offer is visible");
    assert_eq!(ubuntu_offer.channel, "noble");
    assert_eq!(debian_offer.channel, "trixie");

    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let provider = AppImageProvider::new(data.path(), applications.path());
    let mut installed = Vec::new();
    for (source, offer) in [(&debian_source, debian_offer), (&ubuntu_source, ubuntu_offer)] {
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
        let operation = generate_key();
        let prepared = app::services::catalog::prepare_offer(&paths, &operation, &prepare)
            .await
            .expect("the exact offer downloads");
        let intent = Intent {
            marker: "offer".to_owned(),
            mode: Some("exact".to_owned()),
            provider: Some("apt".to_owned()),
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
        let plan = plan_ready(&paths, &operation, &intent).await;
        assert_eq!(plan.target_id, offer_target(source.profile.as_str()));
        assert_eq!(plan.trust, "signed_suite");
        assert_eq!(plan.source_key.as_deref(), Some(source.public_key.as_str()));
        let plan = if source.profile == "ubuntu" {
            // Disabling Ubuntu rejects the reviewed plan; so does a revision change.
            let key = source.public_key.clone();
            laravel::db::query!("UPDATE sources SET enabled = FALSE WHERE public_key = {key}")
                .update()
                .await?;
            match installations::apply_deb_install(&paths, &plan).await {
                Err(app::services::operations::Failure::Known(code)) => assert_eq!(code, "source_disabled"),
                _ => panic!("a disabled Ubuntu source still applied"),
            }
            laravel::db::query!("UPDATE sources SET enabled = TRUE, revision = revision + 1 WHERE public_key = {key}")
                .update()
                .await?;
            match installations::apply_deb_install(&paths, &plan).await {
                Err(app::services::operations::Failure::Known(code)) => assert_eq!(code, "stale"),
                _ => panic!("a changed Ubuntu source revision still applied"),
            }
            let refreshed = Source::query()
                .filter(Source::public_key.eq(&source.public_key))
                .first()
                .await?
                .expect("the Ubuntu source still exists");
            let intent = Intent {
                source_revision: Some(refreshed.revision),
                installation_key: Some(plan.installation_key.clone()),
                ..intent
            };
            plan_ready(&paths, &operation, &intent).await
        } else {
            plan
        };
        assert_eq!(
            apply(&provider, &plan, &operation, "install", None).await,
            Observation::Exact
        );
        let installation = Installation::query()
            .filter(Installation::public_key.eq(&plan.installation_key))
            .first()
            .await?
            .expect("the installation row exists");
        let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
        assert_eq!(receipt["identity"]["channel"], offer_target(source.profile.as_str()));
        assert_eq!(receipt["origin"]["sourceKey"], source.public_key);
        installed.push((source.public_key.clone(), plan));
    }

    // Disabling Ubuntu must not disturb the Debian source or its offers.
    let ubuntu_key = ubuntu_source.public_key.clone();
    laravel::db::query!("UPDATE sources SET enabled = FALSE WHERE public_key = {ubuntu_key}")
        .update()
        .await?;
    let still = app::services::catalog::visible_offers(1, 200).await?;
    assert!(
        still
            .iter()
            .any(|offer| offer.name == "desk-clock" && offer.version == "1:1.2.3-1")
    );
    assert!(
        !still
            .iter()
            .any(|offer| offer.name == "desk-clock" && offer.version == "2:2.4.0-1ubuntu1")
    );
    laravel::db::query!("UPDATE sources SET enabled = TRUE WHERE public_key = {ubuntu_key}")
        .update()
        .await?;

    // The Ubuntu image is removed, then the Debian image still launches.
    let (_, ubuntu_plan) = installed
        .iter()
        .find(|(key, _)| key == &ubuntu_source.public_key)
        .unwrap();
    let (_, debian_plan) = installed
        .iter()
        .find(|(key, _)| key == &debian_source.public_key)
        .unwrap();
    let ubuntu_installation = Installation::query()
        .filter(Installation::public_key.eq(&ubuntu_plan.installation_key))
        .first()
        .await?
        .unwrap();
    let ubuntu_image = {
        let receipt: serde_json::Value =
            serde_json::from_str(ubuntu_installation.receipt_json.as_deref().unwrap()).unwrap();
        receipt["locator"]["imageId"].as_str().unwrap().to_owned()
    };
    let remove = installations::plan_remove(
        &paths,
        applications.path(),
        &ubuntu_plan.installation_key,
        &generate_key(),
        ubuntu_installation.revision,
        "remove",
    )
    .await
    .expect("the Ubuntu removal plan builds");
    let remove_operation = remove.operation_key.clone();
    assert_eq!(
        apply(&provider, ubuntu_plan, &remove_operation, "remove", Some(remove)).await,
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&ubuntu_image).await);

    let debian_installation = Installation::query()
        .filter(Installation::public_key.eq(&debian_plan.installation_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(debian_installation.state, "installed");
    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some() {
        let record = LaunchRecord::from(debian_installation.clone());
        let mut launched =
            launch::launch_with(&paths, applications.path(), &record, true).expect("the Debian app launches");
        std::thread::sleep(std::time::Duration::from_secs(3));
        assert!(
            launched.child.try_wait().unwrap().is_none(),
            "the Debian GTK entry exited"
        );
        let _ = launched.child.kill();
        let _ = launched.child.wait();
        let running = std::process::Command::new("podman")
            .args([
                "ps",
                "--filter",
                &format!("label=io.aiopac.installation={}", debian_plan.installation_key),
                "--format",
                "{{.Names}}",
            ])
            .output()
            .unwrap();
        for name in String::from_utf8_lossy(&running.stdout).lines() {
            app::services::packages::guest::stop_instance(name).await.unwrap();
        }
    }
    Ok(())
}

fn offer_target(profile: &str) -> &'static str {
    match profile {
        "ubuntu" => "ubuntu:noble:amd64",
        _ => "debian:trixie:amd64",
    }
}

#[ignore = "lab: needs the APT fixture keys and network"]
#[laravel::test]
async fn the_two_fixture_keys_cannot_authenticate_each_other(_app: Application) -> laravel::Result<()> {
    use app::services::packages::apt;
    let debian_key = std::fs::read_to_string(
        std::env::var("AIO_S13_DEBIAN_KEY").unwrap_or_else(|_| "/tmp/aio-s13/debian-branch-public.asc".to_owned()),
    )
    .expect("the Debian fixture branch key exists");
    let ubuntu_key = std::fs::read_to_string(
        std::env::var("AIO_S13_UBUNTU_KEY").unwrap_or_else(|_| "/tmp/aio-s13/ubuntu/ubuntu-public.asc".to_owned()),
    )
    .expect("the Ubuntu fixture key exists");
    let debian_id = app::services::library::sha256_hex(debian_key.as_bytes());
    let ubuntu_id = app::services::library::sha256_hex(ubuntu_key.as_bytes());
    assert_ne!(debian_id, ubuntu_id);

    let fetch = |url: &'static str| async move {
        let response = laravel::http::client::get(url)
            .timeout(laravel::time::ToSpan::seconds(30))
            .await
            .map_err(|error| laravel::Error::msg(error.to_string()))?;
        assert!(response.successful());
        Ok::<Vec<u8>, laravel::Error>(response.bytes().to_vec())
    };
    let debian_release = fetch(
        "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/debian-fixture/repo/dists/trixie/InRelease",
    )
    .await?;
    let ubuntu_release = fetch(
        "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/ubuntu-fixture/repo/dists/noble/InRelease",
    )
    .await?;
    let scratch = tempfile::tempdir().unwrap();
    let debian_profile = apt::profile_for("debian").unwrap();
    let ubuntu_profile = apt::profile_for("ubuntu").unwrap();
    apt::verify_inrelease_pinned(&debian_key, &debian_release, scratch.path())
        .await
        .expect("the Debian fixture key verifies the Debian suite");
    apt::verify_inrelease_pinned(&ubuntu_key, &ubuntu_release, scratch.path())
        .await
        .expect("the Ubuntu fixture key verifies the Ubuntu suite");
    assert_eq!(
        apt::verify_inrelease_trusted(
            &ubuntu_key,
            &ubuntu_release,
            scratch.path(),
            &debian_profile.native_key_fingerprints
        )
        .await
        .unwrap_err()
        .code,
        "untrusted_key"
    );
    assert_eq!(
        apt::verify_inrelease_trusted(
            &debian_key,
            &ubuntu_release,
            scratch.path(),
            &ubuntu_profile.native_key_fingerprints
        )
        .await
        .unwrap_err()
        .code,
        "signature_invalid"
    );
    assert_eq!(
        apt::verify_inrelease_trusted(
            &debian_key,
            &debian_release,
            scratch.path(),
            &ubuntu_profile.native_key_fingerprints
        )
        .await
        .unwrap_err()
        .code,
        "untrusted_key"
    );
    Ok(())
}

#[ignore = "lab: needs network and the APT fixtures"]
#[laravel::test]
async fn debian_and_ubuntu_fixture_offers_group_into_one_desktop_app(_app: Application) -> laravel::Result<()> {
    let debian_key = std::fs::read_to_string(
        std::env::var("AIO_S13_DEBIAN_KEY").unwrap_or_else(|_| "/tmp/aio-s13/debian-branch-public.asc".to_owned()),
    )
    .expect("the Debian fixture branch key exists");
    let ubuntu_key = std::fs::read_to_string(
        std::env::var("AIO_S13_UBUNTU_KEY").unwrap_or_else(|_| "/tmp/aio-s13/ubuntu/ubuntu-public.asc".to_owned()),
    )
    .expect("the Ubuntu fixture key exists");
    add_source(apt_definition(
        "debian",
        "Debian fixture",
        DEBIAN_BASE,
        "trixie",
        debian_key,
        "fixture",
    ))
    .await;
    add_source(apt_definition(
        "ubuntu",
        "Ubuntu fixture",
        UBUNTU_BASE,
        "noble",
        ubuntu_key,
        "ubuntu-fixture",
    ))
    .await;
    let debian_source = Source::query()
        .filter(Source::profile.eq("debian"))
        .first()
        .await?
        .expect("the Debian source row exists");
    let ubuntu_source = Source::query()
        .filter(Source::profile.eq("ubuntu"))
        .first()
        .await?
        .expect("the Ubuntu source row exists");
    sync(&debian_source).await;
    sync(&ubuntu_source).await;

    let page = app::services::catalog::visible_groups(app::services::catalog::CatalogQuery {
        show_sources: Some(true),
        ..app::services::catalog::CatalogQuery::default()
    })
    .await?;
    let group = page
        .groups
        .iter()
        .find(|group| group.name == "Desk Clock" && group.source_count == 2)
        .expect("the reviewed Debian/Ubuntu pair is one group");
    assert_eq!(group.offer_count, 2);
    let offers = group.offers.as_ref().expect("expanded source rows");
    assert!(offers.iter().any(|offer| offer.source_label == "Debian fixture"));
    assert!(offers.iter().any(|offer| offer.source_label == "Ubuntu fixture"));
    assert_eq!(
        page.source_filters
            .iter()
            .filter(|source| source.profile == "debian" || source.profile == "ubuntu")
            .count(),
        2
    );
    Ok(())
}
