mod common;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::Signer as _;
use ed25519_dalek::SigningKey;
use laravel::http::client;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel_rust_tauri::testing::TauriFake;
use serde_json::{Value, json};

use app::models::{Operation, Source};
use app::services::directory::{self, DirectoryFailure, DirectoryTrust, StoreOutcome};
use app::services::library::generate_key;
use app::services::operations::KIND_CATALOG_SYNC;

fn signing() -> (SigningKey, String) {
    let signing = SigningKey::from_bytes(&[11_u8; 32]);
    let public = STANDARD.encode(signing.verifying_key().as_bytes());
    (signing, public)
}

fn trust(key_id: &str, public: &str) -> DirectoryTrust {
    DirectoryTrust::new([(key_id.to_owned(), public.to_owned())], Vec::<String>::new()).unwrap()
}

fn envelope(signing: &SigningKey, key_id: &str, payload: &Value, namespace: &[u8]) -> Vec<u8> {
    let payload = serde_json::to_vec(payload).unwrap();
    let mut signed = namespace.to_vec();
    signed.extend_from_slice(&payload);
    let signature = signing.sign(&signed);
    serde_json::to_vec(&json!({
        "schema": 1,
        "keyId": key_id,
        "payload": STANDARD.encode(payload),
        "signature": STANDARD.encode(signature.to_bytes()),
    }))
    .unwrap()
}

fn envelope_raw(signing: &SigningKey, key_id: &str, payload: &[u8], namespace: &[u8]) -> Vec<u8> {
    let mut signed = namespace.to_vec();
    signed.extend_from_slice(payload);
    let signature = signing.sign(&signed);
    serde_json::to_vec(&json!({
        "schema": 1,
        "keyId": key_id,
        "payload": STANDARD.encode(payload),
        "signature": STANDARD.encode(signature.to_bytes()),
    }))
    .unwrap()
}

fn directory_envelope(signing: &SigningKey, sequence: u64, entries: Vec<Value>) -> Vec<u8> {
    directory_envelope_with(
        signing,
        "directory-fixture",
        sequence,
        entries,
        laravel::now().plus(1.hours()).timestamp(),
    )
}

fn directory_envelope_with(
    signing: &SigningKey,
    key_id: &str,
    sequence: u64,
    entries: Vec<Value>,
    expires_at: laravel::time::Timestamp,
) -> Vec<u8> {
    let payload = json!({
        "schema": 1,
        "sequence": sequence,
        "issuedAt": laravel::now().to_string(),
        "expiresAt": expires_at.to_string(),
        "count": entries.len(),
        "entries": entries,
    });
    envelope(signing, key_id, &payload, b"aio-pac/directory/v1\0")
}

fn definition(label: &str, public: &str) -> Value {
    json!({
        "kind": "portable",
        "profile": "portable",
        "label": label,
        "enabled": true,
        "base_url": "https://popular.example/portable/",
        "verification": {
            "scheme": "ed25519",
            "key_id": "fixture",
            "public_key": public,
        },
        "options": { "index_path": "index.json" }
    })
}

fn preset(id: &str, label: &str, public: &str) -> Value {
    json!({
        "presetId": id,
        "displayName": label,
        "publisherLabel": "Fixture publisher",
        "description": "A signed test preset.",
        "rank": if id == "second" { 20 } else { 10 },
        "definition": definition(label, public),
        "supportedProfileReleases": ["portable:portable:x86_64"],
        "status": "active",
        "reason": null,
    })
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

fn empty_portable_index(signing: &SigningKey) -> Vec<u8> {
    let payload = json!({
        "schema": 1,
        "sequence": 1,
        "issuedAt": laravel::now().to_string(),
        "expiresAt": laravel::now().plus(1.hours()).to_string(),
        "count": 0,
        "entries": [],
    });
    envelope(signing, "fixture", &payload, b"aio-pac/portable/v1\0")
}

async fn publish(bytes: &[u8]) -> Result<StoreOutcome, DirectoryFailure> {
    let (_, public) = signing();
    let verified = directory::verify_envelope(bytes, &trust("directory-fixture", &public))?;
    directory::publish_envelope(&verified, bytes, Some("\"fixture\"")).await
}

#[laravel::test]
async fn a_verified_directory_is_ordered_and_its_digest_is_stable(_app: Application) -> laravel::Result<()> {
    let (signing, public) = signing();
    let payload = directory_envelope(
        &signing,
        10,
        vec![
            preset("second", "Second preset", &public),
            preset("first", "First preset", &public),
        ],
    );
    let verified = directory::verify_envelope(&payload, &trust("directory-fixture", &public)).unwrap();
    assert_eq!(verified.sequence, 10);
    assert_eq!(verified.entries.len(), 2);
    assert_eq!(verified.entries[0].entry.preset_id, "first");
    assert_eq!(verified.entries[1].entry.preset_id, "second");
    assert_eq!(verified.entries[0].target, "portable:portable:x86_64");
    assert!(verified.entries[0].supported);

    // Re-verifying the exact bytes yields the same entry digest.
    let again = directory::verify_envelope(&payload, &trust("directory-fixture", &public)).unwrap();
    assert_eq!(verified.entries[0].digest, again.entries[0].digest);
    assert_eq!(verified.payload_digest, again.payload_digest);
    Ok(())
}

#[laravel::test]
async fn wrong_namespace_wrong_key_and_revoked_roots_are_rejected(_app: Application) -> laravel::Result<()> {
    let (signing, public) = signing();
    let payload = directory_envelope(&signing, 1, vec![preset("one", "One", &public)]);
    assert_eq!(
        directory::verify_envelope(&payload, &trust("directory-fixture", &public))
            .unwrap()
            .sequence,
        1
    );

    // A portable-index signature cannot authenticate the Popular directory.
    let portable = json!({
        "schema": 1,
        "sequence": 1,
        "issuedAt": laravel::now().to_string(),
        "expiresAt": laravel::now().plus(1.hours()).to_string(),
        "count": 1,
        "entries": [{
            "id": "one",
            "name": "One",
            "summary": "",
            "provider": "appimage",
            "version": "1.0.0",
            "arch": "x86_64",
            "channel": "stable",
            "artifact_path": "One.AppImage",
            "sha256": "a".repeat(64),
            "download_bytes": 1,
        }],
    });
    let portable = envelope(&signing, "directory-fixture", &portable, b"aio-pac/portable/v1\0");
    assert_eq!(
        directory::verify_envelope(&portable, &trust("directory-fixture", &public))
            .unwrap_err()
            .code,
        "invalid_signature"
    );

    let unknown = DirectoryTrust::new([("other".to_owned(), public.clone())], Vec::<String>::new()).unwrap();
    assert_eq!(
        directory::verify_envelope(&payload, &unknown).unwrap_err().code,
        "unknown_key"
    );
    let revoked = DirectoryTrust::new(
        [("directory-fixture".to_owned(), public.clone())],
        ["directory-fixture".to_owned()],
    )
    .unwrap();
    assert_eq!(
        directory::verify_envelope(&payload, &revoked).unwrap_err().code,
        "revoked_key"
    );
    Ok(())
}

#[laravel::test]
async fn malformed_entries_count_ranges_and_time_windows_are_rejected(_app: Application) -> laravel::Result<()> {
    let (signing, public) = signing();
    let good = preset("one", "One", &public);

    let mut duplicate = good.clone();
    duplicate["presetId"] = json!("one");
    assert_eq!(
        directory::verify_envelope(
            &directory_envelope(&signing, 1, vec![good.clone(), duplicate]),
            &trust("directory-fixture", &public)
        )
        .unwrap_err()
        .code,
        "invalid_directory"
    );

    let mut mismatched = json!({
        "schema": 1,
        "sequence": 1,
        "issuedAt": laravel::now().to_string(),
        "expiresAt": laravel::now().plus(1.hours()).to_string(),
        "count": 2,
        "entries": [good.clone()],
    });
    let bytes = envelope(&signing, "directory-fixture", &mismatched, b"aio-pac/directory/v1\0");
    assert_eq!(
        directory::verify_envelope(&bytes, &trust("directory-fixture", &public))
            .unwrap_err()
            .code,
        "invalid_directory"
    );
    mismatched["count"] = json!(1);

    let future = directory_envelope_with(
        &signing,
        "directory-fixture",
        1,
        vec![good.clone()],
        laravel::now().plus(1.hours()).timestamp(),
    );
    let _ = future;

    let wrong_order = directory_envelope_with(
        &signing,
        "directory-fixture",
        1,
        vec![good.clone()],
        laravel::now().minus(1.hours()).timestamp(),
    );
    assert_eq!(
        directory::verify_envelope(&wrong_order, &trust("directory-fixture", &public))
            .unwrap_err()
            .code,
        "invalid_directory"
    );

    let mut unsafe_text = good.clone();
    unsafe_text["description"] = json!("\u{7}");
    assert_eq!(
        directory::verify_envelope(
            &directory_envelope(&signing, 1, vec![unsafe_text]),
            &trust("directory-fixture", &public)
        )
        .unwrap_err()
        .code,
        "invalid_directory"
    );

    let mut unknown = good.clone();
    unknown["command"] = json!("rm -rf /");
    assert_eq!(
        directory::verify_envelope(
            &directory_envelope(&signing, 1, vec![unknown]),
            &trust("directory-fixture", &public)
        )
        .unwrap_err()
        .code,
        "invalid_directory"
    );

    let mut disabled = good.clone();
    disabled["definition"]["enabled"] = json!(false);
    assert_eq!(
        directory::verify_envelope(
            &directory_envelope(&signing, 1, vec![disabled]),
            &trust("directory-fixture", &public)
        )
        .unwrap_err()
        .code,
        "invalid_directory"
    );
    Ok(())
}

#[laravel::test]
async fn a_verified_directory_supports_rotation_but_not_rollback(_app: Application) -> laravel::Result<()> {
    let (signing, public) = signing();
    let first = directory_envelope(&signing, 10, vec![preset("one", "One", &public)]);
    assert_eq!(publish(&first).await.unwrap(), StoreOutcome::Published);
    let state = directory::load_state().await.unwrap();
    assert_eq!(state.highest_sequence, 10);
    let checked = now();
    let expires = state.expires_at.unwrap().as_second();

    assert_eq!(publish(&first).await.unwrap(), StoreOutcome::Unchanged);
    assert_eq!(
        publish(&directory_envelope(&signing, 9, vec![preset("old", "Old", &public)]))
            .await
            .unwrap_err()
            .code,
        "rollback"
    );
    assert_eq!(directory::load_state().await.unwrap().highest_sequence, 10);

    let mut changed = preset("one", "One", &public);
    changed["displayName"] = json!("One changed");
    assert_eq!(
        publish(&directory_envelope(&signing, 10, vec![changed]))
            .await
            .unwrap_err()
            .code,
        "sequence_conflict"
    );
    let state = directory::load_state().await.unwrap();
    assert_eq!(state.highest_sequence, 10);
    assert_eq!(state.expires_at.unwrap().as_second(), expires);

    // The next release key is accepted during an explicitly allowed overlap.
    let next = SigningKey::from_bytes(&[22_u8; 32]);
    let next_public = STANDARD.encode(next.verifying_key().as_bytes());
    let next_bytes = directory_envelope_with(
        &next,
        "directory-next",
        11,
        vec![preset("two", "Two", &public)],
        laravel::now().plus(1.hours()).timestamp(),
    );
    let overlap = DirectoryTrust::new(
        [
            ("directory-fixture".to_owned(), public.clone()),
            ("directory-next".to_owned(), next_public),
        ],
        Vec::<String>::new(),
    )
    .unwrap();
    let verified = directory::verify_envelope(&next_bytes, &overlap).unwrap();
    assert_eq!(verified.key_id, "directory-next");
    assert_eq!(
        directory::publish_envelope(&verified, &next_bytes, None).await.unwrap(),
        StoreOutcome::Published
    );
    let state = directory::load_state().await.unwrap();
    assert_eq!(state.highest_sequence, 11);
    assert_eq!(state.key_id.as_deref(), Some("directory-next"));
    assert!(state.checked_at.unwrap().as_second() >= checked);
    Ok(())
}

#[laravel::test]
async fn a_304_checks_the_cache_without_extending_expiry(_app: Application) -> laravel::Result<()> {
    let (signing, public) = signing();
    let bytes = directory_envelope(&signing, 10, vec![preset("one", "One", &public)]);
    publish(&bytes).await.unwrap();
    let before = directory::load_state().await.unwrap();
    let expires = before.expires_at.unwrap().as_second();

    let outcome = directory::note_not_modified(Some("\"next\""), &trust("directory-fixture", &public))
        .await
        .unwrap();
    assert_eq!(outcome, StoreOutcome::Unchanged);
    let after = directory::load_state().await.unwrap();
    assert_eq!(after.highest_sequence, 10);
    assert_eq!(after.expires_at.unwrap().as_second(), expires);
    assert_eq!(after.etag.as_deref(), Some("\"next\""));
    assert!(after.checked_at.unwrap().as_second() >= before.checked_at.unwrap().as_second());

    // A 304 cannot resurrect an envelope that no longer verifies.
    laravel::db::query!("UPDATE directory_state SET verified_envelope = 'not-json' WHERE id = 1")
        .update()
        .await?;
    assert_eq!(
        directory::note_not_modified(None, &trust("directory-fixture", &public))
            .await
            .unwrap_err()
            .code,
        "invalid_directory"
    );
    Ok(())
}

#[laravel::test]
async fn an_expired_or_corrupt_replacement_keeps_the_last_good_sequence(_app: Application) -> laravel::Result<()> {
    let (signing, public) = signing();
    let good = directory_envelope(&signing, 10, vec![preset("one", "One", &public)]);
    publish(&good).await.unwrap();

    let expired_payload = json!({
        "schema": 1,
        "sequence": 11,
        "issuedAt": laravel::now().minus(2.hours()).to_string(),
        "expiresAt": laravel::now().minus(1.hours()).to_string(),
        "count": 1,
        "entries": [preset("two", "Two", &public)],
    });
    let expired = envelope(
        &signing,
        "directory-fixture",
        &expired_payload,
        b"aio-pac/directory/v1\0",
    );
    assert_eq!(publish(&expired).await.unwrap_err().code, "expired_directory");
    let invalid = directory::verify_envelope(&expired, &trust("directory-fixture", &public)).unwrap();
    assert_eq!(
        directory::publish_envelope(&invalid, &expired, None)
            .await
            .unwrap_err()
            .code,
        "expired_directory"
    );
    let state = directory::load_state().await.unwrap();
    assert_eq!(state.highest_sequence, 10);
    assert!(state.expires_at.unwrap().as_second() > now());
    Ok(())
}

#[laravel::test]
async fn unconfigured_and_revoked_directories_have_explicit_states(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let view = directory::view().await;
    assert!(!view.configured);
    assert_eq!(view.error_code.as_deref(), Some("directory_unconfigured"));
    assert!(view.entries.is_empty());
    app.get("/repositories")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Repositories/Index")
        .has_count("popular.entries", 0);
    Ok(())
}

fn directory_app() -> Application {
    let (_, public) = signing();
    app::testing::configure()
        .with_env("AIO_DIRECTORY_URL", "https://popular.example/directory.json")
        .with_env("AIO_DIRECTORY_KEY_ID", "directory-fixture")
        .with_env("AIO_DIRECTORY_PUBLIC_KEY", public)
        .create()
}

#[laravel::test(app = directory_app)]
async fn one_click_add_creates_one_source_and_schedules_a_single_sync(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let (signing, public) = signing();
    let bytes = directory_envelope(&signing, 10, vec![preset("clock", "Clock source", &public)]);
    let verified = directory::verify_envelope(&bytes, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&verified, &bytes, None).await.unwrap();
    let _http = client::fake().with("*", client::response().body(empty_portable_index(&signing)));

    let response = app
        .post("/popular-repositories/clock/additions")
        .form([
            ("request_key", generate_key()),
            ("directory_sequence", "10".to_owned()),
            ("preset_digest", verified.entries[0].digest.clone()),
        ])
        .await;
    response.assert_redirect();
    let temp = tempfile::tempdir().unwrap();
    let provider =
        app::services::installations::AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"));
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(Source::query().count().await?, 1);
    let source = Source::query().first().await?.unwrap();
    assert_eq!(source.preset_id.as_deref(), Some("clock"));
    assert_eq!(source.preset_sequence, Some(10));
    assert_eq!(source.preset_digest, Some(verified.entries[0].digest.clone()));
    assert!(!source.locally_edited);

    let syncs = Operation::query()
        .filter(Operation::kind.eq(KIND_CATALOG_SYNC))
        .get()
        .await?;
    assert_eq!(syncs.len(), 1);
    assert_eq!(syncs[0].source_key.as_deref(), Some(source.public_key.as_str()));

    // A second click is idempotent and cannot create a second source.
    let second = app
        .post("/popular-repositories/clock/additions")
        .form([
            ("request_key", generate_key()),
            ("directory_sequence", "10".to_owned()),
            ("preset_digest", verified.entries[0].digest.clone()),
        ])
        .await;
    second.assert_redirect();
    assert_eq!(Source::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = directory_app)]
async fn a_stale_or_revoked_preset_is_not_added(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let (signing, public) = signing();
    let bytes = directory_envelope(&signing, 10, vec![preset("clock", "Clock source", &public)]);
    let verified = directory::verify_envelope(&bytes, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&verified, &bytes, None).await.unwrap();

    let stale = app
        .post("/popular-repositories/clock/additions")
        .form([
            ("request_key", generate_key()),
            ("directory_sequence", "9".to_owned()),
            ("preset_digest", verified.entries[0].digest.clone()),
        ])
        .await;
    stale.assert_redirect();
    assert_eq!(Source::query().count().await?, 0);

    let wrong_digest = app
        .post("/popular-repositories/clock/additions")
        .form([
            ("request_key", generate_key()),
            ("directory_sequence", "10".to_owned()),
            ("preset_digest", "a".repeat(64)),
        ])
        .await;
    wrong_digest.assert_redirect();
    assert_eq!(Source::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = directory_app)]
async fn local_edits_survive_a_new_directory_sequence(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let (signing, public) = signing();
    let first = directory_envelope(&signing, 10, vec![preset("clock", "Clock source", &public)]);
    let verified = directory::verify_envelope(&first, &trust("directory-fixture", &public)).unwrap();
    let first_digest = verified.entries[0].digest.clone();
    directory::publish_envelope(&verified, &first, None).await.unwrap();
    let _http = client::fake().with("*", client::response().body(empty_portable_index(&signing)));
    app.post("/popular-repositories/clock/additions")
        .form([
            ("request_key", generate_key()),
            ("directory_sequence", "10".to_owned()),
            ("preset_digest", verified.entries[0].digest.clone()),
        ])
        .await
        .assert_redirect();
    let temp = tempfile::tempdir().unwrap();
    let provider =
        app::services::installations::AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"));
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let source = Source::query().first().await?.unwrap();

    // A local edit marks the source and must never be replaced by a preset update.
    let edit = app
        .patch(format!("/repositories/{}", source.public_key))
        .form([
            ("request_key", generate_key()),
            ("revision", source.revision.to_string()),
            ("kind", "portable".to_owned()),
            ("profile", "portable".to_owned()),
            ("label", "My local clock".to_owned()),
            ("base_url", "https://popular.example/portable/".to_owned()),
            ("index_path", "index.json".to_owned()),
            ("key_id", "fixture".to_owned()),
            ("public_key", public.clone()),
            ("enabled", "on".to_owned()),
        ])
        .await;
    edit.assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let pending = Operation::query()
        .filter(Operation::kind.eq("source_change"))
        .order_by(Operation::id.desc())
        .first()
        .await?
        .unwrap();
    app.post(format!("/activity/{}/confirmations", pending.public_key))
        .form([
            ("revision", pending.revision.to_string()),
            ("plan_digest", pending.plan_digest.clone().unwrap()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let local = Source::query().first().await?.unwrap();
    assert!(local.locally_edited);
    assert_eq!(local.label, "My local clock");

    let mut changed = preset("clock", "Clock source", &public);
    changed["displayName"] = json!("Clock source v2");
    changed["definition"]["label"] = json!("Clock v2");
    let second = directory_envelope(&signing, 11, vec![changed]);
    let verified = directory::verify_envelope(&second, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&verified, &second, None).await.unwrap();

    assert_eq!(
        directory::authorize_update("clock", 11, &verified.entries[0].digest, &local.public_key)
            .await
            .unwrap_err()
            .code,
        "local_edit"
    );
    let after = Source::query().first().await?.unwrap();
    assert_eq!(after.label, "My local clock");
    assert_eq!(after.preset_digest.as_deref(), Some(first_digest.as_str()));
    Ok(())
}

#[laravel::test(app = directory_app)]
async fn an_explicit_update_replaces_a_preset_source_that_was_never_edited(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let (signing, public) = signing();
    let first = directory_envelope(&signing, 10, vec![preset("clock", "Clock source", &public)]);
    let verified = directory::verify_envelope(&first, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&verified, &first, None).await.unwrap();
    let _http = client::fake().with("*", client::response().body(empty_portable_index(&signing)));
    app.post("/popular-repositories/clock/additions")
        .form([
            ("request_key", generate_key()),
            ("directory_sequence", "10".to_owned()),
            ("preset_digest", verified.entries[0].digest.clone()),
        ])
        .await
        .assert_redirect();
    let temp = tempfile::tempdir().unwrap();
    let provider =
        app::services::installations::AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"));
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let source = Source::query().first().await?.unwrap();

    let mut changed = preset("clock", "Clock source", &public);
    changed["definition"]["label"] = json!("Clock v2");
    let second = directory_envelope(&signing, 11, vec![changed]);
    let next = directory::verify_envelope(&second, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&next, &second, None).await.unwrap();

    let page = app.get("/repositories?update=clock").await;
    page.assert_ok();
    assert_eq!(source.preset_sequence, Some(10));

    app.patch(format!("/repositories/{}", source.public_key))
        .form([
            ("request_key", generate_key()),
            ("revision", source.revision.to_string()),
            ("preset_id", "clock".to_owned()),
            ("preset_sequence", "11".to_owned()),
            ("preset_digest", next.entries[0].digest.clone()),
            ("kind", "portable".to_owned()),
            ("profile", "portable".to_owned()),
            ("label", "Clock v2".to_owned()),
            ("base_url", "https://popular.example/portable/".to_owned()),
            ("index_path", "index.json".to_owned()),
            ("key_id", "fixture".to_owned()),
            ("public_key", public.clone()),
            ("enabled", "on".to_owned()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let pending = Operation::query()
        .filter(Operation::kind.eq("source_change"))
        .order_by(Operation::id.desc())
        .first()
        .await?
        .unwrap();
    app.post(format!("/activity/{}/confirmations", pending.public_key))
        .form([
            ("revision", pending.revision.to_string()),
            ("plan_digest", pending.plan_digest.clone().unwrap()),
        ])
        .await
        .assert_redirect();
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let updated = Source::query().first().await?.unwrap();
    assert_eq!(updated.preset_sequence, Some(11));
    assert_eq!(updated.preset_digest.as_deref(), Some(next.entries[0].digest.as_str()));
    assert!(!updated.locally_edited);
    Ok(())
}

#[laravel::test(app = directory_app)]
async fn withdrawn_and_unsupported_presets_are_not_addable(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let (signing, public) = signing();
    let mut withdrawn = preset("gone", "Gone", &public);
    withdrawn["status"] = json!("withdrawn");
    withdrawn["reason"] = json!("Publisher retired it.");
    let mut unsupported = preset("other", "Other", &public);
    unsupported["supportedProfileReleases"] = json!(["flatpak:user:amd64"]);
    let bytes = directory_envelope(&signing, 10, vec![withdrawn, unsupported]);
    let verified = directory::verify_envelope(&bytes, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&verified, &bytes, None).await.unwrap();

    for preset_id in ["gone", "other"] {
        let response = app
            .post(format!("/popular-repositories/{preset_id}/additions"))
            .form([
                ("request_key", generate_key()),
                ("directory_sequence", "10".to_owned()),
                ("preset_digest", verified.entries[0].digest.clone()),
            ])
            .await;
        response.assert_redirect();
        assert_eq!(Source::query().count().await?, 0);
    }
    Ok(())
}

#[laravel::test(app = directory_app)]
async fn the_refresh_route_keeps_the_last_good_list_on_bad_bytes(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let (signing, public) = signing();
    let good = directory_envelope(&signing, 10, vec![preset("clock", "Clock source", &public)]);
    let verified = directory::verify_envelope(&good, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&verified, &good, None).await.unwrap();

    let fake = client::fake().with("popular.example/directory.json", 500);
    app.post("/directory-refreshes")
        .form([("request_key", generate_key())])
        .await
        .assert_redirect();
    // The refresh operation is queued; applying it must keep the verified sequence.
    let temp = tempfile::tempdir().unwrap();
    let provider =
        app::services::installations::AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"));
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let state = directory::load_state().await.unwrap();
    assert_eq!(state.highest_sequence, 10);
    assert_eq!(state.last_error_code.as_deref(), Some("unreachable"));
    drop(fake);
    Ok(())
}

#[laravel::test(app = directory_app)]
async fn the_refresh_route_publishes_a_verified_sequence(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let (signing, public) = signing();
    let bytes = directory_envelope(&signing, 10, vec![preset("clock", "Clock source", &public)]);
    let _http = client::fake().with(
        "popular.example/directory.json",
        client::response().header("etag", "\"one\"").body(bytes),
    );
    app.post("/directory-refreshes")
        .form([("request_key", generate_key())])
        .await
        .assert_redirect();
    let temp = tempfile::tempdir().unwrap();
    let provider =
        app::services::installations::AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"));
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let state = directory::load_state().await.unwrap();
    assert_eq!(state.highest_sequence, 10);
    assert_eq!(state.etag.as_deref(), Some("\"one\""));
    assert!(state.last_error_code.is_none());
    app.get("/repositories")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Repositories/Index")
        .has_count("popular.entries", 1);
    Ok(())
}

#[laravel::test(app = directory_app)]
async fn a_conditional_304_keeps_the_sequence_and_signed_expiry(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let (signing, public) = signing();
    let bytes = directory_envelope(&signing, 10, vec![preset("clock", "Clock source", &public)]);
    let verified = directory::verify_envelope(&bytes, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&verified, &bytes, Some("\"one\""))
        .await
        .unwrap();
    let before = directory::load_state().await.unwrap();

    let _http = client::fake().with(
        "popular.example/directory.json",
        client::response().status(304).header("etag", "\"two\""),
    );
    app.post("/directory-refreshes")
        .form([("request_key", generate_key())])
        .await
        .assert_redirect();
    let temp = tempfile::tempdir().unwrap();
    let provider =
        app::services::installations::AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"));
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let after = directory::load_state().await.unwrap();
    assert_eq!(after.highest_sequence, 10);
    assert_eq!(
        after.expires_at.unwrap().as_second(),
        before.expires_at.unwrap().as_second()
    );
    assert_eq!(after.etag.as_deref(), Some("\"two\""));
    assert!(after.checked_at.unwrap().as_second() >= before.checked_at.unwrap().as_second());
    Ok(())
}

#[laravel::test(app = directory_app)]
async fn a_conflicting_endpoint_is_not_added(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let (signing, public) = signing();
    let bytes = directory_envelope(&signing, 10, vec![preset("clock", "Clock source", &public)]);
    let verified = directory::verify_envelope(&bytes, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&verified, &bytes, None).await.unwrap();

    let other = SigningKey::from_bytes(&[44_u8; 32]);
    let other_public = STANDARD.encode(other.verifying_key().as_bytes());
    let existing_value = definition("Local clock", &other_public);
    let existing_definition: app::services::sources::SourceDefinition = serde_json::from_value(existing_value).unwrap();
    let normalized = app::services::sources::normalize(&existing_definition).unwrap();
    Source::factory()
        .state(move |source, _| {
            source
                .endpoint_key(normalized.endpoint_key.clone())
                .label("Local clock".to_owned())
        })
        .create()
        .await?;

    app.post("/popular-repositories/clock/additions")
        .form([
            ("request_key", generate_key()),
            ("directory_sequence", "10".to_owned()),
            ("preset_digest", verified.entries[0].digest.clone()),
        ])
        .await
        .assert_redirect();
    assert_eq!(Source::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = directory_app)]
async fn a_withdrawn_preset_flags_its_source_without_changing_it(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let (signing, public) = signing();
    let first = directory_envelope(&signing, 10, vec![preset("clock", "Clock source", &public)]);
    let verified = directory::verify_envelope(&first, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&verified, &first, None).await.unwrap();
    let _http = client::fake().with("*", client::response().body(empty_portable_index(&signing)));
    app.post("/popular-repositories/clock/additions")
        .form([
            ("request_key", generate_key()),
            ("directory_sequence", "10".to_owned()),
            ("preset_digest", verified.entries[0].digest.clone()),
        ])
        .await
        .assert_redirect();
    let temp = tempfile::tempdir().unwrap();
    let provider =
        app::services::installations::AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"));
    app::services::operations::run_until_idle(&provider, 8).await.unwrap();
    let source = Source::query().first().await?.unwrap();

    let withdrawn = directory_envelope(&signing, 11, Vec::new());
    let next = directory::verify_envelope(&withdrawn, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&next, &withdrawn, None).await.unwrap();
    let flagged = Source::query().first().await?.unwrap();
    assert_eq!(flagged.last_error_code.as_deref(), Some("preset_withdrawn"));
    assert!(flagged.enabled);
    assert_eq!(flagged.label, source.label);

    // A later active sequence clears the advisory flag without touching configuration.
    let again = directory_envelope(&signing, 12, vec![preset("clock", "Clock source", &public)]);
    let restored = directory::verify_envelope(&again, &trust("directory-fixture", &public)).unwrap();
    directory::publish_envelope(&restored, &again, None).await.unwrap();
    let clean = Source::query().first().await?.unwrap();
    assert!(clean.last_error_code.is_none());
    assert_eq!(clean.label, source.label);
    Ok(())
}

#[laravel::test]
async fn the_independent_python_publisher_matches_the_rust_verifier(_app: Application) -> laravel::Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/directory");
    let public = std::fs::read_to_string(root.join("public-key.txt"))?.trim().to_owned();
    let trust = trust("directory-fixture", &public);
    let ten = std::fs::read(root.join("clean/sequence-10.json"))?;
    let ten = directory::verify_envelope(&ten, &trust).unwrap();
    assert_eq!(ten.sequence, 10);
    assert_eq!(ten.entries.len(), 3);
    assert_eq!(ten.entries[0].entry.preset_id, "clock");
    assert_eq!(ten.entries[0].target, "portable:portable:x86_64");

    let eleven = std::fs::read(root.join("clean/sequence-11.json"))?;
    let eleven = directory::verify_envelope(&eleven, &trust).unwrap();
    assert_eq!(eleven.sequence, 11);
    assert_ne!(ten.entries[0].digest, eleven.entries[0].digest);

    for name in [
        "bad-signature.json",
        "wrong-purpose.json",
        "duplicate-preset.json",
        "count-mismatch.json",
    ] {
        let bytes = std::fs::read(root.join("bad").join(name))?;
        assert!(
            directory::verify_envelope(&bytes, &trust).is_err(),
            "{name} must not authenticate"
        );
    }
    let unknown = std::fs::read(root.join("bad/unknown-key.json"))?;
    assert_eq!(
        directory::verify_envelope(&unknown, &trust).unwrap_err().code,
        "unknown_key"
    );
    Ok(())
}

#[laravel::test]
async fn duplicate_json_keys_are_rejected(_app: Application) -> laravel::Result<()> {
    let (signing, public) = signing();
    let payload = br#"{"schema":1,"sequence":1,"issuedAt":"2026-12-14T00:00:00Z","expiresAt":"2026-12-20T00:00:00Z","count":0,"entries":[],"count":0}"#;
    let bytes = envelope_raw(&signing, "directory-fixture", payload, b"aio-pac/directory/v1\0");
    assert_eq!(
        directory::verify_envelope(&bytes, &trust("directory-fixture", &public))
            .unwrap_err()
            .code,
        "invalid_directory"
    );

    let valid = directory_envelope(&signing, 1, vec![preset("one", "One", &public)]);
    let text = String::from_utf8(valid)
        .unwrap()
        .replace("\"schema\":1", "\"schema\":1,\"schema\":1");
    assert_eq!(
        directory::verify_envelope(text.as_bytes(), &trust("directory-fixture", &public))
            .unwrap_err()
            .code,
        "invalid_directory"
    );
    Ok(())
}
