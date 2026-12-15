use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use app::services::selection::{
    Candidate, CandidateIdentity, CandidateTransfer, ConnectionState, MonotonicClock, OriginSample, OriginTask,
    ProbeRequest, ProbeResult, ProbeTransport, SelectionContext, SelectionOutcome, SelectionState,
};
use laravel::testing::prelude::*;

const MIB: u64 = 1_048_576;

#[derive(Clone, Default)]
struct FakeTransport {
    state: Arc<Mutex<FakeState>>,
}

#[derive(Default)]
struct FakeState {
    probes: Vec<ProbeRequest>,
    answers: HashMap<String, ProbeResult>,
    delay_ms: u64,
}

impl FakeTransport {
    fn answer(&self, origin: &str, result: ProbeResult) -> Self {
        self.state.lock().unwrap().answers.insert(origin.to_owned(), result);
        self.clone()
    }

    fn delay(&self, delay_ms: u64) -> Self {
        self.state.lock().unwrap().delay_ms = delay_ms;
        self.clone()
    }

    fn probe_count(&self) -> usize {
        self.state.lock().unwrap().probes.len()
    }
}

impl ProbeTransport for FakeTransport {
    fn probe(&self, request: ProbeRequest) -> Pin<Box<dyn Future<Output = ProbeResult> + Send + 'static>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let (delay, result) = {
                let mut locked = state.lock().unwrap();
                locked.probes.push(request.clone());
                let result = locked
                    .answers
                    .get(&request.origin_key)
                    .copied()
                    .unwrap_or(ProbeResult::Unavailable);
                (locked.delay_ms, result)
            };
            if delay > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            }
            result
        })
    }
}

#[derive(Clone, Default)]
struct FakeClock {
    now: Arc<Mutex<u64>>,
}

impl FakeClock {
    fn set(&self, value: u64) {
        *self.now.lock().unwrap() = value;
    }
}

impl MonotonicClock for FakeClock {
    fn now_ms(&self) -> u64 {
        *self.now.lock().unwrap()
    }
}

fn identity(offer_key: &str, source_key: &str) -> CandidateIdentity {
    CandidateIdentity {
        app_key: "app".to_owned(),
        offer_key: offer_key.to_owned(),
        generation: "gen".to_owned(),
        source_key: source_key.to_owned(),
        source_label: format!("Source {source_key}"),
        source_revision: 1,
        provider: "tar".to_owned(),
        profile: "portable".to_owned(),
        native_id: "org.example.Clock".to_owned(),
        version: "1.0.0".to_owned(),
        arch: "x86_64".to_owned(),
        channel: "stable".to_owned(),
        display_name: "Clock".to_owned(),
        artifact_pin: "pin".to_owned(),
    }
}

fn candidate(
    offer_key: &str,
    origin_key: &str,
    bytes: Option<u64>,
    sizes_known: bool,
    fully_cached: bool,
) -> Candidate {
    Candidate::eligible(
        identity(offer_key, &format!("src-{offer_key}")),
        CandidateTransfer {
            sizes_known,
            fully_cached,
            origins: if fully_cached {
                Vec::new()
            } else {
                vec![OriginTask {
                    origin_key: origin_key.to_owned(),
                    url: format!("https://{origin_key}/artifact.tar.gz"),
                    bytes,
                }]
            },
            known_bytes: if fully_cached {
                Some(0)
            } else if sizes_known {
                bytes
            } else {
                None
            },
        },
    )
}

fn sample(latency_ms: u64, mib_per_sec: u64) -> ProbeResult {
    ProbeResult::Sample(OriginSample {
        latency_ms,
        throughput_bps: mib_per_sec * MIB,
        bytes_read: 64 * 1024,
    })
}

fn context(epoch: &str) -> SelectionContext {
    SelectionContext {
        connection: ConnectionState::Online,
        measurement_enabled: true,
        network_epoch: epoch.to_owned(),
        catalog_revision: 1,
    }
}

fn state_for(transport: &FakeTransport, clock: &FakeClock) -> SelectionState {
    let state = SelectionState::default();
    state.replace_transport(Arc::new(transport.clone()));
    state.replace_clock(Arc::new(clock.clone()));
    state
}

fn chosen(outcome: SelectionOutcome) -> (String, app::services::selection::SelectionEvidence) {
    match outcome {
        SelectionOutcome::Chosen { identity, evidence } => (identity.offer_key, evidence),
        other => panic!("expected a chosen candidate, got {other:?}"),
    }
}

#[laravel::test]
async fn fast_bandwidth_beats_latency_and_network_change_reverses_winner(_app: Application) {
    let transport = FakeTransport::default()
        .answer("a.example", sample(80, 10))
        .answer("b.example", sample(20, 4));
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let candidates = vec![
        candidate("offer-a", "a.example", Some(20 * MIB), true, false),
        candidate("offer-b", "b.example", Some(20 * MIB), true, false),
    ];
    let (first, evidence) = chosen(app::services::selection::choose(&candidates, &context("epoch-1"), &state).await);
    assert_eq!(first, "offer-a");
    assert_eq!(evidence.candidates[0].estimated_ms, Some(2080));
    assert_eq!(evidence.candidates[1].estimated_ms, Some(5020));
    assert_eq!(evidence.reason_code, "lowest_estimated_download_time");
    assert_eq!(transport.probe_count(), 2);

    let transport2 = FakeTransport::default()
        .answer("a.example", sample(80, 2))
        .answer("b.example", sample(20, 8));
    let state2 = state_for(&transport2, &clock);
    let (second, evidence2) = chosen(app::services::selection::choose(&candidates, &context("epoch-2"), &state2).await);
    assert_eq!(second, "offer-b");
    assert_eq!(evidence2.candidates[0].estimated_ms, Some(10080));
    assert_eq!(evidence2.candidates[1].estimated_ms, Some(2520));
    assert_eq!(transport2.probe_count(), 2);
}

#[laravel::test]
async fn base_cost_and_cached_base_reverse_the_result(_app: Application) {
    let transport = FakeTransport::default()
        .answer("a.example", sample(80, 10))
        .answer("b.example", sample(20, 4));
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let a_with_base = candidate("offer-a", "a.example", Some(200 * MIB), true, false);
    let b = candidate("offer-b", "b.example", Some(20 * MIB), true, false);
    let (winner, evidence) =
        chosen(app::services::selection::choose(&[a_with_base, b.clone()], &context("epoch-base"), &state).await);
    assert_eq!(winner, "offer-b");
    assert_eq!(evidence.candidates[0].estimated_ms, Some(20_080));
    assert_eq!(evidence.candidates[1].estimated_ms, Some(5_020));

    let transport2 = FakeTransport::default()
        .answer("a.example", sample(80, 10))
        .answer("b.example", sample(20, 4));
    let state2 = state_for(&transport2, &clock);
    let a_cached_base = candidate("offer-a", "a.example", Some(20 * MIB), true, false);
    let (winner, evidence) =
        chosen(app::services::selection::choose(&[a_cached_base, b], &context("epoch-cached-base"), &state2).await);
    assert_eq!(winner, "offer-a");
    assert_eq!(evidence.candidates[0].estimated_ms, Some(2_080));
    assert_eq!(evidence.candidates[1].estimated_ms, Some(5_020));
}

#[laravel::test]
async fn equivalent_estimates_prefer_fewer_missing_bytes(_app: Application) {
    let transport = FakeTransport::default()
        .answer("a.example", sample(20, 10))
        .answer("b.example", sample(60, 5));
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let candidates = vec![
        candidate("offer-a", "a.example", Some(20 * MIB), true, false),
        candidate("offer-b", "b.example", Some(10 * MIB), true, false),
    ];
    let (winner, evidence) = chosen(app::services::selection::choose(&candidates, &context("epoch-tie"), &state).await);
    assert_eq!(winner, "offer-b");
    assert_eq!(evidence.candidates[0].estimated_ms, Some(2_020));
    assert_eq!(evidence.candidates[1].estimated_ms, Some(2_060));
    assert_eq!(evidence.reason_code, "fewer_missing_bytes");
}

#[laravel::test]
async fn unknown_size_uses_equal_data_speed_not_a_fabricated_app_eta(_app: Application) {
    let transport = FakeTransport::default()
        .answer("a.example", sample(80, 10))
        .answer("b.example", sample(20, 4));
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let candidates = vec![
        candidate("offer-a", "a.example", None, false, false),
        candidate("offer-b", "b.example", Some(20 * MIB), true, false),
    ];
    let (winner, evidence) =
        chosen(app::services::selection::choose(&candidates, &context("epoch-unknown"), &state).await);
    assert_eq!(winner, "offer-a");
    assert_eq!(evidence.comparison, "equal_data_speed");
    assert_eq!(evidence.reason_code, "equal_data_speed");
    assert!(evidence.explanation.contains("equal data"));
    assert_eq!(evidence.candidates[0].estimated_ms, Some(180));
    assert_eq!(evidence.candidates[1].estimated_ms, Some(270));
}

#[laravel::test]
async fn bad_and_offline_alternatives_never_probe_untrusted_sources(_app: Application) {
    let transport = FakeTransport::default().answer("c.example", sample(1, 100));
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let candidates = vec![
        Candidate::ineligible(identity("offer-c", "src-c"), "untrusted_source"),
        candidate("offer-a", "a.example", Some(20 * MIB), true, true),
        candidate("offer-b", "b.example", Some(20 * MIB), true, false),
    ];
    let mut offline = context("epoch-offline");
    offline.connection = ConnectionState::Offline;
    let (winner, evidence) = chosen(app::services::selection::choose(&candidates, &offline, &state).await);
    assert_eq!(winner, "offer-a");
    assert!(evidence.cache_flag);
    assert_eq!(evidence.reason_code, "already_downloaded");
    assert_eq!(transport.probe_count(), 0);
    assert_eq!(
        evidence
            .candidates
            .iter()
            .find(|entry| entry.offer_key == "offer-c")
            .unwrap()
            .reason_codes,
        vec!["untrusted_source".to_owned()]
    );

    let uncached = vec![
        candidate("offer-a", "a.example", Some(20 * MIB), true, false),
        candidate("offer-b", "b.example", Some(20 * MIB), true, false),
    ];
    let outcome = app::services::selection::choose(&uncached, &offline, &state).await;
    assert_eq!(
        outcome,
        SelectionOutcome::ConnectionRequired {
            code: "connection_required".to_owned(),
            message: "Connection required: no verified offer is completely cached.".to_owned(),
        }
    );
    assert_eq!(transport.probe_count(), 0);
}

#[laravel::test]
async fn ambiguity_and_too_many_origins_require_manual_choice(_app: Application) {
    let transport = FakeTransport::default()
        .answer("a.example", ProbeResult::Unknown)
        .answer("b.example", ProbeResult::Unknown);
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let candidates = vec![
        candidate("offer-a", "a.example", Some(20 * MIB), true, false),
        candidate("offer-b", "b.example", Some(20 * MIB), true, false),
    ];
    let outcome = app::services::selection::choose(&candidates, &context("epoch-unknowns"), &state).await;
    match outcome {
        SelectionOutcome::ManualChoice { code, .. } => assert_eq!(code, "comparison_unavailable"),
        other => panic!("expected manual choice, got {other:?}"),
    }
    assert_eq!(transport.probe_count(), 2);

    let transport7 = FakeTransport::default();
    let state7 = state_for(&transport7, &clock);
    let seven: Vec<Candidate> = (0..7)
        .map(|index| {
            candidate(
                &format!("offer-{index}"),
                &format!("origin-{index}.example"),
                Some(20 * MIB),
                true,
                false,
            )
        })
        .collect();
    let outcome = app::services::selection::choose(&seven, &context("epoch-seven"), &state7).await;
    match outcome {
        SelectionOutcome::ManualChoice { code, .. } => assert_eq!(code, "too_many_origins"),
        other => panic!("expected manual choice, got {other:?}"),
    }
    assert_eq!(transport7.probe_count(), 0);
}

#[laravel::test]
async fn shared_origin_is_probed_once_and_cache_respects_age_epoch_and_errors(_app: Application) {
    let transport = FakeTransport::default().answer("shared.example", sample(30, 5));
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let a = candidate("offer-a", "shared.example", Some(20 * MIB), true, false);
    let b = candidate("offer-b", "shared.example", Some(10 * MIB), true, false);
    let context1 = context("epoch-shared");
    let (winner, evidence) = chosen(app::services::selection::choose(&[a.clone(), b.clone()], &context1, &state).await);
    assert_eq!(winner, "offer-b");
    assert_eq!(transport.probe_count(), 1);
    assert_eq!(evidence.measured_origin_count, 1);
    assert_eq!(evidence.probe_bytes, 64 * 1024);

    clock.set(29_000);
    let (_, evidence) = chosen(app::services::selection::choose(&[a.clone(), b.clone()], &context1, &state).await);
    assert!(evidence.used_recent_measurements);
    assert_eq!(transport.probe_count(), 1);

    clock.set(30_001);
    let _ = app::services::selection::choose(&[a.clone(), b.clone()], &context1, &state).await;
    assert_eq!(transport.probe_count(), 2);

    transport
        .state
        .lock()
        .unwrap()
        .answers
        .insert("shared.example".to_owned(), ProbeResult::Unavailable);
    clock.set(60_002);
    let outcome = app::services::selection::choose(&[a.clone(), b.clone()], &context1, &state).await;
    assert!(matches!(outcome, SelectionOutcome::ConnectionRequired { .. }));
    assert_eq!(transport.probe_count(), 3);

    transport
        .state
        .lock()
        .unwrap()
        .answers
        .insert("shared.example".to_owned(), sample(30, 5));
    clock.set(60_003);
    let _ = app::services::selection::choose(&[a, b], &context1, &state).await;
    assert_eq!(transport.probe_count(), 4);
}

#[laravel::test]
async fn metered_disabled_measurement_uses_fresh_cache_or_manual_choice(_app: Application) {
    let transport = FakeTransport::default().answer("a.example", sample(30, 5));
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let a = candidate("offer-a", "a.example", Some(20 * MIB), true, false);
    let mut online = context("epoch-metered");
    let (_, first) = chosen(app::services::selection::choose(std::slice::from_ref(&a), &online, &state).await);
    assert!(!first.used_recent_measurements);

    online.connection = ConnectionState::Metered;
    online.measurement_enabled = false;
    let (winner, cached) = chosen(app::services::selection::choose(&[a], &online, &state).await);
    assert_eq!(winner, "offer-a");
    assert!(cached.used_recent_measurements);
    assert_eq!(transport.probe_count(), 1);

    let b = candidate("offer-b", "b.example", Some(20 * MIB), true, false);
    let outcome = app::services::selection::choose(&[b], &online, &state).await;
    match outcome {
        SelectionOutcome::ManualChoice { code, .. } => assert_eq!(code, "metered_measurement_disabled"),
        other => panic!("expected manual choice, got {other:?}"),
    }
    assert_eq!(transport.probe_count(), 1);
}

#[laravel::test]
async fn invalid_throughput_is_not_used_as_a_sample(_app: Application) {
    let transport = FakeTransport::default().answer(
        "bad.example",
        ProbeResult::Sample(OriginSample {
            latency_ms: 10,
            throughput_bps: 0,
            bytes_read: 64 * 1024,
        }),
    );
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let candidates = vec![candidate("offer-a", "bad.example", Some(20 * MIB), true, false)];
    let outcome = app::services::selection::choose(&candidates, &context("epoch-bad"), &state).await;
    match outcome {
        SelectionOutcome::ManualChoice { code, .. } => assert_eq!(code, "comparison_unavailable"),
        other => panic!("expected manual choice, got {other:?}"),
    }
    assert_eq!(transport.probe_count(), 1);
}

#[laravel::test]
async fn zero_missing_bytes_and_full_cache_win_with_zero_cost(_app: Application) {
    let transport = FakeTransport::default();
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let cached = candidate("offer-cached", "a.example", Some(0), true, false);
    let other = candidate("offer-other", "b.example", Some(20 * MIB), true, false);
    let (winner, evidence) =
        chosen(app::services::selection::choose(&[cached, other], &context("epoch-zero"), &state).await);
    assert_eq!(winner, "offer-cached");
    assert!(evidence.cache_flag);
    assert_eq!(evidence.candidates[0].estimated_ms, Some(0));
    assert_eq!(transport.probe_count(), 0);
}

#[laravel::test]
async fn comparison_deadline_stops_pending_probes_safely(_app: Application) {
    let transport = FakeTransport::default()
        .answer("slow.example", sample(20, 4))
        .delay(3_000);
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let candidates = vec![candidate("offer-slow", "slow.example", Some(20 * MIB), true, false)];
    let started = std::time::Instant::now();
    let outcome = app::services::selection::choose(&candidates, &context("epoch-deadline"), &state).await;
    let elapsed = started.elapsed();
    assert!(
        elapsed >= std::time::Duration::from_millis(2_400),
        "returned too early: {elapsed:?}"
    );
    assert!(
        elapsed < std::time::Duration::from_millis(3_400),
        "deadline exceeded: {elapsed:?}"
    );
    match outcome {
        SelectionOutcome::ConnectionRequired { code, .. } => assert_eq!(code, "connection_required"),
        other => panic!("expected connection required, got {other:?}"),
    }
}

#[laravel::test]
async fn equal_estimates_and_equal_bytes_use_stable_identity(_app: Application) {
    let transport = FakeTransport::default()
        .answer("a.example", sample(20, 5))
        .answer("b.example", sample(20, 5));
    let clock = FakeClock::default();
    let state = state_for(&transport, &clock);
    let candidates = vec![
        candidate("offer-b", "b.example", Some(20 * MIB), true, false),
        candidate("offer-a", "a.example", Some(20 * MIB), true, false),
    ];
    let (winner, evidence) =
        chosen(app::services::selection::choose(&candidates, &context("epoch-identity"), &state).await);
    assert_eq!(winner, "offer-a");
    assert_eq!(evidence.reason_code, "stable_identity_tie");
}

mod integration {
    use super::*;
    use app::models::{Installation, Offer, Operation, Source};
    use app::services::catalog;
    use app::services::catalog_identity;
    use app::services::installations::AppImageProvider;
    use app::services::library::{generate_key, sha256_file};
    use app::services::operations::{self, Observation, OperationProvider, Plan};
    use laravel::http::client;
    use laravel::time::ToSpan;
    use laravel_rust_tauri::testing::TauriFake;
    use tempfile::tempdir;

    const GROUP_KEY: &str = "3f2e2b24f70403dffcd7f7e9dfc41a81be4facbe5d39ee786524f12f993cdb2d";
    const ENDPOINT_A: &str = "f997338706f1a98acd4c1ad28751e361a69c360067319f2989f164c25a21f6d2";
    const ENDPOINT_B: &str = "33750be62360aeef1d036f83a9c437798df6f9699870da69da44c90e6fd8490a";
    const ORIGIN_A: &str = "https://127.0.0.1:18443";
    const ORIGIN_B: &str = "https://127.0.0.1:18444";
    const FINGERPRINT: &str = "61ffe62a475c1334e4b3de46026609d4cdf1e11093081c4547530a69608248e2";

    fn artifact_bytes() -> Vec<u8> {
        std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/network/clock.tar.gz"))
            .unwrap()
    }

    fn artifact_pin() -> String {
        sha256_file(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/network/clock.tar.gz"))
            .unwrap()
    }

    async fn make_source(
        label: &str,
        public_key: &str,
        endpoint_key: &str,
        base_url: &str,
        generation: &str,
        fingerprint: &str,
    ) -> Source {
        let public_key = public_key.to_owned();
        let endpoint_key = endpoint_key.to_owned();
        let label = label.to_owned();
        let config_json = format!(r#"{{"schema":1,"base_url":"{base_url}","options":{{"index_path":"index.json"}}}}"#);
        let fingerprint = fingerprint.to_owned();
        let verification_json = format!(
            r#"{{"scheme":"ed25519","key_id":"selection-fixture","public_key":"Ez8gQj9ccmuu6JkiuO4pCNhqidErV5OzEw/xxvUw4ZU=","fingerprint":"{fingerprint}"}}"#
        );
        let generation = generation.to_owned();
        Source::factory()
            .state(move |source, _| {
                source
                    .public_key(public_key.clone())
                    .kind("portable".to_owned())
                    .profile("portable".to_owned())
                    .label(label.clone())
                    .endpoint_key(endpoint_key.clone())
                    .config_json(config_json.clone())
                    .verification_json(verification_json.clone())
                    .trust("pinned".to_owned())
                    .enabled(true)
                    .active_generation(Some(generation.clone()))
                    .revision(1)
            })
            .create()
            .await
            .unwrap()
    }

    async fn make_offer(source: &Source, generation: &str, offer_key: &str, pin: &str, bytes: u64) -> Offer {
        let source_id = source.id;
        let generation = generation.to_owned();
        let offer_key = offer_key.to_owned();
        let pin = pin.to_owned();
        Offer::factory()
            .state(move |offer, _| {
                offer
                    .source_id(source_id)
                    .generation(generation.clone())
                    .offer_key(offer_key.clone())
                    .app_key(GROUP_KEY.to_owned())
                    .provider("tar".to_owned())
                    .profile("portable".to_owned())
                    .native_id("org.example.Clock".to_owned())
                    .version("1.0.0".to_owned())
                    .arch("x86_64".to_owned())
                    .channel("stable".to_owned())
                    .display_name("Clock".to_owned())
                    .summary(Some("Fixture portable clock".to_owned()))
                    .group_name(Some("Clock".to_owned()))
                    .group_summary(Some("Fixture portable clock".to_owned()))
                    .canonical_id(Some("org.example.clock".to_owned()))
                    .edition(Some("portable".to_owned()))
                    .release_line(Some("stable".to_owned()))
                    .auto_allowed(true)
                    .group_registry_version(catalog_identity::REGISTRY_VERSION)
                    .aliases_json("[]".to_owned())
                    .artifact_pin(pin.clone())
                    .download_bytes(Some(bytes))
                    .metadata_json(r#"{"artifact_path":"clock.tar.gz"}"#.to_owned())
            })
            .create()
            .await
            .unwrap()
    }

    async fn seed_group() -> (Source, Offer, Source, Offer) {
        let pin = artifact_pin();
        let size = artifact_bytes().len() as u64;
        let a = make_source(
            "Origin A",
            &"a".repeat(32),
            ENDPOINT_A,
            "https://127.0.0.1:18443/portable/",
            "gen-a",
            FINGERPRINT,
        )
        .await;
        let b = make_source(
            "Origin B",
            &"b".repeat(32),
            ENDPOINT_B,
            "https://127.0.0.1:18444/portable/",
            "gen-b",
            FINGERPRINT,
        )
        .await;
        let offer_a = make_offer(&a, "gen-a", &"1".repeat(64), &pin, size).await;
        let offer_b = make_offer(&b, "gen-b", &"2".repeat(64), &pin, size).await;
        (a, offer_a, b, offer_b)
    }

    fn transport_a_faster() -> FakeTransport {
        FakeTransport::default()
            .answer(ORIGIN_A, sample(10, 10))
            .answer(ORIGIN_B, sample(200, 1))
    }

    async fn configure_state(
        transport: &FakeTransport,
        connection: ConnectionState,
    ) -> laravel::container::Inject<SelectionState> {
        let state = laravel::resolve::<SelectionState>().await.unwrap();
        state.replace_transport(Arc::new(transport.clone()));
        state.replace_clock(Arc::new(FakeClock::default()));
        state.set_policy(connection, true);
        state
    }

    fn auto_form(app_key: &str, catalog_revision: i64) -> Vec<(String, String)> {
        vec![
            ("request_key".to_owned(), generate_key()),
            ("app_key".to_owned(), app_key.to_owned()),
            ("policy".to_owned(), "auto".to_owned()),
            ("catalog_revision".to_owned(), catalog_revision.to_string()),
        ]
    }

    async fn find_operation(key: &str) -> Operation {
        Operation::query()
            .filter(Operation::public_key.eq(key))
            .first()
            .await
            .unwrap()
            .unwrap()
    }

    #[laravel::test]
    async fn auto_handler_selects_fastest_and_rejects_mixed_stale_and_metered_requests(
        app: Application,
    ) -> laravel::Result<()> {
        let temp = tempdir().unwrap();
        let data = temp.path().join("data");
        let fake = TauriFake::new().with_data_dir(&data);
        let _tauri = app.swap(fake.handle());
        let (_a, offer_a, _b, offer_b) = seed_group().await;
        let transport = transport_a_faster();
        let state = configure_state(&transport, ConnectionState::Online).await;
        let revision = catalog::catalog_revision().await?;
        let before = Operation::query().count().await?;

        // Exact selection never probes and pins the requested slower offer.
        let response = app
            .post("/install-plans")
            .form([
                ("request_key", generate_key()),
                ("offer_key", offer_b.offer_key.clone()),
                ("generation", offer_b.generation.clone()),
                ("source_revision", "1".to_owned()),
                ("app_key", GROUP_KEY.to_owned()),
                ("policy", "exact".to_owned()),
            ])
            .await;
        response.assert_redirect();
        assert_eq!(transport.probe_count(), 0);
        let exact_location = response.header("location").expect("activity location").to_owned();
        assert_eq!(
            exact_location,
            "/activity/".to_owned() + &exact_location["/activity/".len()..]
        );
        let exact_op = Operation::query()
            .order_by(Operation::id.desc())
            .first()
            .await?
            .unwrap();
        let exact_intent: operations::Intent = serde_json::from_str(&exact_op.intent_json)?;
        assert_eq!(exact_intent.offer_key.as_deref(), Some(offer_b.offer_key.as_str()));
        assert!(exact_intent.selection.is_none());

        // Automatic selection records measured evidence and chosen exact offer.
        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        let auto_location = response.header("location").expect("activity location").to_owned();
        let auto_key = auto_location.trim_start_matches("/activity/").to_owned();
        assert!(auto_key.len() == 32 && auto_key.bytes().all(|b| b.is_ascii_hexdigit()));
        let auto_op = find_operation(&auto_key).await;
        let auto_intent: operations::Intent = serde_json::from_str(&auto_op.intent_json)?;
        assert_eq!(auto_intent.mode.as_deref(), Some("auto"));
        assert_eq!(auto_intent.offer_key.as_deref(), Some(offer_a.offer_key.as_str()));
        let evidence = auto_intent.selection.as_ref().expect("selection evidence");
        assert_eq!(evidence.chosen_source_label, "Origin A");
        assert_eq!(evidence.candidate_count, 2);
        assert_eq!(evidence.eligible_count, 2);
        assert_eq!(evidence.reason_code, "lowest_estimated_download_time");
        assert_eq!(transport.probe_count(), 2);
        let after_auto = Operation::query().count().await?;
        assert_eq!(after_auto, before + 2);

        // Mixed auto + exact fields is rejected without creating an operation.
        let mut mixed = auto_form(GROUP_KEY, revision);
        mixed.push(("offer_key".to_owned(), offer_a.offer_key.clone()));
        let response = app.post("/install-plans").form(mixed).await;
        response.assert_redirect();
        assert_eq!(Operation::query().count().await?, after_auto);

        // Stale catalog revision is rejected.
        let response = app
            .post("/install-plans")
            .form(auto_form(GROUP_KEY, revision + 5))
            .await;
        response.assert_redirect();
        assert_eq!(Operation::query().count().await?, after_auto);

        // Metered connection with measurement disabled needs a manual source choice.
        state.set_policy(ConnectionState::Metered, false);
        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        assert_eq!(Operation::query().count().await?, after_auto);
        assert_eq!(transport.probe_count(), 2);

        let _ = offer_b;
        state.set_policy(ConnectionState::Online, true);
        Ok(())
    }

    #[laravel::test]
    async fn disabled_and_unapproved_fast_alternatives_are_excluded_before_probes(
        app: Application,
    ) -> laravel::Result<()> {
        let temp = tempdir().unwrap();
        let data = temp.path().join("data");
        let fake = TauriFake::new().with_data_dir(&data);
        let _tauri = app.swap(fake.handle());
        let (_a, offer_a, _b, offer_b) = seed_group().await;
        let transport = transport_a_faster();
        let _state = configure_state(&transport, ConnectionState::Online).await;
        let revision = catalog::catalog_revision().await?;

        let a_key = "a".repeat(32);
        laravel::db::query!("UPDATE sources SET enabled = FALSE WHERE public_key = {a_key}")
            .update()
            .await?;
        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        let location = response.header("location").expect("activity location").to_owned();
        let operation_key = location.trim_start_matches("/activity/").to_owned();
        let operation = find_operation(&operation_key).await;
        let intent: operations::Intent = serde_json::from_str(&operation.intent_json)?;
        assert_eq!(intent.offer_key.as_deref(), Some(offer_b.offer_key.as_str()));
        let evidence = intent.selection.as_ref().unwrap();
        let excluded = evidence
            .candidates
            .iter()
            .find(|candidate| candidate.offer_key == offer_a.offer_key)
            .unwrap();
        assert_eq!(excluded.state, "ineligible");
        assert!(excluded.reason_codes.contains(&"source_disabled".to_owned()));
        assert_eq!(transport.probe_count(), 1);
        assert_eq!(transport.state.lock().unwrap().probes[0].origin_key, ORIGIN_B);

        // A different key fingerprint on the fast source is not approved.
        let b_source_key = "b".repeat(32);
        laravel::db::query!("UPDATE sources SET enabled = TRUE WHERE public_key = {a_key}")
            .update()
            .await?;
        let bad_verification = format!(
            r#"{{"scheme":"ed25519","key_id":"selection-fixture","public_key":"Ez8gQj9ccmuu6JkiuO4pCNhqidErV5OzEw/xxvUw4ZU=","fingerprint":"{}"}}"#,
            "0".repeat(64)
        );
        laravel::db::query!("UPDATE sources SET verification_json = {bad_verification} WHERE public_key = {a_key}")
            .update()
            .await?;
        let _ = b_source_key;
        let transport2 = transport_a_faster();
        let _state2 = configure_state(&transport2, ConnectionState::Online).await;
        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        let location = response.header("location").expect("activity location").to_owned();
        let operation_key = location.trim_start_matches("/activity/").to_owned();
        let operation = find_operation(&operation_key).await;
        let intent: operations::Intent = serde_json::from_str(&operation.intent_json)?;
        let evidence = intent.selection.as_ref().unwrap();
        assert_eq!(intent.offer_key.as_deref(), Some(offer_b.offer_key.as_str()));
        let excluded = evidence
            .candidates
            .iter()
            .find(|candidate| candidate.offer_key == offer_a.offer_key)
            .unwrap();
        assert!(excluded.reason_codes.contains(&"unapproved_key".to_owned()));
        assert_eq!(transport2.probe_count(), 1);

        // A revoked fast source is excluded as well.
        laravel::db::query!(
            "UPDATE sources SET verification_json = verification_json, retired_at = CURRENT_TIMESTAMP WHERE public_key = {a_key}"
        )
        .update()
        .await?;
        let transport3 = transport_a_faster();
        let _state3 = configure_state(&transport3, ConnectionState::Online).await;
        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        let location = response.header("location").expect("activity location").to_owned();
        let operation_key = location.trim_start_matches("/activity/").to_owned();
        let operation = find_operation(&operation_key).await;
        let intent: operations::Intent = serde_json::from_str(&operation.intent_json)?;
        let evidence = intent.selection.as_ref().unwrap();
        let excluded = evidence
            .candidates
            .iter()
            .find(|candidate| candidate.offer_key == offer_a.offer_key)
            .unwrap();
        assert!(excluded.reason_codes.contains(&"source_revoked".to_owned()));
        assert_eq!(transport3.probe_count(), 1);
        Ok(())
    }

    #[laravel::test]
    async fn auto_winner_freezes_evidence_applies_and_rechecks_changed_source(app: Application) -> laravel::Result<()> {
        let temp = tempdir().unwrap();
        let data = temp.path().join("data");
        let applications = temp.path().join("applications");
        let fake = TauriFake::new().with_data_dir(&data);
        let _tauri = app.swap(fake.handle());
        let provider = AppImageProvider::new(&data, &applications);
        let (a, offer_a, _b, _offer_b) = seed_group().await;
        let artifact = artifact_bytes();
        let pin = artifact_pin();
        let _http = client::fake()
            .with("127.0.0.1:18443/*", client::response().body(artifact.clone()))
            .with("127.0.0.1:18444/*", client::response().body(artifact.clone()));
        let transport = transport_a_faster();
        let _state = configure_state(&transport, ConnectionState::Online).await;
        let revision = catalog::catalog_revision().await?;

        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        let location = response.header("location").expect("activity location").to_owned();
        let operation_key = location.trim_start_matches("/activity/").to_owned();
        operations::run_until_idle(&provider, 8).await.unwrap();
        let planned = find_operation(&operation_key).await;
        assert_eq!(planned.state, "awaiting_review", "{:?}", planned.error_code);
        let plan: Plan = serde_json::from_str(planned.plan_json.as_deref().unwrap())?;
        let selection = plan.selection.as_ref().expect("plan selection evidence");
        assert_eq!(selection.chosen_source_label, "Origin A");
        assert_eq!(selection.chosen_offer_key, offer_a.offer_key);
        assert_eq!(selection.chosen_artifact_pin, pin);
        assert_eq!(
            plan.tar.as_ref().and_then(|tar| tar.source_key.as_deref()),
            Some(a.public_key.as_str())
        );
        assert_eq!(
            plan.tar.as_ref().and_then(|tar| tar.offer_key.as_deref()),
            Some(offer_a.offer_key.as_str())
        );
        assert_eq!(plan.selection.as_ref().unwrap().candidates.len(), 2);
        let staged = data.join("staging").join(&plan.tar.as_ref().unwrap().intake_key);
        assert!(staged.join("input").is_file());

        operations::confirm(
            &planned.public_key,
            planned.revision,
            planned.plan_digest.as_deref().unwrap(),
            &[],
        )
        .await
        .unwrap();
        operations::run_until_idle(&provider, 8).await.unwrap();
        let done = find_operation(&operation_key).await;
        assert_eq!(done.state, "succeeded", "{:?}", done.error_code);
        assert!(!staged.exists(), "completed offer left its staged download");
        let installation = Installation::query().first().await?.unwrap();
        assert_eq!(installation.source_key.as_deref(), Some(a.public_key.as_str()));
        assert_eq!(installation.source_revision, Some(1));
        let receipt = app::services::library::read_receipt(
            &app::services::library::DesktopPaths::from_data_dir(&data).apps,
            &installation.public_key,
        )?;
        assert_eq!(receipt.origin.source_key.as_deref(), Some(a.public_key.as_str()));

        // A restart after the terminal commit but before cleanup is safe and idempotent.
        std::fs::create_dir_all(&staged)?;
        std::fs::write(staged.join("input"), &artifact)?;
        operations::recover_pending(Some(&data)).await.unwrap();
        operations::recover_pending(Some(&data)).await.unwrap();
        assert!(!staged.exists());
        assert_eq!(Installation::query().count().await?, 1);
        Ok(())
    }

    #[laravel::test]
    async fn changed_source_after_confirm_is_rechecked_before_apply(app: Application) -> laravel::Result<()> {
        let temp = tempdir().unwrap();
        let data = temp.path().join("data");
        let applications = temp.path().join("applications");
        let fake = TauriFake::new().with_data_dir(&data);
        let _tauri = app.swap(fake.handle());
        let provider = AppImageProvider::new(&data, &applications);
        let (_a, _offer_a, _b, _offer_b) = seed_group().await;
        let artifact = artifact_bytes();
        let _http = client::fake()
            .with("127.0.0.1:18443/*", client::response().body(artifact.clone()))
            .with("127.0.0.1:18444/*", client::response().body(artifact));
        let transport = transport_a_faster();
        let _state = configure_state(&transport, ConnectionState::Online).await;
        let revision = catalog::catalog_revision().await?;
        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        let location = response.header("location").expect("activity location").to_owned();
        let operation_key = location.trim_start_matches("/activity/").to_owned();
        operations::run_until_idle(&provider, 8).await.unwrap();
        let planned = find_operation(&operation_key).await;
        assert_eq!(planned.state, "awaiting_review");
        let plan: Plan = serde_json::from_str(planned.plan_json.as_deref().unwrap())?;
        let staged = data.join("staging").join(plan.tar.unwrap().intake_key);
        assert!(staged.join("input").is_file());
        operations::confirm(
            &planned.public_key,
            planned.revision,
            planned.plan_digest.as_deref().unwrap(),
            &[],
        )
        .await
        .unwrap();
        let a_key = "a".repeat(32);
        laravel::db::query!("UPDATE sources SET enabled = FALSE WHERE public_key = {a_key}")
            .update()
            .await?;
        operations::run_until_idle(&provider, 8).await.unwrap();
        let failed = find_operation(&operation_key).await;
        assert_eq!(failed.state, "failed");
        assert_eq!(failed.error_code.as_deref(), Some("selection_stale"));
        assert!(!staged.exists(), "known failure left its staged download");
        assert_eq!(Installation::query().count().await?, 0);
        Ok(())
    }

    #[laravel::test]
    async fn cancelled_review_and_reconciled_offer_release_only_their_owned_stages(
        app: Application,
    ) -> laravel::Result<()> {
        let temporary = tempdir().unwrap();
        let data = temporary.path().join("data");
        let _tauri = app.swap(TauriFake::new().with_data_dir(&data).handle());
        let provider = AppImageProvider::new(&data, temporary.path().join("applications"));
        let original = temporary.path().join("original.tar.gz");
        let artifact = artifact_bytes();
        std::fs::write(&original, &artifact)?;
        let previews = app::services::intake::IntakeRegistry::default();
        let batch = app::services::intake::accept_paths(&previews, &data, vec![original.clone()]).await?;
        let preview = previews.staged_file(&batch.key, &batch.items[0].intake_key).unwrap();
        let _group = seed_group().await;
        let _http = client::fake()
            .with("127.0.0.1:18443/*", client::response().body(artifact.clone()))
            .with("127.0.0.1:18444/*", client::response().body(artifact.clone()));
        let _state = configure_state(&transport_a_faster(), ConnectionState::Online).await;
        let revision = catalog::catalog_revision().await?;

        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        let location = response.header("location").expect("activity location");
        let key = location.trim_start_matches("/activity/");
        operations::run_until_idle(&provider, 8).await.unwrap();
        let reviewed = find_operation(key).await;
        let plan: Plan = serde_json::from_str(reviewed.plan_json.as_deref().unwrap())?;
        let staged = data.join("staging").join(&plan.tar.unwrap().intake_key);
        assert!(staged.join("input").is_file());
        app.post(format!("/activity/{key}/cancellations"))
            .form([("revision", reviewed.revision.to_string())])
            .await
            .assert_redirect();
        assert_eq!(find_operation(key).await.state, "cancelled");
        assert!(!staged.exists());

        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        let location = response.header("location").expect("activity location");
        let key = location.trim_start_matches("/activity/");
        operations::run_until_idle(&provider, 8).await.unwrap();
        let reviewed = find_operation(key).await;
        let mut plan: Plan = serde_json::from_str(reviewed.plan_json.as_deref().unwrap())?;
        let intake_key = &mut plan.tar.as_mut().unwrap().intake_key;
        let legacy_key = generate_key();
        let legacy_stage = data.join("staging").join(&legacy_key);
        std::fs::rename(data.join("staging").join(&*intake_key), &legacy_stage)?;
        *intake_key = legacy_key;
        let plan_json = serde_json::to_string(&plan)?;
        laravel::db::query!(
            "UPDATE operations SET state = 'applying', plan_json = {plan_json} WHERE public_key = {key}"
        )
        .update()
        .await?;
        assert_eq!(provider.apply(&plan).await.unwrap(), Observation::Exact);

        operations::recover_pending(Some(&data)).await.unwrap();
        let repairing = find_operation(key).await;
        assert_eq!(repairing.state, "needs_repair");
        assert!(operations::cancel(key, repairing.revision, Some(&data)).await.is_err());
        assert_eq!(std::fs::read(legacy_stage.join("input"))?, artifact);
        operations::reconcile(key, repairing.revision).await.unwrap();
        operations::run_until_idle(&provider, 8).await.unwrap();
        assert_eq!(find_operation(key).await.state, "succeeded");
        assert_eq!(Installation::query().first().await?.unwrap().state, "installed");
        assert!(!legacy_stage.exists());
        assert_eq!(std::fs::read(original)?, artifact);
        assert_eq!(std::fs::read(preview)?, artifact);
        Ok(())
    }

    #[laravel::test]
    async fn offline_cached_winner_uses_no_probes_and_manual_group_requires_choice(
        app: Application,
    ) -> laravel::Result<()> {
        let temp = tempdir().unwrap();
        let data = temp.path().join("data");
        let fake = TauriFake::new().with_data_dir(&data);
        let _tauri = app.swap(fake.handle());
        let (_a, offer_a, _b, _offer_b) = seed_group().await;
        let downloads = data.join("downloads");
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::write(downloads.join(artifact_pin()), artifact_bytes()).unwrap();
        let transport = transport_a_faster();
        let state = configure_state(&transport, ConnectionState::Offline).await;
        let revision = catalog::catalog_revision().await?;
        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        let location = response.header("location").expect("activity location").to_owned();
        let operation_key = location.trim_start_matches("/activity/").to_owned();
        let operation = find_operation(&operation_key).await;
        let intent: operations::Intent = serde_json::from_str(&operation.intent_json)?;
        assert_eq!(intent.offer_key.as_deref(), Some(offer_a.offer_key.as_str()));
        let evidence = intent.selection.as_ref().unwrap();
        assert!(evidence.cache_flag);
        assert_eq!(evidence.reason_code, "already_downloaded");
        assert_eq!(transport.probe_count(), 0);

        state.set_policy(ConnectionState::Online, true);
        laravel::db::query!("UPDATE offers SET auto_allowed = FALSE WHERE app_key = {GROUP_KEY}")
            .update()
            .await?;
        let before = Operation::query().count().await?;
        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        assert_eq!(Operation::query().count().await?, before);
        assert_eq!(transport.probe_count(), 0);
        Ok(())
    }

    #[laravel::test]
    async fn expired_review_requires_fresh_selection_evidence(app: Application) -> laravel::Result<()> {
        let temp = tempdir().unwrap();
        let data = temp.path().join("data");
        let applications = temp.path().join("applications");
        let fake = TauriFake::new().with_data_dir(&data);
        let _tauri = app.swap(fake.handle());
        let provider = AppImageProvider::new(&data, &applications);
        let (_a, _offer_a, _b, _offer_b) = seed_group().await;
        let artifact = artifact_bytes();
        let _http = client::fake()
            .with("127.0.0.1:18443/*", client::response().body(artifact.clone()))
            .with("127.0.0.1:18444/*", client::response().body(artifact));
        let transport = transport_a_faster();
        let _state = configure_state(&transport, ConnectionState::Online).await;
        let revision = catalog::catalog_revision().await?;
        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        let location = response.header("location").expect("activity location").to_owned();
        let first_key = location.trim_start_matches("/activity/").to_owned();
        operations::run_until_idle(&provider, 8).await.unwrap();
        let first = find_operation(&first_key).await;
        assert_eq!(first.state, "awaiting_review");
        let first_plan: Plan = serde_json::from_str(first.plan_json.as_deref().unwrap())?;
        let first_evidence = first_plan.selection.clone().unwrap();
        assert_eq!(transport.probe_count(), 2);

        app.travel(16.minutes());
        let error = operations::confirm(
            &first.public_key,
            first.revision,
            first.plan_digest.as_deref().unwrap(),
            &[],
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("expired"), "{error}");

        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        let location = response.header("location").expect("activity location").to_owned();
        let second_key = location.trim_start_matches("/activity/").to_owned();
        assert_ne!(second_key, first_key);
        assert_eq!(transport.probe_count(), 4);
        operations::run_until_idle(&provider, 8).await.unwrap();
        let second = find_operation(&second_key).await;
        assert_eq!(second.state, "awaiting_review");
        let second_plan: Plan = serde_json::from_str(second.plan_json.as_deref().unwrap())?;
        let second_evidence = second_plan.selection.clone().unwrap();
        assert_ne!(second_evidence.measured_at, first_evidence.measured_at);
        operations::confirm(
            &second.public_key,
            second.revision,
            second.plan_digest.as_deref().unwrap(),
            &[],
        )
        .await
        .unwrap();
        operations::run_until_idle(&provider, 8).await.unwrap();
        assert_eq!(find_operation(&second_key).await.state, "succeeded");
        Ok(())
    }

    #[laravel::test]
    async fn missing_download_size_uses_equal_data_explanation(app: Application) -> laravel::Result<()> {
        let temp = tempdir().unwrap();
        let data = temp.path().join("data");
        let fake = TauriFake::new().with_data_dir(&data);
        let _tauri = app.swap(fake.handle());
        let (_a, _offer_a, b, offer_b) = seed_group().await;
        let transport = transport_a_faster();
        let _state = configure_state(&transport, ConnectionState::Online).await;
        let revision = catalog::catalog_revision().await?;
        let source_id = b.id;
        laravel::db::query!("UPDATE offers SET download_bytes = NULL WHERE source_id = {source_id}")
            .update()
            .await?;
        let response = app.post("/install-plans").form(auto_form(GROUP_KEY, revision)).await;
        response.assert_redirect();
        let location = response.header("location").expect("activity location").to_owned();
        let operation_key = location.trim_start_matches("/activity/").to_owned();
        let operation = find_operation(&operation_key).await;
        let intent: operations::Intent = serde_json::from_str(&operation.intent_json)?;
        let evidence = intent.selection.as_ref().expect("selection evidence");
        assert_eq!(evidence.comparison, "equal_data_speed");
        assert_eq!(evidence.reason_code, "equal_data_speed");
        assert!(evidence.explanation.contains("equal data"));
        assert_ne!(intent.offer_key.as_deref(), Some(offer_b.offer_key.as_str()));
        assert_eq!(transport.probe_count(), 2);
        Ok(())
    }
}
