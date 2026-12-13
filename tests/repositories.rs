use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::Signer as _;
use ed25519_dalek::SigningKey;
use laravel::http::client;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel_rust_tauri::testing::TauriFake;
use serde_json::json;
use tempfile::tempdir;

use app::models::Source;
use app::services::installations::AppImageProvider;
use app::services::library::generate_key;
use app::services::operations::{self, Intent, KIND_SOURCE_CHANGE};
use app::services::sources::{PortableOptions, SourceDefinition, VerificationInput, normalize, verify_envelope};

fn keypair() -> (SigningKey, String) {
    let signing = SigningKey::from_bytes(&[7_u8; 32]);
    let public = STANDARD.encode(signing.verifying_key().as_bytes());
    (signing, public)
}

fn make_envelope(signing: &SigningKey, key_id: &str, payload: serde_json::Value) -> serde_json::Value {
    let payload = payload.to_string();
    let mut signed = b"aio-pac/portable/v1\0".to_vec();
    signed.extend_from_slice(payload.as_bytes());
    let signature = signing.sign(&signed);
    json!({
        "schema": 1,
        "keyId": key_id,
        "payload": STANDARD.encode(payload.as_bytes()),
        "signature": STANDARD.encode(signature.to_bytes()),
    })
}

fn empty_payload(sequence: u64) -> serde_json::Value {
    json!({
        "schema": 1,
        "sequence": sequence,
        "issuedAt": laravel::now().to_string(),
        "expiresAt": laravel::now().plus(1.hours()).to_string(),
        "count": 0,
        "entries": [],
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

fn definition(public: &str, enabled: bool) -> SourceDefinition {
    SourceDefinition {
        kind: "portable".to_owned(),
        profile: "portable".to_owned(),
        label: "Fixture portable".to_owned(),
        enabled,
        base_url: "https://source.example/portable/".to_owned(),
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

fn provider() -> AppImageProvider {
    let temp = tempdir().unwrap();
    AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"))
}

async fn create_source(
    provider: &AppImageProvider,
    definition: SourceDefinition,
    label: &str,
) -> Result<Source, String> {
    let source_key = generate_key();
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some("add".to_owned()),
        source_key: Some(source_key.clone()),
        source_definition: Some(definition),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, label, intent)
        .await
        .map_err(|error| error.to_string())?;
    operations::run_until_idle(provider, 8).await.unwrap();
    let planned = find_op(&operation.public_key).await;
    if planned.state != operations::STATE_AWAITING_REVIEW {
        return Err(planned.error_code.unwrap_or_else(|| "plan_failed".to_owned()));
    }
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
    if finished.state != operations::STATE_SUCCEEDED {
        return Err(finished.error_code.unwrap_or_else(|| "apply_failed".to_owned()));
    }
    Source::query()
        .filter(Source::public_key.eq(&source_key))
        .first()
        .await
        .unwrap()
        .ok_or_else(|| "source missing".to_owned())
}

#[laravel::test]
async fn normalization_canonicalizes_the_endpoint_and_rejects_untrusted_input(_app: Application) {
    let (_, public) = keypair();
    let mut value = definition(&public, false);
    value.base_url = "HTTPS://Source.Example:443/Portable".to_owned();
    let normalized = normalize(&value).unwrap();
    assert_eq!(normalized.base_url, "https://source.example/Portable/");
    let mut other = value.clone();
    other.base_url = "https://source.example/Portable/".to_owned();
    assert_eq!(normalize(&other).unwrap().endpoint_key, normalized.endpoint_key);

    let mut invalid = value.clone();
    invalid.base_url = "http://source.example/".to_owned();
    assert_eq!(normalize(&invalid).unwrap_err().code, "invalid_url");
    invalid.base_url = "https://user@source.example/".to_owned();
    assert_eq!(normalize(&invalid).unwrap_err().code, "invalid_url");
    invalid.base_url = "https://source.example/?x=1".to_owned();
    assert_eq!(normalize(&invalid).unwrap_err().code, "invalid_url");
    invalid = value.clone();
    invalid.options.index_path = "../index.json".to_owned();
    assert_eq!(normalize(&invalid).unwrap_err().code, "invalid_index_path");
    invalid = value.clone();
    invalid.verification.public_key = STANDARD.encode([0_u8; 33]);
    assert_eq!(normalize(&invalid).unwrap_err().code, "invalid_key");
    invalid = value.clone();
    invalid.kind = "snap".to_owned();
    assert_eq!(normalize(&invalid).unwrap_err().code, "unsupported_source");
}

#[laravel::test]
async fn a_disabled_draft_is_saved_offline_and_duplicates_are_rejected(app: Application) -> laravel::Result<()> {
    let _ = app;
    let provider = provider();
    let (_, public) = keypair();
    let source = create_source(&provider, definition(&public, false), "Draft")
        .await
        .unwrap();
    assert!(!source.enabled);
    assert!(source.last_success_at.is_none());

    let mut equivalent = definition(&public, false);
    equivalent.base_url = "HTTPS://Source.Example:443/portable".to_owned();
    let duplicate = create_source(&provider, equivalent, "Duplicate").await;
    assert_eq!(duplicate.unwrap_err(), "duplicate_source");
    let other_public = STANDARD.encode(SigningKey::from_bytes(&[8_u8; 32]).verifying_key().as_bytes());
    let conflict = create_source(&provider, definition(&other_public, false), "Conflict").await;
    assert_eq!(conflict.unwrap_err(), "trust_conflict");
    Ok(())
}

#[laravel::test]
async fn an_enabled_source_verifies_the_signed_index_before_publish(_app: Application) -> laravel::Result<()> {
    let (signing, public) = keypair();
    let envelope = make_envelope(&signing, "fixture", empty_payload(1));
    let _http = client::fake().with("source.example/*", envelope);
    let provider = provider();
    let source = create_source(&provider, definition(&public, true), "Signed")
        .await
        .unwrap();
    assert!(source.enabled);
    assert!(source.last_success_at.is_some());
    let verification: serde_json::Value = serde_json::from_str(&source.verification_json).unwrap();
    assert_eq!(verification["validated_sequence"], 1);
    assert_eq!(verification["entry_count"], 0);
    Ok(())
}

#[laravel::test]
async fn invalid_or_expired_envelopes_are_rejected_before_any_row(_app: Application) -> laravel::Result<()> {
    let (signing, public) = keypair();
    let bad_signature = json!({
        "schema": 1,
        "keyId": "fixture",
        "payload": STANDARD.encode(empty_payload(1).to_string().as_bytes()),
        "signature": STANDARD.encode([0_u8; 64]),
    });
    let _http = client::fake().with("source.example/*", bad_signature);
    let provider = provider();
    let failed = create_source(&provider, definition(&public, true), "Bad").await;
    assert_eq!(failed.unwrap_err(), "invalid_signature");
    assert_eq!(Source::query().count().await?, 0);

    let mut expired = empty_payload(2);
    expired["issuedAt"] = json!("2020-01-01T00:00:00Z");
    expired["expiresAt"] = json!("2020-01-02T00:00:00Z");
    let envelope = make_envelope(&signing, "fixture", expired);
    let _http = client::fake().with("source.example/*", envelope);
    let failed = create_source(&provider, definition(&public, true), "Expired").await;
    assert_eq!(failed.unwrap_err(), "expired_index");
    assert_eq!(Source::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn edits_use_revision_checks_and_disable_and_retire_stay_offline(_app: Application) -> laravel::Result<()> {
    let provider = provider();
    let (_, public) = keypair();
    let source = create_source(&provider, definition(&public, false), "Draft")
        .await
        .unwrap();
    let key = source.public_key.clone();
    let mut changed = definition(&public, false);
    changed.label = "Draft renamed".to_owned();
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some("edit".to_owned()),
        source_key: Some(key.clone()),
        expected_revision: Some(source.revision),
        source_definition: Some(changed.clone()),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Draft", intent)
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
    assert_eq!(
        Source::query()
            .filter(Source::public_key.eq(&key))
            .first()
            .await?
            .unwrap()
            .label,
        "Draft renamed"
    );

    let stale = Intent {
        marker: "source".to_owned(),
        mode: Some("edit".to_owned()),
        source_key: Some(key.clone()),
        expected_revision: Some(source.revision),
        source_definition: Some(changed),
        ..Intent::default()
    };
    let stale = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Stale", stale)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find_op(&stale.public_key).await.error_code.as_deref(), Some("stale"));

    let current = Source::query()
        .filter(Source::public_key.eq(&key))
        .first()
        .await?
        .unwrap();
    let disable = Intent {
        marker: "source".to_owned(),
        mode: Some("disable".to_owned()),
        source_key: Some(key.clone()),
        expected_revision: Some(current.revision),
        ..Intent::default()
    };
    let op = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Disable", disable)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_op(&op.public_key).await;
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let current = Source::query()
        .filter(Source::public_key.eq(&key))
        .first()
        .await?
        .unwrap();
    assert!(!current.enabled);

    let retire = Intent {
        marker: "source".to_owned(),
        mode: Some("retire".to_owned()),
        source_key: Some(key.clone()),
        expected_revision: Some(current.revision),
        ..Intent::default()
    };
    let op = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Retire", retire)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_op(&op.public_key).await;
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert!(
        Source::query()
            .filter(Source::public_key.eq(&key))
            .first()
            .await?
            .unwrap()
            .retired_at
            .is_some()
    );
    Ok(())
}

#[laravel::test]
async fn unmanaged_sources_cannot_be_edited(_app: Application) -> laravel::Result<()> {
    let _fake = TauriFake::new();
    let (_, public) = keypair();
    let source = Source::factory()
        .disabled()
        .unmanaged()
        .state(|source, _| source.public_key(generate_key()))
        .create()
        .await?;
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some("edit".to_owned()),
        source_key: Some(source.public_key.clone()),
        expected_revision: Some(source.revision),
        source_definition: Some(definition(&public, false)),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Unmanaged", intent)
        .await
        .unwrap();
    operations::run_until_idle(&provider(), 8).await.unwrap();
    assert_eq!(
        find_op(&operation.public_key).await.error_code.as_deref(),
        Some("not_owned")
    );
    Ok(())
}

#[laravel::test]
async fn envelope_validation_rejects_bad_structure_and_counts(_app: Application) -> laravel::Result<()> {
    let (signing, public) = keypair();
    let mut bad_count = empty_payload(1);
    bad_count["count"] = json!(1);
    let envelope = make_envelope(&signing, "fixture", bad_count);
    assert_eq!(
        verify_envelope(&serde_json::to_vec(&envelope).unwrap(), "fixture", &public)
            .unwrap_err()
            .code,
        "invalid_index"
    );
    let mut duplicate = empty_payload(1);
    duplicate["count"] = json!(2);
    duplicate["entries"] = json!([
        {"id":"a","name":"A","summary":"","provider":"appimage","version":"1","arch":"x86_64","channel":"local","artifactPath":"a.AppImage","sha256":"a".repeat(64),"downloadBytes":1},
        {"id":"a","name":"B","summary":"","provider":"appimage","version":"1","arch":"x86_64","channel":"local","artifactPath":"b.AppImage","sha256":"b".repeat(64),"downloadBytes":1}
    ]);
    let envelope = make_envelope(&signing, "fixture", duplicate);
    assert_eq!(
        verify_envelope(&serde_json::to_vec(&envelope).unwrap(), "fixture", &public)
            .unwrap_err()
            .code,
        "invalid_index"
    );
    Ok(())
}

#[laravel::test]
async fn the_repositories_page_is_desktop_only_and_starts_a_reviewed_add(app: Application) -> laravel::Result<()> {
    app.get("/repositories").await.assert_not_found();
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    app.get("/repositories")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Repositories/Index")
        .has_count("sources", 0);

    let (_, public) = keypair();
    let response = app
        .post("/repositories")
        .form([
            ("request_key", generate_key()),
            ("kind", "portable".to_owned()),
            ("profile", "portable".to_owned()),
            ("label", "Fixture portable".to_owned()),
            ("base_url", "https://source.example/portable/".to_owned()),
            ("index_path", "index.json".to_owned()),
            ("key_id", "fixture".to_owned()),
            ("public_key", public),
        ])
        .await;
    response.assert_redirect();
    let location = response.header("location").expect("activity location").to_owned();
    let operation_key = location.trim_start_matches("/activity/").to_owned();
    operations::run_until_idle(&provider(), 8).await.unwrap();
    assert_eq!(find_op(&operation_key).await.state, "awaiting_review");
    app.get("/repositories")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Repositories/Index")
        .has_count("sources", 0);
    Ok(())
}

#[laravel::test]
async fn re_enabling_requires_verification_and_sequence_regression_is_rejected(
    _app: Application,
) -> laravel::Result<()> {
    let provider = provider();
    let (signing, public) = keypair();
    let source = create_source(&provider, definition(&public, false), "Draft")
        .await
        .unwrap();
    let key = source.public_key.clone();
    let revision = source.revision;

    let invalid_envelope = json!({
        "schema": 1,
        "keyId": "fixture",
        "payload": STANDARD.encode(empty_payload(1).to_string().as_bytes()),
        "signature": STANDARD.encode([0_u8; 64]),
    });
    let fake = client::fake().with("source.example/*", invalid_envelope);
    let mut enabled = definition(&public, true);
    enabled.label = "Should not apply".to_owned();
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some("edit".to_owned()),
        source_key: Some(key.clone()),
        expected_revision: Some(revision),
        source_definition: Some(enabled.clone()),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Enable", intent)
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
    let failed = find_op(&operation.public_key).await;
    assert_eq!(failed.state, "failed");
    assert_eq!(failed.error_code.as_deref(), Some("invalid_signature"));
    let unchanged = Source::query()
        .filter(Source::public_key.eq(&key))
        .first()
        .await?
        .unwrap();
    assert!(!unchanged.enabled);
    assert_eq!(unchanged.label, "Fixture portable");
    drop(fake);

    let valid = make_envelope(&signing, "fixture", empty_payload(1));
    let _fake = client::fake().with("source.example/*", valid);
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some("edit".to_owned()),
        source_key: Some(key.clone()),
        expected_revision: Some(unchanged.revision),
        source_definition: Some(enabled.clone()),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Enable", intent)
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
    let enabled_row = Source::query()
        .filter(Source::public_key.eq(&key))
        .first()
        .await?
        .unwrap();
    assert!(enabled_row.enabled);

    let mut same_sequence = empty_payload(1);
    same_sequence["issuedAt"] = json!("2026-12-12T00:00:00Z");
    let envelope = make_envelope(&signing, "fixture", same_sequence);
    let _fake = client::fake().with("source.example/*", envelope);
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some("edit".to_owned()),
        source_key: Some(key.clone()),
        expected_revision: Some(enabled_row.revision),
        source_definition: Some(enabled.clone()),
        ..Intent::default()
    };
    let operation = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Sequence", intent)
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
    let sequence = find_op(&operation.public_key).await;
    assert_eq!(sequence.state, "failed");
    assert_eq!(sequence.error_code.as_deref(), Some("sequence"));

    let mut invalid = enabled.clone();
    invalid.base_url = "http://source.example/".to_owned();
    let intent = Intent {
        marker: "source".to_owned(),
        mode: Some("edit".to_owned()),
        source_key: Some(key.clone()),
        expected_revision: Some(enabled_row.revision),
        source_definition: Some(invalid),
        ..Intent::default()
    };
    let invalid = operations::submit(&generate_key(), KIND_SOURCE_CHANGE, "Invalid", intent)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(
        find_op(&invalid.public_key).await.error_code.as_deref(),
        Some("invalid_url")
    );
    assert_eq!(
        Source::query()
            .filter(Source::public_key.eq(&key))
            .first()
            .await?
            .unwrap()
            .config_json,
        enabled_row.config_json
    );
    Ok(())
}

#[laravel::test]
async fn http_patch_and_delete_start_reviewed_source_changes(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let provider = provider();
    let (_, public) = keypair();
    let source = create_source(&provider, definition(&public, false), "Draft")
        .await
        .unwrap();
    let key = source.public_key.clone();

    let response = app
        .patch(format!("/repositories/{key}"))
        .form([
            ("request_key", generate_key()),
            ("kind", "portable".to_owned()),
            ("profile", "portable".to_owned()),
            ("label", "Edited label".to_owned()),
            ("base_url", "https://source.example/portable/".to_owned()),
            ("index_path", "index.json".to_owned()),
            ("key_id", "fixture".to_owned()),
            ("public_key", public.clone()),
            ("revision", source.revision.to_string()),
        ])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_op(&operation_key).await;
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let edited = Source::query()
        .filter(Source::public_key.eq(&key))
        .first()
        .await?
        .unwrap();
    assert_eq!(edited.label, "Edited label");

    let response = app
        .delete(format!("/repositories/{key}"))
        .form([
            ("request_key", generate_key()),
            ("revision", edited.revision.to_string()),
            ("label", edited.label.clone()),
        ])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let planned = find_op(&operation_key).await;
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &planned.plan_digest.clone().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert!(
        Source::query()
            .filter(Source::public_key.eq(&key))
            .first()
            .await?
            .unwrap()
            .retired_at
            .is_some()
    );
    Ok(())
}

#[cfg(not(feature = "flatpak"))]
#[test]
fn a_flatpak_source_reports_the_adapter_unavailable_in_a_stripped_build() {
    let definition = SourceDefinition {
        kind: "flatpak".to_owned(),
        profile: "user-remote".to_owned(),
        label: "Fixture".to_owned(),
        enabled: true,
        base_url: "https://flatpak.example/".to_owned(),
        verification: VerificationInput {
            scheme: "gpg".to_owned(),
            key_id: "fixture".to_owned(),
            public_key: "ZmFrZQ==".to_owned(),
        },
        options: PortableOptions {
            index_path: String::new(),
            ..PortableOptions::default()
        },
    };
    assert_eq!(normalize(&definition).unwrap_err().code, "provider_unavailable");
}

#[laravel::test]
async fn an_apt_source_editor_saves_an_offline_draft_and_rejects_a_wrong_suite(
    app: Application,
) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let response = app
        .post("/repositories")
        .form([
            ("request_key", generate_key()),
            ("kind", "apt".to_owned()),
            ("profile", "debian".to_owned()),
            ("label", "Debian draft".to_owned()),
            ("base_url", "https://deb.example/debian/".to_owned()),
            ("scheme", "pinned".to_owned()),
            ("key_id", "fixture".to_owned()),
            ("public_key", "fixture-key".to_owned()),
            ("suite", "trixie".to_owned()),
            ("components", "main".to_owned()),
            ("architectures", "amd64".to_owned()),
        ])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    operations::run_until_idle(&provider(), 8).await.unwrap();
    assert_eq!(find_op(&operation_key).await.state, "awaiting_review");
    let planned = find_op(&operation_key).await;
    let plan: serde_json::Value = serde_json::from_str(planned.plan_json.as_deref().unwrap()).unwrap();
    assert_eq!(plan["source"]["definition"]["kind"], "apt");

    let response = app
        .post("/repositories")
        .form([
            ("request_key", generate_key()),
            ("kind", "apt".to_owned()),
            ("profile", "debian".to_owned()),
            ("label", "Wrong suite".to_owned()),
            ("base_url", "https://deb.example/debian/".to_owned()),
            ("scheme", "pinned".to_owned()),
            ("key_id", "fixture".to_owned()),
            ("public_key", "fixture-key".to_owned()),
            ("suite", "bookworm".to_owned()),
            ("components", "main".to_owned()),
            ("architectures", "amd64".to_owned()),
        ])
        .await;
    response.assert_redirect();
    let operation_key = response
        .header("location")
        .expect("activity location")
        .trim_start_matches("/activity/")
        .to_owned();
    operations::run_until_idle(&provider(), 8).await.unwrap();
    assert_eq!(find_op(&operation_key).await.error_code.as_deref(), Some("wrong_suite"));
    assert_eq!(Source::query().count().await?, 0);
    Ok(())
}
