//! The shared update operation, driven by a provider that exists only in this file.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use app::models::{Installation, InstallationUpdate, Operation};
use app::services::installations::{AppImageProvider, plan_check, plan_remove};
use app::services::launch::{LaunchRecord, launch_record};
use app::services::library::{
    DesktopPaths, Locator, Receipt, ReceiptIdentity, ReceiptOrigin, app_lock, generate_key, read_receipt_in,
    receipt_digest, sha256_hex, write_receipt_in,
};
use app::services::operations::{self, Failure, Intent, KIND_UPDATE, Observation, OperationProvider, Plan};
use app::services::update_operation::{UpdateDetails, UpdateObservation, UpdatePlan, UpdateRequest, UpdatedCopy};
use laravel::db;
use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;
use tempfile::{TempDir, tempdir};
use tokio::sync::Notify;

const OLD: &str = "1.0.0";
const NEW: &str = "2.0.0";

/// Where the test provider stops, as if the whole app was killed there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    BeforePrepare,
    AfterPrepare,
    BeforeEffect,
    AfterEffect,
    BeforeRetire,
    AfterRetire,
    BeforeDiscard,
    AfterDiscard,
}

/// Keeps the "installed" version in one file, like a package manager would.
#[derive(Clone)]
struct Store {
    data: PathBuf,
    root: PathBuf,
    stop: Option<Stop>,
    stopped: Arc<Notify>,
    fail_apply: Option<Failure>,
    offline: bool,
    change_on_prepare: Option<&'static str>,
    cancel_on_prepare: bool,
}

impl Store {
    fn new(temp: &TempDir) -> Self {
        let root = temp.path().join("provider");
        fs::create_dir_all(&root).unwrap();
        let store = Self {
            data: temp.path().join("data"),
            root,
            stop: None,
            stopped: Arc::new(Notify::new()),
            fail_apply: None,
            offline: false,
            change_on_prepare: None,
            cancel_on_prepare: false,
        };
        store.install(OLD);
        store
    }

    fn install(&self, version: &str) {
        fs::write(self.root.join("installed"), version).unwrap();
    }

    fn installed(&self) -> String {
        fs::read_to_string(self.root.join("installed")).unwrap_or_default()
    }

    fn effects(&self) -> usize {
        fs::read_to_string(self.root.join("effects")).map_or(0, |text| text.lines().count())
    }

    async fn at(&self, stop: Stop) {
        if self.stop == Some(stop) {
            self.stopped.notify_one();
            std::future::pending::<()>().await;
        }
    }

    fn paths(&self) -> DesktopPaths {
        DesktopPaths::from_data_dir(&self.data)
    }

    /// Run until idle, or until the chosen stop drops everything.
    async fn run(&self) {
        tokio::select! {
            result = operations::run_until_idle(self, 8) => { result.unwrap(); }
            () = self.stopped.notified() => {}
        }
    }
}

fn locator(version: &str) -> Locator {
    Locator::Flatpak {
        scope: "user".to_owned(),
        reference: "app/org.example.Clock/x86_64/stable".to_owned(),
        origin: "example".to_owned(),
        commit: sha256_hex(version),
    }
}

impl OperationProvider for Store {
    async fn apply(&self, _plan: &Plan) -> Result<Observation, Failure> {
        Err(Failure::Known("unsupported_operation".to_owned()))
    }

    async fn observe(&self, _plan: &Plan) -> Observation {
        Observation::Unknown
    }

    async fn plan_update(&self, _request: &UpdateRequest) -> Result<UpdateDetails, Failure> {
        Ok(UpdateDetails {
            permission_changes: vec!["Adds: network".to_owned()],
            dependency_changes: vec!["Adds: example-runtime 2".to_owned()],
            download_bytes: Some(1_500_000),
            disk_bytes: Some(4_000_000),
            required_acknowledgements: vec!["new_permissions".to_owned()],
            warnings: vec!["This version asks for network access.".to_owned()],
            ..UpdateDetails::default()
        })
    }

    async fn prepare_update(&self, plan: &UpdatePlan) -> Result<(), Failure> {
        self.at(Stop::BeforePrepare).await;
        fs::write(self.root.join("prepared"), &plan.candidate_version).unwrap();
        if let Some(version) = self.change_on_prepare {
            self.install(version);
        }
        if self.cancel_on_prepare {
            let operation = find(&plan.operation_key).await;
            operations::cancel(&operation.public_key, operation.revision, None)
                .await
                .unwrap();
        }
        self.at(Stop::AfterPrepare).await;
        Ok(())
    }

    async fn apply_update(&self, plan: &UpdatePlan) -> Result<(), Failure> {
        self.at(Stop::BeforeEffect).await;
        let log = self.root.join("effects");
        let seen = fs::read_to_string(&log).unwrap_or_default();
        fs::write(log, format!("{seen}{}\n", plan.operation_key)).unwrap();
        if let Some(Failure::Known(code)) = &self.fail_apply {
            return Err(Failure::Known(code.clone()));
        }
        fs::write(self.root.join("leftover"), &plan.current_version).unwrap();
        self.install(&plan.candidate_version);
        self.at(Stop::AfterEffect).await;
        self.fail_apply.clone().map_or(Ok(()), Err)
    }

    async fn observe_update(&self, plan: &UpdatePlan) -> UpdateObservation {
        if self.offline {
            return UpdateObservation::Unavailable("test_offline");
        }
        match self.installed() {
            found if found == plan.current_version => UpdateObservation::Old,
            found if found == plan.candidate_version => UpdateObservation::New(UpdatedCopy {
                locator: locator(&found),
                inventory_digest: None,
                exports: Vec::new(),
            }),
            _ => UpdateObservation::Changed("changed_outside"),
        }
    }

    async fn discard_update(&self, _plan: &UpdatePlan) -> Result<(), Failure> {
        self.at(Stop::BeforeDiscard).await;
        let _ = fs::remove_file(self.root.join("prepared"));
        self.at(Stop::AfterDiscard).await;
        Ok(())
    }

    async fn retire_update(&self, _plan: &UpdatePlan) -> Result<(), Failure> {
        self.at(Stop::BeforeRetire).await;
        let _ = fs::remove_file(self.root.join("leftover"));
        let _ = fs::remove_file(self.root.join("prepared"));
        self.at(Stop::AfterRetire).await;
        Ok(())
    }

    fn workspace(&self) -> Option<&Path> {
        Some(&self.data)
    }

    fn applications(&self) -> Option<&Path> {
        Some(&self.root)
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

async fn row(key: &str) -> Installation {
    Installation::query()
        .filter(Installation::public_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

/// An installed app with a receipt on disk and one fresh update candidate.
async fn installed_app(store: &Store) -> (Installation, String) {
    let key = generate_key();
    let receipt = Receipt {
        receipt_version: 1,
        installation_key: key.clone(),
        operation_key: generate_key(),
        generation: 1,
        provider: "flatpak".to_owned(),
        profile: "flatpak-user".to_owned(),
        identity: ReceiptIdentity {
            native_id: "org.example.Clock".to_owned(),
            version: OLD.to_owned(),
            arch: "x86_64".to_owned(),
            channel: "stable".to_owned(),
        },
        origin: ReceiptOrigin {
            kind: "repository".to_owned(),
            label: "Example".to_owned(),
            source_key: None,
        },
        artifact_pin: sha256_hex(OLD),
        inventory_digest: None,
        locator: locator(OLD),
        exports: Vec::new(),
    };
    let digest = receipt_digest(&receipt).unwrap();
    write_receipt_in(&store.paths().app_dir(&key), &receipt).unwrap();
    let json = serde_json::to_string(&receipt).unwrap();
    let locator_json = serde_json::to_string(&receipt.locator).unwrap();
    let installation = Installation::factory()
        .named("Clock")
        .state({
            let digest = digest.clone();
            move |installation, _| {
                installation
                    .public_key(key.clone())
                    .provider("flatpak".to_owned())
                    .profile("flatpak-user".to_owned())
                    .native_id("org.example.Clock".to_owned())
                    .version(OLD.to_owned())
                    .channel("stable".to_owned())
                    .artifact_pin(sha256_hex(OLD))
                    .locator_json(Some(locator_json.clone()))
                    .receipt_json(Some(json.clone()))
                    .receipt_digest(Some(digest.clone()))
            }
        })
        .create()
        .await
        .unwrap();
    let candidate = sha256_hex(format!("decision:{}", installation.public_key));
    let expires = laravel::now().timestamp().as_second() + 3600;
    InstallationUpdate::factory()
        .state({
            let key = installation.public_key.clone();
            let candidate = candidate.clone();
            move |update, _| {
                update
                    .installation_key(key.clone())
                    .receipt_digest(Some(digest.clone()))
                    .valid_until(Some(laravel::time::Timestamp::from_second(expires).unwrap()))
                    .status("available".to_owned())
                    .candidate_version(Some(NEW.to_owned()))
                    .artifact_pin(Some(sha256_hex(NEW)))
                    .decision_digest(Some(candidate.clone()))
            }
        })
        .create()
        .await
        .unwrap();
    (installation, candidate)
}

async fn reviewed<P: OperationProvider>(provider: &P, installation: &Installation, candidate: &str) -> Operation {
    let intent = Intent {
        marker: "update".to_owned(),
        installation_key: Some(installation.public_key.clone()),
        expected_revision: Some(installation.revision),
        candidate_digest: Some(candidate.to_owned()),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_UPDATE, "Clock", intent)
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find(&operation.public_key).await
}

async fn confirm(operation: &Operation) -> Result<Operation, operations::OperationError> {
    operations::confirm(
        &operation.public_key,
        operation.revision,
        operation.plan_digest.as_deref().unwrap_or_default(),
        &["new_permissions".to_owned()],
    )
    .await
}

/// Restart the manager twice, then press "Check again".
async fn restart_twice_and_check(store: &Store, operation_key: &str) {
    let store = Store {
        stop: None,
        ..store.clone()
    };
    for _ in 0..2 {
        operations::recover_pending(Some(&store.data)).await.unwrap();
        store.run().await;
    }
    let operation = find(operation_key).await;
    if operation.state == "needs_repair" {
        operations::reconcile(operation_key, operation.revision).await.unwrap();
        store.run().await;
    }
}

fn assert_receipt_matches(store: &Store, row: &Installation) -> Receipt {
    let (bytes, receipt) = read_receipt_in(&store.paths().app_dir(&row.public_key)).unwrap();
    assert_eq!(row.receipt_digest.as_deref(), Some(sha256_hex(bytes).as_str()));
    assert_eq!(receipt.identity.version, row.version);
    receipt
}

async fn assert_new_version(store: &Store, before: &Installation, operation_key: &str) {
    let after = row(&before.public_key).await;
    assert_eq!((after.state.as_str(), after.version.as_str()), ("installed", NEW));
    assert_eq!(after.installed_at, before.installed_at);
    assert_eq!(after.created_by_operation_key, before.created_by_operation_key);
    assert_eq!(after.artifact_pin, sha256_hex(NEW));
    assert_eq!(assert_receipt_matches(store, &after).generation, 2);
    assert_eq!(find(operation_key).await.state, "succeeded");
    assert_eq!(store.installed(), NEW);
    assert_eq!(store.effects(), 1);
    assert!(!store.root.join("leftover").exists());
}

async fn assert_old_version(store: &Store, before: &Installation, operation_key: &str, code: &str) {
    let after = row(&before.public_key).await;
    assert_eq!((after.state.as_str(), after.version.as_str()), ("installed", OLD));
    assert_eq!(after.receipt_digest, before.receipt_digest);
    assert_eq!(assert_receipt_matches(store, &after).generation, 1);
    let operation = find(operation_key).await;
    assert_eq!(operation.state, "failed");
    assert_eq!(operation.error_code.as_deref(), Some(code));
    assert!(!store.root.join("prepared").exists());
}

#[laravel::test]
async fn an_update_changes_the_same_copy_once_after_a_double_confirm(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let store = Store::new(&temp);
    let (installation, candidate) = installed_app(&store).await;
    let review = reviewed(&store, &installation, &candidate).await;
    assert_eq!(review.state, "awaiting_review");
    assert_eq!(store.effects(), 0);
    let plan: Plan = serde_json::from_str(review.plan_json.as_deref().unwrap()).unwrap();
    let update = plan.update.unwrap();
    assert_eq!(update.current_version, OLD);
    assert_eq!(update.candidate_version, NEW);

    let (first, second) = tokio::join!(confirm(&review), confirm(&review));
    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    store.run().await;
    store.run().await;

    assert_new_version(&store, &installation, &review.public_key).await;
    assert_eq!(Installation::query().count().await?, 1);
    assert_eq!(InstallationUpdate::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn an_update_is_refused_when_its_facts_are_not_current(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let store = Store::new(&temp);
    let (installation, candidate) = installed_app(&store).await;

    let mut stale = row(&installation.public_key).await;
    stale.revision += 1;
    let refused = reviewed(&store, &stale, &candidate).await;
    assert_eq!(refused.error_code.as_deref(), Some("changed"));

    let refused = reviewed(&store, &installation, &"0".repeat(64)).await;
    assert_eq!(refused.error_code.as_deref(), Some("candidate_changed"));

    let real = AppImageProvider::new(&store.data, temp.path().join("applications"));
    let refused = reviewed(&real, &installation, &candidate).await;
    assert_eq!(refused.state, "failed");
    assert_eq!(refused.error_code.as_deref(), Some("provider_not_wired"));

    let review = reviewed(&store, &installation, &candidate).await;
    let key = review.public_key.clone();
    db::query!("UPDATE operations SET expires_at = '2020-01-01 00:00:00' WHERE public_key = {key}")
        .update()
        .await?;
    assert!(confirm(&review).await.is_err());

    let review = reviewed(&store, &installation, &candidate).await;
    confirm(&review).await.unwrap();
    db::query!("UPDATE installation_updates SET valid_until = '2020-01-01 00:00:00'")
        .update()
        .await?;
    store.run().await;
    assert_old_version(&store, &installation, &review.public_key, "candidate_changed").await;
    assert_eq!(store.effects(), 0);
    Ok(())
}

#[laravel::test]
async fn a_copy_changed_after_the_review_is_left_alone(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let store = Store::new(&temp);
    let (installation, candidate) = installed_app(&store).await;
    let review = reviewed(&store, &installation, &candidate).await;
    confirm(&review).await.unwrap();
    store.install("1.5.0");
    store.run().await;
    assert_old_version(&store, &installation, &review.public_key, "changed").await;
    assert_eq!((store.effects(), store.installed().as_str()), (0, "1.5.0"));

    store.install(OLD);
    let review = reviewed(&store, &row(&installation.public_key).await, &candidate).await;
    confirm(&review).await.unwrap();
    let racing = Store {
        change_on_prepare: Some(NEW),
        ..store.clone()
    };
    racing.run().await;
    assert_old_version(&store, &installation, &review.public_key, "changed").await;
    assert_eq!(store.effects(), 0);
    Ok(())
}

#[laravel::test]
async fn an_updating_app_refuses_every_other_action(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let mut store = Store::new(&temp);
    let (installation, candidate) = installed_app(&store).await;
    let review = reviewed(&store, &installation, &candidate).await;
    confirm(&review).await.unwrap();
    store.stop = Some(Stop::BeforeEffect);
    store.run().await;

    let busy = row(&installation.public_key).await;
    assert_eq!(busy.state, "updating");
    let paths = store.paths();
    let key = busy.public_key.clone();
    let record = LaunchRecord::from(row(&key).await);
    assert_eq!(
        launch_record(&paths, &store.root, &record).unwrap_err().code,
        "not_installed"
    );
    let check = plan_check(&paths, &store.root, &key, busy.revision).await.unwrap_err();
    assert_eq!(check.code, "busy");
    for mode in ["remove", "missing_entry", "forget"] {
        assert!(
            plan_remove(&paths, &store.root, &key, &generate_key(), busy.revision, mode)
                .await
                .is_err()
        );
    }
    let fake = TauriFake::new().with_data_dir(&store.data);
    let _tauri = app.swap(fake.handle());
    let before = Operation::query().count().await?;
    let revision = busy.revision.to_string();
    for (url, fields) in [
        (format!("/installations/{key}/launches"), vec![]),
        (format!("/installations/{key}/checks"), vec![]),
        ("/removal-plans".to_owned(), vec![("mode", "remove".to_owned())]),
        (
            "/update-plans".to_owned(),
            vec![("candidate_digest", candidate.clone())],
        ),
    ] {
        let mut form = vec![
            ("request_key", generate_key()),
            ("installation_key", key.clone()),
            ("revision", revision.clone()),
        ];
        form.extend(fields);
        app.post(&url).form(form).await.assert_redirect();
    }
    assert_eq!(Operation::query().count().await?, before);

    let page = app.get("/installed").await;
    page.assert_ok();
    let shown = page.assert_inertia();
    assert_eq!(
        shown
            .prop("installations.data.0.openUpdateKey")
            .and_then(|v| v.as_str()),
        Some(review.public_key.as_str())
    );
    for action in ["canOpen", "canCheck", "canRemove", "canUpdateCheck", "canRemoveMissing"] {
        assert_eq!(
            shown
                .prop(&format!("installations.data.0.{action}"))
                .and_then(|v| v.as_bool()),
            Some(false),
            "{action}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn a_stop_at_any_step_ends_as_the_old_or_the_new_version(_app: Application) -> laravel::Result<()> {
    for (stop, updated) in [
        (Stop::BeforePrepare, false),
        (Stop::AfterPrepare, false),
        (Stop::BeforeEffect, false),
        (Stop::AfterEffect, true),
        (Stop::BeforeRetire, true),
        (Stop::AfterRetire, true),
    ] {
        let temp = tempdir().unwrap();
        let mut store = Store::new(&temp);
        let (installation, candidate) = installed_app(&store).await;
        let review = reviewed(&store, &installation, &candidate).await;
        confirm(&review).await.unwrap();
        store.stop = Some(stop);
        store.run().await;
        assert_eq!(row(&installation.public_key).await.state, "updating", "{stop:?}");

        restart_twice_and_check(&store, &review.public_key).await;
        if updated {
            assert_new_version(&store, &installation, &review.public_key).await;
        } else {
            assert_old_version(&store, &installation, &review.public_key, "interrupted_update").await;
            assert_eq!(store.effects(), 0, "{stop:?}");
        }
    }
    Ok(())
}

#[laravel::test]
async fn a_stop_while_undoing_or_finishing_can_be_repeated(_app: Application) -> laravel::Result<()> {
    for stop in [
        Stop::BeforeDiscard,
        Stop::AfterDiscard,
        Stop::BeforeRetire,
        Stop::AfterRetire,
    ] {
        let temp = tempdir().unwrap();
        let mut store = Store::new(&temp);
        let (installation, candidate) = installed_app(&store).await;
        let review = reviewed(&store, &installation, &candidate).await;
        confirm(&review).await.unwrap();
        let undoing = matches!(stop, Stop::BeforeDiscard | Stop::AfterDiscard);
        store.stop = Some(if undoing { Stop::BeforeEffect } else { Stop::AfterEffect });
        store.run().await;

        // The first recovery is interrupted as well.
        operations::recover_pending(Some(&store.data)).await.unwrap();
        let operation = find(&review.public_key).await;
        operations::reconcile(&operation.public_key, operation.revision)
            .await
            .unwrap();
        store.stop = Some(stop);
        store.run().await;
        assert_eq!(find(&review.public_key).await.state, "reconciling", "{stop:?}");

        restart_twice_and_check(&store, &review.public_key).await;
        if undoing {
            assert_old_version(&store, &installation, &review.public_key, "interrupted_update").await;
        } else {
            assert_new_version(&store, &installation, &review.public_key).await;
        }
    }
    Ok(())
}

#[laravel::test]
async fn a_lost_result_is_read_back_and_never_repeated(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let mut store = Store::new(&temp);
    let (installation, candidate) = installed_app(&store).await;
    let review = reviewed(&store, &installation, &candidate).await;
    confirm(&review).await.unwrap();
    store.fail_apply = Some(Failure::Unknown("lost".to_owned()));
    store.run().await;
    assert_eq!(find(&review.public_key).await.state, "needs_repair");

    store.offline = true;
    restart_twice_and_check(&store, &review.public_key).await;
    assert_eq!(find(&review.public_key).await.state, "needs_repair");
    assert_eq!(row(&installation.public_key).await.state, "updating");

    store.offline = false;
    restart_twice_and_check(&store, &review.public_key).await;
    assert_new_version(&store, &installation, &review.public_key).await;
    Ok(())
}

#[laravel::test]
async fn a_failed_save_after_the_receipt_was_written_goes_either_way(_app: Application) -> laravel::Result<()> {
    for rolled_back in [false, true] {
        let temp = tempdir().unwrap();
        let store = Store::new(&temp);
        let (installation, candidate) = installed_app(&store).await;
        let review = reviewed(&store, &installation, &candidate).await;
        confirm(&review).await.unwrap();
        db::query!(
            "CREATE TRIGGER fail_save BEFORE UPDATE OF receipt_digest ON installations
             BEGIN SELECT RAISE(ABORT, 'disk full'); END"
        )
        .statement()
        .await?;
        store.run().await;
        let (_, receipt) = read_receipt_in(&store.paths().app_dir(&installation.public_key)).unwrap();
        assert_eq!(receipt.generation, 2);
        assert_eq!(row(&installation.public_key).await.version, OLD);
        assert_eq!(find(&review.public_key).await.state, "needs_repair");

        db::query!("DROP TRIGGER fail_save").statement().await?;
        if rolled_back {
            store.install(OLD);
        }
        restart_twice_and_check(&store, &review.public_key).await;
        if rolled_back {
            assert_old_version(&store, &installation, &review.public_key, "interrupted_update").await;
        } else {
            assert_new_version(&store, &installation, &review.public_key).await;
        }
    }
    Ok(())
}

#[laravel::test]
async fn an_app_changed_by_another_tool_meanwhile_can_be_checked_again(_app: Application) -> laravel::Result<()> {
    for (stop, recorded) in [(Stop::AfterEffect, OLD), (Stop::BeforeRetire, NEW)] {
        let temp = tempdir().unwrap();
        let mut store = Store::new(&temp);
        let (installation, candidate) = installed_app(&store).await;
        let review = reviewed(&store, &installation, &candidate).await;
        confirm(&review).await.unwrap();
        store.stop = Some(stop);
        store.run().await;
        store.install("3.0.0");
        restart_twice_and_check(&store, &review.public_key).await;

        let after = row(&installation.public_key).await;
        assert_eq!(
            (after.state.as_str(), after.version.as_str()),
            ("needs_repair", recorded)
        );
        assert_eq!(after.problem_code.as_deref(), Some("changed_outside"));
        assert_eq!(after.removal_mode(), Some("remove"));
        assert_receipt_matches(&store, &after);
        let operation = find(&review.public_key).await;
        assert_eq!(operation.state, "failed");
        assert_eq!(operation.error_code.as_deref(), Some("changed_during_update"));
        assert_eq!(store.effects(), 1);
    }
    Ok(())
}

#[laravel::test]
async fn cancel_failure_and_a_running_app_keep_the_old_version(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let store = Store::new(&temp);
    let (installation, candidate) = installed_app(&store).await;

    let review = reviewed(&store, &installation, &candidate).await;
    confirm(&review).await.unwrap();
    let running = app_lock(&store.paths(), &installation.public_key, false, false).unwrap();
    store.run().await;
    drop(running);
    assert_old_version(&store, &installation, &review.public_key, "in_use").await;
    assert_eq!(row(&installation.public_key).await.revision, installation.revision);

    let review = reviewed(&store, &installation, &candidate).await;
    confirm(&review).await.unwrap();
    let failing = Store {
        fail_apply: Some(Failure::Known("test_refused".to_owned())),
        ..store.clone()
    };
    failing.run().await;
    assert_old_version(&store, &installation, &review.public_key, "test_refused").await;

    let review = reviewed(&store, &row(&installation.public_key).await, &candidate).await;
    confirm(&review).await.unwrap();
    let cancelling = Store {
        cancel_on_prepare: true,
        ..store.clone()
    };
    cancelling.run().await;
    assert_eq!(find(&review.public_key).await.state, "cancelled");
    assert_eq!(row(&installation.public_key).await.state, "installed");
    assert_eq!(store.installed(), OLD);
    Ok(())
}

#[laravel::test]
async fn an_updating_app_without_an_operation_is_released_at_startup(_app: Application) -> laravel::Result<()> {
    let app = Installation::factory()
        .state(|installation, _| installation.state("updating".to_owned()))
        .create()
        .await?;
    operations::recover_pending(None).await.unwrap();
    let released = row(&app.public_key).await;
    assert_eq!(released.state, "needs_repair");
    assert_eq!(released.problem_code.as_deref(), Some("interrupted_update"));
    Ok(())
}

#[laravel::test]
async fn the_update_review_and_route_work_without_enabling_a_real_format(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let store = Store::new(&temp);
    let (installation, candidate) = installed_app(&store).await;
    let form = [
        ("request_key", generate_key()),
        ("installation_key", installation.public_key.clone()),
        ("revision", installation.revision.to_string()),
        ("candidate_digest", candidate),
    ];
    app.post("/update-plans").form(form.clone()).await.assert_not_found();

    let fake = TauriFake::new().with_data_dir(&store.data);
    let _tauri = app.swap(fake.handle());
    let response = app.post("/update-plans").form(form.clone()).await;
    response.assert_redirect();
    let location = response.header("location").unwrap().to_owned();
    let again = app.post("/update-plans").form(form).await;
    assert_eq!(again.header("location"), Some(location.as_str()));
    store.run().await;

    let page = app.get(&location).await;
    page.assert_ok();
    let shown = page.assert_inertia();
    let text = |path: &str| shown.prop(path).and_then(|value| value.as_str()).map(str::to_owned);
    assert_eq!(text("operation.review.update.currentVersion").as_deref(), Some(OLD));
    assert_eq!(text("operation.review.update.candidateVersion").as_deref(), Some(NEW));
    assert_eq!(text("operation.review.update.sourceLabel").as_deref(), Some("Example"));
    assert_eq!(
        text("operation.review.update.details.permissionChanges.0").as_deref(),
        Some("Adds: network")
    );
    assert_eq!(
        text("operation.review.requiredAcknowledgements.0").as_deref(),
        Some("new_permissions")
    );

    let page = app.get("/installed").await;
    assert_eq!(
        page.assert_inertia()
            .prop("installations.data.0.update.canPlan")
            .and_then(|value| value.as_bool()),
        Some(false)
    );
    Ok(())
}

#[laravel::test]
async fn open_uses_the_record_read_under_the_lock(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let store = Store::new(&temp);
    let (installation, _) = installed_app(&store).await;
    let paths = store.paths();
    let saved = rusqlite::Connection::open(&paths.database).unwrap();
    saved
        .execute_batch("CREATE TABLE installations (public_key, provider, state, receipt_json, receipt_digest)")
        .unwrap();
    saved
        .execute(
            "INSERT INTO installations VALUES (?1, 'flatpak', 'updating', NULL, NULL)",
            [&installation.public_key],
        )
        .unwrap();
    let read_earlier = LaunchRecord::from(installation);
    assert_eq!(read_earlier.state, "installed");
    let refused = launch_record(&paths, &store.root, &read_earlier).unwrap_err();
    assert_eq!(refused.code, "not_installed");
    Ok(())
}
