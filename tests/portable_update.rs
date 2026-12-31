//! Updating AppImage and archive apps in place, with real files.

mod common;
#[path = "common/stopping.rs"]
mod stopping;

use std::fs;
use std::path::{Path, PathBuf};

use app::models::{Installation, Operation};
use app::services::installations::{AppImageProvider, paths_for, verify_installed_copy};
use app::services::intake::{IntakeRegistry, accept_paths};
use app::services::launch::LaunchRecord;
use app::services::library::{DesktopPaths, app_lock, generate_key, read_receipt_in, sha256_file};
use app::services::operations::{
    self, Failure, Intent, KIND_CHECK, KIND_INSTALL, KIND_REMOVE, KIND_UPDATE, OperationProvider,
};
use app::services::update_operation::UpdatePlan;
use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;
use stopping::{Stop, Stopping};
use tempfile::{TempDir, tempdir};

struct Lab {
    temp: TempDir,
    data: PathBuf,
    applications: PathBuf,
    provider: AppImageProvider,
    key: String,
}

/// An archive with the program, its menu data, `salt.txt` and extra files.
fn archive(path: &Path, id: &str, version: &str, extra: &[(&str, &str)]) -> PathBuf {
    let id_line = if id.is_empty() {
        String::new()
    } else {
        format!("X-AppImage-ID={id}\n")
    };
    let desktop =
        format!("[Desktop Entry]\nName=Clock\nExec=AppRun\nIcon=clock\n{id_line}X-AppImage-Version={version}\n");
    let mut builder = tar::Builder::new(fs::File::create(path).unwrap());
    let mut add = |name: &str, mode: u32, data: &[u8]| {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(mode);
        header.set_cksum();
        builder.append_data(&mut header, name, data).unwrap();
    };
    add("AppRun", 0o755, &common::probe_bytes());
    add("clock.desktop", 0o644, desktop.as_bytes());
    add("salt.txt", 0o644, version.as_bytes());
    for (name, text) in extra {
        add(name, 0o644, text.as_bytes());
    }
    builder.finish().unwrap();
    path.to_path_buf()
}

const ID: &str = "org.example.Clock";

impl Lab {
    async fn installed() -> Self {
        Self::installed_in(tempdir().unwrap()).await
    }

    async fn installed_in(temp: TempDir) -> Self {
        let data = temp.path().join("data");
        let applications = temp.path().join("applications");
        let provider = AppImageProvider::new(&data, &applications);
        let mut lab = Self {
            temp,
            data,
            applications,
            provider,
            key: String::new(),
        };
        let file = lab.file("clock-1.9.0.tar", ID, "1.9.0", &[]);
        lab.key = lab.install(&file).await;
        lab
    }

    fn file(&self, name: &str, id: &str, version: &str, extra: &[(&str, &str)]) -> PathBuf {
        archive(&self.temp.path().join(name), id, version, extra)
    }

    fn paths(&self) -> DesktopPaths {
        paths_for(&self.data)
    }

    fn app_dir(&self) -> PathBuf {
        self.paths().app_dir(&self.key)
    }

    fn payload(&self, name: &str) -> String {
        fs::read_to_string(self.app_dir().join("payload").join(name)).unwrap_or_default()
    }

    fn kept(&self, name: &str) -> String {
        let folder = self.data.join("user-data").join(&self.key).join("kept-files");
        fs::read_to_string(folder.join(name)).unwrap_or_default()
    }

    fn menu_entry(&self) -> PathBuf {
        let (_, receipt) = read_receipt_in(&self.app_dir()).unwrap();
        self.applications.join(&receipt.exports[0].name)
    }

    async fn intent(&self, file: &Path) -> Intent {
        let batch = accept_paths(&IntakeRegistry::default(), &self.data, vec![file.to_path_buf()])
            .await
            .unwrap();
        let item = &batch.items[0];
        Intent {
            provider: Some(item.family.to_owned()),
            intake_key: Some(item.intake_key.clone()),
            source_name: Some(item.safe_name.clone()),
            source_sha256: Some(item.sha256.clone()),
            ..Intent::default()
        }
    }

    async fn submit(&self, kind: &str, intent: Intent) -> Operation {
        let operation = operations::submit(&generate_key(), kind, "Clock", intent)
            .await
            .unwrap();
        operations::run_until_idle(&self.provider, 8).await.unwrap();
        find(&operation.public_key).await
    }

    async fn confirmed(&self, operation: &Operation) -> Operation {
        confirm(operation).await;
        operations::run_until_idle(&self.provider, 8).await.unwrap();
        find(&operation.public_key).await
    }

    async fn install(&self, file: &Path) -> String {
        let key = generate_key();
        let intent = Intent {
            marker: "install".to_owned(),
            installation_key: Some(key.clone()),
            ..self.intent(file).await
        };
        let planned = self.submit(KIND_INSTALL, intent).await;
        assert_eq!(self.confirmed(&planned).await.state, "succeeded");
        key
    }

    async fn row(&self) -> Installation {
        Installation::query()
            .filter(Installation::public_key.eq(&self.key))
            .first()
            .await
            .unwrap()
            .unwrap()
    }

    async fn on_this_app(&self, kind: &str, mode: Option<&str>, intent: Intent) -> Operation {
        let intent = Intent {
            marker: kind.to_owned(),
            installation_key: Some(self.key.clone()),
            expected_revision: Some(self.row().await.revision),
            mode: mode.map(str::to_owned),
            ..intent
        };
        self.submit(kind, intent).await
    }

    async fn review(&self, file: &Path) -> Operation {
        self.on_this_app(KIND_UPDATE, None, self.intent(file).await).await
    }

    async fn check(&self) {
        let checked = self.on_this_app(KIND_CHECK, None, Intent::default()).await;
        if checked.state == "awaiting_review" {
            self.confirmed(&checked).await;
        }
    }

    async fn assert_version(&self, version: &str) -> Installation {
        let row = self.row().await;
        assert_eq!((row.state.as_str(), row.version.as_str()), ("installed", version));
        verify_installed_copy(
            &self.paths(),
            &self.applications,
            &self.key,
            &row.state,
            row.receipt_json.as_deref(),
            row.receipt_digest.as_deref(),
        )
        .unwrap();
        assert_eq!(self.payload("salt.txt"), version);
        row
    }

    fn assert_no_leftovers(&self, operation: &str) {
        assert!(!self.paths().staging_root(operation).exists());
    }

    async fn opens(&self) -> bool {
        let record = LaunchRecord::from(self.row().await);
        match app::services::launch::launch_with(&self.paths(), &self.applications, &record, true) {
            Ok(launched) => launched.wait().is_ok(),
            Err(_) => false,
        }
    }
}

async fn find(key: &str) -> Operation {
    Operation::query()
        .filter(Operation::public_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn confirm(operation: &Operation) {
    assert_eq!(operation.state, "awaiting_review", "{:?}", operation.error_code);
    let plan: serde_json::Value = serde_json::from_str(operation.plan_json.as_deref().unwrap()).unwrap();
    let acknowledged: Vec<String> = serde_json::from_value(plan["requiredAcknowledgements"].clone()).unwrap();
    let digest = operation.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, operation.revision, &digest, &acknowledged)
        .await
        .unwrap();
}

#[laravel::test]
async fn a_newer_file_replaces_the_same_app(_app: Application) -> laravel::Result<()> {
    let lab = Lab::installed().await;
    let before = lab.row().await;
    let menu = fs::read(lab.menu_entry()).unwrap();
    let newer = lab.file("clock-1.10.0.tar", ID, "1.10.0", &[("new.txt", "new")]);
    let original = sha256_file(&newer).unwrap();

    let planned = lab.review(&newer).await;
    assert_eq!(lab.payload("salt.txt"), "1.9.0", "a review changes nothing");
    let done = lab.confirmed(&planned).await;
    assert_eq!(done.state, "succeeded", "{:?}", done.error_code);

    let after = lab.assert_version("1.10.0").await;
    assert_eq!(after.installed_at, before.installed_at);
    assert_eq!(after.created_by_operation_key, before.created_by_operation_key);
    assert_eq!(after.artifact_pin, original);
    assert!(after.origin_json.contains("clock-1.10.0.tar"));
    assert_eq!(Installation::query().get().await?.len(), 1);
    assert_eq!(fs::read(lab.menu_entry()).unwrap(), menu);
    assert_eq!(sha256_file(&newer).unwrap(), original);
    lab.assert_no_leftovers(&planned.public_key);
    assert!(lab.opens().await);
    Ok(())
}

#[laravel::test]
async fn a_file_that_proves_nothing_is_refused(_app: Application) -> laravel::Result<()> {
    let lab = Lab::installed().await;
    let image = common::appimage_type1(&lab.temp.path().join("Clock.AppImage"), true);
    for (file, code) in [
        (lab.file("same.tar", ID, "1.9.0", &[("x", "x")]), "not_newer"),
        (lab.file("older.tar", ID, "1.8.9", &[]), "not_newer"),
        (
            lab.file("other.tar", "org.example.Other", "2.0.0", &[]),
            "different_app",
        ),
        (
            lab.file("other-old.tar", "org.example.Other", "1.0.0", &[]),
            "different_app",
        ),
        (lab.file("no-id.tar", "", "2.0.0", &[]), "no_verified_update_path"),
        (lab.file("odd.tar", ID, "2.0-beta", &[]), "no_verified_update_path"),
        (image, "different_format"),
    ] {
        let refused = lab.review(&file).await;
        assert_eq!(refused.state, "failed", "{}", file.display());
        assert_eq!(refused.error_code.as_deref(), Some(code), "{}", file.display());
    }

    let newer = lab.file("newer.tar", ID, "2.0.0", &[]);
    let intent = lab.intent(&newer).await;
    let staged = lab
        .paths()
        .staging_root(intent.intake_key.as_deref().unwrap())
        .join("input");
    let planned = lab.on_this_app(KIND_UPDATE, None, intent).await;
    fs::write(&staged, "something else").unwrap();
    let failed = lab.confirmed(&planned).await;
    assert_eq!(failed.error_code.as_deref(), Some("input_changed"));
    lab.assert_version("1.9.0").await;
    lab.assert_no_leftovers(&planned.public_key);
    Ok(())
}

#[laravel::test]
async fn the_users_own_files_survive(_app: Application) -> laravel::Result<()> {
    let lab = Lab::installed().await;
    let payload = lab.app_dir().join("payload");
    fs::create_dir(payload.join("settings")).unwrap();
    fs::write(payload.join("settings/mine.ini"), "mine").unwrap();
    fs::write(payload.join("notes.txt"), "my notes").unwrap();
    fs::write(payload.join("salt.txt"), "edited").unwrap();
    fs::write(lab.menu_entry(), "[Desktop Entry]\nName=My Clock\n").unwrap();
    lab.check().await;
    let accepted = lab.on_this_app(KIND_CHECK, Some("accept"), Intent::default()).await;
    assert_eq!(lab.confirmed(&accepted).await.state, "succeeded");

    let newer = lab.file("newer.tar", ID, "1.10.0", &[("notes.txt", "their notes")]);
    let planned = lab.review(&newer).await;
    let plan = planned.plan_json.clone().unwrap();
    assert!(
        plan.contains("delete_changed_files") && plan.contains("removes them: salt.txt"),
        "{plan}"
    );
    assert!(plan.contains("kept in the app folder: settings/mine.ini"), "{plan}");
    assert_eq!(lab.confirmed(&planned).await.state, "succeeded");

    lab.assert_version("1.10.0").await;
    assert_eq!(lab.payload("settings/mine.ini"), "mine");
    assert_eq!(lab.payload("notes.txt"), "their notes");
    assert_eq!(lab.kept("notes.txt"), "my notes");
    assert!(fs::read_to_string(lab.menu_entry()).unwrap().contains("My Clock"));

    // They still count as the user's at the next update and at removal.
    let newest = lab.file("newest.tar", ID, "1.11.0", &[]);
    let planned = lab.review(&newest).await;
    assert_eq!(lab.confirmed(&planned).await.state, "succeeded");
    assert_eq!(lab.payload("settings/mine.ini"), "mine");
    let removal = lab.on_this_app(KIND_REMOVE, Some("remove"), Intent::default()).await;
    assert_eq!(lab.confirmed(&removal).await.state, "succeeded");
    assert_eq!(lab.kept("settings/mine.ini"), "mine");
    Ok(())
}

#[laravel::test]
async fn a_stop_at_any_step_leaves_one_complete_version(_app: Application) -> laravel::Result<()> {
    for stop in Stop::ALL {
        let lab = Lab::installed().await;
        let planned = lab.review(&lab.file("newer.tar", ID, "1.10.0", &[])).await;
        confirm(&planned).await;
        Stopping::run(AppImageProvider::new(&lab.data, &lab.applications), stop).await;
        restart_and_check_again(&lab, &planned.public_key).await;

        let (version, state) = if stop.swapped() {
            ("1.10.0", "succeeded")
        } else {
            ("1.9.0", "failed")
        };
        lab.assert_version(version).await;
        assert_eq!(find(&planned.public_key).await.state, state, "{stop:?}");
        lab.assert_no_leftovers(&planned.public_key);
        assert!(lab.opens().await, "{stop:?}");
        lab.provider_removes().await;
    }
    Ok(())
}

async fn restart_and_check_again(lab: &Lab, operation: &str) {
    for _ in 0..2 {
        operations::recover_pending(Some(&lab.data)).await.unwrap();
        operations::prune_stale_staging(&lab.data).await.unwrap();
        operations::run_until_idle(&lab.provider, 8).await.unwrap();
    }
    let interrupted = find(operation).await;
    if interrupted.state == "needs_repair" {
        operations::reconcile(operation, interrupted.revision).await.unwrap();
        operations::run_until_idle(&lab.provider, 8).await.unwrap();
    }
}

impl Lab {
    async fn provider_removes(&self) {
        let removal = self.on_this_app(KIND_REMOVE, Some("remove"), Intent::default()).await;
        assert_eq!(self.confirmed(&removal).await.state, "succeeded");
    }
}

#[laravel::test]
async fn a_damaged_new_version_gives_the_old_one_back(_app: Application) -> laravel::Result<()> {
    for delete in [false, true] {
        let lab = Lab::installed().await;
        let planned = lab.review(&lab.file("newer.tar", ID, "1.10.0", &[])).await;
        confirm(&planned).await;
        Stopping::run(AppImageProvider::new(&lab.data, &lab.applications), Stop::AfterSwap).await;
        if delete {
            fs::remove_dir_all(lab.app_dir()).unwrap();
        } else {
            fs::write(lab.app_dir().join("payload/salt.txt"), "damaged").unwrap();
        }
        restart_and_check_again(&lab, &planned.public_key).await;
        assert_eq!(find(&planned.public_key).await.state, "failed");
        assert_eq!(lab.row().await.state, "needs_repair");
        lab.check().await;
        lab.assert_version("1.9.0").await;
        assert!(lab.opens().await);
        lab.provider_removes().await;
    }
    Ok(())
}

#[laravel::test]
async fn a_running_or_changed_app_is_not_updated(_app: Application) -> laravel::Result<()> {
    let lab = Lab::installed().await;
    let newer = lab.file("newer.tar", ID, "1.10.0", &[]);
    let planned = lab.review(&newer).await;
    let open = app_lock(&lab.paths(), &lab.key, false, false).unwrap();
    let refused = lab.confirmed(&planned).await;
    assert_eq!(refused.error_code.as_deref(), Some("in_use"));
    drop(open);
    lab.assert_version("1.9.0").await;

    let planned = lab.review(&newer).await;
    fs::write(lab.app_dir().join("payload/mine.txt"), "mine").unwrap();
    let refused = lab.confirmed(&planned).await;
    assert_eq!(refused.state, "failed");
    assert_eq!(lab.payload("mine.txt"), "mine");
    assert_eq!(lab.payload("salt.txt"), "1.9.0");
    let refused = lab.review(&newer).await;
    assert_eq!(refused.error_code.as_deref(), Some("check_app_first"));
    Ok(())
}

/// Another program can touch the app after the new version was built.
#[laravel::test]
async fn a_change_just_before_the_swap_is_not_lost(_app: Application) -> laravel::Result<()> {
    let lab = Lab::installed().await;
    let planned = lab.review(&lab.file("newer.tar", ID, "1.10.0", &[])).await;
    let plan: serde_json::Value = serde_json::from_str(planned.plan_json.as_deref().unwrap()).unwrap();
    let plan: UpdatePlan = serde_json::from_value(plan["update"].clone()).unwrap();
    lab.provider.prepare_update(&plan).await.unwrap();
    fs::write(lab.app_dir().join("payload/salt.txt"), "edited").unwrap();

    let refused = lab.provider.apply_update(&plan).await.unwrap_err();
    assert!(matches!(refused, Failure::Known(code) if code == "changed"));
    lab.provider.discard_update(&plan).await.unwrap();
    assert_eq!(lab.payload("salt.txt"), "edited");
    lab.assert_no_leftovers(&planned.public_key);
    Ok(())
}

/// Needs `AIO_SMALL_DISK`, a folder on a disk of about 40 MB.
#[laravel::test]
#[ignore = "needs a nearly full disk"]
async fn a_full_disk_changes_nothing(_app: Application) -> laravel::Result<()> {
    let disk = std::env::var("AIO_SMALL_DISK").expect("AIO_SMALL_DISK");
    let lab = Lab::installed_in(tempfile::tempdir_in(disk).unwrap()).await;
    let planned = lab.review(&lab.file("newer.tar", ID, "1.10.0", &[])).await;
    let failed = lab.confirmed(&planned).await;
    assert_eq!(failed.error_code.as_deref(), Some("not_enough_space"));
    lab.assert_version("1.9.0").await;
    lab.assert_no_leftovers(&planned.public_key);
    assert!(lab.opens().await);
    Ok(())
}

#[laravel::test]
async fn the_file_button_leads_to_the_review(app: Application) -> laravel::Result<()> {
    let lab = Lab::installed().await;
    let fake = TauriFake::new().with_data_dir(&lab.data);
    let _tauri = app.swap(fake.handle());
    app.get("/installed")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("installations.data.0.canSelectFile", true);

    let url = format!("/installations/{}/file-updates", lab.key);
    let revision = lab.row().await.revision;
    let body = |revision: i64| serde_json::json!({ "request_key": generate_key(), "revision": revision });
    fake.script_open_files(None);
    app.post(&url).json(body(revision)).await.assert_redirect();
    app.post(&url).json(body(revision + 1)).await.assert_redirect();
    assert_eq!(updates().await, 0);

    fake.script_open_files(Some(vec![lab.file("newer.tar", ID, "1.10.0", &[])]));
    let response = app.post(&url).json(body(revision)).await;
    assert!(response.header("location").unwrap().contains("/activity/"));
    operations::run_until_idle(&lab.provider, 8).await.unwrap();
    assert_eq!(updates().await, 1);
    let operation = Operation::query()
        .filter(Operation::kind.eq(KIND_UPDATE))
        .first()
        .await?
        .unwrap();
    assert_eq!(operation.state, "awaiting_review", "{:?}", operation.error_code);
    Ok(())
}

async fn updates() -> usize {
    let all = Operation::query().filter(Operation::kind.eq(KIND_UPDATE)).get().await;
    all.unwrap().len()
}
