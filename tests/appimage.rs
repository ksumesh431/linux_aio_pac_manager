mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use app::services::packages::appimage::{
    ImageKind, exec_allowed, filesystem_allows_exec, fuse_available, inspect, lacks_fuse2,
};
use tempfile::tempdir;

#[test]
fn a_type_two_layout_is_recognized_without_running_it() {
    let temp = tempdir().unwrap();
    let image = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    let before = fs::read(&image).unwrap();
    let info = inspect(&image).unwrap();

    assert_eq!(info.kind, ImageKind::Type2);
    assert_eq!(info.arch, "x86_64");
    assert_eq!(info.metadata_source, "fallback");
    assert!(!Path::new("launch-probe-ran").exists());
    assert_eq!(
        fs::read(&image).unwrap(),
        before,
        "inspection must not modify or run the image"
    );
}

#[test]
fn a_type_one_iso_carries_safe_desktop_metadata_and_icon() {
    let temp = tempdir().unwrap();
    let image = common::appimage_type1(&temp.path().join("Clock.AppImage"), true);
    let info = inspect(&image).unwrap();

    assert_eq!(info.kind, ImageKind::Type1);
    assert_eq!(info.metadata_source, "desktop");
    assert_eq!(info.metadata.name.as_deref(), Some("Clock Probe"));
    assert_eq!(info.metadata.native_id.as_deref(), Some("org.example.ClockProbe"));
    assert_eq!(info.metadata.version.as_deref(), Some("1.2.3"));
    assert!(info.icon.as_ref().is_some_and(|icon| icon.starts_with(b"\x89PNG")));
}

#[test]
fn missing_desktop_metadata_falls_back_to_a_generic_label() {
    let temp = tempdir().unwrap();
    let image = common::appimage_type1(&temp.path().join("Plain.AppImage"), false);
    let info = inspect(&image).unwrap();

    assert_eq!(info.metadata_source, "fallback");
    assert_eq!(info.metadata, Default::default());
    assert!(info.icon.is_none());
}

#[test]
fn ordinary_elf_invalid_layout_and_wrong_cpu_are_distinct_failures() {
    let temp = tempdir().unwrap();

    let ordinary = common::ordinary_elf(&temp.path().join("ordinary"));
    assert_eq!(inspect(&ordinary).unwrap_err().code, "not_appimage");

    let invalid = common::invalid_layout(&temp.path().join("invalid.AppImage"));
    assert_eq!(inspect(&invalid).unwrap_err().code, "invalid_layout");

    let arch = common::wrong_architecture(&temp.path().join("arch.AppImage"));
    assert_eq!(inspect(&arch).unwrap_err().code, "wrong_architecture");
}

#[test]
fn inspecting_and_staging_leave_the_original_mode_unchanged() {
    let temp = tempdir().unwrap();
    let image = common::appimage_type2(&temp.path().join("Clock.AppImage"));
    fs::set_permissions(&image, fs::Permissions::from_mode(0o644)).unwrap();

    inspect(&image).unwrap();
    assert_eq!(fs::metadata(&image).unwrap().permissions().mode() & 0o777, 0o644);
}

#[test]
fn runtime_and_mount_checks_are_separate_from_layout() {
    assert!(!fuse_available(Path::new("/definitely/missing/fuse")));

    let table = "24 29 0:23 / /home/user rw,nosuid,nodev,noexec,relatime shared:6 - ext4 /dev/sda1 rw\n\
                 25 29 0:24 / /home/user/data rw,relatime shared:7 - ext4 /dev/sda2 rw\n";
    assert!(exec_allowed(table, Path::new("/home/user/data/apps")));
    assert!(!exec_allowed(table, Path::new("/home/user/apps")));
    assert!(!filesystem_allows_exec(Path::new("/proc/self")));
}

#[test]
fn an_older_runtime_without_its_fuse_library_is_recognised() {
    let dir = tempfile::tempdir().unwrap();
    let payload = dir.path().join("app.AppImage");
    std::fs::write(&payload, b"\x7fELF dlopen(): error loading libfuse.so.2").unwrap();
    assert!(lacks_fuse2(&payload, &[dir.path()]));
    std::fs::write(dir.path().join("libfuse.so.2"), b"").unwrap();
    assert!(!lacks_fuse2(&payload, &[dir.path()]));
    std::fs::remove_file(dir.path().join("libfuse.so.2")).unwrap();
    std::fs::write(&payload, b"\x7fELF static runtime").unwrap();
    assert!(!lacks_fuse2(&payload, &[dir.path()]));
}
