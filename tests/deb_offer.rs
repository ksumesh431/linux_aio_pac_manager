//! Real signed Debian source → offer → guest install through the manager.

use app::models::{Installation, Source};
use app::services::installations::{self, AppImageProvider};
use app::services::library::generate_key;
use app::services::operations::{Intent, Observation, OperationProvider, Plan};
use app::services::sources::{self, PortableOptions, SourceDefinition, VerificationInput};
use laravel::Application;

const BASE: &str = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/debian-fixture/repo/";

#[ignore = "lab: needs rootless Podman, the pinned Debian image and network"]
#[laravel::test]
async fn a_signed_debian_source_syncs_and_installs_an_exact_offer(_app: Application) -> laravel::Result<()> {
    let key = std::fs::read_to_string(
        std::env::var("AIO_S13_DEBIAN_KEY").unwrap_or_else(|_| "/tmp/aio-s13/debian-branch-public.asc".to_owned()),
    )
    .expect("the Debian fixture branch public key exists");
    let definition = SourceDefinition {
        kind: "apt".to_owned(),
        profile: "debian".to_owned(),
        label: "Debian fixture".to_owned(),
        enabled: true,
        base_url: BASE.to_owned(),
        verification: VerificationInput {
            scheme: "pinned".to_owned(),
            key_id: "fixture".to_owned(),
            public_key: key,
        },
        options: PortableOptions {
            index_path: String::new(),
            suite: "trixie".to_owned(),
            components: vec!["main".to_owned()],
            architectures: vec!["amd64".to_owned()],
            release: String::new(),
            repo_id: String::new(),
            repodata: String::new(),
        },
    };
    let add = Intent {
        mode: Some("add".to_owned()),
        source_definition: Some(definition),
        ..Intent::default()
    };
    let change = sources::plan_change(&add).await.expect("the APT source plan builds");
    sources::apply_change(&change)
        .await
        .expect("the APT source verifies and saves");
    let source = Source::query().first().await?.expect("the source row exists");
    assert_eq!(source.kind, "apt");
    let normalized = sources::normalize(&sources::definition_from_row(&source)).unwrap();
    assert_eq!(normalized.trust, "signed_suite");
    assert_eq!(normalized.scheme, "pinned");

    let sync_intent = Intent {
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    };
    let sync = app::services::catalog::plan_sync(&sync_intent)
        .await
        .expect("the APT sync plan builds");
    app::services::catalog::apply_sync(&sync)
        .await
        .expect("the signed offers publish");
    let offers = app::services::catalog::visible_offers(1, 200).await?;
    let offer = offers
        .iter()
        .find(|offer| offer.provider == "apt" && offer.name == "desk-clock")
        .expect("the fixture offer is visible");
    assert_eq!(offer.version, "1:1.2.3-1");
    assert_eq!(offer.arch, "amd64");

    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let prepare_intent = Intent {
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
    let prepared = app::services::catalog::prepare_offer(&paths, &operation, &prepare_intent)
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
        target: Some(format!(
            "debian:trixie:amd64@sha256:{}",
            app::services::packages::apt::profile_digest()
        )),
        ..Intent::default()
    };
    let plan = match installations::plan_deb_install(&paths, &operation, &intent)
        .await
        .expect("the signed offer plan builds")
    {
        installations::DebPlanOutcome::Ready(plan) => *plan,
        installations::DebPlanOutcome::Choice { .. } => panic!("the source target was bound"),
    };
    assert_eq!(plan.trust, "signed_suite");
    assert_eq!(plan.source_key.as_deref(), Some(source.public_key.as_str()));
    assert_eq!(plan.resolved, vec!["desk-clock"]);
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
    let provider = AppImageProvider::new(data.path(), applications.path());
    assert_eq!(
        provider.apply(&install_plan).await.expect("the signed offer installs"),
        Observation::Exact
    );
    assert_eq!(provider.observe(&install_plan).await, Observation::Exact);
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the installation row exists");
    assert_eq!(installation.source_key.as_deref(), Some(source.public_key.as_str()));
    assert_eq!(installation.version, "1:1.2.3-1");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["origin"]["kind"], "source");
    assert_eq!(receipt["identity"]["channel"], "debian:trixie:amd64");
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
        provider.apply(&removal).await.expect("the removal applies"),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    let leftovers = std::process::Command::new("podman")
        .args([
            "ps",
            "-a",
            "--filter",
            "label=io.aiopac.manager=aio-pac-manager",
            "--format",
            "{{.Names}}",
        ])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&leftovers.stdout).trim(), "");
    Ok(())
}
