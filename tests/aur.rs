//! AUR recipe inspection, manual review, disposable build and install labs.
//!
//! The real-fixture tests are ignored in normal runs; they need the AUR fixture
//! from `tests/fixtures/aur/build-fixture.sh`, the Arch test image and the
//! pinned disposable Arch builder image.

use std::path::PathBuf;

use app::services::packages::aur;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/aio-s16/out/{name}"))
}

const AUR_BASE: &str = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/aur-fixture-v3/";

#[ignore = "lab: needs the AUR fixture"]
#[test]
fn a_recipe_snapshot_is_read_without_executing_anything() {
    let bytes = std::fs::read(fixture("snapshots/desk-clock-aur-1.0-1.tar.gz")).expect("the snapshot exists");
    let recipe = aur::inspect_snapshot(&bytes, None).expect("the recipe parses");
    assert_eq!(recipe.pkgbase, "desk-clock-aur");
    assert_eq!(recipe.version, "1.0-1");
    assert_eq!(recipe.outputs, vec!["desk-clock-aur", "desk-clock-aur-extra"]);
    assert!(recipe.depends.iter().any(|depend| depend == "zenity"));
    assert!(recipe.sources.is_empty());
    assert!(recipe.files.iter().any(|file| file.path == "PKGBUILD"));
    assert!(
        recipe
            .files
            .iter()
            .any(|file| file.path == ".SRCINFO" && file.text.is_some())
    );
    assert_eq!(recipe.graph_digest.len(), 64);

    let bad_source = std::fs::read(fixture("snapshots/desk-clock-aur-bad-source-1.0-1.tar.gz")).unwrap();
    assert_eq!(
        aur::inspect_snapshot(&bad_source, None).unwrap_err().code,
        "unsupported_source"
    );
    let extra = std::fs::read(fixture("snapshots/desk-clock-aur-extra-input-1.0-1.tar.gz")).unwrap();
    assert_eq!(
        aur::inspect_snapshot(&extra, None).unwrap_err().code,
        "unreviewed_input"
    );
}

fn aur_definition() -> app::services::sources::SourceDefinition {
    use app::services::sources::{PortableOptions, SourceDefinition, VerificationInput};
    SourceDefinition {
        kind: "aur".to_owned(),
        profile: "arch".to_owned(),
        label: "AUR fixture".to_owned(),
        enabled: true,
        base_url: AUR_BASE.to_owned(),
        verification: VerificationInput {
            scheme: "recipe".to_owned(),
            key_id: String::new(),
            public_key: String::new(),
        },
        options: PortableOptions {
            index_path: "index.json".to_owned(),
            suite: String::new(),
            components: Vec::new(),
            architectures: Vec::new(),
            release: "snapshots".to_owned(),
            repo_id: String::new(),
            repodata: String::new(),
        },
    }
}

async fn add_aur_source() -> app::models::Source {
    use app::services::operations::Intent;
    use app::services::sources;
    let change = sources::plan_change(&Intent {
        mode: Some("add".to_owned()),
        source_definition: Some(aur_definition()),
        ..Intent::default()
    })
    .await
    .expect("the AUR source plan builds");
    let source_key = change.source_key.clone().expect("the source key exists");
    sources::apply_change(&change)
        .await
        .expect("the AUR metadata verifies and saves");
    app::models::Source::query()
        .filter(app::models::Source::public_key.eq(&source_key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn sync_recipes(source: &app::models::Source) -> Vec<app::services::catalog::RecipeRow> {
    use app::services::operations::Intent;
    let sync = app::services::catalog::plan_sync(&Intent {
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    })
    .await
    .expect("the AUR sync plan builds");
    app::services::catalog::apply_sync(&sync)
        .await
        .expect("the AUR recipes publish");
    app::services::catalog::visible_recipes(1, 100).await.unwrap()
}

fn recipe_intent(
    source: &app::models::Source,
    recipe: &app::services::catalog::RecipeRow,
    choice: Option<&str>,
) -> app::services::operations::Intent {
    app::services::operations::Intent {
        marker: "recipe".to_owned(),
        mode: Some("exact".to_owned()),
        source_key: Some(source.public_key.clone()),
        source_revision: Some(source.revision),
        recipe_key: Some(recipe.recipe_key.clone()),
        generation: Some(recipe.generation.clone()),
        choice: choice.map(str::to_owned),
        installation_key: Some(app::services::library::generate_key()),
        ..app::services::operations::Intent::default()
    }
}

#[ignore = "lab: needs rootless Podman, the Arch images, network and the AUR fixture"]
#[laravel::test]
async fn aur_metadata_sync_publishes_recipes_and_never_builds(_app: laravel::Application) -> laravel::Result<()> {
    use app::services::installations;
    let source = add_aur_source().await;
    let recipes = sync_recipes(&source).await;
    let recipe = recipes
        .iter()
        .find(|recipe| recipe.pkgbase == "desk-clock-aur")
        .expect("the F05 recipe is visible");
    assert_eq!(recipe.outputs, vec!["desk-clock-aur", "desk-clock-aur-extra"]);
    assert_eq!(recipe.version, "1.0-1");
    assert_eq!(recipe.maintainer, "fixture");
    let offers = app::services::catalog::visible_offers(1, 100).await?;
    assert!(
        !offers.iter().any(|offer| offer.provider == "aur"),
        "AUR leaked into binary offers"
    );

    let data = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let intent = recipe_intent(&source, recipe, None);
    let plan = installations::plan_recipe_install(&paths, &app::services::library::generate_key(), &intent)
        .await
        .expect("the recipe plan builds without a build");
    assert_eq!(plan.pkgbase, "desk-clock-aur");
    assert_eq!(plan.outputs, vec!["desk-clock-aur", "desk-clock-aur-extra"]);
    assert!(plan.selected_output.is_none(), "split output was auto-selected");
    assert_eq!(plan.memory_limit_mb, 512);
    assert_eq!(plan.cpus, 1);
    let builders = std::process::Command::new("podman")
        .args([
            "ps",
            "-a",
            "--filter",
            "label=io.aiopac.role=builder",
            "--format",
            "{{.Names}}",
        ])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&builders.stdout).trim().is_empty(),
        "metadata sync built a recipe"
    );
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Arch images, network and the AUR fixture"]
#[laravel::test]
async fn a_reviewed_aur_recipe_builds_installs_launches_and_removes(_app: laravel::Application) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations::{self, AppImageProvider};
    use app::services::launch::{self, LaunchRecord};
    use app::services::library::generate_key;
    use app::services::operations::{Observation, OperationProvider};

    let source = add_aur_source().await;
    let recipes = sync_recipes(&source).await;
    let recipe = recipes
        .iter()
        .find(|recipe| recipe.pkgbase == "desk-clock-aur")
        .expect("the F05 recipe is visible")
        .clone();
    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let intent = recipe_intent(&source, &recipe, Some("desk-clock-aur"));
    let plan = installations::plan_recipe_install(&paths, &generate_key(), &intent)
        .await
        .expect("the recipe plan builds");
    assert_eq!(plan.selected_output.as_deref(), Some("desk-clock-aur"));
    assert_eq!(plan.graph_digest.len(), 64);
    assert_eq!(plan.snapshot_sha256.len(), 64);
    let local_bytes = std::fs::read(fixture("snapshots/desk-clock-aur-1.0-1.tar.gz")).unwrap();
    let local = aur::inspect_snapshot(&local_bytes, None).unwrap();
    assert_eq!(
        local.graph_digest, plan.graph_digest,
        "catalog and native snapshot reviews disagree"
    );
    installations::apply_recipe_install(&paths, &plan)
        .await
        .expect("the acknowledged recipe builds and installs");
    let installation = Installation::query()
        .filter(Installation::public_key.eq(&plan.installation_key))
        .first()
        .await?
        .expect("the AUR installation exists");
    assert_eq!(installation.version, "1.0-1");
    let receipt: serde_json::Value = serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    assert_eq!(receipt["origin"]["kind"], "recipe");
    assert_eq!(receipt["locator"]["recipeDigest"], plan.graph_digest);
    assert_eq!(
        receipt["locator"]["packageIdentity"],
        "pacman:desk-clock-aur-1.0-1-x86_64"
    );
    let origin: serde_json::Value = serde_json::from_str(&installation.origin_json).unwrap();
    assert_eq!(origin["kind"], "recipe");
    assert!(origin["recipe"]["buildSecondsMillis"].as_u64().unwrap() > 0);
    assert!(origin["recipe"]["peakMemoryBytes"].as_u64().unwrap_or(0) > 0);
    let image_id = receipt["locator"]["imageId"].as_str().unwrap().to_owned();
    let observed = app::services::packages::pacman::observe_image(&image_id, "desk-clock-aur")
        .await
        .unwrap();
    assert_eq!(observed.version, "1.0");
    assert!(observed.files.contains(&"/usr/bin/desk-clock-aur".to_owned()));
    let builders = std::process::Command::new("podman")
        .args([
            "ps",
            "-a",
            "--filter",
            "label=io.aiopac.role=builder",
            "--format",
            "{{.Names}}",
        ])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&builders.stdout).trim().is_empty(),
        "builder was not removed"
    );

    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some() {
        let mut launched = launch::launch_with(
            &paths,
            applications.path(),
            &LaunchRecord::from(installation.clone()),
            true,
        )
        .expect("the AUR-built entry launches");
        std::thread::sleep(std::time::Duration::from_secs(4));
        assert!(
            launched.child.try_wait().unwrap().is_none(),
            "the AUR-built entry exited"
        );
        let _ = launched.child.kill();
        let _ = launched.child.wait();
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

    let remove = installations::plan_remove(
        &paths,
        applications.path(),
        &plan.installation_key,
        &generate_key(),
        installation.revision,
        "remove",
    )
    .await
    .expect("the AUR removal plan builds");
    let provider = AppImageProvider::new(data.path(), applications.path());
    let remove_operation = remove.operation_key.clone();
    assert_eq!(
        provider
            .apply(&app::services::operations::Plan {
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
            })
            .await
            .unwrap(),
        Observation::Absent
    );
    assert!(!app::services::packages::guest::image_exists(&image_id).await);
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Arch images, network and the AUR fixture"]
#[laravel::test]
async fn aur_negative_cases_reject_changed_bytes_extra_inputs_cycles_and_failed_builds(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::models::Installation;
    use app::services::installations;
    use app::services::library::generate_key;
    use laravel::model::create;

    let source = add_aur_source().await;
    let recipes = sync_recipes(&source).await;
    let data = tempfile::tempdir().unwrap();
    let paths = installations::paths_for(data.path());
    let cases = [
        ("desk-clock-aur-changed", "snapshot_changed"),
        ("desk-clock-aur-extra-input", "unreviewed_input"),
        ("desk-clock-aur-bad-source", "unsupported_source"),
        ("desk-clock-aur-cycle-a", "dependency_cycle"),
    ];
    for (name, code) in cases {
        let recipe = recipes
            .iter()
            .find(|recipe| recipe.pkgbase == name)
            .expect("the negative recipe is visible");
        let failure =
            installations::plan_recipe_install(&paths, &generate_key(), &recipe_intent(&source, recipe, None))
                .await
                .expect_err("the negative recipe is rejected");
        assert_eq!(failure.code, code, "{name}");
    }

    let fail = recipes
        .iter()
        .find(|recipe| recipe.pkgbase == "desk-clock-aur-fail")
        .expect("the failed-build recipe is visible");
    let plan = installations::plan_recipe_install(&paths, &generate_key(), &recipe_intent(&source, fail, None))
        .await
        .expect("the failed-build recipe plans");
    match installations::apply_recipe_install(&paths, &plan).await {
        Err(app::services::operations::Failure::Known(code)) => assert_eq!(code, "build_failed"),
        _ => panic!("a failing AUR build was reported as success"),
    }
    let builders = std::process::Command::new("podman")
        .args([
            "ps",
            "-a",
            "--filter",
            "label=io.aiopac.role=builder",
            "--format",
            "{{.Names}}",
        ])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&builders.stdout).trim().is_empty(),
        "failed builder was not removed"
    );

    // A recipe output that collides with an existing pacman installation slot.
    let slot_public = generate_key();
    let slot_ownership = generate_key();
    let slot_app = generate_key();
    let slot_operation = generate_key();
    create!(Installation {
        public_key: slot_public,
        ownership_key: slot_ownership,
        app_key: slot_app,
        provider: "guest".to_owned(),
        profile: "arch-rolling-pacman-test".to_owned(),
        native_id: "desk-clock".to_owned(),
        version: "9.9-1".to_owned(),
        arch: "x86_64".to_owned(),
        channel: "arch:rolling:x86_64".to_owned(),
        display_name: "Slot fixture".to_owned(),
        state: "installed".to_owned(),
        revision: 1,
        source_key: None,
        source_revision: None,
        origin_json: "{}".to_owned(),
        artifact_pin: String::new(),
        created_by_operation_key: slot_operation,
        locator_json: None,
        receipt_json: None,
        receipt_digest: None,
        installed_at: None,
        removed_at: None,
        last_observed_at: None,
        problem_code: None,
    })
    .await?;
    let snapshot = std::fs::read(fixture("snapshots/desk-clock-aur-slot-1.0-1.tar.gz")).unwrap();
    let intake = generate_key();
    let directory = paths.staging_root(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("input"), &snapshot).unwrap();
    let slot_intent = app::services::operations::Intent {
        marker: "recipe".to_owned(),
        provider: Some("aur".to_owned()),
        intake_key: Some(intake),
        source_sha256: Some(app::services::library::sha256_hex(&snapshot)),
        installation_key: Some(generate_key()),
        ..app::services::operations::Intent::default()
    };
    let failure = installations::plan_recipe_install(&paths, &generate_key(), &slot_intent)
        .await
        .expect_err("a recipe that collides with a pacman slot is rejected");
    assert_eq!(failure.code, "slot_in_use");

    // A staged snapshot that changes after review must be discarded.
    let original = std::fs::read(fixture("snapshots/desk-clock-aur-1.0-1.tar.gz")).unwrap();
    let intake = generate_key();
    let directory = paths.staging_root(&intake);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("input"), &original).unwrap();
    let intent = app::services::operations::Intent {
        marker: "recipe".to_owned(),
        provider: Some("aur".to_owned()),
        intake_key: Some(intake.clone()),
        source_sha256: Some(app::services::library::sha256_hex(&original)),
        choice: Some("desk-clock-aur".to_owned()),
        installation_key: Some(generate_key()),
        ..app::services::operations::Intent::default()
    };
    let plan = installations::plan_recipe_install(&paths, &generate_key(), &intent)
        .await
        .expect("the dropped recipe plans");
    let changed = std::fs::read(fixture("snapshots/desk-clock-aur-slow-1.0-1.tar.gz")).unwrap();
    std::fs::write(directory.join("input"), &changed).unwrap();
    match installations::apply_recipe_install(&paths, &plan).await {
        Err(app::services::operations::Failure::Known(code)) => assert_eq!(code, "recipe_changed"),
        _ => panic!("changed AUR bytes were not rejected"),
    }
    Ok(())
}

#[ignore = "lab: needs rootless Podman and the pinned Arch builder image"]
#[laravel::test]
async fn the_builder_is_disposable_unprivileged_and_has_no_desktop_or_engine_access(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::services::packages::guest;
    let image = aur::verify_builder().await.expect("the pinned builder exists");
    let scratch = tempfile::tempdir().unwrap();
    let name = guest::create_builder(
        guest::arch_profile(),
        &image.id,
        &app::services::library::generate_key(),
        &app::services::library::generate_key(),
        scratch.path(),
    )
    .await
    .expect("the builder container is created");
    let output = std::process::Command::new("podman")
        .args(["inspect", &name])
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let config = &value[0];
    assert_eq!(config["Config"]["User"], "1000:1000");
    assert_eq!(config["HostConfig"]["NetworkMode"], "none");
    assert_eq!(config["HostConfig"]["Memory"], 512 * 1024 * 1024);
    assert_eq!(config["HostConfig"]["NanoCpus"], 1_000_000_000);
    assert_eq!(config["HostConfig"]["PidsLimit"], 128);
    assert_eq!(config["HostConfig"]["ReadonlyRootfs"], true);
    assert!(config["HostConfig"]["CapAdd"].as_array().unwrap().is_empty());
    let env = config["Config"]["Env"].as_array().unwrap();
    assert!(!env.iter().any(|value| {
        let value = value.as_str().unwrap_or_default();
        value.starts_with("DISPLAY=") || value.starts_with("WAYLAND_DISPLAY=") || value.starts_with("XAUTHORITY=")
    }));
    let mounts = config["Mounts"].as_array().unwrap();
    assert!(!mounts.iter().any(|mount| {
        let destination = mount["Destination"].as_str().unwrap_or_default();
        destination.contains("/run/user") || destination.contains("podman.sock") || destination == "/home/aio"
    }));
    guest::remove_container(&name).await.unwrap();
    Ok(())
}

#[ignore = "lab: needs rootless Podman, the Arch images, network and the AUR fixture"]
#[laravel::test]
async fn cancelling_a_recipe_before_execution_never_builds(_app: laravel::Application) -> laravel::Result<()> {
    use app::services::installations::{self, AppImageProvider};
    use app::services::library::generate_key;
    use app::services::operations;

    let source = add_aur_source().await;
    let recipes = sync_recipes(&source).await;
    let recipe = recipes
        .iter()
        .find(|recipe| recipe.pkgbase == "desk-clock-aur")
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let applications = tempfile::tempdir().unwrap();
    let provider = AppImageProvider::new(data.path(), applications.path());
    let request_key = generate_key();
    let intent = recipe_intent(&source, recipe, Some("desk-clock-aur"));
    let operation = operations::submit(&request_key, operations::KIND_INSTALL, "desk-clock-aur", intent)
        .await
        .expect("the recipe operation is queued");
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = app::models::Operation::query()
        .filter(app::models::Operation::public_key.eq(&operation.public_key))
        .first()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(planned.state, "awaiting_review");
    let plan: operations::Plan = serde_json::from_str(planned.plan_json.as_deref().unwrap()).unwrap();
    assert!(
        plan.required_acknowledgements
            .iter()
            .any(|ack| ack == "reviewed_recipe")
    );
    let builders = std::process::Command::new("podman")
        .args([
            "ps",
            "-a",
            "--filter",
            "label=io.aiopac.role=builder",
            "--format",
            "{{.Names}}",
        ])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&builders.stdout).trim().is_empty(),
        "review built a recipe"
    );
    operations::cancel(&operation.public_key, planned.revision, None)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let cancelled = app::models::Operation::query()
        .filter(app::models::Operation::public_key.eq(&operation.public_key))
        .first()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cancelled.state, "cancelled");
    let _ = installations::paths_for(data.path());
    Ok(())
}

#[ignore = "lab: needs rootless Podman and the Arch images"]
#[laravel::test]
async fn interrupting_a_recipe_build_removes_the_builder_and_publishes_nothing(
    _app: laravel::Application,
) -> laravel::Result<()> {
    use app::services::packages::guest;
    let bytes = std::fs::read(fixture("snapshots/desk-clock-aur-slow-1.0-1.tar.gz")).unwrap();
    let recipe = aur::inspect_snapshot(&bytes, None).expect("the slow recipe parses");
    let scratch = tempfile::tempdir().unwrap();
    for (path, body) in recipe.raw_files.iter() {
        let target = scratch.path().join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(target, body).unwrap();
    }
    let operation_key = app::services::library::generate_key();
    let installation_key = app::services::library::generate_key();
    let profile = guest::arch_profile();
    let scratch_path = scratch.path().to_path_buf();
    let task = tokio::spawn(async move {
        aur::build_recipe(
            profile,
            &operation_key,
            &installation_key,
            &scratch_path,
            &recipe,
            "desk-clock-aur-slow",
        )
        .await
    });
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let builders = std::process::Command::new("podman")
        .args([
            "ps",
            "-a",
            "--filter",
            "label=io.aiopac.role=builder",
            "--format",
            "{{.Names}}",
        ])
        .output()
        .unwrap();
    let names: Vec<String> = String::from_utf8_lossy(&builders.stdout)
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(!names.is_empty(), "the builder did not start");
    for name in &names {
        let _ = std::process::Command::new("podman").args(["rm", "-f", name]).output();
    }
    let result = task.await.unwrap();
    assert!(result.is_err(), "an interrupted build was reported as success");
    let remaining = std::process::Command::new("podman")
        .args([
            "ps",
            "-a",
            "--filter",
            "label=io.aiopac.role=builder",
            "--format",
            "{{.Names}}",
        ])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&remaining.stdout).trim().is_empty());
    Ok(())
}
