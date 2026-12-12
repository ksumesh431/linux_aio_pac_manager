#![cfg(feature = "flatpak")]

use app::services::packages::flatpak;

#[ignore = "lab fixture: run with the signed /tmp/aio-s10 fixture remote"]
#[test]
fn a_user_ref_installs_launches_and_removes_from_the_fixture_remote() {
    let reference = "app/org.example.Clock/x86_64/master";
    if flatpak::observe(reference).unwrap().is_some() {
        flatpak::remove(reference).unwrap();
    }
    let installed = flatpak::install_from_remote("fixture", reference).expect("install");
    assert_eq!(installed.reference, reference);
    assert!(!installed.commit.is_empty());
    assert_eq!(installed.origin, "fixture");
    assert!(flatpak::observe(reference).unwrap().is_some());

    let status = flatpak::launch(reference).unwrap().wait().unwrap();
    assert!(status.success());

    flatpak::remove(reference).unwrap();
    assert!(flatpak::observe(reference).unwrap().is_none());
}
