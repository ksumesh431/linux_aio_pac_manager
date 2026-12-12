use app::http::middleware::desktop::{ManagerMode, manager_mode};
use laravel_rust_tauri::Tauri;
use laravel_rust_tauri::testing::TauriFake;

#[test]
fn a_detached_runtime_is_preview_mode() {
    assert_eq!(manager_mode(&Tauri::detached()), ManagerMode::Preview);
}

#[test]
fn a_fake_runtime_is_desktop_mode() {
    assert_eq!(manager_mode(&TauriFake::new().handle()), ManagerMode::Desktop);
}
