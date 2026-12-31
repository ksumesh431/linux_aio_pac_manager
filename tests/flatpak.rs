#![cfg(feature = "flatpak")]

use app::models::Installation;
use app::services::flatpak_offers::{FlatpakOffersState, FlatpakSource};
use app::services::installations::AppImageProvider;
use app::services::library::generate_key;
use app::services::operations::{self, Intent, KIND_CHECK, KIND_INSTALL, KIND_REMOVE};
use app::services::packages::flatpak;
use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;
use tempfile::tempdir;

const REFERENCE: &str = "app/org.example.Clock/x86_64/master";
static LAB: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn fixture_repo() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("AIO_S10_REPO").unwrap_or_else(|_| "/tmp/aio-s10/fixture/repo".to_owned()))
}

fn fixture_key() -> String {
    use base64::Engine as _;
    let path = std::env::var("AIO_S10_GPG_KEY").unwrap_or_else(|_| "/tmp/aio-s10/fixture/public.asc".to_owned());
    base64::engine::general_purpose::STANDARD.encode(std::fs::read(path).unwrap())
}

fn gpg_home() -> String {
    std::env::var("AIO_S10_GNUPGHOME").unwrap_or_else(|_| "/tmp/aio-s10/fixture/gnupg".to_owned())
}

fn key_id() -> String {
    std::env::var("AIO_S10_KEY_ID").unwrap_or_else(|_| "DC7109D4F9279F735774EFF96FF5F3F8718C931D".to_owned())
}

fn run(command: &str, args: &[&str]) {
    let status = std::process::Command::new(command).args(args).status().unwrap();
    assert!(status.success(), "{command} {args:?} failed");
}

fn copy_tree(source: &std::path::Path, target: &std::path::Path) {
    let status = std::process::Command::new("cp")
        .args(["-a", &source.to_string_lossy(), &target.to_string_lossy()])
        .status()
        .unwrap();
    assert!(status.success());
}

const RUNTIME: &str = "runtime/org.example.Platform/x86_64/master";
const GTK_REFERENCE: &str = "app/org.example.GtkClock/x86_64/master";
const GTK_RUNTIME: &str = "runtime/org.example.GtkPlatform/x86_64/master";
const PHRASES: &str = "app/org.example.Phrases/x86_64/master";
const PHRASES_LOCALE: &str = "runtime/org.example.Phrases.Locale/x86_64/master";
const BETA_REFERENCE: &str = "app/org.example.Clock/x86_64/beta";

fn intent() -> Intent {
    Intent {
        marker: "flatpak".to_owned(),
        mode: Some("remote".to_owned()),
        flatpak_remote: Some("fixture".to_owned()),
        flatpak_ref: Some(REFERENCE.to_owned()),
        installation_key: Some(generate_key()),
        ..Intent::default()
    }
}

async fn find(key: &str) -> app::models::Operation {
    app::models::Operation::query()
        .filter(app::models::Operation::public_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

#[test]
fn flatpak_key_files_are_bounded_and_typed() {
    let repo =
        flatpak::parse_flatpakrepo(b"[Flatpak Repo]\nTitle=Fixture\nUrl=https://example.com/repo/\nGPGKey=ZmFrZQ==\n")
            .unwrap();
    assert_eq!(repo.url, "https://example.com/repo/");
    assert_eq!(repo.gpg_key.as_deref(), Some("ZmFrZQ=="));
    assert!(flatpak::parse_flatpakrepo(b"[Flatpak Repo]\nUrl=http://example.com/\n").is_err());
    assert!(flatpak::parse_flatpakrepo(b"[Flatpak Repo]\nGPGKey=ZmFrZQ==\n").is_err());

    let reference = flatpak::parse_flatpakref(
        b"[Flatpak Ref]\nName=org.example.Clock\nBranch=beta\nUrl=https://example.com/repo/\nGPGKey=ZmFrZQ==\n",
    )
    .unwrap();
    assert_eq!(reference.branch, "beta");
    assert_eq!(reference.gpg_key.as_deref(), Some("ZmFrZQ=="));
}

#[ignore = "lab fixture: needs the signed Flatpak repository and isolated XDG roots"]
#[laravel::test]
async fn unreadable_flatpak_folders_never_look_like_a_removed_app(_app: Application) -> laravel::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let _guard = LAB.lock().await;
    run(
        "flatpak",
        &[
            "--user",
            "install",
            "--noninteractive",
            "--or-update",
            "fixture",
            REFERENCE,
        ],
    );
    let root = std::path::PathBuf::from(std::env::var("XDG_DATA_HOME").unwrap()).join("flatpak");
    for folder in ["", "app", "app/org.example.Clock"] {
        let folder = root.join(folder);
        let before = std::fs::metadata(&folder).unwrap().permissions();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o000)).unwrap();
        let found = flatpak::observe(REFERENCE);
        std::fs::set_permissions(&folder, before).unwrap();
        assert_eq!(
            found.err().map(|error| error.code),
            Some("provider_unavailable"),
            "{}",
            folder.display()
        );
    }
    flatpak::remove(REFERENCE).unwrap();
    assert!(flatpak::observe(REFERENCE).unwrap().is_none());
    Ok(())
}

/// Whether Flatpak still stores a version on disk.
fn stored(commit: &str) -> bool {
    std::path::PathBuf::from(std::env::var("XDG_DATA_HOME").unwrap())
        .join("flatpak/repo/objects")
        .join(&commit[..2])
        .join(format!("{}.commit", &commit[2..]))
        .exists()
}

#[ignore = "lab fixture: needs the signed Flatpak repository and isolated XDG roots"]
#[laravel::test]
async fn removing_an_app_also_removes_its_translations(_app: Application) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let flatpak_user = |args: &[&str]| run("flatpak", &[&["--user"], args].concat());
    flatpak_user(&["install", "--noninteractive", "--or-update", "fixture", PHRASES]);
    flatpak_user(&["install", "--noninteractive", "--or-update", "fixture", REFERENCE]);
    assert!(flatpak::observe_any(PHRASES_LOCALE).unwrap().is_some());
    let commit = flatpak::observe(PHRASES).unwrap().unwrap().commit;
    assert!(stored(&commit));

    flatpak::remove(PHRASES).unwrap();

    assert!(!stored(&commit), "a removed app frees its files");
    assert!(flatpak::observe(PHRASES).unwrap().is_none());
    assert!(flatpak::observe_any(PHRASES_LOCALE).unwrap().is_none());
    assert!(flatpak::observe_any(RUNTIME).unwrap().is_some(), "the runtime stays");
    assert!(flatpak::observe(REFERENCE).unwrap().is_some(), "other apps stay");
    flatpak::remove(REFERENCE).unwrap();
    Ok(())
}

#[ignore = "lab fixture: needs the signed /tmp/aio-s10 user remote and isolated XDG roots"]
#[laravel::test]
async fn a_flatpak_user_ref_completes_plan_apply_check_launch_and_exact_removal(
    _app: Application,
) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);

    if flatpak::observe(REFERENCE).unwrap().is_some() {
        flatpak::remove(REFERENCE).unwrap();
    }
    assert!(
        flatpak::observe_any(RUNTIME).unwrap().is_some(),
        "fixture runtime is required"
    );

    let operation = operations::submit(&generate_key(), KIND_INSTALL, "Clock", intent())
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    assert_eq!(
        planned.state,
        operations::STATE_AWAITING_REVIEW,
        "code={:?} detail={:?}",
        planned.error_code,
        planned.error_detail_json
    );
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let installed = find(&operation.public_key).await;
    assert_eq!(
        installed.state,
        operations::STATE_SUCCEEDED,
        "code={:?} detail={:?}",
        installed.error_code,
        installed.error_detail_json
    );
    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(installation.provider, "flatpak");
    assert_eq!(installation.profile, "flatpak-user");
    let receipt: app::services::library::Receipt =
        serde_json::from_str(installation.receipt_json.as_deref().unwrap()).unwrap();
    receipt.validate().unwrap();
    assert_eq!(
        app::services::library::receipt_digest(&receipt).unwrap(),
        installation.receipt_digest.clone().unwrap()
    );
    let app::services::library::Locator::Flatpak {
        scope,
        reference,
        commit,
        origin,
    } = &receipt.locator
    else {
        panic!("expected a Flatpak locator");
    };
    assert_eq!(scope, "user");
    assert_eq!(reference, REFERENCE);
    assert_eq!(origin, "fixture");
    assert!(!commit.is_empty());
    assert!(flatpak::observe(REFERENCE).unwrap().is_some());

    let record = app::services::launch::LaunchRecord::from(installation.clone());
    let status = app::services::launch::launch_record(&provider.paths, &applications, &record)
        .unwrap()
        .wait()
        .unwrap();
    assert!(status.success());

    let check = operations::submit(
        &generate_key(),
        KIND_CHECK,
        "Clock",
        Intent {
            marker: "check".to_owned(),
            installation_key: Some(installation.public_key.clone()),
            expected_revision: Some(installation.revision),
            mode: Some("check".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let checked = find(&check.public_key).await;
    assert_eq!(checked.state, operations::STATE_AWAITING_REVIEW);
    let digest = checked.plan_digest.clone().unwrap();
    operations::confirm(&check.public_key, checked.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&check.public_key).await.state, operations::STATE_SUCCEEDED);

    let current = Installation::query().first().await?.unwrap();
    let removal = operations::submit(
        &generate_key(),
        KIND_REMOVE,
        "Clock",
        Intent {
            marker: "remove".to_owned(),
            installation_key: Some(current.public_key.clone()),
            expected_revision: Some(current.revision),
            mode: Some("remove".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned_removal = find(&removal.public_key).await;
    assert_eq!(planned_removal.state, operations::STATE_AWAITING_REVIEW);
    let digest = planned_removal.plan_digest.clone().unwrap();
    operations::confirm(&removal.public_key, planned_removal.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let removed = find(&removal.public_key).await;
    assert_eq!(
        removed.state,
        operations::STATE_SUCCEEDED,
        "code={:?} detail={:?}",
        removed.error_code,
        removed.error_detail_json
    );
    assert!(flatpak::observe(REFERENCE).unwrap().is_none());
    assert!(
        flatpak::observe_any(RUNTIME).unwrap().is_some(),
        "the shared runtime is preserved"
    );
    Ok(())
}

#[ignore = "lab fixture: needs the signed /tmp/aio-s10 repository and isolated XDG roots"]
#[laravel::test]
async fn a_signed_repo_source_adds_an_unmanaged_user_remote_and_lists_typed_offers(
    _app: Application,
) -> laravel::Result<()> {
    use base64::Engine as _;

    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let url = std::env::var("AIO_S10_REPO_URL").unwrap_or_else(|_| "file:///tmp/aio-s10/fixture/repo".to_owned());
    let key = std::fs::read(
        std::env::var("AIO_S10_GPG_KEY").unwrap_or_else(|_| "/tmp/aio-s10/fixture/public.asc".to_owned()),
    )
    .unwrap();
    let key = base64::engine::general_purpose::STANDARD.encode(key);
    let url = format!("{}/", url.trim_end_matches('/'));
    let remote = flatpak::remote_name_for_url(&url);
    let _ = flatpak::remove_remote(&remote);

    let definition = app::services::sources::flatpak_definition_from_repo(
        &flatpak::FlatpakRepoFile {
            url: url.clone(),
            gpg_key: Some(key),
            title: Some("Fixture".to_owned()),
            comment: None,
            default_branch: None,
            runtime_repo: None,
        },
        None,
    );
    let operation = operations::submit(
        &generate_key(),
        operations::KIND_SOURCE_CHANGE,
        "Fixture",
        Intent {
            marker: "source".to_owned(),
            mode: Some("add".to_owned()),
            source_key: Some(generate_key()),
            source_definition: Some(definition),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    assert_eq!(
        planned.state,
        operations::STATE_AWAITING_REVIEW,
        "code={:?} detail={:?}",
        planned.error_code,
        planned.error_detail_json
    );
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let applied = find(&operation.public_key).await;
    assert_eq!(
        applied.state,
        operations::STATE_SUCCEEDED,
        "code={:?} detail={:?}",
        applied.error_code,
        applied.error_detail_json
    );
    assert!(flatpak::find_remote(&remote).unwrap().is_some());
    let offers = flatpak::remote_offers(&remote).unwrap();
    assert!(offers.iter().any(|offer| offer.reference == REFERENCE));
    assert!(offers.iter().all(|offer| offer.reference.starts_with("app/")));

    let _ = flatpak::remove_remote(&remote);
    Ok(())
}

#[ignore = "lab fixture: needs /tmp/aio-s10/fixture/clock.flatpak and isolated XDG roots"]
#[laravel::test]
async fn a_reviewed_local_bundle_installs_and_removes_only_its_user_ref(_app: Application) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let bundle = std::env::var("AIO_S10_BUNDLE").unwrap_or_else(|_| "/tmp/aio-s10/fixture/clock.flatpak".to_owned());
    if flatpak::observe(REFERENCE).unwrap().is_some() {
        flatpak::remove(REFERENCE).unwrap();
    }
    let runtime = flatpak::observe_any(RUNTIME).unwrap();
    assert!(runtime.is_some(), "fixture runtime is required");
    let runtime = runtime.unwrap();

    let registry = app::services::intake::IntakeRegistry::default();
    let batch = app::services::intake::accept_paths(&registry, &data, vec![bundle.into()])
        .await
        .unwrap();
    let item = batch.items.into_iter().next().unwrap();
    assert_eq!(item.family, "flatpak");
    let operation = operations::submit(
        &generate_key(),
        KIND_INSTALL,
        "Clock bundle",
        Intent {
            marker: "bundle".to_owned(),
            mode: Some("bundle".to_owned()),
            provider: Some("flatpak".to_owned()),
            intake_key: Some(item.intake_key),
            source_name: Some(item.safe_name),
            installation_key: Some(generate_key()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    assert_eq!(
        planned.state,
        operations::STATE_AWAITING_REVIEW,
        "code={:?} detail={:?}",
        planned.error_code,
        planned.error_detail_json
    );
    let plan: serde_json::Value = serde_json::from_str(planned.plan_json.as_deref().unwrap()).unwrap();
    assert_eq!(plan["flatpak"]["bundle"], true);
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let installed = find(&operation.public_key).await;
    assert_eq!(
        installed.state,
        operations::STATE_SUCCEEDED,
        "code={:?} detail={:?}",
        installed.error_code,
        installed.error_detail_json
    );
    assert!(flatpak::observe(REFERENCE).unwrap().is_some());
    let current = Installation::query().first().await?.unwrap();
    let removal = operations::submit(
        &generate_key(),
        KIND_REMOVE,
        "Clock",
        Intent {
            marker: "remove".to_owned(),
            installation_key: Some(current.public_key.clone()),
            expected_revision: Some(current.revision),
            mode: Some("remove".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&removal.public_key).await;
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&removal.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&removal.public_key).await.state, operations::STATE_SUCCEEDED);
    assert!(flatpak::observe(REFERENCE).unwrap().is_none());
    assert_eq!(flatpak::observe_any(RUNTIME).unwrap().unwrap().commit, runtime.commit);
    Ok(())
}

#[ignore = "lab fixture: needs /tmp/aio-s10/fixture/clock.flatpak and isolated XDG roots"]
#[laravel::test]
async fn the_native_intake_route_reviews_a_flatpak_bundle_before_install(app: Application) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let bundle = std::env::var("AIO_S10_BUNDLE").unwrap_or_else(|_| "/tmp/aio-s10/fixture/clock.flatpak".to_owned());
    if flatpak::observe(REFERENCE).unwrap().is_some() {
        flatpak::remove(REFERENCE).unwrap();
    }
    fake.script_open_files(Some(vec![bundle.into()]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("intake location").to_owned();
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
        .post(format!("/intake/{batch_key}/flatpak"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let provider = AppImageProvider::new(&data, &applications);
    operations::run_until_idle(&provider, 8).await.unwrap();
    let reviewed = find(&operation_key).await;
    assert_eq!(
        reviewed.state,
        operations::STATE_AWAITING_REVIEW,
        "code={:?} detail={:?}",
        reviewed.error_code,
        reviewed.error_detail_json
    );
    let digest = reviewed.plan_digest.clone().unwrap();
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([("revision", reviewed.revision.to_string()), ("plan_digest", digest)])
        .await
        .assert_redirect();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&operation_key).await.state, operations::STATE_SUCCEEDED);
    assert!(flatpak::observe(REFERENCE).unwrap().is_some());
    let installation = Installation::query().first().await?.unwrap();
    flatpak::remove(REFERENCE).unwrap();
    let _ = installation;
    Ok(())
}

#[ignore = "lab fixture: needs the signed /tmp/aio-s10 user remote and isolated XDG roots"]
#[laravel::test]
async fn cancelling_a_flatpak_review_leaves_no_ref_or_remote_change(_app: Application) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    if flatpak::observe(REFERENCE).unwrap().is_some() {
        flatpak::remove(REFERENCE).unwrap();
    }
    let before = flatpak::installed_refs().unwrap();
    let operation = operations::submit(&generate_key(), KIND_INSTALL, "Clock", intent())
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    assert_eq!(planned.state, operations::STATE_AWAITING_REVIEW);
    operations::cancel(&operation.public_key, planned.revision, None)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&operation.public_key).await.state, operations::STATE_CANCELLED);
    assert!(flatpak::observe(REFERENCE).unwrap().is_none());
    let after = flatpak::installed_refs().unwrap();
    assert_eq!(
        before
            .iter()
            .map(|reference| (&reference.reference, &reference.commit))
            .collect::<Vec<_>>(),
        after
            .iter()
            .map(|reference| (&reference.reference, &reference.commit))
            .collect::<Vec<_>>()
    );
    Ok(())
}

#[ignore = "lab fixture: needs the signed /tmp/aio-s10/gtkfixture remote and isolated XDG roots"]
#[laravel::test]
async fn a_real_gtk_bundle_opens_one_window_and_one_native_menu_entry(_app: Application) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    if flatpak::observe(GTK_REFERENCE).unwrap().is_some() {
        flatpak::remove(GTK_REFERENCE).unwrap();
    }
    assert!(
        flatpak::observe_any(GTK_RUNTIME).unwrap().is_some(),
        "GTK fixture runtime is required"
    );
    let exports = std::path::PathBuf::from(std::env::var("XDG_DATA_HOME").unwrap())
        .join("flatpak/exports/share/applications/org.example.GtkClock.desktop");
    let _ = std::fs::remove_file(&exports);

    let operation = operations::submit(
        &generate_key(),
        KIND_INSTALL,
        "GTK Clock",
        Intent {
            marker: "remote".to_owned(),
            mode: Some("remote".to_owned()),
            flatpak_remote: Some("gtkfixture".to_owned()),
            flatpak_ref: Some(GTK_REFERENCE.to_owned()),
            installation_key: Some(generate_key()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    assert_eq!(
        planned.state,
        operations::STATE_AWAITING_REVIEW,
        "code={:?} detail={:?}",
        planned.error_code,
        planned.error_detail_json
    );
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let installed = find(&operation.public_key).await;
    assert_eq!(
        installed.state,
        operations::STATE_SUCCEEDED,
        "code={:?} detail={:?}",
        installed.error_code,
        installed.error_detail_json
    );
    assert!(flatpak::observe(GTK_REFERENCE).unwrap().is_some());
    assert!(exports.is_symlink(), "the native Flatpak menu export is missing");
    assert_eq!(
        flatpak::installed_apps()
            .unwrap()
            .iter()
            .filter(|app| app.reference == GTK_REFERENCE)
            .count(),
        1
    );

    let installation = Installation::query().first().await?.unwrap();
    let record = app::services::launch::LaunchRecord::from(installation.clone());
    let status = app::services::launch::launch_record(&provider.paths, &applications, &record)
        .unwrap()
        .wait()
        .unwrap();
    assert!(status.success(), "the GTK window process failed");

    let removal = operations::submit(
        &generate_key(),
        KIND_REMOVE,
        "GTK Clock",
        Intent {
            marker: "remove".to_owned(),
            installation_key: Some(installation.public_key.clone()),
            expected_revision: Some(installation.revision),
            mode: Some("remove".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&removal.public_key).await;
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&removal.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&removal.public_key).await.state, operations::STATE_SUCCEEDED);
    assert!(flatpak::observe(GTK_REFERENCE).unwrap().is_none());
    assert!(!exports.exists());
    assert!(flatpak::observe_any(GTK_RUNTIME).unwrap().is_some());
    Ok(())
}

async fn reviewed(provider: &AppImageProvider, intent: Intent) -> app::models::Operation {
    let operation = operations::submit(&generate_key(), KIND_INSTALL, "Clock", intent)
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    assert_eq!(
        planned.state,
        operations::STATE_AWAITING_REVIEW,
        "code={:?} detail={:?}",
        planned.error_code,
        planned.error_detail_json
    );
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find(&operation.public_key).await
}

async fn remove_installed(provider: &AppImageProvider, installation: &Installation) -> app::models::Operation {
    let removal = operations::submit(
        &generate_key(),
        KIND_REMOVE,
        "Clock",
        Intent {
            marker: "remove".to_owned(),
            installation_key: Some(installation.public_key.clone()),
            expected_revision: Some(installation.revision),
            mode: Some("remove".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    let planned = find(&removal.public_key).await;
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&removal.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find(&removal.public_key).await
}

#[ignore = "lab fixture: needs the signed /tmp/aio-s10 remote and isolated XDG roots"]
#[laravel::test]
async fn a_bad_signature_and_a_changed_commit_never_publish_a_managed_copy(_app: Application) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    if flatpak::observe(REFERENCE).unwrap().is_some() {
        flatpak::remove(REFERENCE).unwrap();
    }
    let key = fixture_key();

    let bad_repo = temp.path().join("badrepo");
    copy_tree(&fixture_repo(), &bad_repo);
    // Changing the signed summary index content makes its detached signature invalid.
    let index = bad_repo.join("summary.idx");
    let mut bytes = std::fs::read(&index).unwrap();
    bytes.extend_from_slice(b"tampered");
    std::fs::write(&index, bytes).unwrap();
    let bad_remote = "aio-badfixture";
    let _ = flatpak::remove_remote(bad_remote);
    flatpak::add_remote(bad_remote, &format!("file://{}/", bad_repo.display()), Some(&key)).unwrap();
    let bad = operations::submit(
        &generate_key(),
        KIND_INSTALL,
        "Clock",
        Intent {
            marker: "remote".to_owned(),
            mode: Some("remote".to_owned()),
            flatpak_remote: Some(bad_remote.to_owned()),
            flatpak_ref: Some(REFERENCE.to_owned()),
            installation_key: Some(generate_key()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let mut bad_plan = find(&bad.public_key).await;
    if bad_plan.state == operations::STATE_AWAITING_REVIEW {
        let digest = bad_plan.plan_digest.clone().unwrap();
        operations::confirm(&bad.public_key, bad_plan.revision, &digest, &[])
            .await
            .unwrap();
        operations::run_until_idle(&provider, 8).await.unwrap();
        bad_plan = find(&bad.public_key).await;
    }
    assert_eq!(bad_plan.state, operations::STATE_FAILED, "a bad signature was accepted");
    assert!(flatpak::observe(REFERENCE).unwrap().is_none());
    let _ = flatpak::remove_remote(bad_remote);

    let old_repo = temp.path().join("oldrepo");
    let new_repo = temp.path().join("newrepo");
    copy_tree(&fixture_repo(), &old_repo);
    copy_tree(&fixture_repo(), &new_repo);
    let changed_remote = "aio-changefixture";
    let _ = flatpak::remove_remote(changed_remote);
    flatpak::add_remote(changed_remote, &format!("file://{}/", old_repo.display()), Some(&key)).unwrap();
    let operation = operations::submit(
        &generate_key(),
        KIND_INSTALL,
        "Clock",
        Intent {
            marker: "remote".to_owned(),
            mode: Some("remote".to_owned()),
            flatpak_remote: Some(changed_remote.to_owned()),
            flatpak_ref: Some(REFERENCE.to_owned()),
            installation_key: Some(generate_key()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    assert_eq!(planned.state, operations::STATE_AWAITING_REVIEW);
    let plan: serde_json::Value = serde_json::from_str(planned.plan_json.as_deref().unwrap()).unwrap();
    let old_commit = plan["flatpak"]["commit"].as_str().unwrap().to_owned();

    let app = temp.path().join("changedapp");
    copy_tree(
        &std::path::PathBuf::from(
            std::env::var("AIO_S10_APP").unwrap_or_else(|_| "/tmp/aio-s10/fixture/app".to_owned()),
        ),
        &app,
    );
    std::fs::write(app.join("files/bin/probe"), b"changed fixture").unwrap();
    run(
        "flatpak",
        &[
            "build-export",
            "--arch=x86_64",
            &new_repo.to_string_lossy(),
            &app.to_string_lossy(),
            "master",
        ],
    );
    run(
        "flatpak",
        &[
            "build-sign",
            "--arch=x86_64",
            &format!("--gpg-sign={}", key_id()),
            &format!("--gpg-homedir={}", gpg_home()),
            &new_repo.to_string_lossy(),
            "org.example.Clock",
            "master",
        ],
    );
    run(
        "flatpak",
        &[
            "build-update-repo",
            &format!("--gpg-sign={}", key_id()),
            &format!("--gpg-homedir={}", gpg_home()),
            &new_repo.to_string_lossy(),
        ],
    );
    flatpak::remove_remote(changed_remote).unwrap();
    flatpak::add_remote(changed_remote, &format!("file://{}/", new_repo.display()), Some(&key)).unwrap();
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let changed = find(&operation.public_key).await;
    assert_eq!(changed.state, operations::STATE_FAILED, "a changed commit was accepted");
    let current = flatpak::observe(REFERENCE).unwrap();
    assert!(current.is_none() || current.unwrap().commit != old_commit);
    if flatpak::observe(REFERENCE).unwrap().is_some() {
        flatpak::remove(REFERENCE).unwrap();
    }
    let _ = flatpak::remove_remote(changed_remote);
    Ok(())
}

#[ignore = "lab fixture: needs the signed /tmp/aio-s10 remote and isolated XDG roots"]
#[laravel::test]
async fn an_external_ref_is_managed_elsewhere_and_another_branch_stays_independent(
    _app: Application,
) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    if flatpak::observe(REFERENCE).unwrap().is_some() {
        flatpak::remove(REFERENCE).unwrap();
    }
    if flatpak::observe(BETA_REFERENCE).unwrap().is_some() {
        flatpak::remove(BETA_REFERENCE).unwrap();
    }

    flatpak::install_from_remote("fixture", REFERENCE).unwrap();
    let external = operations::submit(&generate_key(), KIND_INSTALL, "Clock", intent())
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let external = find(&external.public_key).await;
    assert_eq!(external.state, operations::STATE_FAILED);
    assert_eq!(external.error_code.as_deref(), Some("managed_elsewhere"));
    flatpak::remove(REFERENCE).unwrap();

    let master = reviewed(&provider, intent()).await;
    assert_eq!(master.state, operations::STATE_SUCCEEDED);
    let beta = reviewed(
        &provider,
        Intent {
            marker: "remote".to_owned(),
            mode: Some("remote".to_owned()),
            flatpak_remote: Some("fixture".to_owned()),
            flatpak_ref: Some(BETA_REFERENCE.to_owned()),
            installation_key: Some(generate_key()),
            ..Intent::default()
        },
    )
    .await;
    assert_eq!(beta.state, operations::STATE_SUCCEEDED);
    assert!(flatpak::observe(REFERENCE).unwrap().is_some());
    assert!(flatpak::observe(BETA_REFERENCE).unwrap().is_some());

    let master_installation = Installation::query()
        .filter(Installation::channel.eq("master"))
        .first()
        .await?
        .unwrap();
    assert_eq!(
        remove_installed(&provider, &master_installation).await.state,
        operations::STATE_SUCCEEDED
    );
    assert!(flatpak::observe(REFERENCE).unwrap().is_none());
    assert!(flatpak::observe(BETA_REFERENCE).unwrap().is_some());
    let beta_installation = Installation::query()
        .filter(Installation::channel.eq("beta"))
        .first()
        .await?
        .unwrap();
    assert_eq!(
        remove_installed(&provider, &beta_installation).await.state,
        operations::STATE_SUCCEEDED
    );
    assert!(flatpak::observe(BETA_REFERENCE).unwrap().is_none());
    assert!(flatpak::observe_any(RUNTIME).unwrap().is_some());
    Ok(())
}

#[ignore = "lab fixture: needs /tmp/aio-s10/fixture/clock.flatpakref and isolated XDG roots"]
#[laravel::test]
async fn a_new_flatpakref_creates_one_source_review_then_resumes_with_a_fresh_install_plan(
    _app: Application,
) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let reference = std::env::var("AIO_S10_REF").unwrap_or_else(|_| "/tmp/aio-s10/fixture/clock.flatpakref".to_owned());
    let url = std::env::var("AIO_S10_REPO_URL").unwrap_or_else(|_| "file:///tmp/aio-s10/fixture/repo".to_owned());
    let url = format!("{}/", url.trim_end_matches('/'));
    let remote = flatpak::remote_name_for_url(&url);
    let _ = flatpak::remove_remote(&remote);
    if flatpak::observe(REFERENCE).unwrap().is_some() {
        flatpak::remove(REFERENCE).unwrap();
    }

    let registry = app::services::intake::IntakeRegistry::default();
    let batch = app::services::intake::accept_paths(&registry, &data, vec![reference.into()])
        .await
        .unwrap();
    let item = batch.items.into_iter().next().unwrap();
    assert_eq!(item.family, "flatpakref");
    let source_operation = operations::submit(
        &generate_key(),
        operations::KIND_SOURCE_CHANGE,
        "Fixture reference",
        Intent {
            marker: "source".to_owned(),
            mode: Some("add".to_owned()),
            source_key: Some(generate_key()),
            source_definition: Some(app::services::sources::flatpak_definition_from_repo(
                &flatpak::FlatpakRepoFile {
                    url: url.clone(),
                    gpg_key: Some(fixture_key()),
                    title: Some("Fixture Clock".to_owned()),
                    comment: None,
                    default_branch: Some("master".to_owned()),
                    runtime_repo: None,
                },
                None,
            )),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&source_operation.public_key).await;
    assert_eq!(
        planned.state,
        operations::STATE_AWAITING_REVIEW,
        "code={:?} detail={:?}",
        planned.error_code,
        planned.error_detail_json
    );
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&source_operation.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(
        find(&source_operation.public_key).await.state,
        operations::STATE_SUCCEEDED
    );
    assert!(flatpak::find_remote(&remote).unwrap().is_some());

    let install = operations::submit(
        &generate_key(),
        KIND_INSTALL,
        "Clock",
        Intent {
            marker: "remote".to_owned(),
            mode: Some("remote".to_owned()),
            source_key: Some(
                app::models::Source::query()
                    .filter(app::models::Source::kind.eq("flatpak"))
                    .first()
                    .await?
                    .unwrap()
                    .public_key,
            ),
            source_revision: Some(1),
            flatpak_remote: Some(remote.clone()),
            flatpak_ref: Some(REFERENCE.to_owned()),
            installation_key: Some(generate_key()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&install.public_key).await;
    assert_eq!(planned.state, operations::STATE_AWAITING_REVIEW);
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&install.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&install.public_key).await.state, operations::STATE_SUCCEEDED);
    assert!(flatpak::observe(REFERENCE).unwrap().is_some());
    flatpak::remove(REFERENCE).unwrap();
    let _ = item;
    flatpak::remove_remote(&remote).unwrap();
    Ok(())
}

#[ignore = "lab fixture: needs /tmp/aio-s10/fixture/clock.flatpakref and isolated XDG roots"]
#[laravel::test]
async fn the_native_flatpakref_route_reviews_a_new_remote_then_installs_the_exact_ref(
    app: Application,
) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let reference = std::env::var("AIO_S10_REF").unwrap_or_else(|_| "/tmp/aio-s10/fixture/clock.flatpakref".to_owned());
    let url = std::env::var("AIO_S10_REPO_URL").unwrap_or_else(|_| "file:///tmp/aio-s10/fixture/repo".to_owned());
    let url = format!("{}/", url.trim_end_matches('/'));
    let remote = flatpak::remote_name_for_url(&url);
    let _ = flatpak::remove_remote(&remote);
    if flatpak::observe(REFERENCE).unwrap().is_some() {
        flatpak::remove(REFERENCE).unwrap();
    }
    let provider = AppImageProvider::new(&data, &applications);
    fake.script_open_files(Some(vec![reference.into()]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let batch_key = response
        .header("location")
        .expect("intake location")
        .trim_start_matches("/intake/")
        .to_owned();

    let page = app.get(format!("/intake/{batch_key}")).await;
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("an intake key")
        .to_owned();
    let response = app
        .post(format!("/intake/{batch_key}/flatpak"))
        .form([("request_key", generate_key()), ("intake_key", intake_key.clone())])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let operation = find(&operation_key).await;
    assert_eq!(operation.kind, "source_change");
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation_key).await;
    assert_eq!(
        planned.state,
        operations::STATE_AWAITING_REVIEW,
        "code={:?} detail={:?}",
        planned.error_code,
        planned.error_detail_json
    );
    let digest = planned.plan_digest.clone().unwrap();
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([("revision", planned.revision.to_string()), ("plan_digest", digest)])
        .await
        .assert_redirect();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&operation_key).await.state, operations::STATE_SUCCEEDED);
    assert!(flatpak::find_remote(&remote).unwrap().is_some());

    let response = app
        .post(format!("/intake/{batch_key}/flatpak"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let operation = find(&operation_key).await;
    assert_eq!(operation.kind, "install");
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation_key).await;
    assert_eq!(
        planned.state,
        operations::STATE_AWAITING_REVIEW,
        "code={:?} detail={:?}",
        planned.error_code,
        planned.error_detail_json
    );
    let digest = planned.plan_digest.clone().unwrap();
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([("revision", planned.revision.to_string()), ("plan_digest", digest)])
        .await
        .assert_redirect();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&operation_key).await.state, operations::STATE_SUCCEEDED);
    assert!(flatpak::observe(REFERENCE).unwrap().is_some());
    flatpak::remove(REFERENCE).unwrap();
    flatpak::remove_remote(&remote).unwrap();
    Ok(())
}

#[ignore = "lab fixture: needs /tmp/aio-s10/fixture/fixture.flatpakrepo and isolated XDG roots"]
#[laravel::test]
async fn a_flatpakrepo_drop_only_starts_a_source_review(app: Application) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let repo =
        std::env::var("AIO_S10_FLATPAKREPO").unwrap_or_else(|_| "/tmp/aio-s10/fixture/fixture.flatpakrepo".to_owned());
    let url = std::env::var("AIO_S10_REPO_URL").unwrap_or_else(|_| "file:///tmp/aio-s10/fixture/repo".to_owned());
    let url = format!("{}/", url.trim_end_matches('/'));
    let remote = flatpak::remote_name_for_url(&url);
    let _ = flatpak::remove_remote(&remote);
    fake.script_open_files(Some(vec![repo.into()]));
    let provider = AppImageProvider::new(&data, &applications);

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let batch_key = response
        .header("location")
        .expect("intake location")
        .trim_start_matches("/intake/")
        .to_owned();
    let page = app.get(format!("/intake/{batch_key}")).await;
    let intake_key = page
        .assert_inertia()
        .prop("batch.items.0.intakeKey")
        .and_then(|value| value.as_str())
        .expect("an intake key")
        .to_owned();
    let response = app
        .post(format!("/intake/{batch_key}/flatpak"))
        .form([("request_key", generate_key()), ("intake_key", intake_key)])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    let operation = find(&operation_key).await;
    assert_eq!(operation.kind, "source_change");
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find(&operation_key).await;
    assert_eq!(
        planned.state,
        operations::STATE_AWAITING_REVIEW,
        "code={:?} detail={:?}",
        planned.error_code,
        planned.error_detail_json
    );
    assert!(
        flatpak::observe(REFERENCE).unwrap().is_none(),
        "a repo review installed an app"
    );
    let digest = planned.plan_digest.clone().unwrap();
    app.post(format!("/activity/{operation_key}/confirmations"))
        .form([("revision", planned.revision.to_string()), ("plan_digest", digest)])
        .await
        .assert_redirect();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&operation_key).await.state, operations::STATE_SUCCEEDED);
    assert!(flatpak::find_remote(&remote).unwrap().is_some());
    flatpak::remove_remote(&remote).unwrap();
    Ok(())
}

#[ignore = "lab fixture: needs the signed /tmp/aio-s10 remote and isolated XDG roots"]
#[laravel::test]
async fn an_existing_system_copy_is_left_untouched_when_the_user_copy_is_managed(
    _app: Application,
) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    if flatpak::observe(REFERENCE).unwrap().is_some() {
        flatpak::remove(REFERENCE).unwrap();
    }
    let system_dir = temp.path().join("fakesystem");
    let _ = std::fs::remove_dir_all(&system_dir);

    // Build a read-only-looking second installation by copying the user deployment,
    // then remove the user copy so only the simulated system copy remains.
    flatpak::install_from_remote("fixture", REFERENCE).unwrap();
    let user_flatpak = std::path::PathBuf::from(std::env::var("XDG_DATA_HOME").unwrap()).join("flatpak");
    copy_tree(&user_flatpak, &system_dir);
    flatpak::remove(REFERENCE).unwrap();
    assert!(flatpak::observe(REFERENCE).unwrap().is_none());
    let system_refs = |args: &[&str]| {
        let mut command = std::process::Command::new("flatpak");
        command
            .arg("--system")
            .args(args)
            .env("FLATPAK_SYSTEM_DIR", &system_dir)
            .env("XDG_DATA_HOME", std::env::var("XDG_DATA_HOME").unwrap())
            .env("XDG_CONFIG_HOME", std::env::var("XDG_CONFIG_HOME").unwrap());
        command.output().unwrap()
    };
    let before = system_refs(&["list", "--app", "--columns=ref"]);
    assert!(
        String::from_utf8_lossy(&before.stdout).contains(&REFERENCE.replace("app/", "")),
        "the simulated system copy is missing"
    );

    let operation = reviewed(&provider, intent()).await;
    assert_eq!(operation.state, operations::STATE_SUCCEEDED);
    assert!(flatpak::observe(REFERENCE).unwrap().is_some());
    let during = system_refs(&["list", "--app", "--columns=ref"]);
    assert!(
        String::from_utf8_lossy(&during.stdout).contains(&REFERENCE.replace("app/", "")),
        "managing the user copy disturbed the system copy"
    );

    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(
        remove_installed(&provider, &installation).await.state,
        operations::STATE_SUCCEEDED
    );
    assert!(flatpak::observe(REFERENCE).unwrap().is_none());
    let after = system_refs(&["list", "--app", "--columns=ref"]);
    assert!(
        String::from_utf8_lossy(&after.stdout).contains(&REFERENCE.replace("app/", "")),
        "removing the user copy removed the system copy"
    );
    let _ = std::fs::remove_dir_all(&system_dir);
    Ok(())
}

struct RepoMove {
    from: std::path::PathBuf,
    to: std::path::PathBuf,
}

impl Drop for RepoMove {
    fn drop(&mut self) {
        if self.to.exists() && !self.from.exists() {
            let _ = std::fs::rename(&self.to, &self.from);
        }
    }
}

#[ignore = "lab fixture: needs the signed /tmp/aio-s10 remote and isolated XDG roots"]
#[laravel::test]
async fn cached_flatpak_offers_remain_visible_when_the_remote_is_offline(_app: Application) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let repo = fixture_repo();
    let sources = [FlatpakSource {
        key: "fixture".to_owned(),
        revision: 1,
        label: "Fixture".to_owned(),
        remote: "fixture".to_owned(),
    }];
    let state = || {
        FlatpakOffersState::new(Some(data.clone()), |remote| {
            flatpak::remote_offers(remote).map_err(|error| error.code.to_owned())
        })
    };
    let online = state();
    online.refresh("fixture", 1).await.unwrap();
    let cache = online.page(&sources, None, None, 1).await;
    assert!(!cache.sources[0].stale);
    assert!(cache.offers.iter().any(|offer| offer.reference == REFERENCE));

    let moved = temp.path().join("repo-offline");
    std::fs::rename(&repo, &moved).unwrap();
    let _restore = RepoMove { from: repo, to: moved };
    let restarted = state();
    assert!(restarted.refresh("fixture", 1).await.is_err());
    let offline = restarted.page(&sources, None, None, 1).await;
    assert!(offline.sources[0].stale);
    assert!(offline.sources[0].error_code.is_some());
    assert!(
        offline.offers.iter().any(|offer| offer.reference == REFERENCE),
        "the last cached offers were not retained"
    );
    Ok(())
}

async fn confirmed(provider: &AppImageProvider, kind: &str, intent: Intent) -> app::models::Operation {
    let operation = operations::submit(&generate_key(), kind, "Clock", intent)
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    let planned = find(&operation.public_key).await;
    if planned.state != operations::STATE_AWAITING_REVIEW {
        return planned;
    }
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&planned.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find(&operation.public_key).await
}

fn change(mode: &str, installation: &Installation) -> Intent {
    Intent {
        marker: mode.to_owned(),
        installation_key: Some(installation.public_key.clone()),
        expected_revision: Some(installation.revision),
        mode: Some(mode.to_owned()),
        ..Intent::default()
    }
}

#[ignore = "lab fixture: needs tests/fixtures/flatpak/build-fixture.sh"]
#[laravel::test]
async fn an_outside_flatpak_update_is_accepted_and_an_outside_removal_is_forgotten(
    _app: Application,
) -> laravel::Result<()> {
    let _guard = LAB.lock().await;
    let temp = tempdir().unwrap();
    let provider = AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"));
    if flatpak::observe(REFERENCE).unwrap().is_some() {
        flatpak::remove(REFERENCE).unwrap();
    }
    let installed = confirmed(&provider, KIND_INSTALL, intent()).await;
    assert_eq!(
        installed.state,
        operations::STATE_SUCCEEDED,
        "{:?}",
        installed.error_code
    );
    let before = Installation::query().first().await?.unwrap();
    let old_commit = flatpak::observe(REFERENCE).unwrap().unwrap().commit;

    // Another tool publishes and installs a new commit of the same ref.
    let repo = fixture_repo();
    let lab = repo.parent().unwrap().to_str().unwrap();
    run("tests/fixtures/flatpak/build-fixture.sh", &[lab, "--bump"]);
    run(
        "flatpak",
        &["--user", "update", "--noninteractive", "org.example.Clock"],
    );
    let new_commit = flatpak::observe(REFERENCE).unwrap().unwrap().commit;
    assert_ne!(old_commit, new_commit);

    let checked = confirmed(&provider, KIND_CHECK, change("check", &before)).await;
    assert_eq!(checked.state, operations::STATE_SUCCEEDED, "{:?}", checked.error_code);
    let after = Installation::query().first().await?.unwrap();
    assert_eq!((after.state.as_str(), &after.problem_code), ("installed", &None));
    assert!(after.locator_json.clone().unwrap().contains(&new_commit));
    let (_, receipt) = app::services::library::read_receipt_in(&provider.paths.app_dir(&after.public_key)).unwrap();
    assert_eq!(receipt.generation, 2);

    run(
        "flatpak",
        &["--user", "uninstall", "--noninteractive", "org.example.Clock//master"],
    );
    confirmed(&provider, KIND_CHECK, change("check", &after)).await;
    let missing = Installation::query().first().await?.unwrap();
    assert_eq!(missing.problem_code.as_deref(), Some("missing_ref"));
    assert_eq!(missing.removal_mode(), Some("forget"));
    let forgotten = confirmed(&provider, KIND_REMOVE, change("forget", &missing)).await;
    assert_eq!(
        forgotten.state,
        operations::STATE_SUCCEEDED,
        "{:?}",
        forgotten.error_code
    );
    assert_eq!(Installation::query().first().await?.unwrap().state, "removed");
    Ok(())
}
