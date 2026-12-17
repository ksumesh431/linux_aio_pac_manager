use std::fs;
use std::path::Path;

use app::services::intake::{IntakeRegistry, accept_or_reuse, accept_paths};
use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;
use tempfile::tempdir;

fn appimage(root: &Path) -> std::path::PathBuf {
    let mut bytes = vec![0_u8; 128];
    bytes[0..4].copy_from_slice(b"\x7fELF");
    bytes[8] = 0x41;
    bytes[9] = 0x49;
    bytes[10] = 0x02;
    let path = root.join("Clock.AppImage");
    fs::write(&path, bytes).unwrap();
    path
}

fn deb(root: &Path) -> std::path::PathBuf {
    let path = root.join("clock.deb");
    fs::write(
        &path,
        b"!<arch>\ndebian-binary   0           0     0     100644  4         `\n2.0\n",
    )
    .unwrap();
    path
}

fn rpm(root: &Path) -> std::path::PathBuf {
    let path = root.join("clock.rpm");
    fs::write(&path, [0xed, 0xab, 0xee, 0xdb, 0, 0, 0, 0]).unwrap();
    path
}

fn tarball(root: &Path) -> std::path::PathBuf {
    let path = root.join("clock.tar.gz");
    fs::write(&path, [0x1f, 0x8b, 0x08, 0, 0, 0, 0, 0]).unwrap();
    path
}

#[laravel::test]
async fn the_shared_intake_action_classifies_without_a_provider(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let registry = IntakeRegistry::default();
    let root = temp.path().join("data");

    let batch = accept_paths(
        &registry,
        &root,
        vec![
            appimage(temp.path()),
            deb(temp.path()),
            rpm(temp.path()),
            tarball(temp.path()),
        ],
    )
    .await
    .unwrap();

    assert_eq!(batch.items.len(), 4);
    assert_eq!(batch.items[0].family, "appimage");
    assert_eq!(batch.items[1].family, "deb");
    assert_eq!(batch.items[2].family, "rpm");
    assert_eq!(batch.items[3].family, "unreadable");
    assert!(batch.items.iter().all(|item| !item.provider_available));
    assert!(batch.items.iter().all(|item| item.sha256.len() == 64));
    assert!(root.join("staging").is_dir());
    Ok(())
}

#[laravel::test]
async fn unsupported_and_oversized_batches_are_reported(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let registry = IntakeRegistry::default();
    let root = temp.path().join("data");
    let unknown = temp.path().join("notes.txt");
    fs::write(&unknown, b"just text").unwrap();

    let batch = accept_paths(&registry, &root, vec![unknown]).await.unwrap();
    assert_eq!(batch.items[0].family, "unknown");
    assert_eq!(batch.items[0].reason_code, Some("unsupported"));

    let files: Vec<_> = (0..9)
        .map(|index| {
            let path = temp.path().join(format!("file-{index}"));
            fs::write(&path, b"x").unwrap();
            path
        })
        .collect();
    assert!(accept_paths(&registry, &root, files).await.is_err());
    Ok(())
}

#[laravel::test]
async fn old_batches_are_evicted_with_their_staging(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let registry = IntakeRegistry::default();
    let root = temp.path().join("data");
    let file = appimage(temp.path());

    let mut first = None;
    for _ in 0..17 {
        let batch = accept_paths(&registry, &root, vec![file.clone()]).await.unwrap();
        if first.is_none() {
            first = Some(batch);
        }
    }
    let first = first.unwrap();
    assert!(registry.find(&first.key).is_none());
    assert!(!root.join("staging").join(&first.items[0].intake_key).exists());
    Ok(())
}

#[laravel::test]
async fn the_picker_and_native_action_share_the_preview_path(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let fake = TauriFake::new().with_data_dir(temp.path());
    let _tauri = app.swap(fake.handle());
    let file = appimage(temp.path());
    fake.script_open_files(Some(vec![file]));

    let response = app.post("/file-selections").await;
    response.assert_redirect();
    let location = response.header("location").expect("a redirect location").to_owned();

    app.get(&location)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Intake/Preview")
        .equals("batch.items.0.family", "appimage")
        .equals("batch.items.0.providerAvailable", false)
        .has("batch.items.0.sha256");
    Ok(())
}

#[laravel::test]
async fn a_cancelled_picker_starts_no_intake(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let fake = TauriFake::new().with_data_dir(temp.path());
    let _tauri = app.swap(fake.handle());
    fake.script_open_files(None);

    app.post("/file-selections").await.assert_redirect();
    assert!(
        !temp.path().join("staging").exists() || fs::read_dir(temp.path().join("staging")).unwrap().next().is_none()
    );
    Ok(())
}

#[laravel::test]
async fn preview_mode_cannot_start_intake(app: Application) {
    app.post("/file-selections").await.assert_not_found();
    app.get("/intake/00000000000000000000000000000000")
        .await
        .assert_not_found();
}

#[laravel::test]
async fn the_same_source_reuses_its_preview_instead_of_copying_again(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let registry = IntakeRegistry::default();
    let root = temp.path().join("data");
    let file = appimage(temp.path());
    let first = accept_or_reuse(&registry, &root, vec![file.clone()]).await.unwrap();
    let second = accept_or_reuse(&registry, &root, vec![file]).await.unwrap();
    assert_eq!(first.key, second.key);
    assert_eq!(first.items[0].intake_key, second.items[0].intake_key);
    assert_eq!(fs::read_dir(root.join("staging")).unwrap().count(), 1);
    Ok(())
}
