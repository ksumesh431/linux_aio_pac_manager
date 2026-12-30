//! Host package behavior against fake `apt-get` and `dpkg-query` tools.
//!
//! `AIO_HOST_ROOT` (debug builds only) points the host module at a temporary
//! folder, so these tests never read or change the real computer.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use app::models::{Installation, Operation};
use app::services::installations::AppImageProvider;
use app::services::launch::{self, LaunchRecord};
use app::services::library::{generate_key, read_receipt_in, sha256_hex};
use app::services::operations::{self, Intent, KIND_CHECK, KIND_INSTALL, KIND_REMOVE};
use app::services::packages::host::{HostManager, resolve};
use laravel::testing::prelude::*;
use tempfile::{TempDir, tempdir};

// One test at a time owns the environment variable.
static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const DPKG_QUERY: &str = r#"#!/bin/sh
[ -e "$AIO_HOST_ROOT/broken" ] && exit 2
case "$1" in
  -W)
    [ -e "$AIO_HOST_ROOT/installed" ] || { echo "no packages found" >&2; exit 1; }
    read -r version arch < "$AIO_HOST_ROOT/installed"
    printf 'install ok installed\t%s\t%s\n' "$version" "$arch" ;;
  -L) cat "$AIO_HOST_ROOT/files" ;;
esac
"#;

const APT_GET: &str = r#"#!/bin/sh
case "$*" in *no-install-recommends*|*install_weak_deps=False*) echo "a terminal install keeps recommended packages" >&2; exit 9;; esac
echo "$*" >> "$AIO_HOST_ROOT/calls"
case "$*" in
  "-s "*) echo "Inst desk-clock (1.0-1 local [amd64])" ;;
  *"remove"*) rm -f "$AIO_HOST_ROOT/installed" ;;
  *"install"*) cp "$AIO_HOST_ROOT/next" "$AIO_HOST_ROOT/installed" ;;
esac
"#;

struct FakeHost {
    root: PathBuf,
    _temp: Option<TempDir>,
    provider: AppImageProvider,
    _env: tokio::sync::MutexGuard<'static, ()>,
}

impl FakeHost {
    async fn new() -> Self {
        let temp = tempdir().unwrap();
        let mut host = Self::at(temp.path()).await;
        host._temp = Some(temp);
        host
    }

    async fn at(root: &Path) -> Self {
        let env = ENV_LOCK.lock().await;
        for dir in ["etc", "usr/bin", "usr/share/applications"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join("etc/os-release"), "ID=debian\nVERSION_CODENAME=trixie\n").unwrap();
        for (name, script) in [
            ("dpkg-query", DPKG_QUERY),
            ("apt-get", APT_GET),
            ("desk-clock", "#!/bin/sh\nexit 0\n"),
            ("desk-clock-2", "#!/bin/sh\nexit 0\n"),
        ] {
            let path = root.join("usr/bin").join(name);
            fs::write(&path, script).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // SAFETY: ENV_LOCK keeps every other test in this file out until this value is dropped.
        unsafe { std::env::set_var("AIO_HOST_ROOT", root) };
        let provider = AppImageProvider::new(root.join("data/com.kp.aiopacmanager"), root.join("data/applications"));
        let host = Self {
            root: root.to_path_buf(),
            _temp: None,
            provider,
            _env: env,
        };
        host.opens_with("desk-clock");
        host
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn data(&self) -> PathBuf {
        self.provider.paths.data_dir.clone()
    }

    /// What the fake package database reports as installed.
    fn installed(&self, version: &str, arch: &str) {
        fs::write(self.path("installed"), format!("{version} {arch}\n")).unwrap();
    }

    fn removed(&self) {
        fs::remove_file(self.path("installed")).unwrap();
    }

    /// Which program the installed package's menu entry starts.
    fn opens_with(&self, program: &str) {
        fs::write(
            self.path("files"),
            format!("/usr/bin/{program}\n/usr/share/applications/desk-clock.desktop\n"),
        )
        .unwrap();
        fs::write(
            self.path("usr/share/applications/desk-clock.desktop"),
            format!("[Desktop Entry]\nType=Application\nName=Desk Clock\nExec={program}\n"),
        )
        .unwrap();
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.path("calls")).unwrap_or_default()
    }

    fn app_dir(&self, key: &str) -> PathBuf {
        self.data().join("apps").join(key)
    }

    /// Install version `version` of a small package through the normal operation.
    async fn install(&self, version: &str, arch: &str) -> Operation {
        fs::write(self.path("next"), format!("{version} {arch}\n")).unwrap();
        let intake = generate_key();
        let staging = self.data().join("staging").join(&intake);
        fs::create_dir_all(&staging).unwrap();
        write_deb(&staging.join("input"), version, arch);
        let intent = Intent {
            marker: "install".to_owned(),
            provider: Some("deb".to_owned()),
            intake_key: Some(intake),
            source_name: Some("desk-clock.deb".to_owned()),
            source_sha256: Some(sha256_hex(fs::read(staging.join("input")).unwrap())),
            installation_key: Some(generate_key()),
            ..Intent::default()
        };
        self.run(KIND_INSTALL, intent).await
    }

    async fn check(&self, key: &str) -> Operation {
        self.run(KIND_CHECK, change_intent("check", &row(key).await)).await
    }

    async fn remove(&self, key: &str, mode: &str) -> Operation {
        self.run(KIND_REMOVE, change_intent(mode, &row(key).await)).await
    }

    /// Plan and confirm one operation. A plan that failed is returned as it is.
    async fn run(&self, kind: &str, intent: Intent) -> Operation {
        let planned = self.plan(kind, intent).await;
        if planned.state != operations::STATE_AWAITING_REVIEW {
            return planned;
        }
        self.confirm(&planned).await
    }

    async fn plan(&self, kind: &str, intent: Intent) -> Operation {
        let operation = operations::submit(&generate_key(), kind, "Desk Clock", intent)
            .await
            .unwrap();
        operations::run_until_idle(&self.provider, 8).await.unwrap();
        operation_row(&operation.public_key).await
    }

    async fn confirm(&self, planned: &Operation) -> Operation {
        let digest = planned.plan_digest.clone().unwrap();
        operations::confirm(&planned.public_key, planned.revision, &digest, &[])
            .await
            .unwrap();
        operations::run_until_idle(&self.provider, 8).await.unwrap();
        operation_row(&planned.public_key).await
    }

    fn open(&self, installation: Installation) -> Result<(), &'static str> {
        let paths = app::services::installations::paths_for(self.data());
        launch::launch_record(
            &paths,
            &self.path("data/applications"),
            &LaunchRecord::from(installation),
        )
        .map(|launched| {
            let _ = launched.wait();
        })
        .map_err(|error| error.code)
    }
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        // SAFETY: this value still holds ENV_LOCK.
        unsafe { std::env::remove_var("AIO_HOST_ROOT") };
    }
}

fn change_intent(mode: &str, installation: &Installation) -> Intent {
    Intent {
        marker: mode.to_owned(),
        installation_key: Some(installation.public_key.clone()),
        expected_revision: Some(installation.revision),
        mode: Some(mode.to_owned()),
        ..Intent::default()
    }
}

async fn row(key: &str) -> Installation {
    Installation::query()
        .filter(Installation::public_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn active_rows() -> Vec<Installation> {
    Installation::query()
        .filter(Installation::state.ne("removed"))
        .get()
        .await
        .unwrap()
        .into_iter()
        .collect()
}

async fn operation_row(key: &str) -> Operation {
    Operation::query()
        .filter(Operation::public_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

fn write_deb(path: &Path, version: &str, arch: &str) {
    let control = format!(
        "Package: desk-clock\nVersion: {version}\nArchitecture: {arch}\nMaintainer: Test <test@example.org>\nDescription: clock\n"
    );
    let mut bytes = b"!<arch>\n".to_vec();
    for (name, data) in [
        ("debian-binary", b"2.0\n".to_vec()),
        ("control.tar.gz", tar_gz("./control", control.as_bytes())),
        ("data.tar.gz", tar_gz("./usr/bin/desk-clock", b"#!/bin/sh\n")),
    ] {
        bytes.extend(
            format!(
                "{name:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
                0,
                0,
                0,
                "100644",
                data.len()
            )
            .into_bytes(),
        );
        bytes.extend(&data);
        if data.len() % 2 == 1 {
            bytes.push(b'\n');
        }
    }
    fs::write(path, bytes).unwrap();
}

fn tar_gz(name: &str, data: &[u8]) -> Vec<u8> {
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let mut builder = tar::Builder::new(encoder);
    let mut header = tar::Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o755);
    header.set_cksum();
    builder.append_data(&mut header, name, data).unwrap();
    builder.into_inner().unwrap().finish().unwrap()
}

async fn installed_clock(host: &FakeHost) -> Installation {
    let operation = host.install("1.0-1", "amd64").await;
    assert_eq!(
        operation.state,
        operations::STATE_SUCCEEDED,
        "{:?}",
        operation.error_code
    );
    let mut rows = active_rows().await;
    assert_eq!(rows.len(), 1);
    rows.remove(0)
}

#[laravel::test]
async fn an_outside_update_opens_and_check_records_it(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let installation = installed_clock(&host).await;
    let key = installation.public_key.clone();

    host.installed("2.0-1", "amd64");
    assert_eq!(host.open(row(&key).await), Ok(()), "an update must not block Open");

    host.opens_with("desk-clock-2");
    let operation = host.check(&key).await;
    assert_eq!(operation.state, operations::STATE_SUCCEEDED);
    let plan = operation.plan_json.clone().unwrap();
    assert!(plan.contains("\"status\":\"updated\""), "{plan}");
    assert!(plan.contains("1.0-1 → 2.0-1"), "{plan}");

    let updated = row(&key).await;
    assert_eq!(updated.state, "installed");
    assert_eq!(updated.version, "2.0-1");
    assert_eq!(updated.problem_code, None);
    assert_eq!(updated.revision, installation.revision + 1);
    let (bytes, receipt) = read_receipt_in(&host.app_dir(&key)).unwrap();
    assert_eq!(receipt.generation, 2);
    assert_eq!(receipt.identity.version, "2.0-1");
    assert_eq!(updated.receipt_digest, Some(sha256_hex(&bytes)));
    assert!(updated.locator_json.unwrap().contains("/usr/bin/desk-clock-2"));

    // Nothing changed since, so a second check keeps the revision.
    host.check(&key).await;
    assert_eq!(row(&key).await.revision, updated.revision);
    Ok(())
}

#[laravel::test]
async fn an_outside_update_can_be_removed_unless_it_changes_after_review(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let key = installed_clock(&host).await.public_key;
    host.installed("2.0-1", "amd64");
    let planned = host.plan(KIND_REMOVE, change_intent("remove", &row(&key).await)).await;
    assert_eq!(planned.state, operations::STATE_AWAITING_REVIEW);

    host.installed("3.0-1", "amd64");
    let refused = host.confirm(&planned).await;
    assert_eq!(refused.state, operations::STATE_FAILED);
    assert_eq!(refused.error_code.as_deref(), Some("changed"));
    assert_eq!(row(&key).await.state, "installed");
    assert!(!host.calls().contains("remove"));

    let removed = host.remove(&key, "remove").await;
    assert_eq!(removed.state, operations::STATE_SUCCEEDED, "{:?}", removed.error_code);
    assert_eq!(row(&key).await.state, "removed");
    assert!(host.calls().contains("remove desk-clock"));
    assert!(!host.app_dir(&key).exists());
    Ok(())
}

#[laravel::test]
async fn a_package_removed_outside_can_only_be_forgotten(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let key = installed_clock(&host).await.public_key;
    host.removed();
    assert_eq!(host.open(row(&key).await), Err("missing_package"));

    host.check(&key).await;
    let missing = row(&key).await;
    assert_eq!(missing.state, "needs_repair");
    assert_eq!(missing.problem_code.as_deref(), Some("missing_package"));
    assert_eq!(missing.removal_mode(), Some("forget"));

    // A file the manager did not create is kept.
    fs::write(host.app_dir(&key).join("notes.txt"), "mine").unwrap();
    let forgotten = host.remove(&key, "forget").await;
    assert_eq!(
        forgotten.state,
        operations::STATE_SUCCEEDED,
        "{:?}",
        forgotten.error_code
    );
    assert_eq!(row(&key).await.state, "removed");
    assert!(!host.app_dir(&key).exists());
    let kept = host.data().join("user-data").join(&key).join("kept-files/notes.txt");
    assert_eq!(fs::read_to_string(kept).unwrap(), "mine");
    assert!(
        !host.calls().contains("remove"),
        "forgetting must not run the package manager"
    );
    Ok(())
}

#[laravel::test]
async fn a_package_that_came_back_cannot_be_forgotten(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let key = installed_clock(&host).await.public_key;
    host.removed();
    host.check(&key).await;
    host.installed("1.0-1", "amd64");
    let refused = host.remove(&key, "forget").await;
    assert_eq!(refused.state, operations::STATE_FAILED);
    assert_eq!(refused.error_code.as_deref(), Some("present_again"));

    host.check(&key).await;
    let back = row(&key).await;
    assert_eq!((back.state.as_str(), back.problem_code), ("installed", None));
    Ok(())
}

#[laravel::test]
async fn an_unreadable_package_database_never_looks_like_a_removed_app(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let before = installed_clock(&host).await;
    fs::write(host.path("broken"), "").unwrap();
    assert_eq!(host.open(before.clone()), Err("host_query_failed"));
    let operation = host.check(&before.public_key).await;
    assert_eq!(operation.state, operations::STATE_SUCCEEDED);
    let after = row(&before.public_key).await;
    assert_eq!(after.state, "installed");
    assert_eq!(after.problem_code, None);
    assert_eq!(after.revision, before.revision);
    Ok(())
}

#[laravel::test]
async fn an_interrupted_removal_finishes_or_puts_the_app_back(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let key = installed_clock(&host).await.public_key;
    for (package_gone, expected_state, expected_problem) in [
        (false, "installed", Some("interrupted_removal")),
        (true, "removed", None),
    ] {
        let planned = host.plan(KIND_REMOVE, change_intent("remove", &row(&key).await)).await;
        // The manager stopped after it marked the row and before it finished.
        let digest = planned.plan_digest.clone().unwrap();
        operations::confirm(&planned.public_key, planned.revision, &digest, &[])
            .await
            .unwrap();
        let operation_key = planned.public_key.clone();
        laravel::db::query!("UPDATE operations SET state = 'needs_repair' WHERE public_key = {operation_key}")
            .update()
            .await?;
        laravel::db::query!("UPDATE installations SET state = 'removing' WHERE public_key = {key}")
            .update()
            .await?;
        if package_gone {
            host.removed();
        }
        let stopped = operation_row(&planned.public_key).await;
        operations::reconcile(&stopped.public_key, stopped.revision)
            .await
            .unwrap();
        operations::run_until_idle(&host.provider, 8).await.unwrap();
        let installation = row(&key).await;
        assert_eq!(installation.state, expected_state);
        assert_eq!(installation.problem_code.as_deref(), expected_problem);
        let finished = operation_row(&planned.public_key).await;
        assert_ne!(finished.state, operations::STATE_NEEDS_REPAIR);
    }
    Ok(())
}

#[laravel::test]
async fn an_interrupted_install_that_did_nothing_frees_the_app(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let key = installed_clock(&host).await.public_key;
    host.removed();
    laravel::db::query!("UPDATE installations SET state = 'pending' WHERE public_key = {key}")
        .update()
        .await?;
    laravel::db::query!("UPDATE operations SET state = 'needs_repair'")
        .update()
        .await?;
    let stopped = Operation::query().first().await?.unwrap();
    assert_eq!(stopped.installation_key.as_deref(), Some(key.as_str()));
    operations::reconcile(&stopped.public_key, stopped.revision)
        .await
        .unwrap();
    operations::run_until_idle(&host.provider, 8).await.unwrap();
    assert_eq!(row(&key).await.state, "removed");

    let again = host.install("1.0-1", "amd64").await;
    assert_eq!(again.state, operations::STATE_SUCCEEDED, "{:?}", again.error_code);
    Ok(())
}

#[laravel::test]
async fn a_row_that_v0_1_0_left_stuck_recovers_through_check(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let key = installed_clock(&host).await.public_key;
    host.installed("2.0-1", "amd64");
    // What the v0.1.0 check wrote for an updated host package.
    laravel::db::query!(
        "UPDATE installations SET state = 'needs_repair', problem_code = 'missing_entry' WHERE public_key = {key}"
    )
    .update()
    .await?;
    assert_eq!(row(&key).await.removal_mode(), Some("remove"));
    host.check(&key).await;
    let recovered = row(&key).await;
    assert_eq!(
        (recovered.state.as_str(), recovered.version.as_str()),
        ("installed", "2.0-1")
    );
    assert_eq!(host.open(recovered), Ok(()));
    Ok(())
}

#[laravel::test]
async fn a_newer_file_replaces_the_record_of_the_old_version(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let old = installed_clock(&host).await.public_key;
    let upgraded = host.install("2.0-1", "amd64").await;
    assert_eq!(upgraded.state, operations::STATE_SUCCEEDED, "{:?}", upgraded.error_code);
    assert!(
        upgraded
            .plan_json
            .unwrap()
            .contains("This replaces desk-clock 1.0-1 on this computer with 2.0-1 from your file.")
    );
    let rows = active_rows().await;
    assert_eq!(rows.len(), 1, "one host package must have one record");
    assert_eq!(rows[0].version, "2.0-1");
    assert_eq!(row(&old).await.state, "removed");
    assert!(!host.app_dir(&old).exists());
    Ok(())
}

#[laravel::test]
async fn an_install_after_an_outside_removal_is_not_blocked_by_the_old_record(
    _app: Application,
) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let old = installed_clock(&host).await.public_key;
    host.removed();
    let again = host.install("1.0-1", "amd64").await;
    assert_eq!(again.state, operations::STATE_SUCCEEDED, "{:?}", again.error_code);
    assert_eq!(row(&old).await.state, "removed");
    assert_eq!(active_rows().await.len(), 1);
    Ok(())
}

#[laravel::test]
async fn a_package_without_an_app_is_recorded_and_can_be_removed(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    fs::write(host.path("files"), "/usr/share/doc/desk-clock/copyright\n").unwrap();
    let operation = host.install("1.0-1", "all").await;
    assert_eq!(
        operation.state,
        operations::STATE_SUCCEEDED,
        "{:?}",
        operation.error_code
    );
    let installation = active_rows().await.remove(0);
    assert_eq!(installation.state, "needs_repair");
    assert_eq!(installation.problem_code.as_deref(), Some("no_entrypoint"));
    assert_eq!(installation.removal_mode(), Some("remove"));

    let removed = host.remove(&installation.public_key, "remove").await;
    assert_eq!(removed.state, operations::STATE_SUCCEEDED, "{:?}", removed.error_code);
    assert_eq!(row(&installation.public_key).await.state, "removed");
    Ok(())
}

#[laravel::test]
async fn a_receipt_file_that_was_written_before_a_stop_is_finished_by_check(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let key = installed_clock(&host).await.public_key;
    fs::remove_file(host.app_dir(&key).join("manifest.json")).unwrap();
    assert_eq!(host.open(row(&key).await), Err("missing_receipt"));
    host.check(&key).await;
    assert_eq!(host.open(row(&key).await), Ok(()));
    Ok(())
}

/// Like dnf5 5.2.17 on Fedora 43: without root it only plans a transaction it will not run.
const DNF5: &str = r#"#!/bin/sh
case "$*" in *no-install-recommends*|*install_weak_deps=False*) echo "a terminal install keeps recommended packages" >&2; exit 9;; esac
case "$*" in
  *--downloadonly*) ;;
  *) echo "The requested operation requires superuser privileges." >&2; exit 1 ;;
esac
for arg; do case "$arg" in --store=*) store=${arg#--store=} ;; esac; done
echo '{"rpms":[{"action":"Install","nevra":"desk-clock-0:1.0-1.x86_64"}]}' > "$store/transaction.json"
"#;

#[laravel::test]
async fn a_fedora_package_is_planned_without_root(_app: Application) -> laravel::Result<()> {
    let host = FakeHost::new().await;
    let rpm = "#!/bin/sh\necho \"package desk-clock is not installed\"; exit 1\n";
    for (name, script) in [("dnf5", DNF5), ("rpm", rpm)] {
        let path = host.path("usr/bin").join(name);
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let manager = HostManager::Dnf5 {
        release: "43".to_owned(),
    };

    let plan = resolve(
        &manager,
        &host.path("desk-clock.rpm"),
        "desk-clock",
        "1.0-1",
        "x86_64",
        &host.path("scratch"),
    )
    .await
    .unwrap();

    assert_eq!(plan.resolved, ["desk-clock-0:1.0-1.x86_64"]);
    Ok(())
}

/// Not a `laravel::test`: those roll their database back, and the desktop app must see this one.
#[ignore = "lab: prepares the folder for tests/e2e/outside_changes.py"]
#[test]
fn lab_prepare_an_installed_host_package() {
    let root = PathBuf::from(std::env::var("AIO_E2E_XDG_ROOT").expect("AIO_E2E_XDG_ROOT"));
    let application = app::configure().create();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(application.scope(async || {
            let host = FakeHost::at(&root).await;
            installed_clock(&host).await;
        }));
}
