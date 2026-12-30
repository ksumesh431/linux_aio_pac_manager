mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer as _, SigningKey};
use laravel::http::client;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use tempfile::tempdir;

use app::models::{Installation, Source};
use app::services::catalog;
use app::services::flatpak_offers::{FlatpakOffer, FlatpakOffersState};
use app::services::installations::AppImageProvider;
use app::services::library::{generate_key, sha256_hex};
use app::services::operations::{self, Intent, KIND_CATALOG_SYNC, KIND_INSTALL, KIND_SOURCE_CHANGE};
use app::services::sources::{PortableOptions, SourceDefinition, VerificationInput};

fn signing() -> (SigningKey, String) {
    let key = SigningKey::from_bytes(&[9_u8; 32]);
    let public = STANDARD.encode(key.verifying_key().as_bytes());
    (key, public)
}

fn envelope(key: &SigningKey, sequence: u64, entries: Vec<Value>) -> Value {
    let payload = json!({
        "schema": 1,
        "sequence": sequence,
        "issuedAt": laravel::now().to_string(),
        "expiresAt": laravel::now().plus(1.hours()).to_string(),
        "count": entries.len(),
        "entries": entries,
    })
    .to_string();
    let mut signed = b"aio-pac/portable/v1\0".to_vec();
    signed.extend_from_slice(payload.as_bytes());
    let signature = key.sign(&signed);
    json!({
        "schema": 1,
        "keyId": "fixture",
        "payload": STANDARD.encode(payload.as_bytes()),
        "signature": STANDARD.encode(signature.to_bytes()),
    })
}

fn definition(public: &str, base: &str) -> SourceDefinition {
    SourceDefinition {
        kind: "portable".to_owned(),
        profile: "portable".to_owned(),
        label: "Fixture source".to_owned(),
        enabled: true,
        base_url: base.to_owned(),
        verification: VerificationInput {
            scheme: "ed25519".to_owned(),
            key_id: "fixture".to_owned(),
            public_key: public.to_owned(),
        },
        options: PortableOptions {
            index_path: "index.json".to_owned(),
            ..PortableOptions::default()
        },
    }
}

fn entry(name: &str, version: &str, artifact: &str, bytes: &[u8]) -> Value {
    json!({
        "id": "org.example.Clock",
        "name": name,
        "summary": "Fixture clock",
        "provider": "appimage",
        "version": version,
        "arch": "x86_64",
        "channel": "local",
        "artifactPath": artifact,
        "sha256": sha256_hex(bytes),
        "downloadBytes": bytes.len(),
    })
}

async fn find_op(public_key: &str) -> app::models::Operation {
    app::models::Operation::query()
        .filter(app::models::Operation::public_key.eq(public_key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn create_source(provider: &AppImageProvider, definition: SourceDefinition) -> Source {
    let source_key = generate_key();
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some("add".to_owned()),
        source_key: Some(source_key.clone()),
        source_definition: Some(definition),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Fixture source", intent)
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    let planned = find_op(&operation.public_key).await;
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    assert_eq!(find_op(&operation.public_key).await.state, "succeeded");
    Source::query()
        .filter(Source::public_key.eq(&source_key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn sync(provider: &AppImageProvider, source: &Source) -> app::models::Operation {
    let intent = Intent {
        marker: "catalog".to_owned(),
        mode: Some("catalog_sync".to_owned()),
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_CATALOG_SYNC, "Refresh", intent)
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    let planned = find_op(&operation.public_key).await;
    assert_eq!(planned.state, "awaiting_review", "{:?}", planned.error_code);
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find_op(&operation.public_key).await
}

async fn install_offer(
    provider: &AppImageProvider,
    source: &Source,
    offer: &catalog::OfferRow,
) -> app::models::Operation {
    let intent = Intent {
        marker: "offer".to_owned(),
        mode: Some("exact".to_owned()),
        source_key: Some(source.public_key.clone()),
        source_revision: Some(offer.source_revision),
        offer_key: Some(offer.offer_key.clone()),
        generation: Some(offer.generation.clone()),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_INSTALL, &offer.name, intent)
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    operation
}

#[laravel::test]
async fn catalog_publication_swaps_complete_generations_and_browses_offline(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let (key, public) = signing();
    let artifact_path = temp.path().join("Clock.AppImage");
    let artifact = common::appimage_type2(&artifact_path);
    let artifact_bytes = std::fs::read(artifact).unwrap();
    let entry_a = entry("Clock A", "1.0.0", "artifacts/Clock.AppImage", &artifact_bytes);
    let index_a = envelope(&key, 1, vec![entry_a.clone()]);
    let fake = client::fake().with("source.example/portable/index.json", index_a).with(
        "source.example/portable/artifacts/*",
        client::response().body(artifact_bytes.clone()),
    );
    let source = create_source(&provider, definition(&public, "https://source.example/portable/")).await;
    let refreshed = sync(&provider, &source).await;
    assert_eq!(refreshed.state, "succeeded", "{:?}", refreshed.error_code);
    let offers = catalog::visible_offers(1, 50).await?;
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].name, "Clock A");
    let revision_a: i64 = laravel::db::query!("SELECT revision FROM catalog_state WHERE id = 1")
        .select()
        .await?
        .first()
        .and_then(|row| row.try_get("revision").ok())
        .unwrap_or(0);
    drop(fake);
    let offline = catalog::visible_offers(1, 50).await?;
    assert_eq!(offline.len(), 1, "cached browse must not need the source");

    let entry_b = entry("Clock B", "2.0.0", "artifacts/Clock.AppImage", &artifact_bytes);
    let _fake = client::fake().with("source.example/portable/index.json", envelope(&key, 2, vec![entry_b]));
    let source = Source::query()
        .filter(Source::public_key.eq(&source.public_key))
        .first()
        .await?
        .unwrap();
    let refreshed = sync(&provider, &source).await;
    assert_eq!(refreshed.state, "succeeded");
    let offers = catalog::visible_offers(1, 50).await?;
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].name, "Clock B");
    let revision_b: i64 = laravel::db::query!("SELECT revision FROM catalog_state WHERE id = 1")
        .select()
        .await?
        .first()
        .and_then(|row| row.try_get("revision").ok())
        .unwrap_or(0);
    assert!(revision_b > revision_a);

    let _fake = client::fake().with("source.example/portable/index.json", envelope(&key, 3, Vec::new()));
    let source = Source::query()
        .filter(Source::public_key.eq(&source.public_key))
        .first()
        .await?
        .unwrap();
    let refreshed = sync(&provider, &source).await;
    assert_eq!(refreshed.state, "succeeded");
    assert!(catalog::visible_offers(1, 50).await?.is_empty());

    let stale = client::fake().with(
        "source.example/portable/index.json",
        envelope(
            &key,
            2,
            vec![entry("Clock old", "1.0.0", "artifacts/Clock.AppImage", &artifact_bytes)],
        ),
    );
    let source = Source::query()
        .filter(Source::public_key.eq(&source.public_key))
        .first()
        .await?
        .unwrap();
    let operation = operations::submit(
        &generate_key(),
        KIND_CATALOG_SYNC,
        "Stale",
        Intent {
            marker: "catalog".to_owned(),
            mode: Some("catalog_sync".to_owned()),
            source_key: Some(source.public_key.clone()),
            expected_revision: Some(source.revision),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_op(&operation.public_key).await;
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(
        find_op(&operation.public_key).await.error_code.as_deref(),
        Some("stale_sequence")
    );
    assert!(catalog::visible_offers(1, 50).await?.is_empty());
    drop(stale);
    let _ = app;
    Ok(())
}

#[laravel::test]
async fn an_exact_install_downloads_and_verifies_the_offer(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let (key, public) = signing();
    let artifact_path = temp.path().join("Clock.AppImage");
    let artifact = common::appimage_type2(&artifact_path);
    let artifact_bytes = std::fs::read(artifact).unwrap();
    let index = envelope(
        &key,
        1,
        vec![entry("Clock", "1.0.0", "artifacts/Clock.AppImage", &artifact_bytes)],
    );
    let _fake = client::fake().with("source.example/portable/index.json", index).with(
        "source.example/portable/artifacts/*",
        client::response().body(artifact_bytes.clone()),
    );
    let source = create_source(&provider, definition(&public, "https://source.example/portable/")).await;
    let refreshed = sync(&provider, &source).await;
    assert_eq!(refreshed.state, "succeeded");
    let offers = catalog::visible_offers(1, 50).await?;
    let offer = &offers[0];

    let operation = install_offer(&provider, &source, offer).await;
    let planned = find_op(&operation.public_key).await;
    assert_eq!(planned.state, "awaiting_review", "{:?}", planned.error_code);
    let plan: operations::Plan = serde_json::from_str(planned.plan_json.as_deref().unwrap()).unwrap();
    let install = plan.install.as_ref().unwrap();
    assert_eq!(install.source_key.as_deref(), Some(source.public_key.as_str()));
    assert_eq!(install.offer_key.as_deref(), Some(offer.offer_key.as_str()));
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_op(&operation.public_key).await.state, "succeeded");
    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(installation.source_key.as_deref(), Some(source.public_key.as_str()));
    assert_eq!(installation.source_revision, Some(source.revision));
    let receipt = app::services::library::read_receipt(
        &app::services::library::DesktopPaths::from_data_dir(&data).apps,
        &installation.public_key,
    )?;
    assert_eq!(receipt.origin.source_key.as_deref(), Some(source.public_key.as_str()));
    let record = app::services::launch::LaunchRecord::from(installation);
    assert!(
        app::services::launch::launch_with(
            &app::services::installations::paths_for(&data),
            &applications,
            &record,
            true,
        )
        .unwrap()
        .wait()
        .unwrap()
        .success()
    );
    let _ = app;
    Ok(())
}

#[laravel::test]
async fn changed_artifacts_and_package_tar_offers_are_refused(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let (key, public) = signing();
    let artifact_path = temp.path().join("Clock.AppImage");
    let artifact = common::appimage_type2(&artifact_path);
    let artifact_bytes = std::fs::read(artifact).unwrap();
    let index = envelope(
        &key,
        1,
        vec![entry("Clock", "1.0.0", "artifacts/Clock.AppImage", &artifact_bytes)],
    );
    let fake = client::fake().with("source.example/portable/index.json", index).with(
        "source.example/portable/artifacts/*",
        client::response().body(artifact_bytes.clone()),
    );
    let source = create_source(&provider, definition(&public, "https://source.example/portable/")).await;
    sync(&provider, &source).await;
    let offer = catalog::visible_offers(1, 50).await?.remove(0);
    drop(fake);

    let _fake = client::fake().with(
        "source.example/portable/artifacts/*",
        client::response().body(b"different bytes".to_vec()),
    );
    let operation = install_offer(&provider, &source, &offer).await;
    let failed = find_op(&operation.public_key).await;
    assert_eq!(failed.state, "failed");
    assert_eq!(failed.error_code.as_deref(), Some("artifact_changed"));
    assert_eq!(Installation::query().count().await?, 0);
    drop(_fake);

    let package_bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/f09/desk-clock-1.2-x86_64-2.txz"),
    )
    .unwrap();
    let (key2, public2) = (
        SigningKey::from_bytes(&[10_u8; 32]),
        STANDARD.encode(SigningKey::from_bytes(&[10_u8; 32]).verifying_key().as_bytes()),
    );
    let mut tar_entry = entry("Clock Slack", "1.0.0", "artifacts/Clock.txz", &package_bytes);
    tar_entry["provider"] = json!("tar");
    let index = envelope(&key2, 1, vec![tar_entry]);
    let fake = client::fake().with("source2.example/portable/index.json", index).with(
        "source2.example/portable/artifacts/*",
        client::response().body(package_bytes),
    );
    let source2 = create_source(&provider, definition(&public2, "https://source2.example/portable/")).await;
    sync(&provider, &source2).await;
    let offer2 = catalog::visible_offers(1, 50)
        .await?
        .into_iter()
        .find(|offer| offer.source_key == source2.public_key)
        .unwrap();
    let operation = install_offer(&provider, &source2, &offer2).await;
    let _ = fake;
    let failed = find_op(&operation.public_key).await;
    assert_eq!(failed.state, "failed");
    assert_eq!(failed.error_code.as_deref(), Some("provider_mismatch"));
    assert_eq!(Installation::query().count().await?, 0);
    let _ = app;
    Ok(())
}

#[laravel::test]
async fn disabling_a_source_hides_offers_and_blocks_refresh(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let (key, public) = signing();
    let artifact_path = temp.path().join("Clock.AppImage");
    let artifact = common::appimage_type2(&artifact_path);
    let artifact_bytes = std::fs::read(artifact).unwrap();
    let index = envelope(
        &key,
        1,
        vec![entry("Clock", "1.0.0", "artifacts/Clock.AppImage", &artifact_bytes)],
    );
    let _fake = client::fake().with("source.example/portable/index.json", index).with(
        "source.example/portable/artifacts/*",
        client::response().body(artifact_bytes),
    );
    let source = create_source(&provider, definition(&public, "https://source.example/portable/")).await;
    sync(&provider, &source).await;
    assert_eq!(catalog::visible_offers(1, 50).await?.len(), 1);
    let before: i64 = laravel::db::query!("SELECT revision FROM catalog_state WHERE id = 1")
        .select()
        .await?
        .first()
        .and_then(|row| row.try_get("revision").ok())
        .unwrap_or(0);

    let source = Source::query()
        .filter(Source::public_key.eq(&source.public_key))
        .first()
        .await?
        .unwrap();
    let disable = Intent {
        marker: "source".to_owned(),
        mode: Some("disable".to_owned()),
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Disable", disable)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_op(&operation.public_key).await;
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_op(&operation.public_key).await.state, "succeeded");
    assert!(catalog::visible_offers(1, 50).await?.is_empty());
    let after: i64 = laravel::db::query!("SELECT revision FROM catalog_state WHERE id = 1")
        .select()
        .await?
        .first()
        .and_then(|row| row.try_get("revision").ok())
        .unwrap_or(0);
    assert!(after > before);

    let source = Source::query()
        .filter(Source::public_key.eq(&source.public_key))
        .first()
        .await?
        .unwrap();
    let refresh = operations::submit(
        &generate_key(),
        KIND_CATALOG_SYNC,
        "Refresh disabled",
        Intent {
            marker: "catalog".to_owned(),
            mode: Some("catalog_sync".to_owned()),
            source_key: Some(source.public_key.clone()),
            expected_revision: Some(source.revision),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let failed = find_op(&refresh.public_key).await;
    assert_eq!(failed.state, "failed");
    assert_eq!(failed.error_code.as_deref(), Some("source_disabled"));
    assert!(catalog::visible_offers(1, 50).await?.is_empty());
    let _ = app;
    Ok(())
}

#[laravel::test]
async fn a_tar_offer_completes_the_common_journey(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let (key, public) = signing();
    let artifact_bytes =
        std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/f09/portable.tgz"))
            .unwrap();
    let mut tar_entry = entry("Clock tar", "3.0.0", "artifacts/Clock.tgz", &artifact_bytes);
    tar_entry["provider"] = json!("tar");
    let index = envelope(&key, 1, vec![tar_entry]);
    let _fake = client::fake().with("source.example/portable/index.json", index).with(
        "source.example/portable/artifacts/*",
        client::response().body(artifact_bytes),
    );
    let source = create_source(&provider, definition(&public, "https://source.example/portable/")).await;
    let refreshed = sync(&provider, &source).await;
    assert_eq!(refreshed.state, "succeeded");
    let offer = catalog::visible_offers(1, 50).await?.remove(0);
    let operation = install_offer(&provider, &source, &offer).await;
    let planned = find_op(&operation.public_key).await;
    assert_eq!(planned.state, "awaiting_review", "{:?}", planned.error_code);
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_op(&operation.public_key).await.state, "succeeded");
    let installation = Installation::query().first().await?.unwrap();
    assert_eq!(installation.provider, "tar");
    let app_dir = data.join("apps").join(&installation.public_key);
    let marker = app_dir.join("payload/launch-probe-ran");
    let record = app::services::launch::LaunchRecord::from(installation.clone());
    assert!(
        app::services::launch::launch_with(
            &app::services::installations::paths_for(&data),
            &applications,
            &record,
            true,
        )
        .unwrap()
        .wait()
        .unwrap()
        .success()
    );
    assert!(marker.is_file());
    std::fs::remove_file(&marker).unwrap();
    let removal = operations::submit(
        &generate_key(),
        operations::KIND_REMOVE,
        "Clock tar",
        Intent {
            marker: "remove".to_owned(),
            installation_key: Some(installation.public_key.clone()),
            expected_revision: Some(installation.revision),
            mode: Some("remove".to_owned()),
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_op(&removal.public_key).await;
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_op(&removal.public_key).await.state, "succeeded");
    assert!(!app_dir.exists());
    let _ = app;
    Ok(())
}

#[laravel::test]
async fn refreshing_a_flatpak_source_fetches_its_list_again(app: Application) -> laravel::Result<()> {
    let online = Arc::new(AtomicBool::new(true));
    let reachable = Arc::clone(&online);
    let _offers = app.swap(FlatpakOffersState::new(None, move |_| {
        if reachable.load(Ordering::SeqCst) {
            Ok(vec![FlatpakOffer {
                reference: "app/org.example.Clock/x86_64/stable".to_owned(),
                download_size: 1,
                installed_size: 1,
            }])
        } else {
            Err("remote_unreachable".to_owned())
        }
    }));
    let source = Source::factory()
        .state(|source, _| {
            source
                .kind("flatpak".to_owned())
                .config_json(r#"{"schema":1,"base_url":"https://flatpak.example/","remote":"example"}"#.to_owned())
        })
        .create()
        .await?;
    let temp = tempdir().unwrap();
    let provider = AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"));

    let refreshed = sync(&provider, &source).await;
    assert_eq!(refreshed.state, "succeeded", "{:?}", refreshed.error_code);
    let source = source.fresh().await?.unwrap();
    assert!(source.last_success_at.is_some() && source.last_error_code.is_none());

    online.store(false, Ordering::SeqCst);
    let failed = sync(&provider, &source).await;
    assert_eq!(failed.state, "failed");
    assert_eq!(failed.error_code.as_deref(), Some("remote_unreachable"));
    let source = source.fresh().await?.unwrap();
    assert_eq!(source.last_error_code.as_deref(), Some("remote_unreachable"));
    Ok(())
}

#[laravel::test]
#[ignore = "budget: publishes a signed 20,000-app index"]
async fn refresh_budget_20k(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let provider = AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"));
    let (key, public) = signing();
    let entries = (0..20_000)
        .map(|number| {
            let mut value = entry(&format!("App {number}"), "1.0.0", "artifacts/App.AppImage", b"app");
            value["id"] = json!(format!("org.example.App{number}"));
            value
        })
        .collect();
    let _fake = client::fake().with("source.example/portable/index.json", envelope(&key, 1, entries));
    let source = create_source(&provider, definition(&public, "https://source.example/portable/")).await;
    let started = std::time::Instant::now();
    let refreshed = sync(&provider, &source).await;
    eprintln!("refresh_budget offers=20000 ms={}", started.elapsed().as_millis());
    assert_eq!(refreshed.state, "succeeded", "{:?}", refreshed.error_code);
    assert_eq!(app::models::Offer::query().count().await?, 20_000);
    Ok(())
}
