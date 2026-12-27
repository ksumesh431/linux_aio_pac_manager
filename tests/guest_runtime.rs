use std::time::Duration;

use app::services::packages::guest;

static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
use app::services::runner::{CommandSpec, Program, RunnerAction, RunnerError};

fn script(body: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("aio-guest-{}", app::services::library::generate_key()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("podman");
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    (root, path)
}

#[test]
fn the_runner_passes_arguments_separately_and_enforces_a_deadline() {
    let (root, path) = script("#!/bin/sh\nprintf '%s|' \"$@\"\n");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut spec =
        CommandSpec::new(RunnerAction::Query, Program::Podman).args(["one".to_owned(), "two words".to_owned()]);
    spec.executable = Some(path.clone());
    let output = runtime.block_on(app::services::runner::run(&spec)).unwrap();
    assert_eq!(output.stdout, "one|two words|");
    let slow = script("#!/bin/sh\nsleep 5\n");
    let mut spec = CommandSpec::new(RunnerAction::Query, Program::Podman);
    spec.executable = Some(slow.1);
    spec.timeout = Duration::from_millis(100);
    assert_eq!(
        runtime.block_on(app::services::runner::run(&spec)).unwrap_err(),
        RunnerError::Timeout
    );
    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(slow.0);
}

#[test]
fn guest_labels_names_and_image_identity_are_strict() {
    let operation = "a".repeat(32);
    let installation = "b".repeat(32);
    let labels = guest::labels(&operation, &installation, "launch");
    assert!(
        labels
            .iter()
            .any(|(key, value)| key == "io.aiopac.role" && value == "launch")
    );
    assert!(
        labels
            .iter()
            .any(|(key, value)| key == "io.aiopac.profileDigest" && value == &guest::profile_digest())
    );
    assert!(guest::container_name("launch", &operation, &installation).is_ok());
    assert!(guest::container_name("../../shell", &operation, &installation).is_err());
    assert!(!guest::valid_image_id("sha256:1234"));
}

#[test]
fn an_unavailable_engine_and_wrong_image_are_distinct_failures() {
    let _guard = ENV_LOCK.blocking_lock();
    let (root, fake) = script(
        "#!/bin/sh\ncase \"$1 $2\" in\n  'version --format') echo 5.8.6;;\n  'info --format') echo '{\"host\":{\"security\":{\"rootless\":true},\"arch\":\"amd64\"},\"store\":{\"graphDriverName\":\"overlay\"}}';;\n  'image exists') exit 0;;\n  'image inspect') echo '{\"Id\":\"sha256:1111111111111111111111111111111111111111111111111111111111111111\",\"Size\":1,\"Labels\":{}}';;\n  *) exit 0;;\nesac\n",
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    unsafe { std::env::set_var("AIO_GUEST_PODMAN", &fake) };
    let error = runtime
        .block_on(guest::verify_image(
            "fixture",
            &format!("sha256:{}", "2".repeat(64)),
            &[],
        ))
        .unwrap_err();
    assert_eq!(error.code, "image_identity");
    let error = runtime
        .block_on(guest::verify_image(
            "fixture",
            &format!("sha256:{}", "1".repeat(64)),
            &[("io.aiopac.manager".to_owned(), "foreign".to_owned())],
        ))
        .unwrap_err();
    assert_eq!(error.code, "image_identity");
    unsafe { std::env::set_var("AIO_GUEST_PODMAN", root.join("missing")) };
    let capability = runtime.block_on(guest::capability());
    assert!(!capability.available);
    assert_eq!(capability.reason_code, Some("provider_unavailable"));
    unsafe { std::env::remove_var("AIO_GUEST_PODMAN") };
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_launch_integrates_host_network_home_and_session() {
    let _guard = ENV_LOCK.blocking_lock();
    let args_file = std::env::temp_dir().join(format!("aio-launch-args-{}", app::services::library::generate_key()));
    let (root, fake) = script(&format!(
        "#!/bin/sh\ncase \"$1 $2\" in\n  'container inspect') exit 1;;\n  'start '*) exit 0;;\n  exec*) exit 0;;\n  create*) printf '%s ' \"$@\" > {};;\nesac\nexit 0\n",
        args_file.display()
    ));
    unsafe { std::env::set_var("AIO_GUEST_PODMAN", &fake) };
    let home = std::env::temp_dir().join(format!("aio-private-home-{}", app::services::library::generate_key()));
    let launched = guest::launch(&guest::LaunchSpec {
        image_id: format!("sha256:{}", "1".repeat(64)),
        operation_key: "a".repeat(32),
        installation_key: "b".repeat(32),
        home: home.clone(),
        executable: vec!["zenity".to_owned(), "--info".to_owned()],
        arguments: Vec::new(),
    })
    .unwrap();
    let _ = launched.wait();
    unsafe { std::env::remove_var("AIO_GUEST_PODMAN") };
    let args = std::fs::read_to_string(&args_file).unwrap();
    assert!(args.contains("--network=host"));
    assert!(!args.contains("--network=none"));
    assert!(args.contains("--pull=never"));
    assert!(!args.contains("--privileged"));
    assert!(!args.contains("--rm"));
    assert!(args.contains("/bin/sleep"));
    if let Ok(home) = std::env::var("HOME") {
        assert!(args.contains(&format!("{home}:/home/ubuntu:rw")));
        assert!(args.contains(&format!("--env HOME={home}")));
    }
    if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR") {
        assert!(args.contains(&format!("{runtime}:/run/user/1000:rw")));
    }
    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(home);
    let _ = std::fs::remove_file(args_file);
}

#[ignore = "lab: needs rootless Podman and the pinned GUI test image"]
#[test]
fn two_guest_instances_share_the_base_and_clean_up_exactly() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let capability = runtime.block_on(guest::capability());
    assert!(
        capability.available,
        "guest engine unavailable: {:?}",
        capability.reason_code
    );
    let image = runtime
        .block_on(guest::inspect_image(&guest::profile().test_image_reference))
        .unwrap();
    assert_eq!(image.id, guest::profile().verified_test_image_digest);
    let operation_a = "a".repeat(32);
    let operation_b = "b".repeat(32);
    let installation_a = "c".repeat(32);
    let installation_b = "d".repeat(32);
    let first = runtime
        .block_on(guest::create_transient(&image.id, &operation_a, &installation_a))
        .unwrap();
    let second = runtime
        .block_on(guest::create_transient(&image.id, &operation_b, &installation_b))
        .unwrap();
    let derived_a = runtime
        .block_on(guest::commit_image(&first, &operation_a, &installation_a, 1))
        .unwrap();
    let derived_b = runtime
        .block_on(guest::commit_image(&second, &operation_b, &installation_b, 1))
        .unwrap();
    assert_ne!(derived_a.id, derived_b.id);
    assert!(runtime.block_on(guest::image_layers(&derived_a.id)).unwrap().len() >= 2);
    runtime.block_on(guest::remove_container(&first)).unwrap();
    runtime.block_on(guest::remove_container(&second)).unwrap();
    let home_a = std::env::temp_dir().join(format!("aio-guest-home-a-{}", app::services::library::generate_key()));
    let home_b = std::env::temp_dir().join(format!("aio-guest-home-b-{}", app::services::library::generate_key()));
    let launched_a = guest::launch(&guest::LaunchSpec {
        image_id: derived_a.id.clone(),
        operation_key: operation_a.clone(),
        installation_key: installation_a.clone(),
        home: home_a.clone(),
        executable: vec![
            "zenity".to_owned(),
            "--info".to_owned(),
            "--text=AIO guest A".to_owned(),
        ],
        arguments: Vec::new(),
    })
    .unwrap();
    let launched_b = guest::launch(&guest::LaunchSpec {
        image_id: derived_b.id.clone(),
        operation_key: operation_b.clone(),
        installation_key: installation_b.clone(),
        home: home_b.clone(),
        executable: vec![
            "zenity".to_owned(),
            "--info".to_owned(),
            "--text=AIO guest B".to_owned(),
        ],
        arguments: Vec::new(),
    })
    .unwrap();
    let mut running_a = Vec::new();
    let mut running_b = Vec::new();
    for _ in 0..40 {
        running_a = runtime.block_on(guest::running_instances(&installation_a)).unwrap();
        running_b = runtime.block_on(guest::running_instances(&installation_b)).unwrap();
        if !running_a.is_empty() && !running_b.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    assert_eq!(running_a.len(), 1);
    assert_eq!(running_b.len(), 1);
    assert!(
        running_a[0]
            .image_id
            .contains(derived_a.id.trim_start_matches("sha256:"))
    );
    runtime.block_on(guest::stop_instance(&launched_a.name)).unwrap();
    let _ = launched_a.wait();
    runtime
        .block_on(guest::remove_image(&derived_a.id, &installation_a))
        .unwrap();
    assert_eq!(
        runtime
            .block_on(guest::running_instances(&installation_b))
            .unwrap()
            .len(),
        1
    );
    runtime.block_on(guest::stop_instance(&launched_b.name)).unwrap();
    let _ = launched_b.wait();
    runtime
        .block_on(guest::remove_image(&derived_b.id, &installation_b))
        .unwrap();
    assert!(
        runtime
            .block_on(guest::running_instances(&installation_a))
            .unwrap()
            .is_empty()
    );
    assert!(
        runtime
            .block_on(guest::running_instances(&installation_b))
            .unwrap()
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(home_a);
    let _ = std::fs::remove_dir_all(home_b);
}

#[test]
fn the_launch_record_binds_the_guest_image_and_host_home() {
    let _guard = ENV_LOCK.blocking_lock();
    let args_file = std::env::temp_dir().join(format!("aio-guest-launch-{}", app::services::library::generate_key()));
    let image_id = format!("sha256:{}", "1".repeat(64));
    let operation = "a".repeat(32);
    let installation = "b".repeat(32);
    let labels: std::collections::BTreeMap<_, _> = guest::labels(&operation, &installation, "installed")
        .into_iter()
        .collect();
    let label_json = serde_json::to_string(&labels).unwrap();
    let body = format!(
        r#"#!/bin/sh
if [ "$1" = "image" ] && [ "$2" = "inspect" ]; then
  echo '{{"Id":"{image_id}","Size":1,"Labels":{label_json}}}'
elif [ "$1" = "container" ] && [ "$2" = "inspect" ]; then
  exit 1
elif [ "$1" = "create" ]; then
  printf '%s ' "$@" > {args}
fi
exit 0
"#,
        args = args_file.display()
    );
    let (root, fake) = script(&body);
    unsafe { std::env::set_var("AIO_GUEST_PODMAN", &fake) };
    let temp = std::env::temp_dir().join(format!("aio-guest-receipt-{}", app::services::library::generate_key()));
    let paths = app::services::library::DesktopPaths::from_data_dir(&temp);
    std::fs::create_dir_all(&paths.apps).unwrap();
    let app_dir = paths.app_dir(&installation);
    std::fs::create_dir_all(&app_dir).unwrap();
    let receipt = app::services::library::Receipt {
        receipt_version: 1,
        installation_key: installation.clone(),
        operation_key: operation.clone(),
        generation: 1,
        provider: guest::PROVIDER.to_owned(),
        profile: guest::PROFILE.to_owned(),
        identity: app::services::library::ReceiptIdentity {
            native_id: "org.example.GuestClock".to_owned(),
            version: "1.0.0".to_owned(),
            arch: "x86_64".to_owned(),
            channel: "test".to_owned(),
        },
        origin: app::services::library::ReceiptOrigin {
            kind: "source".to_owned(),
            label: "Guest fixture".to_owned(),
            source_key: None,
        },
        artifact_pin: app::services::library::sha256_hex("artifact"),
        inventory_digest: None,
        locator: app::services::library::Locator::Guest {
            image_id: image_id.clone(),
            profile_digest: guest::profile_digest(),
            package_identity: "fixture".to_owned(),
            entry_id: "e".repeat(32),
            executable: vec!["zenity".to_owned(), "--info".to_owned()],
            recipe_digest: None,
        },
        exports: Vec::new(),
    };
    app::services::library::write_receipt_in(&app_dir, &receipt).unwrap();
    let digest = app::services::library::receipt_digest(&receipt).unwrap();
    let record = app::services::launch::LaunchRecord {
        installation_key: installation.clone(),
        provider: guest::PROVIDER.to_owned(),
        state: "installed".to_owned(),
        receipt_json: Some(serde_json::to_string(&receipt).unwrap()),
        receipt_digest: Some(digest),
    };
    let launched = app::services::launch::launch_with(&paths, &temp, &record, true).unwrap();
    let _ = launched.wait();
    unsafe { std::env::remove_var("AIO_GUEST_PODMAN") };
    let args = std::fs::read_to_string(&args_file).unwrap();
    assert!(args.contains("--network=host"));
    if let Ok(home) = std::env::var("HOME") {
        assert!(args.contains(&format!("{home}:/home/ubuntu:rw")));
    } else {
        assert!(args.contains(&format!(
            "{}:/home/ubuntu:rw",
            paths.user_data.join(&installation).display()
        )));
    }
    assert!(args.contains("--pull=never"));
    assert!(!args.contains("--privileged"));
    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(temp);
    let _ = std::fs::remove_file(args_file);
}

#[ignore = "lab: needs rootless Podman and the pinned GUI test image"]
#[test]
fn an_interrupted_guest_operation_is_recovered_only_by_its_labels() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let capability = runtime.block_on(guest::capability());
    assert!(
        capability.available,
        "guest engine unavailable: {:?}",
        capability.reason_code
    );
    let image = runtime
        .block_on(guest::inspect_image(&guest::profile().test_image_reference))
        .unwrap();
    let operation_a = "a".repeat(32);
    let operation_b = "b".repeat(32);
    let installation_a = "c".repeat(32);
    let installation_b = "d".repeat(32);
    let first = runtime
        .block_on(guest::create_transient(&image.id, &operation_a, &installation_a))
        .unwrap();
    let second = runtime
        .block_on(guest::create_transient(&image.id, &operation_b, &installation_b))
        .unwrap();
    runtime
        .block_on(guest::commit_image(&first, &operation_a, &installation_a, 1))
        .unwrap();
    runtime
        .block_on(guest::commit_image(&second, &operation_b, &installation_b, 1))
        .unwrap();
    // Simulate a process death without cleanup, then recover one operation only.
    let (containers, images) = runtime.block_on(guest::remove_owned(&operation_a)).unwrap();
    assert_eq!((containers, images), (1, 1));
    assert!(
        runtime
            .block_on(guest::owned_containers(&operation_a))
            .unwrap()
            .is_empty()
    );
    assert!(runtime.block_on(guest::owned_images(&operation_a)).unwrap().is_empty());
    assert_eq!(
        runtime.block_on(guest::owned_containers(&operation_b)).unwrap().len(),
        1
    );
    let (containers, images) = runtime.block_on(guest::remove_owned(&operation_b)).unwrap();
    assert_eq!((containers, images), (1, 1));
    assert!(
        runtime
            .block_on(guest::owned_containers(&operation_b))
            .unwrap()
            .is_empty()
    );
    assert!(runtime.block_on(guest::owned_images(&operation_b)).unwrap().is_empty());
    let _ = installation_a;
    let _ = installation_b;
}

/// A `podman` that has only the public base images, like every user's computer.
fn podman_without_test_images(image_id: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    script(&format!(
        r#"#!/bin/sh
case "$1 $2" in
  "image inspect") case "$3$4$5" in *localhost/*) exit 1;; *) echo '{{"Id":"{image_id}","Size":1,"Labels":{{}}}}';; esac;;
  "image exists") exit 0;;
  create*) printf '%s ' "$@" > "$(dirname "$0")/create";;
esac
exit 0
"#
    ))
}

#[tokio::test]
async fn folders_mounted_into_a_guest_stay_readable_under_selinux() {
    let _guard = ENV_LOCK.lock().await;
    let image_id = format!("sha256:{}", "1".repeat(64));
    let (root, fake) = podman_without_test_images(&image_id);
    let scratch = root.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    let mounts = [guest::InstallerMount {
        source: scratch.clone(),
        target: "/home/ubuntu/aio".to_owned(),
        read_only: false,
    }];
    let (operation, installation) = ("a".repeat(32), "b".repeat(32));
    // SAFETY: ENV_LOCK keeps the other tests in this file out.
    unsafe { std::env::set_var("AIO_GUEST_PODMAN", &fake) };
    for (selinux, expected) in [("1", true), ("0", false)] {
        unsafe { std::env::set_var("AIO_GUEST_SELINUX", selinux) };
        for role in ["installer", "builder"] {
            if role == "installer" {
                guest::create_installer(guest::profile(), &image_id, &operation, &installation, &mounts).await
            } else {
                guest::create_builder(guest::arch_profile(), &image_id, &operation, &installation, &scratch).await
            }
            .unwrap();
            let args = std::fs::read_to_string(root.join("create")).unwrap();
            assert!(args.contains("--volume"), "{role}: {args}");
            assert_eq!(
                args.contains("--security-opt label=disable"),
                expected,
                "{role}: {args}"
            );
        }
    }
    unsafe {
        std::env::remove_var("AIO_GUEST_SELINUX");
        std::env::remove_var("AIO_GUEST_PODMAN");
    }
    let _ = std::fs::remove_dir_all(root);
}

fn guest_plan<T: serde::de::DeserializeOwned>(profile: &str, runtime_digest: &str) -> T {
    let mut plan = serde_json::Map::new();
    for field in [
        "installationKey",
        "operationKey",
        "intakeKey",
        "provider",
        "profile",
        "targetId",
        "targetRevision",
        "nativeId",
        "version",
        "arch",
        "packageName",
        "channel",
        "displayName",
        "sourceLabel",
        "sourceSha256",
        "trust",
        "snapshot",
        "snapshotDigest",
        "entryId",
        "runtimeReference",
        "runtimeDigest",
        "locationLabel",
        "metadataTrust",
        "snapshotSha256",
        "nevra",
        "build",
        "tag",
    ] {
        plan.insert(field.to_owned(), "fixture".into());
    }
    for field in [
        "files",
        "scripts",
        "declaredDependencies",
        "resolved",
        "executable",
        "effects",
        "warnings",
    ] {
        plan.insert(field.to_owned(), serde_json::json!([]));
    }
    for field in ["sourceSize", "installedBytes"] {
        plan.insert(field.to_owned(), 1.into());
    }
    plan.insert("profile".to_owned(), profile.into());
    plan.insert("runtimeDigest".to_owned(), runtime_digest.into());
    serde_json::from_value(plan.into()).unwrap()
}

#[laravel::test]
async fn every_family_installs_with_only_the_public_base_image(_app: laravel::foundation::Application) {
    use app::services::installations as install;
    let _guard = ENV_LOCK.lock().await;
    let image_id = format!("sha256:{}", "1".repeat(64));
    let (root, fake) = podman_without_test_images(&image_id);
    // SAFETY: ENV_LOCK keeps the other tests in this file out.
    unsafe { std::env::set_var("AIO_GUEST_PODMAN", &fake) };
    assert!(guest::runtime_obtainable().await);
    let paths = app::services::library::DesktopPaths::from_data_dir(root.join("data"));
    let other = format!("sha256:{}", "2".repeat(64));
    for (digest, accepted) in [(&image_id, true), (&other, false)] {
        for profile in [
            guest::fedora_profile(),
            guest::arch_profile(),
            guest::alpine_profile(),
            guest::void_profile(),
            guest::slackware_profile(),
        ] {
            assert_eq!(guest::ensure_runtime_image(profile).await.unwrap().id, image_id);
            let id = profile.id.as_str();
            let result = match id {
                id if id == guest::fedora_profile().id => {
                    install::apply_rpm_install(&paths, &guest_plan(id, digest)).await
                }
                id if id == guest::arch_profile().id => {
                    install::apply_pacman_install(&paths, &guest_plan(id, digest)).await
                }
                id if id == guest::alpine_profile().id => {
                    install::apply_apk_install(&paths, &guest_plan(id, digest)).await
                }
                id if id == guest::void_profile().id => {
                    install::apply_xbps_install(&paths, &guest_plan(id, digest)).await
                }
                id => install::apply_slackware_install(&paths, &guest_plan(id, digest)).await,
            };
            // The package file does not exist, so an accepted image fails later on.
            let error = format!("{:?}", result.unwrap_err());
            assert_eq!(error.contains("runtime_changed"), !accepted, "{id}: {error}");
        }
    }
    unsafe { std::env::set_var("AIO_GUEST_PODMAN", root.join("missing")) };
    assert!(!guest::runtime_obtainable().await);
    unsafe { std::env::remove_var("AIO_GUEST_PODMAN") };
    let _ = std::fs::remove_dir_all(root);
}
