mod common;
#[path = "common/stopping.rs"]
mod stopping;

use std::fs;
use std::io::Write;

use app::models::{Installation, InstallationUpdate, Operation, Source};
use app::services::catalog;
use app::services::installations::AppImageProvider;
use app::services::library::{generate_key, sha256_hex};
use app::services::operations::{self, Intent, KIND_INSTALL, KIND_SOURCE_CHANGE, KIND_UPDATE, KIND_UPDATE_CHECK};
use app::services::sources::{PortableOptions, SourceDefinition, VerificationInput};
use app::services::updates::{
    self, STATUS_AVAILABLE, STATUS_BLOCKED, STATUS_CURRENT, STATUS_MANUAL_INPUT, STATUS_UNKNOWN, UpdateCheckResult,
    UpdateTarget,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer as _, SigningKey};
use laravel::http::client;
use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;
use serde_json::{Value, json};
use stopping::{Stop, Stopping};
use tempfile::tempdir;

fn signing(seed: u8) -> (SigningKey, String) {
    let key = SigningKey::from_bytes(&[seed; 32]);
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

fn tar_bytes(version: &str, salt: &str) -> Vec<u8> {
    tar_app_bytes("org.example.Clock", "Clock", version, salt)
}

fn tar_app_bytes(id: &str, name: &str, version: &str, salt: &str) -> Vec<u8> {
    let desktop = format!(
        "[Desktop Entry]\nName={name}\nExec=AppRun\nIcon=clock\nX-AppImage-ID={id}\nX-AppImage-Version={version}\n"
    );
    let mut builder = tar::Builder::new(Vec::new());
    for (path, mode, data) in [
        ("AppRun", 0o755, common::probe_bytes()),
        ("clock.desktop", 0o644, desktop.into_bytes()),
        ("salt.txt", 0o644, salt.as_bytes().to_vec()),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(mode);
        header.set_cksum();
        builder.append_data(&mut header, path, data.as_slice()).unwrap();
    }
    let tar = builder.into_inner().unwrap();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&tar).unwrap();
    encoder.finish().unwrap()
}

fn tar_entry(name: &str, id: &str, provider: &str, version: &str, arch: &str, channel: &str, bytes: &[u8]) -> Value {
    json!({
        "id": id,
        "name": name,
        "summary": "Fixture clock",
        "provider": provider,
        "version": version,
        "arch": arch,
        "channel": channel,
        "artifactPath": format!("artifacts/{id}-{version}.tar.gz"),
        "sha256": sha256_hex(bytes),
        "downloadBytes": bytes.len(),
    })
}

fn matching_entry(version: &str, bytes: &[u8]) -> Value {
    tar_entry("Clock", "org.example.Clock", "tar", version, "x86_64", "stable", bytes)
}

async fn find_op(public_key: &str) -> Operation {
    Operation::query()
        .filter(Operation::public_key.eq(public_key))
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

async fn sync_source(provider: &AppImageProvider, source: &Source) {
    let intent = Intent {
        marker: "catalog".to_owned(),
        mode: Some("catalog_sync".to_owned()),
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), operations::KIND_CATALOG_SYNC, "Refresh", intent)
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    let planned = find_op(&operation.public_key).await;
    assert_eq!(planned.state, "awaiting_review");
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
}

async fn install_offer(provider: &AppImageProvider, source: &Source, offer: &catalog::OfferRow) -> Installation {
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
    let finished = find_op(&operation.public_key).await;
    assert_eq!(
        finished.state, "succeeded",
        "code={:?} detail={:?}",
        finished.error_code, finished.error_detail_json
    );
    Installation::query()
        .filter(
            Installation::public_key.eq(planned
                .plan_json
                .as_deref()
                .and_then(|json| serde_json::from_str::<Value>(json).ok())
                .and_then(|plan| {
                    plan.pointer("/tar/installationKey")
                        .or_else(|| plan.pointer("/install/installationKey"))
                        .and_then(|value| value.as_str())
                        .map(str::to_owned)
                })
                .unwrap_or_default()),
        )
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn check_updates(provider: &AppImageProvider, targets: Vec<UpdateTarget>) -> Operation {
    let intent = Intent {
        marker: "update_check".to_owned(),
        update_targets: targets,
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_UPDATE_CHECK, "Check for updates", intent)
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
    let finished = find_op(&operation.public_key).await;
    assert_eq!(
        finished.state, "succeeded",
        "code={:?} detail={:?}",
        finished.error_code, finished.error_detail_json
    );
    finished
}

fn results(operation: &Operation) -> Vec<UpdateCheckResult> {
    let checkpoint: Value = serde_json::from_str(operation.checkpoint_json.as_deref().unwrap()).unwrap();
    serde_json::from_value(checkpoint.get("updateResults").cloned().unwrap()).unwrap()
}

async fn install_fixture(
    app: &Application,
    temp: &tempfile::TempDir,
    key: &SigningKey,
    public: &str,
) -> (AppImageProvider, Source, Installation, Vec<u8>) {
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let bytes = tar_bytes("1.9.0", "a");
    let index = envelope(key, 1, vec![matching_entry("1.9.0", &bytes)]);
    let fake = client::fake().with("source.example/portable/index.json", index).with(
        "source.example/portable/artifacts/*",
        client::response().body(bytes.clone()),
    );
    let source = create_source(&provider, definition(public, "https://source.example/portable/")).await;
    sync_source(&provider, &source).await;
    let offer = catalog::visible_offers(1, 50)
        .await
        .unwrap()
        .into_iter()
        .find(|offer| offer.provider == "tar" && offer.name == "Clock")
        .unwrap();
    let installation = install_offer(&provider, &source, &offer).await;
    drop(fake);
    let _ = app;
    (provider, source, installation, bytes)
}

#[laravel::test]
async fn update_check_reports_only_the_matching_stream_and_preserves_the_install(
    app: Application,
) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let (key, public) = signing(9);
    let (provider, source, installation, installed_bytes) = install_fixture(&app, &temp, &key, &public).await;
    let installation_key = installation.public_key.clone();
    let revision = installation.revision;
    let binding_json = installation
        .update_binding_json
        .clone()
        .expect("new portable install is bound");
    assert!(updates::parse_binding(&binding_json).is_some());

    let sentinel = Installation::factory()
        .named("Clock")
        .state(|installation, _| {
            installation
                .provider("flatpak".to_owned())
                .profile("flatpak-user".to_owned())
                .native_id("org.example.Clock".to_owned())
        })
        .create()
        .await?;
    let app_dir = data.join("apps").join(&installation_key);
    let baseline_files: Vec<(String, String)> = ["manifest.json", "inventory.json", "launch.desktop", "payload/AppRun"]
        .iter()
        .map(|name| (name.to_string(), sha256_hex(fs::read(app_dir.join(name)).unwrap())))
        .collect();
    let baseline_receipt = installation.receipt_json.clone();
    let baseline_count = Installation::query().count().await?;

    let candidate_bytes = tar_bytes("1.10.0", "b");
    let namesakes = vec![
        matching_entry("1.10.0", &candidate_bytes),
        tar_entry(
            "Clock",
            "org.example.ClockAppImage",
            "appimage",
            "9.0.0",
            "x86_64",
            "stable",
            &candidate_bytes,
        ),
        tar_entry(
            "Clock Beta",
            "org.example.ClockBeta",
            "tar",
            "8.0.0",
            "x86_64",
            "beta",
            &candidate_bytes,
        ),
        tar_entry(
            "Clock Arm",
            "org.example.ClockArm",
            "tar",
            "7.0.0",
            "aarch64",
            "stable",
            &candidate_bytes,
        ),
        tar_entry(
            "Other",
            "org.example.Other",
            "tar",
            "99.0.0",
            "x86_64",
            "stable",
            &candidate_bytes,
        ),
    ];
    let http = client::fake().with("source.example/portable/index.json", envelope(&key, 2, namesakes));
    let operation = check_updates(
        &provider,
        vec![
            UpdateTarget {
                installation_key: installation_key.clone(),
                revision,
            },
            UpdateTarget {
                installation_key: sentinel.public_key.clone(),
                revision: sentinel.revision,
            },
        ],
    )
    .await;
    let checked = results(&operation);
    assert_eq!(checked.len(), 2);
    assert_eq!(checked[0].installation_key, installation_key);
    assert_eq!(checked[0].status, STATUS_AVAILABLE);
    assert_eq!(checked[0].candidate_version.as_deref(), Some("1.10.0"));
    assert_eq!(checked[1].installation_key, sentinel.public_key);
    assert_eq!(checked[1].status, STATUS_MANUAL_INPUT);
    assert_eq!(checked[1].reason_code.as_deref(), Some("provider_not_wired"));
    http.assert_sent_count(1);
    http.assert_not_sent(|request| request.url().contains("/artifacts/"));
    drop(http);

    let after = Installation::query()
        .filter(Installation::public_key.eq(&installation_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(after.revision, revision);
    assert_eq!(after.state, "installed");
    assert_eq!(after.receipt_digest, installation.receipt_digest);
    assert_eq!(after.receipt_json, baseline_receipt);
    assert_eq!(after.update_binding_json.as_deref(), Some(binding_json.as_str()));
    assert_eq!(Installation::query().count().await?, baseline_count);
    for (name, digest) in baseline_files {
        assert_eq!(
            sha256_hex(fs::read(app_dir.join(&name)).unwrap()),
            digest,
            "{name} changed"
        );
    }
    let update_row = InstallationUpdate::query()
        .filter(InstallationUpdate::installation_key.eq(&installation_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(update_row.status, STATUS_AVAILABLE);
    assert_eq!(update_row.candidate_version.as_deref(), Some("1.10.0"));
    assert_eq!(update_row.receipt_generation, 1);
    assert_eq!(update_row.receipt_digest, installation.receipt_digest);
    assert!(update_row.decision_digest.is_some());
    let sentinel_row = InstallationUpdate::query()
        .filter(InstallationUpdate::installation_key.eq(&sentinel.public_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(sentinel_row.status, STATUS_MANUAL_INPUT);
    assert_eq!(sentinel_row.reason_code.as_deref(), Some("provider_not_wired"));

    let page = app.get("/installed").await;
    page.assert_ok()
        .assert_inertia()
        .component("Installed/Index")
        .equals("updateCount", 1);
    let rows = page
        .assert_inertia()
        .prop("installations.data")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap();
    let primary = rows
        .iter()
        .find(|row| row["installationKey"] == installation_key)
        .unwrap();
    assert_eq!(primary["update"]["status"], "available");
    assert_eq!(primary["update"]["canPlan"], true);
    assert_eq!(primary["update"]["candidateVersion"], "1.10.0");
    let sentinel_row = rows
        .iter()
        .find(|row| row["installationKey"] == sentinel.public_key)
        .unwrap();
    assert_eq!(sentinel_row["update"]["status"], "manual_input");
    assert_eq!(sentinel_row["update"]["canPlan"], false);
    let filtered = app.get("/installed?updates=available").await;
    filtered
        .assert_ok()
        .assert_inertia()
        .component("Installed/Index")
        .equals("updateCount", 1)
        .equals("installations.total", 1)
        .equals("installations.data.0.installationKey", installation_key.as_str());
    assert_eq!(
        catalog::visible_offers(1, 50)
            .await?
            .into_iter()
            .find(|offer| offer.provider == "tar" && offer.name == "Clock")
            .map(|offer| offer.version),
        Some("1.10.0".to_owned())
    );
    let _ = (source, installed_bytes);
    Ok(())
}

#[laravel::test]
async fn update_check_version_order_ambiguity_failure_and_offline_states(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let (key, public) = signing(11);
    let (_, _source, installation, installed_bytes) = install_fixture(&app, &temp, &key, &public).await;
    let target = UpdateTarget {
        installation_key: installation.public_key.clone(),
        revision: installation.revision,
    };
    let candidate = tar_bytes("1.10.0", "candidate");

    let offline = client::fake().with("source.example/portable/index.json", client::failed_connection());
    let operation = check_updates(&provider, vec![target.clone()]).await;
    let offline_result = &results(&operation)[0];
    assert_eq!(offline_result.status, STATUS_UNKNOWN);
    assert_eq!(offline_result.reason_code.as_deref(), Some("unreachable"));
    drop(offline);
    let offline_row = InstallationUpdate::query()
        .filter(InstallationUpdate::installation_key.eq(&installation.public_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(offline_row.status, STATUS_UNKNOWN);
    assert_eq!(offline_row.reason_code.as_deref(), Some("refresh_failed"));
    assert_eq!(offline_row.last_error_code.as_deref(), Some("unreachable"));
    assert!(offline_row.verified_at.is_none());

    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&key, 2, vec![matching_entry("1.10.0", &candidate)]),
    );
    let operation = check_updates(&provider, vec![target.clone()]).await;
    assert_eq!(results(&operation)[0].status, STATUS_AVAILABLE);
    drop(http);

    let (wrong, _) = signing(12);
    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&wrong, 3, vec![matching_entry("1.10.0", &candidate)]),
    );
    let operation = check_updates(&provider, vec![target.clone()]).await;
    let failed = &results(&operation)[0];
    assert_eq!(failed.status, STATUS_AVAILABLE);
    assert_eq!(failed.reason_code.as_deref(), Some("invalid_signature"));
    drop(http);
    let row = InstallationUpdate::query()
        .filter(InstallationUpdate::installation_key.eq(&installation.public_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(row.status, STATUS_AVAILABLE);
    assert_eq!(row.candidate_version.as_deref(), Some("1.10.0"));
    assert_eq!(row.last_error_code.as_deref(), Some("invalid_signature"));
    assert_eq!(
        catalog::visible_offers(1, 50)
            .await?
            .into_iter()
            .find(|offer| offer.provider == "tar" && offer.name == "Clock")
            .map(|offer| offer.version),
        Some("1.10.0".to_owned()),
        "a failed refresh must keep the last verified generation"
    );
    let source = Source::query().first().await?.unwrap();
    let view = updates::view_for(&installation, Some(&row), Some(&source));
    assert_eq!(view.freshness, "stale");
    assert!(!view.can_plan);

    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&key, 4, vec![matching_entry("1.9.0", &installed_bytes)]),
    );
    let operation = check_updates(&provider, vec![target.clone()]).await;
    assert_eq!(results(&operation)[0].status, STATUS_CURRENT);
    drop(http);

    let changed_bytes = tar_bytes("1.9.0", "different-bytes");
    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&key, 5, vec![matching_entry("1.9.0", &changed_bytes)]),
    );
    let operation = check_updates(&provider, vec![target.clone()]).await;
    let ambiguous = &results(&operation)[0];
    assert_eq!(ambiguous.status, STATUS_UNKNOWN);
    assert_eq!(ambiguous.reason_code.as_deref(), Some("ambiguous_version"));
    drop(http);

    let older = tar_bytes("1.8.0", "older");
    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&key, 6, vec![matching_entry("1.8.0", &older)]),
    );
    let operation = check_updates(&provider, vec![target.clone()]).await;
    assert_eq!(results(&operation)[0].status, STATUS_CURRENT);
    drop(http);

    let nightly = tar_bytes("nightly", "nightly");
    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&key, 7, vec![matching_entry("nightly", &nightly)]),
    );
    let operation = check_updates(&provider, vec![target]).await;
    let unknown = &results(&operation)[0];
    assert_eq!(unknown.status, STATUS_UNKNOWN);
    assert_eq!(unknown.reason_code.as_deref(), Some("version_unknown"));
    drop(http);
    Ok(())
}

#[laravel::test]
async fn update_check_blocks_disabled_or_replaced_sources_and_handles_legacy_bindings(
    app: Application,
) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let (key, public) = signing(13);
    let (_, source, installation, _) = install_fixture(&app, &temp, &key, &public).await;
    let target = UpdateTarget {
        installation_key: installation.public_key.clone(),
        revision: installation.revision,
    };
    let candidate = tar_bytes("1.10.0", "candidate");
    let binding_json = installation.update_binding_json.clone().unwrap();
    let installation_key = installation.public_key.clone();

    laravel::db::query!("UPDATE installations SET update_binding_json = NULL WHERE public_key = {installation_key}")
        .update()
        .await?;
    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&key, 2, vec![matching_entry("1.10.0", &candidate)]),
    );
    let operation = check_updates(&provider, vec![target.clone()]).await;
    let legacy = &results(&operation)[0];
    assert_eq!(legacy.status, STATUS_BLOCKED);
    assert_eq!(legacy.reason_code.as_deref(), Some("no_verified_update_source"));
    drop(http);
    let legacy_row = Installation::query()
        .filter(Installation::public_key.eq(&installation.public_key))
        .first()
        .await?
        .unwrap();
    assert!(
        legacy_row.update_binding_json.is_none(),
        "legacy check must not bind the row"
    );

    let binding_for_update = binding_json.clone();
    laravel::db::query!(
        "UPDATE installations SET update_binding_json = {binding_for_update} WHERE public_key = {installation_key}"
    )
    .update()
    .await?;
    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&key, 3, vec![matching_entry("1.10.0", &candidate)]),
    );
    let operation = check_updates(&provider, vec![target.clone()]).await;
    assert_eq!(results(&operation)[0].status, STATUS_AVAILABLE);
    drop(http);

    let source_key = source.public_key.clone();
    let revision = source.revision;
    let disable = Intent {
        marker: "source".to_owned(),
        mode: Some("disable".to_owned()),
        source_key: Some(source_key.clone()),
        expected_revision: Some(revision),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Disable source", disable)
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
    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&key, 4, vec![matching_entry("1.10.0", &candidate)]),
    );
    let operation = check_updates(&provider, vec![target.clone()]).await;
    let disabled = &results(&operation)[0];
    assert_eq!(disabled.status, STATUS_BLOCKED);
    assert_eq!(disabled.reason_code.as_deref(), Some("source_disabled"));
    drop(http);

    laravel::db::query!(
        "UPDATE sources SET enabled = TRUE, endpoint_key = 'replaced', revision = revision + 1 WHERE public_key = {source_key}"
    )
    .update()
    .await?;
    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&key, 5, vec![matching_entry("1.10.0", &candidate)]),
    );
    let operation = check_updates(&provider, vec![target]).await;
    let replaced = &results(&operation)[0];
    assert_eq!(replaced.status, STATUS_BLOCKED);
    assert_eq!(replaced.reason_code.as_deref(), Some("source_changed"));
    drop(http);
    Ok(())
}

#[laravel::test]
async fn update_check_http_guards_duplicates_and_captures_per_key_results(app: Application) -> laravel::Result<()> {
    app.post("/update-checks")
        .json(json!({
            "request_key": generate_key(),
            "targets": [{ "installation_key": generate_key(), "revision": 1 }]
        }))
        .await
        .assert_not_found();

    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let fake = TauriFake::new().with_data_dir(&data);
    let _tauri = app.swap(fake.handle());
    let first = Installation::factory().named("Local Clock").create().await?;
    let second = Installation::factory()
        .named("Flatpak Clock")
        .state(|installation, _| {
            installation
                .provider("flatpak".to_owned())
                .profile("flatpak-user".to_owned())
        })
        .create()
        .await?;
    let request_key = generate_key();
    let form = [
        ("request_key", request_key.clone()),
        ("targets[0][installation_key]", first.public_key.clone()),
        ("targets[0][revision]", first.revision.to_string()),
        ("targets[1][installation_key]", second.public_key.clone()),
        ("targets[1][revision]", second.revision.to_string()),
    ];
    let response = app.post("/update-checks").form(form.clone()).await;
    response.assert_redirect();
    let location = response.header("location").unwrap().to_owned();
    let duplicate = app.post("/update-checks").form(form).await;
    duplicate.assert_redirect();
    assert_eq!(duplicate.header("location"), Some(location.as_str()));
    assert_eq!(
        Operation::query()
            .filter(Operation::kind.eq(KIND_UPDATE_CHECK))
            .count()
            .await?,
        1
    );

    let conflict = app
        .post("/update-checks")
        .form([
            ("request_key", request_key),
            ("targets[0][installation_key]", first.public_key.clone()),
            ("targets[0][revision]", first.revision.to_string()),
        ])
        .await;
    conflict.assert_redirect();
    assert_eq!(
        Operation::query()
            .filter(Operation::kind.eq(KIND_UPDATE_CHECK))
            .count()
            .await?,
        1
    );

    for (label, targets) in [
        ("empty", json!([])),
        (
            "duplicate",
            json!([
                { "installation_key": first.public_key, "revision": first.revision },
                { "installation_key": first.public_key, "revision": first.revision }
            ]),
        ),
        ("bad key", json!([{ "installation_key": "not-a-key", "revision": 1 }])),
        (
            "unknown key",
            json!([{ "installation_key": generate_key(), "revision": 1 }]),
        ),
        (
            "too many",
            json!(
                (0..51)
                    .map(|index| json!({
                        "installation_key": format!("{index:032x}"),
                        "revision": 1
                    }))
                    .collect::<Vec<_>>()
            ),
        ),
    ] {
        let response = app
            .post("/update-checks")
            .json(json!({ "request_key": generate_key(), "targets": targets }))
            .await;
        response.assert_status(422);
        let _ = label;
    }

    let provider = AppImageProvider::new(&data, temp.path().join("applications"));
    operations::run_until_idle(&provider, 8).await.unwrap();
    let operation = Operation::query()
        .filter(Operation::kind.eq(KIND_UPDATE_CHECK))
        .first()
        .await?
        .unwrap();
    assert_eq!(operation.state, "awaiting_review");
    let digest = operation.plan_digest.clone().unwrap();
    app.post(format!("/activity/{}/confirmations", operation.public_key))
        .form([("revision", operation.revision.to_string()), ("plan_digest", digest)])
        .await
        .assert_redirect();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let finished = find_op(&operation.public_key).await;
    assert_eq!(finished.state, "succeeded", "{:?}", finished.error_code);
    let page = app.get(format!("/activity/{}", operation.public_key)).await;
    page.assert_ok()
        .assert_inertia()
        .component("Activity/Show")
        .equals("operation.updateResults.0.status", "manual_input")
        .equals("operation.updateResults.1.status", "manual_input");
    let installed = app.get("/installed").await;
    installed
        .assert_ok()
        .assert_inertia()
        .component("Installed/Index")
        .equals("installations.data.0.update.status", "manual_input")
        .equals("installations.data.0.update.canPlan", false);
    let _ = location;
    Ok(())
}

#[laravel::test]
async fn update_check_coalesces_one_refresh_per_source_and_reports_stale_rows(
    _app: Application,
) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let applications = temp.path().join("applications");
    let provider = AppImageProvider::new(&data, &applications);
    let (key, public) = signing(17);
    let bytes_a = tar_bytes("1.9.0", "a");
    let bytes_b = tar_app_bytes("org.example.Other", "Other", "1.0.0", "b");
    let mut other_entry = tar_entry(
        "Other",
        "org.example.Other",
        "tar",
        "1.0.0",
        "x86_64",
        "stable",
        &bytes_b,
    );
    other_entry["artifactPath"] = json!("artifacts/org.example.Other-1.0.0.tar.gz");
    let index_a = envelope(&key, 1, vec![matching_entry("1.9.0", &bytes_a), other_entry]);
    let fake = client::fake()
        .with("source.example/portable/index.json", index_a)
        .with(
            "source.example/portable/artifacts/org.example.Clock-1.9.0.tar.gz",
            client::response().body(bytes_a.clone()),
        )
        .with(
            "source.example/portable/artifacts/org.example.Other-1.0.0.tar.gz",
            client::response().body(bytes_b.clone()),
        );
    let source = create_source(&provider, definition(&public, "https://source.example/portable/")).await;
    sync_source(&provider, &source).await;
    let offers = catalog::visible_offers(1, 50).await?;
    let clock_offer = offers.iter().find(|offer| offer.name == "Clock").unwrap().clone();
    let other_offer = offers.iter().find(|offer| offer.name == "Other").unwrap().clone();
    let clock = install_offer(&provider, &source, &clock_offer).await;
    let other = install_offer(&provider, &source, &other_offer).await;
    drop(fake);

    let candidate_a = tar_bytes("1.10.0", "ca");
    let candidate_b = tar_app_bytes("org.example.Other", "Other", "2.0.0", "cb");
    let mut other_candidate = tar_entry(
        "Other",
        "org.example.Other",
        "tar",
        "2.0.0",
        "x86_64",
        "stable",
        &candidate_b,
    );
    other_candidate["artifactPath"] = json!("artifacts/org.example.Other-2.0.0.tar.gz");
    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&key, 2, vec![matching_entry("1.10.0", &candidate_a), other_candidate]),
    );
    let operation = check_updates(
        &provider,
        vec![
            UpdateTarget {
                installation_key: clock.public_key.clone(),
                revision: clock.revision,
            },
            UpdateTarget {
                installation_key: other.public_key.clone(),
                revision: other.revision,
            },
        ],
    )
    .await;
    let checked = results(&operation);
    assert_eq!(checked.len(), 2);
    assert!(checked.iter().all(|result| result.status == STATUS_AVAILABLE));
    assert_eq!(checked[0].candidate_version.as_deref(), Some("1.10.0"));
    assert_eq!(checked[1].candidate_version.as_deref(), Some("2.0.0"));
    http.assert_sent_count(1);
    drop(http);

    let stale_revision = clock.revision + 7;
    let http = client::fake().with(
        "source.example/portable/index.json",
        envelope(&key, 3, vec![matching_entry("1.10.0", &candidate_a)]),
    );
    let operation = check_updates(
        &provider,
        vec![UpdateTarget {
            installation_key: clock.public_key.clone(),
            revision: stale_revision,
        }],
    )
    .await;
    let stale = &results(&operation)[0];
    assert_eq!(stale.status, STATUS_BLOCKED);
    assert_eq!(stale.reason_code.as_deref(), Some("stale_revision"));
    drop(http);
    let row = InstallationUpdate::query()
        .filter(InstallationUpdate::installation_key.eq(&clock.public_key))
        .first()
        .await?
        .unwrap();
    assert_eq!(row.status, STATUS_AVAILABLE);
    assert_eq!(row.candidate_version.as_deref(), Some("1.10.0"));
    Ok(())
}

#[laravel::test]
async fn installed_update_projection_uses_a_bounded_number_of_queries(app: Application) -> laravel::Result<()> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    for index in 0..12 {
        let installation = Installation::factory()
            .state(move |installation, _| installation.display_name(format!("Clock {index}")))
            .create()
            .await?;
        let key = installation.public_key.clone();
        let digest = installation.receipt_digest.clone();
        InstallationUpdate::factory()
            .state(move |update, _| {
                update
                    .installation_key(key.clone())
                    .status("available".to_owned())
                    .candidate_version(Some("2.0.0".to_owned()))
                    .receipt_digest(digest.clone())
            })
            .create()
            .await?;
    }
    let counter = Arc::new(AtomicUsize::new(0));
    let observed = counter.clone();
    laravel::db::listen(move |_| {
        observed.fetch_add(1, Ordering::SeqCst);
    });
    app.get("/installed")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Installed/Index");
    let queries = counter.load(Ordering::SeqCst);
    assert!(queries <= 10, "Installed page used {queries} queries");
    Ok(())
}

/// A Type 2 AppImage, which names neither its ID nor its version.
fn image_bytes(temp: &tempfile::TempDir, salt: &str) -> Vec<u8> {
    let path = common::appimage_type2(&temp.path().join("fixture.AppImage"));
    let mut bytes = fs::read(path).unwrap();
    let end = bytes.len() - salt.len();
    bytes[end..].copy_from_slice(salt.as_bytes());
    bytes
}

fn slackware_bytes() -> Vec<u8> {
    let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::default(),
    ));
    for (path, mode, data) in [
        ("install/slack-desc", 0o644, b"clock: desc\n".to_vec()),
        ("usr/bin/clock", 0o755, common::probe_bytes()),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(mode);
        header.set_cksum();
        builder.append_data(&mut header, path, data.as_slice()).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap()
}

fn image_entry(version: &str, bytes: &[u8]) -> Value {
    tar_entry(
        "Clock",
        "org.example.Clock",
        "appimage",
        version,
        "x86_64",
        "stable",
        bytes,
    )
}

async fn row(key: &str) -> Installation {
    Installation::query()
        .filter(Installation::public_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn check_one(provider: &AppImageProvider, installation: &Installation) -> UpdateCheckResult {
    let target = UpdateTarget {
        installation_key: installation.public_key.clone(),
        revision: installation.revision,
    };
    results(&check_updates(provider, vec![target]).await).remove(0)
}

async fn review_update(provider: &AppImageProvider, key: &str) -> Operation {
    let candidate = InstallationUpdate::query()
        .filter(InstallationUpdate::installation_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap();
    let intent = Intent {
        marker: "update".to_owned(),
        installation_key: Some(key.to_owned()),
        expected_revision: Some(row(key).await.revision),
        candidate_digest: candidate.decision_digest,
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_UPDATE, "Clock", intent)
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find_op(&operation.public_key).await
}

async fn confirm_update(provider: &AppImageProvider, planned: &Operation) -> Operation {
    assert_eq!(planned.state, "awaiting_review", "{:?}", planned.error_code);
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(&planned.public_key, planned.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find_op(&planned.public_key).await
}

#[laravel::test]
async fn a_signed_archive_updates_and_forged_bytes_do_not(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let (key, public) = signing(41);
    let (provider, source, installation, _) = install_fixture(&app, &temp, &key, &public).await;
    let newer = tar_bytes("1.10.0", "b");
    let index = envelope(&key, 2, vec![matching_entry("1.10.0", &newer)]);
    let id = installation.public_key.as_str();

    let forged = client::fake()
        .with("source.example/portable/index.json", index.clone())
        .with(
            "source.example/portable/artifacts/*",
            client::response().body(tar_bytes("1.10.0", "forged")),
        );
    assert_eq!(check_one(&provider, &installation).await.status, STATUS_AVAILABLE);
    let refused = review_update(&provider, id).await;
    assert_eq!(refused.error_code.as_deref(), Some("artifact_changed"));
    assert!(!temp.path().join("data/staging").join(&refused.public_key).exists());
    drop(forged);

    // A signed entry says `tar`, but the file is a Slackware package.
    let package = slackware_bytes();
    {
        let _fake = client::fake()
            .with(
                "source.example/portable/index.json",
                envelope(&key, 3, vec![matching_entry("1.11.0", &package)]),
            )
            .with("source.example/portable/artifacts/*", client::response().body(package));
        assert_eq!(check_one(&provider, &installation).await.status, STATUS_AVAILABLE);
        let refused = review_update(&provider, id).await;
        assert_eq!(refused.error_code.as_deref(), Some("provider_mismatch"));
        assert_eq!(row(id).await.version, "1.9.0");
    }
    let index = envelope(&key, 4, vec![matching_entry("1.10.0", &newer)]);

    let _fake = client::fake().with("source.example/portable/index.json", index).with(
        "source.example/portable/artifacts/*",
        client::response().body(newer.clone()),
    );
    assert_eq!(check_one(&provider, &installation).await.status, STATUS_AVAILABLE);
    // The source can go away between the review and the confirmation.
    let planned = review_update(&provider, id).await;
    let source_key = source.public_key.clone();
    laravel::db::query!("UPDATE sources SET enabled = FALSE WHERE public_key = {source_key}")
        .update()
        .await?;
    let refused = confirm_update(&provider, &planned).await;
    assert_eq!(refused.error_code.as_deref(), Some("candidate_changed"));
    assert_eq!(row(id).await.version, "1.9.0");
    laravel::db::query!("UPDATE sources SET enabled = TRUE WHERE public_key = {source_key}")
        .update()
        .await?;

    let planned = review_update(&provider, id).await;
    let done = confirm_update(&provider, &planned).await;
    assert_eq!(done.state, "succeeded", "{:?}", done.error_code);
    let after = row(id).await;
    assert_eq!((after.state.as_str(), after.version.as_str()), ("installed", "1.10.0"));
    assert_eq!(after.artifact_pin, sha256_hex(&newer));
    assert_eq!(check_one(&provider, &after).await.status, STATUS_CURRENT);
    Ok(())
}

#[laravel::test]
async fn a_signed_appimage_without_its_own_version_updates(app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let _ = app;
    let data = temp.path().join("data");
    let provider = AppImageProvider::new(&data, temp.path().join("applications"));
    let (key, public) = signing(42);
    let (old, new) = (image_bytes(&temp, "one"), image_bytes(&temp, "two"));
    {
        let _fake = client::fake()
            .with(
                "source.example/portable/index.json",
                envelope(&key, 1, vec![image_entry("1.9.0", &old)]),
            )
            .with(
                "source.example/portable/artifacts/*",
                client::response().body(old.clone()),
            );
        let source = create_source(&provider, definition(&public, "https://source.example/portable/")).await;
        sync_source(&provider, &source).await;
        let offer = catalog::visible_offers(1, 50).await.unwrap().remove(0);
        install_offer(&provider, &source, &offer).await;
    }
    let installed = Installation::query().first().await?.unwrap();
    assert_eq!(installed.version, "1.9.0", "the signed list names the version");
    assert!(installed.native_id.starts_with("local."));

    let id = installed.public_key.clone();
    let _fake = client::fake()
        .with(
            "source.example/portable/index.json",
            envelope(&key, 2, vec![image_entry("1.10.0", &new)]),
        )
        .with(
            "source.example/portable/artifacts/*",
            client::response().body(new.clone()),
        );
    let before = row(&id).await;
    let checked = check_one(&provider, &before).await;
    assert_eq!(checked.status, STATUS_AVAILABLE, "{:?}", checked.reason_code);
    let planned = review_update(&provider, &id).await;

    let done = confirm_update(&provider, &planned).await;
    assert_eq!(done.state, "succeeded", "{:?}", done.error_code);
    let after = row(&id).await;
    assert_eq!((after.state.as_str(), after.version.as_str()), ("installed", "1.10.0"));
    assert_eq!(after.native_id, format!("local.{}", &sha256_hex(&new)[..16]));
    let held = laravel::db::query!("SELECT id FROM installation_slot_reservations")
        .select()
        .await?;
    assert!(held.is_empty());
    assert_eq!(check_one(&provider, &after).await.status, STATUS_CURRENT);

    // An older manager recorded no version. The list still names the installed file.
    let mut receipt: app::services::library::Receipt =
        serde_json::from_str(after.receipt_json.as_deref().unwrap()).unwrap();
    receipt.identity.version = "unknown".to_owned();
    let digest = app::services::library::replace_receipt_in(&data.join("apps").join(&id), &receipt).unwrap();
    let json = String::from_utf8(app::services::library::receipt_bytes(&receipt).unwrap()).unwrap();
    laravel::db::query!(
        "UPDATE installations SET version = 'unknown', receipt_json = {json}, receipt_digest = {digest} WHERE public_key = {id}"
    )
    .update()
    .await?;
    assert_eq!(check_one(&provider, &row(&id).await).await.status, STATUS_CURRENT);
    Ok(())
}

/// Try to install this file as a separate app.
async fn install_copy(provider: &AppImageProvider, temp: &tempfile::TempDir, bytes: &[u8]) -> Operation {
    let file = temp.path().join("same.AppImage");
    fs::write(&file, bytes).unwrap();
    let batch = app::services::intake::accept_paths(&Default::default(), &temp.path().join("data"), vec![file])
        .await
        .unwrap();
    let item = &batch.items[0];
    let intent = Intent {
        marker: "install".to_owned(),
        intake_key: Some(item.intake_key.clone()),
        source_name: Some(item.safe_name.clone()),
        source_sha256: Some(item.sha256.clone()),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_INSTALL, "Clock", intent)
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find_op(&operation.public_key).await
}

/// The new file of an interrupted update cannot become a second app meanwhile.
#[laravel::test]
async fn an_interrupted_update_keeps_its_new_file_reserved(_app: Application) -> laravel::Result<()> {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    let provider = AppImageProvider::new(&data, temp.path().join("applications"));
    let (key, public) = signing(43);
    let first = image_bytes(&temp, "first");
    let source = {
        let _fake = client::fake()
            .with(
                "source.example/portable/index.json",
                envelope(&key, 1, vec![image_entry("1.0.0", &first)]),
            )
            .with("source.example/portable/artifacts/*", client::response().body(first));
        let source = create_source(&provider, definition(&public, "https://source.example/portable/")).await;
        sync_source(&provider, &source).await;
        source
    };
    let offer = catalog::visible_offers(1, 50).await.unwrap().remove(0);
    let first = image_bytes(&temp, "first");
    {
        let _fake = client::fake().with("source.example/portable/artifacts/*", client::response().body(first));
        install_offer(&provider, &source, &offer).await;
    }
    let id = Installation::query().first().await?.unwrap().public_key;

    for (round, stop) in Stop::ALL.into_iter().enumerate() {
        let before = row(&id).await;
        let (version, sequence) = (format!("1.{}.0", round + 1), round as u64 + 2);
        let new = image_bytes(&temp, &version);
        let _fake = client::fake()
            .with(
                "source.example/portable/index.json",
                envelope(&key, sequence, vec![image_entry(&version, &new)]),
            )
            .with(
                "source.example/portable/artifacts/*",
                client::response().body(new.clone()),
            );
        assert_eq!(check_one(&provider, &before).await.status, STATUS_AVAILABLE);
        let planned = review_update(&provider, &id).await;
        let digest = planned.plan_digest.clone().unwrap();
        operations::confirm(&planned.public_key, planned.revision, &digest, &[])
            .await
            .unwrap();
        Stopping::run(AppImageProvider::new(&data, temp.path().join("applications")), stop).await;
        operations::recover_pending(Some(&data)).await.unwrap();

        let second = install_copy(&provider, &temp, &new).await;
        assert_eq!(second.error_code.as_deref(), Some("already_installed"), "{stop:?}");

        let interrupted = find_op(&planned.public_key).await;
        if interrupted.state == "needs_repair" {
            operations::reconcile(&interrupted.public_key, interrupted.revision)
                .await
                .unwrap();
        }
        operations::run_until_idle(&provider, 8).await.unwrap();
        let after = row(&id).await;
        let slot = format!("local.{}", &sha256_hex(&new)[..16]);
        assert_eq!(after.state, "installed", "{stop:?}");
        assert_eq!(after.native_id == slot, stop.swapped(), "{stop:?}");
        assert_eq!(after.ownership_key == before.ownership_key, !stop.swapped(), "{stop:?}");
        let held = laravel::db::query!("SELECT id FROM installation_slot_reservations")
            .select()
            .await?;
        assert!(held.is_empty(), "{stop:?}");
    }
    Ok(())
}
