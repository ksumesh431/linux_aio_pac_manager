//! A guest app whose container image or Podman is gone, with a fake `podman`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use app::models::{Installation, Operation};
use app::services::installations::AppImageProvider;
use app::services::library::{
    Locator, Receipt, ReceiptExport, ReceiptIdentity, ReceiptOrigin, generate_key, receipt_bytes, sha256_hex,
    write_receipt_in,
};
use app::services::operations::{self, Intent, KIND_CHECK, KIND_REMOVE};
use laravel::testing::prelude::*;
use tempfile::{TempDir, tempdir};

// One test at a time owns the environment variable.
static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct FakePodman {
    root: TempDir,
    provider: AppImageProvider,
    key: String,
    _env: tokio::sync::MutexGuard<'static, ()>,
}

impl FakePodman {
    /// One installed guest app whose image exists.
    async fn new() -> Self {
        let env = ENV_LOCK.lock().await;
        let root = tempdir().unwrap();
        let (key, operation) = (generate_key(), generate_key());
        let image = format!("sha256:{}", "1".repeat(64));
        let podman = root.path().join("podman");
        fs::write(
            &podman,
            format!(
                r#"#!/bin/sh
dir="{dir}"
[ -e "$dir/broken" ] && exit 125
case "$1 $2" in
  "image exists") [ -e "$dir/image" ] ;;
  "image inspect") echo '{{"Id":"{image}","Size":1,"Labels":{{"io.aiopac.manager":"aio-pac-manager","io.aiopac.operation":"{operation}","io.aiopac.installation":"{key}","io.aiopac.role":"installed"}}}}' ;;
  "image rm") rm -f "$dir/image" ;;
  *) exit 0 ;;
esac
"#,
                dir = root.path().display()
            ),
        )
        .unwrap();
        fs::set_permissions(&podman, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(root.path().join("image"), "").unwrap();
        // SAFETY: ENV_LOCK keeps every other test in this file out until this value is dropped.
        unsafe { std::env::set_var("AIO_GUEST_PODMAN", &podman) };

        let data = root.path().join("data");
        let applications = root.path().join("applications");
        let entry = b"[Desktop Entry]\nName=Guest Clock\n";
        fs::create_dir_all(&applications).unwrap();
        fs::write(applications.join("clock.desktop"), entry).unwrap();
        let receipt = Receipt {
            receipt_version: 1,
            installation_key: key.clone(),
            operation_key: operation,
            generation: 1,
            provider: "guest".to_owned(),
            profile: "fixture".to_owned(),
            identity: ReceiptIdentity {
                native_id: "desk-clock".to_owned(),
                version: "1.0-1".to_owned(),
                arch: "amd64".to_owned(),
                channel: "fixture".to_owned(),
            },
            origin: ReceiptOrigin {
                kind: "file".to_owned(),
                label: "Fixture".to_owned(),
                source_key: None,
            },
            artifact_pin: "a".repeat(64),
            inventory_digest: None,
            locator: Locator::Guest {
                image_id: image,
                profile_digest: "b".repeat(64),
                package_identity: "desk-clock".to_owned(),
                entry_id: "c".repeat(32),
                executable: vec!["/usr/bin/desk-clock".to_owned()],
                recipe_digest: None,
            },
            exports: vec![ReceiptExport {
                kind: "desktop".to_owned(),
                name: "clock.desktop".to_owned(),
                digest: sha256_hex(entry),
            }],
        };
        write_receipt_in(&data.join("apps").join(&key), &receipt).unwrap();
        let bytes = receipt_bytes(&receipt).unwrap();
        let (row_key, digest) = (key.clone(), sha256_hex(&bytes));
        Installation::factory()
            .state(move |installation, _| {
                installation
                    .public_key(row_key.clone())
                    .provider("guest".to_owned())
                    .profile("fixture".to_owned())
                    .receipt_json(Some(String::from_utf8(bytes.clone()).unwrap()))
                    .receipt_digest(Some(digest.clone()))
            })
            .create()
            .await
            .unwrap();
        Self {
            provider: AppImageProvider::new(&data, &applications),
            root,
            key,
            _env: env,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    async fn row(&self) -> Installation {
        Installation::query()
            .filter(Installation::public_key.eq(&self.key))
            .first()
            .await
            .unwrap()
            .unwrap()
    }

    async fn plan(&self, kind: &str, mode: &str) -> Operation {
        let row = self.row().await;
        let intent = Intent {
            marker: mode.to_owned(),
            installation_key: Some(row.public_key),
            expected_revision: Some(row.revision),
            mode: Some(mode.to_owned()),
            ..Intent::default()
        };
        let operation = operations::submit(&generate_key(), kind, "Guest Clock", intent)
            .await
            .unwrap();
        self.settle(&operation.public_key).await
    }

    async fn run(&self, kind: &str, mode: &str) -> Operation {
        let planned = self.plan(kind, mode).await;
        assert_eq!(
            planned.state,
            operations::STATE_AWAITING_REVIEW,
            "{:?}",
            planned.error_code
        );
        let digest = planned.plan_digest.clone().unwrap();
        operations::confirm(&planned.public_key, planned.revision, &digest, &[])
            .await
            .unwrap();
        self.settle(&planned.public_key).await
    }

    async fn settle(&self, key: &str) -> Operation {
        operations::run_until_idle(&self.provider, 8).await.unwrap();
        Operation::query()
            .filter(Operation::public_key.eq(key))
            .first()
            .await
            .unwrap()
            .unwrap()
    }
}

impl Drop for FakePodman {
    fn drop(&mut self) {
        // SAFETY: this value still holds ENV_LOCK.
        unsafe { std::env::remove_var("AIO_GUEST_PODMAN") };
    }
}

#[laravel::test]
async fn a_podman_failure_never_marks_the_app_as_missing(_app: Application) -> laravel::Result<()> {
    let podman = FakePodman::new().await;
    let before = podman.row().await;
    fs::write(podman.path("broken"), "").unwrap();
    let checked = podman.run(KIND_CHECK, "check").await;
    assert_eq!(checked.state, operations::STATE_SUCCEEDED);
    let after = podman.row().await;
    assert_eq!((after.state.as_str(), after.revision), ("installed", before.revision));
    Ok(())
}

#[laravel::test]
async fn a_missing_image_is_forgotten_and_a_returned_image_recovers(_app: Application) -> laravel::Result<()> {
    let podman = FakePodman::new().await;
    fs::remove_file(podman.path("image")).unwrap();
    podman.run(KIND_CHECK, "check").await;
    let missing = podman.row().await;
    assert_eq!(missing.problem_code.as_deref(), Some("missing_image"));
    assert_eq!(missing.removal_mode(), Some("forget"));

    fs::write(podman.path("image"), "").unwrap();
    podman.run(KIND_CHECK, "check").await;
    let back = podman.row().await;
    assert_eq!((back.state.as_str(), &back.problem_code), ("installed", &None));

    fs::remove_file(podman.path("image")).unwrap();
    podman.run(KIND_CHECK, "check").await;
    let forgotten = podman.run(KIND_REMOVE, "forget").await;
    assert_eq!(
        forgotten.state,
        operations::STATE_SUCCEEDED,
        "{:?}",
        forgotten.error_code
    );
    assert_eq!(podman.row().await.state, "removed");
    assert!(!podman.path("applications/clock.desktop").exists());
    assert!(!podman.path("data/apps").join(&podman.key).exists());
    Ok(())
}

#[laravel::test]
async fn a_guest_app_from_an_older_profile_can_be_removed(_app: Application) -> laravel::Result<()> {
    // The fixture receipt names a profile digest that no release contains.
    let podman = FakePodman::new().await;
    let removed = podman.run(KIND_REMOVE, "remove").await;
    assert_eq!(removed.state, operations::STATE_SUCCEEDED, "{:?}", removed.error_code);
    assert_eq!(podman.row().await.state, "removed");
    assert!(!podman.path("image").exists());
    Ok(())
}

#[laravel::test]
async fn an_interrupted_guest_removal_resolves_through_reconcile(_app: Application) -> laravel::Result<()> {
    for (image_gone, expected) in [(false, "installed"), (true, "removed")] {
        let podman = FakePodman::new().await;
        let planned = podman.plan(KIND_REMOVE, "remove").await;
        let (operation, key) = (planned.public_key.clone(), podman.key.clone());
        laravel::db::query!("UPDATE operations SET state = 'needs_repair' WHERE public_key = {operation}")
            .update()
            .await?;
        laravel::db::query!("UPDATE installations SET state = 'removing' WHERE public_key = {key}")
            .update()
            .await?;
        if image_gone {
            fs::remove_file(podman.path("image")).unwrap();
        }
        operations::reconcile(&operation, planned.revision).await.unwrap();
        let finished = podman.settle(&operation).await;
        assert_ne!(finished.state, operations::STATE_NEEDS_REPAIR);
        assert_eq!(podman.row().await.state, expected);
        assert_eq!(podman.path("applications/clock.desktop").exists(), !image_gone);
    }
    Ok(())
}
