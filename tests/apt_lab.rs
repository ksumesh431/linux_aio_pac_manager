//! Real signed-repository lab evidence for S12. Ignored in normal runs.

use std::process::Command;

fn podman() -> Command {
    Command::new("podman")
}

fn run(repo: &str, key: &str, image: &str, script: &str) -> std::process::Output {
    podman()
        .args([
            "run",
            "--rm",
            "--network=none",
            "--pull=never",
            "-v",
            &format!("{repo}:/repo:ro"),
            "-v",
            &format!("{key}:/key.asc:ro"),
            "--entrypoint",
            "/bin/sh",
            image,
            "-c",
            script,
        ])
        .output()
        .unwrap()
}

#[ignore = "lab: needs /tmp/aio-s12/repo, its public key and the Debian test image"]
#[test]
fn a_signed_local_repo_installs_a_native_package_and_reports_identity() {
    let repo = std::env::var("AIO_S12_REPO").unwrap_or_else(|_| "/tmp/aio-s12/repo".to_owned());
    let key = std::env::var("AIO_S12_KEY").unwrap_or_else(|_| "/tmp/aio-s12/public.asc".to_owned());
    let image = std::env::var("AIO_S12_IMAGE").unwrap_or_else(|_| "localhost/aio-debian-test:dev".to_owned());
    let output = run(
        &repo,
        &key,
        &image,
        r#"set -e
printf "deb [signed-by=/key.asc] file:///repo trixie main\n" > /tmp/aio.list
apt-get -o Dir::Etc::sourcelist=/tmp/aio.list -o Dir::Etc::sourceparts=- -o APT::Get::List-Cleanup=0 update >/dev/null 2>&1
apt-get -o Dir::Etc::sourcelist=/tmp/aio.list -o Dir::Etc::sourceparts=- -y install desk-clock >/dev/null 2>&1
dpkg-query -W -f='${Package}|${Version}|${Architecture}|${Status}\n' desk-clock
dpkg -S /usr/bin/desk-clock
test -f /usr/share/applications/desk-clock.desktop
"#,
    );
    assert!(
        output.status.success(),
        "apt install failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("desk-clock|1:1.2.3-1|amd64|install ok installed"));
    assert!(stdout.contains("desk-clock: /usr/bin/desk-clock"));
    assert_eq!(
        podman()
            .args([
                "ps",
                "-a",
                "--filter",
                "label=io.aiopac.manager=aio-pac-manager",
                "--format",
                "{{.Names}}",
            ])
            .output()
            .unwrap()
            .stdout
            .len(),
        0,
        "the disposable guest was not removed"
    );
}

fn copy_tree(source: &str, target: &str) {
    let status = Command::new("cp").args(["-a", source, target]).status().unwrap();
    assert!(status.success());
}

#[ignore = "lab: needs /tmp/aio-s12/repo, its public key and the Debian test image"]
#[test]
fn invalid_release_and_wrong_suite_are_rejected_without_host_changes() {
    let repo = std::env::var("AIO_S12_REPO").unwrap_or_else(|_| "/tmp/aio-s12/repo".to_owned());
    let key = std::env::var("AIO_S12_KEY").unwrap_or_else(|_| "/tmp/aio-s12/public.asc".to_owned());
    let image = std::env::var("AIO_S12_IMAGE").unwrap_or_else(|_| "localhost/aio-debian-test:dev".to_owned());
    let before = Command::new("dpkg-query").args(["-W", "desk-clock"]).output();
    let temp = tempfile::tempdir().unwrap();
    let bad = temp.path().join("repo");
    copy_tree(&repo, bad.to_str().unwrap());
    let inrelease = bad.join("dists/trixie/InRelease");
    let mut bytes = std::fs::read(&inrelease).unwrap();
    bytes.extend_from_slice(b"tampered");
    std::fs::write(&inrelease, bytes).unwrap();
    let output = run(
        bad.to_str().unwrap(),
        &key,
        &image,
        "printf \"deb [signed-by=/key.asc] file:///repo trixie main\\n\" >/tmp/aio.list; apt-get -o Dir::Etc::sourcelist=/tmp/aio.list -o Dir::Etc::sourceparts=- update",
    );
    assert!(!output.status.success(), "a tampered InRelease was accepted");
    let output = run(
        &repo,
        &key,
        &image,
        "printf \"deb [signed-by=/key.asc] file:///repo bookworm main\\n\" >/tmp/aio.list; apt-get -o Dir::Etc::sourcelist=/tmp/aio.list -o Dir::Etc::sourceparts=- update",
    );
    assert!(!output.status.success(), "a wrong suite was accepted");
    let after = Command::new("dpkg-query").args(["-W", "desk-clock"]).output();
    assert_eq!(
        before.as_ref().ok().map(|output| output.status.code()),
        after.as_ref().ok().map(|output| output.status.code())
    );
    if before.is_ok() {
        assert!(
            after.unwrap().status.code() != Some(0),
            "the host installed the fixture package"
        );
    }
}

#[ignore = "lab: needs /tmp/aio-s12/repo and the Debian test image"]
#[test]
fn a_local_deb_installs_without_a_repository_claim() {
    let repo = std::env::var("AIO_S12_REPO").unwrap_or_else(|_| "/tmp/aio-s12/repo".to_owned());
    let key = std::env::var("AIO_S12_KEY").unwrap_or_else(|_| "/tmp/aio-s12/public.asc".to_owned());
    let image = std::env::var("AIO_S12_IMAGE").unwrap_or_else(|_| "localhost/aio-debian-test:dev".to_owned());
    let output = run(
        &repo,
        &key,
        &image,
        r#"set -e
dpkg -i /repo/pool/main/d/desk-clock/desk-clock_1.2.3-1_amd64.deb >/dev/null 2>&1
dpkg-query -W -f='${Package}|${Version}|${Architecture}|${Status}\n' desk-clock
test -x /usr/bin/desk-clock
"#,
    );
    assert!(
        output.status.success(),
        "local dpkg install failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("desk-clock|1:1.2.3-1|amd64|install ok installed"));
}

#[ignore = "lab: needs /tmp/aio-s12/repo, its public key and the Debian test image"]
#[test]
fn the_signed_suite_to_index_to_artifact_chain_is_verified() {
    let repo = std::env::var("AIO_S12_REPO").unwrap_or_else(|_| "/tmp/aio-s12/repo".to_owned());
    let key = std::env::var("AIO_S12_KEY").unwrap_or_else(|_| "/tmp/aio-s12/public.asc".to_owned());
    let fingerprint = std::fs::read_to_string("/tmp/aio-s12/key.id")
        .expect("the fixture fingerprint is recorded")
        .trim()
        .to_owned();
    let public_key = std::fs::read_to_string(&key).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let inrelease = std::fs::read(format!("{repo}/dists/trixie/InRelease")).unwrap();
    let release = runtime
        .block_on(app::services::packages::apt::verify_inrelease_trusted(
            &public_key,
            &inrelease,
            scratch.path(),
            std::slice::from_ref(&fingerprint),
        ))
        .unwrap();
    assert_eq!(release.codename, "trixie");
    assert!(release.architectures.contains(&"amd64".to_owned()));
    let index_path = "main/binary-amd64/Packages.gz";
    let index = std::fs::read(format!("{repo}/dists/trixie/{index_path}")).unwrap();
    app::services::packages::apt::verify_index(&release, index_path, &index).unwrap();
    let decoded = flate2::read::GzDecoder::new(index.as_slice());
    let mut text = Vec::new();
    use std::io::Read as _;
    decoded.take(16 * 1024 * 1024).read_to_end(&mut text).unwrap();
    let offers = app::services::packages::apt::parse_packages(&text).unwrap();
    let offer = offers
        .iter()
        .find(|offer| offer.package == "desk-clock")
        .expect("the index has the fixture");
    let artifact = std::fs::read(format!("{repo}/{}", offer.filename)).unwrap();
    app::services::packages::apt::verify_artifact(offer, &artifact).unwrap();
    let inspected =
        app::services::packages::apt::inspect(std::path::Path::new(&format!("{repo}/{}", offer.filename))).unwrap();
    assert_eq!(inspected.package, "desk-clock");
    assert_eq!(inspected.version, "1:1.2.3-1");
    assert_eq!(inspected.sha256, offer.sha256);
    assert_eq!(
        app::services::packages::apt::normalize(&fixture_definition("bookworm"))
            .unwrap_err()
            .code,
        "wrong_suite"
    );
    let mut wrong_scope = app::services::packages::apt::normalize(&fixture_definition("trixie")).unwrap();
    wrong_scope.suite = "bookworm".to_owned();
    assert_eq!(
        app::services::packages::apt::verify_release_scope(&release, &wrong_scope)
            .unwrap_err()
            .code,
        "wrong_suite"
    );
    let tampered = String::from_utf8(inrelease.clone())
        .unwrap()
        .replace("Suite: trixie", "Suite: trixie-evil")
        .into_bytes();
    assert_eq!(
        runtime
            .block_on(app::services::packages::apt::verify_inrelease_trusted(
                &public_key,
                &tampered,
                scratch.path(),
                std::slice::from_ref(&fingerprint),
            ))
            .unwrap_err()
            .code,
        "signature_invalid"
    );
    assert_eq!(
        runtime
            .block_on(app::services::packages::apt::verify_inrelease_trusted(
                &public_key,
                &inrelease,
                scratch.path(),
                &["0".repeat(40)],
            ))
            .unwrap_err()
            .code,
        "untrusted_key"
    );
    let mut bad_index = index.clone();
    bad_index.extend_from_slice(b"x");
    assert_eq!(
        app::services::packages::apt::verify_index(&release, index_path, &bad_index)
            .unwrap_err()
            .code,
        "index_digest"
    );
    let mut bad_artifact = artifact.clone();
    bad_artifact.extend_from_slice(b"x");
    assert_eq!(
        app::services::packages::apt::verify_artifact(offer, &bad_artifact)
            .unwrap_err()
            .code,
        "artifact_size"
    );
}

fn fixture_definition(suite: &str) -> app::services::packages::apt::AptDefinition {
    app::services::packages::apt::AptDefinition {
        kind: "apt".to_owned(),
        profile: "debian".to_owned(),
        label: "Fixture".to_owned(),
        enabled: true,
        base_url: "https://fixture.example.invalid/debian".to_owned(),
        verification: app::services::packages::apt::AptVerification {
            scheme: "profile".to_owned(),
            key_id: "debian-archive".to_owned(),
            public_key: "fixture".to_owned(),
        },
        options: app::services::packages::apt::AptOptions {
            suite: suite.to_owned(),
            components: vec!["main".to_owned()],
            architectures: vec!["amd64".to_owned()],
        },
    }
}

#[ignore = "lab: needs rootless Podman and the pinned Debian test image"]
#[test]
fn a_repository_transaction_is_resolved_installed_and_observed() {
    use app::services::packages::apt;
    use app::services::packages::guest;

    let key =
        std::fs::read_to_string(std::env::var("AIO_S12_KEY").unwrap_or_else(|_| "/tmp/aio-s12/public.asc".to_owned()))
            .unwrap();
    let profile = guest::debian_profile();
    let image = runtime()
        .block_on(guest::inspect_image(&profile.test_image_reference))
        .unwrap();
    assert_eq!(image.id, profile.verified_test_image_digest);
    let scratch = tempfile::tempdir().unwrap();
    let repo = std::env::var("AIO_S12_REPO").unwrap_or_else(|_| "/tmp/aio-s12/repo".to_owned());
    let deb822 = "Types: deb\nURIs: file:///home/ubuntu/aio/repo\nSuites: trixie\nComponents: main\nArchitectures: amd64\nSigned-By: /home/ubuntu/aio/keyrings/debian-archive.asc\n";
    apt::prepare_scratch(scratch.path(), deb822, &key, "debian-archive").unwrap();
    let operation = "e".repeat(32);
    let installation = "f".repeat(32);
    let approved = vec!["desk-clock".to_owned(), "zenity".to_owned()];
    let mounts = [
        guest::InstallerMount {
            source: scratch.path().to_path_buf(),
            target: "/home/ubuntu/aio".to_owned(),
            read_only: false,
        },
        guest::InstallerMount {
            source: std::path::PathBuf::from(&repo),
            target: "/home/ubuntu/aio/repo".to_owned(),
            read_only: true,
        },
    ];
    let (plan, derived) = runtime()
        .block_on(apt::install_exact(&apt::AptInstallRequest {
            profile,
            image_id: &image.id,
            operation_key: &operation,
            installation_key: &installation,
            mounts: &mounts,
            package: "desk-clock",
            version: "1:1.2.3-1",
            approved: &approved,
        }))
        .unwrap();
    assert_eq!(plan.install, vec!["desk-clock"]);
    assert!(plan.remove.is_empty());
    assert_eq!(derived.labels["io.aiopac.profile"], profile.id);
    let observed = runtime()
        .block_on(apt::observe_image(&derived.id, "desk-clock"))
        .unwrap();
    assert_eq!(observed.package, "desk-clock");
    assert_eq!(observed.version, "1:1.2.3-1");
    assert_eq!(observed.architecture, "amd64");
    assert_eq!(
        observed.desktop_entry.as_deref(),
        Some("/usr/share/applications/desk-clock.desktop")
    );
    assert_eq!(observed.entry_command, Some(vec!["desk-clock".to_owned()]));
    assert_eq!(
        observed.executable_owner.as_deref(),
        Some("desk-clock: /usr/bin/desk-clock")
    );
    assert!(observed.files.contains(&"/usr/bin/desk-clock".to_owned()));
    let (containers, images) = runtime().block_on(guest::remove_owned(&operation)).unwrap();
    assert_eq!((containers, images), (0, 1));
    assert!(runtime().block_on(guest::owned_images(&operation)).unwrap().is_empty());
    assert!(
        runtime()
            .block_on(guest::owned_containers(&installation))
            .unwrap()
            .is_empty()
    );
    let leftover = Command::new("podman")
        .args([
            "ps",
            "-a",
            "--filter",
            &format!("label=io.aiopac.operation={operation}"),
            "--format",
            "{{.Names}}",
        ])
        .output()
        .unwrap();
    assert_eq!(leftover.stdout.len(), 0);
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[ignore = "lab: needs rootless Podman and the pinned Debian test image"]
#[test]
fn unapproved_removals_unsatisfied_all_dependencies_and_changed_artifacts_are_rejected() {
    use app::services::packages::apt;
    use app::services::packages::guest;

    let key =
        std::fs::read_to_string(std::env::var("AIO_S12_KEY").unwrap_or_else(|_| "/tmp/aio-s12/public.asc".to_owned()))
            .unwrap();
    let repo = std::env::var("AIO_S12_REPO").unwrap_or_else(|_| "/tmp/aio-s12/repo".to_owned());
    let profile = guest::debian_profile();
    let image = runtime()
        .block_on(guest::inspect_image(&profile.test_image_reference))
        .unwrap();
    let deb822 = "Types: deb\nURIs: file:///home/ubuntu/aio/repo\nSuites: trixie\nComponents: main\nArchitectures: amd64\nSigned-By: /home/ubuntu/aio/keyrings/debian-archive.asc\n";

    let attempt = |operation: &str, package: &str, version: &str, approved: Vec<String>, repo: &str| {
        let scratch = tempfile::tempdir().unwrap();
        apt::prepare_scratch(scratch.path(), deb822, &key, "debian-archive").unwrap();
        let mounts = [
            guest::InstallerMount {
                source: scratch.path().to_path_buf(),
                target: "/home/ubuntu/aio".to_owned(),
                read_only: false,
            },
            guest::InstallerMount {
                source: std::path::PathBuf::from(repo),
                target: "/home/ubuntu/aio/repo".to_owned(),
                read_only: true,
            },
        ];
        let result = runtime().block_on(apt::install_exact(&apt::AptInstallRequest {
            profile,
            image_id: &image.id,
            operation_key: operation,
            installation_key: &"a".repeat(32),
            mounts: &mounts,
            package,
            version,
            approved: &approved,
        }));
        let _ = &scratch;
        result
    };

    let error = attempt(
        &"1".repeat(32),
        "desk-clock-conflict",
        "9.9-1",
        vec!["desk-clock-conflict".to_owned()],
        &repo,
    )
    .unwrap_err();
    assert!(matches!(error.code, "unapproved_transaction" | "resolve_failed"));
    let error = attempt(
        &"2".repeat(32),
        "desk-clock-all",
        "2.0-1",
        vec!["desk-clock-all".to_owned()],
        &repo,
    )
    .unwrap_err();
    assert_eq!(error.code, "resolve_failed");

    let changed = tempfile::tempdir().unwrap();
    let changed_repo = changed.path().join("repo");
    copy_tree(&repo, changed_repo.to_str().unwrap());
    let original = changed_repo.join("pool/main/d/desk-clock/desk-clock_1.2.3-1_amd64.deb");
    let other = changed_repo.join("pool/main/d/desk-clock-conflict/desk-clock-conflict_9.9-1_amd64.deb");
    std::fs::copy(other, &original).unwrap();
    let error = attempt(
        &"3".repeat(32),
        "desk-clock",
        "1:1.2.3-1",
        vec!["desk-clock".to_owned(), "zenity".to_owned()],
        changed_repo.to_str().unwrap(),
    )
    .unwrap_err();
    assert!(matches!(error.code, "install_failed" | "resolve_failed"));

    let observed = runtime().block_on(apt::observe_image(&image.id, "desk-clock"));
    assert_eq!(observed.unwrap_err().code, "not_installed");
    let containers = Command::new("podman")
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
    assert_eq!(String::from_utf8_lossy(&containers.stdout).trim(), "");
}

#[ignore = "lab: needs rootless Podman, a display and the pinned Debian test image"]
#[test]
fn the_installed_entry_launches_from_the_derived_image() {
    use app::services::packages::apt;
    use app::services::packages::guest;

    if std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_none() {
        eprintln!("no display in this host; the GTK/Qt launch cell is not exercised here");
        return;
    }
    let key =
        std::fs::read_to_string(std::env::var("AIO_S12_KEY").unwrap_or_else(|_| "/tmp/aio-s12/public.asc".to_owned()))
            .unwrap();
    let repo = std::env::var("AIO_S12_REPO").unwrap_or_else(|_| "/tmp/aio-s12/repo".to_owned());
    let profile = guest::debian_profile();
    let image = runtime()
        .block_on(guest::inspect_image(&profile.test_image_reference))
        .unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let deb822 = "Types: deb\nURIs: file:///home/ubuntu/aio/repo\nSuites: trixie\nComponents: main\nArchitectures: amd64\nSigned-By: /home/ubuntu/aio/keyrings/debian-archive.asc\n";
    apt::prepare_scratch(scratch.path(), deb822, &key, "debian-archive").unwrap();
    let operation = "9".repeat(32);
    let installation = "8".repeat(32);
    let mounts = [
        guest::InstallerMount {
            source: scratch.path().to_path_buf(),
            target: "/home/ubuntu/aio".to_owned(),
            read_only: false,
        },
        guest::InstallerMount {
            source: std::path::PathBuf::from(&repo),
            target: "/home/ubuntu/aio/repo".to_owned(),
            read_only: true,
        },
    ];
    let (_, derived) = runtime()
        .block_on(apt::install_exact(&apt::AptInstallRequest {
            profile,
            image_id: &image.id,
            operation_key: &operation,
            installation_key: &installation,
            mounts: &mounts,
            package: "desk-clock",
            version: "1:1.2.3-1",
            approved: &["desk-clock".to_owned(), "zenity".to_owned()],
        }))
        .unwrap();
    let observed = runtime()
        .block_on(apt::observe_image(&derived.id, "desk-clock"))
        .unwrap();
    assert_eq!(observed.entry_command, Some(vec!["desk-clock".to_owned()]));
    let home = tempfile::tempdir().unwrap();
    let launched = guest::launch_for(
        profile,
        &guest::LaunchSpec {
            image_id: derived.id.clone(),
            operation_key: operation.clone(),
            installation_key: installation.clone(),
            home: home.path().join("home"),
            executable: vec!["/usr/bin/desk-clock".to_owned()],
            arguments: Vec::new(),
        },
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_secs(3));
    let mut launched = launched;
    assert!(launched.child.try_wait().unwrap().is_none(), "the GTK entry exited");
    assert_eq!(
        runtime()
            .block_on(guest::running_instances(&installation))
            .unwrap()
            .len(),
        1
    );
    if let Ok(path) = std::env::var("AIO_S12_SCREENSHOT_GTK") {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let _ = Command::new("spectacle").args(["-b", "-n", "-o", &path]).status();
    }
    let _ = launched.child.kill();
    let _ = launched.child.wait();
    runtime().block_on(guest::stop_instance(&launched.name)).unwrap();

    let qt_code = "from PyQt5.QtWidgets import QApplication, QLabel; import sys; app=QApplication(sys.argv); w=QLabel('AIO Qt guest'); w.setWindowTitle('AIO Qt guest'); w.resize(420, 180); w.show(); app.exec_()";
    let qt = guest::launch_for(
        profile,
        &guest::LaunchSpec {
            image_id: derived.id.clone(),
            operation_key: operation.clone(),
            installation_key: installation.clone(),
            home: home.path().join("qt-home"),
            executable: vec![
                "/usr/bin/python3".to_owned(),
                "-c".to_owned(),
                qt_code.to_owned(),
                "-platform".to_owned(),
                "wayland".to_owned(),
            ],
            arguments: Vec::new(),
        },
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_secs(3));
    let mut qt = qt;
    assert!(qt.child.try_wait().unwrap().is_none(), "the Qt guest exited");
    if let Ok(path) = std::env::var("AIO_S12_SCREENSHOT_QT") {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let _ = Command::new("spectacle").args(["-b", "-n", "-o", &path]).status();
    }
    let _ = qt.child.kill();
    let _ = qt.child.wait();
    runtime().block_on(guest::stop_instance(&qt.name)).unwrap();
    let (_, images) = runtime().block_on(guest::remove_owned(&operation)).unwrap();
    assert_eq!(images, 1);
    assert!(
        runtime()
            .block_on(guest::owned_containers(&operation))
            .unwrap()
            .is_empty()
    );
    assert!(runtime().block_on(guest::owned_images(&operation)).unwrap().is_empty());
}
