use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;

#[laravel::test]
async fn the_shell_renders_in_preview_mode(app: Application) {
    app.get("/")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalog/Index")
        .equals("manager.mode", "preview")
        .equals("manager.readiness", "ready")
        .has("manager.capabilities");
}

#[laravel::test]
async fn the_shell_reports_desktop_mode_with_a_native_handle(app: Application) {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());

    app.get("/")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalog/Index")
        .equals("manager.mode", "desktop");
}
