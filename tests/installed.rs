use app::models::Installation;
use app::services::library::sha256_hex;
use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;

#[laravel::test]
async fn preview_mode_cannot_open_the_installed_page(app: Application) {
    app.get("/installed").await.assert_not_found();
}

#[laravel::test]
async fn desktop_users_see_an_empty_installed_page(app: Application) {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());

    app.get("/installed")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Installed/Index")
        .equals("installations.total", 0)
        .has_count("installations.data", 0);
}

#[laravel::test]
async fn installed_applications_are_listed_with_their_location(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());

    Installation::factory().named("Clock").create().await?;
    Installation::factory().named("Sketch").create().await?;
    Installation::factory().named("Pending").pending().create().await?;
    Installation::factory().named("Gone").removed().create().await?;

    app.get("/installed")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Installed/Index")
        .equals("installations.total", 2)
        .equals("installations.data.0.name", "Clock")
        .equals("installations.data.1.name", "Sketch")
        .has("installations.data.0.locationLabel")
        .has("installations.data.0.providerLocation");

    Ok(())
}

#[laravel::test]
async fn an_ownership_slot_allows_only_one_live_copy(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let slot = sha256_hex(b"same-slot");

    Installation::factory()
        .removed()
        .state({
            let slot = slot.clone();
            move |installation, _| installation.ownership_key(slot.clone())
        })
        .create()
        .await?;
    Installation::factory()
        .state({
            let slot = slot.clone();
            move |installation, _| installation.ownership_key(slot.clone())
        })
        .create()
        .await?;

    let duplicate = Installation::factory()
        .state(move |installation, _| installation.ownership_key(slot.clone()))
        .create()
        .await;
    assert!(duplicate.is_err(), "a live ownership slot must be unique");

    Ok(())
}

#[laravel::test]
async fn repair_rows_are_listed_by_key_with_safe_actions(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let installed_key = app::services::library::generate_key();
    let missing_key = app::services::library::generate_key();

    Installation::factory()
        .named("Clock")
        .state({
            let key = installed_key.clone();
            move |installation, _| installation.public_key(key.clone())
        })
        .create()
        .await?;
    Installation::factory()
        .named("Clock")
        .state({
            let key = missing_key.clone();
            move |installation, _| {
                installation
                    .public_key(key.clone())
                    .state("needs_repair".to_owned())
                    .problem_code(Some("missing_entry".to_owned()))
            }
        })
        .create()
        .await?;

    let page = app.get("/installed").await;
    page.assert_ok()
        .assert_inertia()
        .component("Installed/Index")
        .equals("installations.total", 2);
    let rows = page
        .assert_inertia()
        .prop("installations.data")
        .and_then(|rows| rows.as_array())
        .cloned()
        .expect("installation rows");
    let installed = rows
        .iter()
        .find(|row| row["installationKey"] == installed_key)
        .expect("installed row");
    assert_eq!(installed["canOpen"], true);
    assert_eq!(installed["canRemove"], true);
    assert_eq!(installed["canCheck"], true);
    assert_eq!(installed["canRemoveMissing"], false);

    let missing = rows
        .iter()
        .find(|row| row["installationKey"] == missing_key)
        .expect("repair row");
    assert_eq!(missing["state"], "needs_repair");
    assert_eq!(missing["problemCode"], "missing_entry");
    assert_eq!(missing["canOpen"], false);
    assert_eq!(missing["canRemove"], false);
    assert_eq!(missing["canCheck"], true);
    assert_eq!(missing["canRemoveMissing"], true);
    Ok(())
}
