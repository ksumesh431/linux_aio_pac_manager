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

use app::models::{Offer, Source};
use app::services::library::generate_key;

#[laravel::test]
async fn a_visible_offer_renders_and_starts_an_exact_install_plan(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let generation = generate_key();
    let source = Source::factory()
        .state({
            let generation = generation.clone();
            move |source, _| source.active_generation(Some(generation.clone()))
        })
        .create()
        .await?;
    let offer = Offer::factory()
        .state({
            let generation = generation.clone();
            let source_id = source.id;
            move |offer, _| offer.source_id(source_id).generation(generation.clone())
        })
        .named("Clock")
        .create()
        .await?;

    app.get("/?show_sources=1")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalog/Index")
        .equals("groups.0.name", "Clock")
        .equals("groups.0.offers.0.provider", "appimage")
        .has("catalogRevision");

    let response = app
        .post("/install-plans")
        .form([
            ("request_key", generate_key()),
            ("offer_key", offer.offer_key.clone()),
            ("generation", generation),
            ("source_revision", source.revision.to_string()),
            ("app_key", offer.app_key.clone()),
            ("policy", "exact".to_owned()),
        ])
        .await;
    response.assert_redirect();
    Ok(())
}
