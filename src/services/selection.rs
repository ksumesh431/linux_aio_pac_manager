//! Bounded current-network selection for approved catalog groups.
//!
//! The selector only considers verified reviewed offers, probes approved delivery
//! origins with strict byte/time/concurrency caps, and records an explanatory
//! evidence snapshot. It never contacts a source from search or catalog render.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use laravel::db;
use laravel::http::client;
use laravel::stream::TryStreamExt;
use laravel::time::ExactDuration;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::models::Installation;
use crate::services::catalog_identity;
use crate::services::operations::Plan;
use crate::services::packages::{apt, guest};

pub const MAX_ORIGINS_PER_ACTION: usize = 6;
pub const MAX_CONCURRENT_PROBES: usize = 3;
pub const MAX_PROBE_BYTES_PER_ORIGIN: u64 = 64 * 1024;
pub const MIN_PROBE_PAYLOAD_BYTES: u64 = 16 * 1024;
pub const PROBE_TIMEOUT_MS: u64 = 1200;
pub const COMPARISON_DEADLINE_MS: u64 = 2500;
pub const SAMPLE_MAX_AGE_MS: u64 = 30_000;
pub const MAX_RECENT_SAMPLES: usize = 3;
pub const EQUAL_DATA_BYTES: u64 = 1_048_576;
pub const MIB: u64 = 1_048_576;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionState {
    Unknown,
    Online,
    Offline,
    Metered,
}

impl ConnectionState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Online => "online",
            Self::Offline => "offline",
            Self::Metered => "metered",
        }
    }

    #[must_use]
    pub fn from_name(value: &str) -> Self {
        match value {
            "online" => Self::Online,
            "offline" => Self::Offline,
            "metered" => Self::Metered,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionPolicy {
    pub connection: ConnectionState,
    pub measurement_enabled: bool,
}

pub trait MonotonicClock: Send + Sync {
    fn now_ms(&self) -> u64;
}

pub struct SystemClock {
    started: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self {
            started: Instant::now(),
        }
    }
}

impl MonotonicClock for SystemClock {
    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeRequest {
    pub origin_key: String,
    pub url: String,
    pub max_bytes: u64,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OriginSample {
    pub latency_ms: u64,
    pub throughput_bps: u64,
    pub bytes_read: u64,
}

impl OriginSample {
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.throughput_bps > 0
            && self.bytes_read >= MIN_PROBE_PAYLOAD_BYTES
            && self.bytes_read <= MAX_PROBE_BYTES_PER_ORIGIN
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeResult {
    Sample(OriginSample),
    Unavailable,
    Unknown,
}

pub trait ProbeTransport: Send + Sync {
    fn probe(&self, request: ProbeRequest) -> Pin<Box<dyn Future<Output = ProbeResult> + Send + 'static>>;
}

pub struct HttpProbeTransport;

impl ProbeTransport for HttpProbeTransport {
    fn probe(&self, request: ProbeRequest) -> Pin<Box<dyn Future<Output = ProbeResult> + Send + 'static>> {
        Box::pin(async move {
            let parsed = match Url::parse(&request.url) {
                Ok(url) if url.scheme() == "https" => url,
                _ => return ProbeResult::Unknown,
            };
            let started = Instant::now();
            let response = match client::get(&request.url)
                .header("range", "bytes=0-65535")
                .timeout(ExactDuration::from(Duration::from_millis(request.timeout_ms)))
                .configure_transport(|builder| builder.redirect(client::reqwest::redirect::Policy::none()))
                .stream()
                .await
            {
                Ok(response) => response,
                Err(_) => return ProbeResult::Unavailable,
            };
            let status = response.status();
            if status != 200 && status != 206 {
                return ProbeResult::Unavailable;
            }
            let final_url = match Url::parse(response.url()) {
                Ok(url) => url,
                Err(_) => return ProbeResult::Unknown,
            };
            if final_url.origin() != parsed.origin() {
                return ProbeResult::Unknown;
            }
            if response
                .header("content-type")
                .is_some_and(|value| value.to_ascii_lowercase().contains("text/html"))
            {
                return ProbeResult::Unknown;
            }
            let headers_elapsed = started.elapsed();
            let body_started = Instant::now();
            let mut chunks = response.chunks();
            let mut bytes_read = 0_u64;
            let mut first_chunk = true;
            loop {
                let remaining = request.max_bytes.saturating_sub(bytes_read);
                if remaining == 0 {
                    break;
                }
                let next = tokio::time::timeout(Duration::from_millis(request.timeout_ms), chunks.try_next()).await;
                match next {
                    Ok(Ok(Some(chunk))) => {
                        if first_chunk && looks_like_html(&chunk) {
                            return ProbeResult::Unknown;
                        }
                        first_chunk = false;
                        let take = remaining.min(chunk.len() as u64) as usize;
                        bytes_read += take as u64;
                        if take < chunk.len() {
                            break;
                        }
                    }
                    Ok(Ok(None)) => break,
                    Ok(Err(_)) => return ProbeResult::Unknown,
                    Err(_) => return ProbeResult::Unavailable,
                }
            }
            drop(chunks);
            if bytes_read < MIN_PROBE_PAYLOAD_BYTES {
                return ProbeResult::Unknown;
            }
            let body_elapsed = body_started.elapsed();
            let total_elapsed = started.elapsed();
            if body_elapsed.is_zero() || total_elapsed.is_zero() {
                return ProbeResult::Unknown;
            }
            let latency_ms = (headers_elapsed.as_secs_f64() * 1000.0).round() as u64;
            let nanos = body_elapsed.as_nanos().max(1);
            let throughput = (bytes_read as u128)
                .saturating_mul(1_000_000_000)
                .checked_div(nanos)
                .unwrap_or(0)
                .min(u128::from(u64::MAX)) as u64;
            if throughput == 0 {
                return ProbeResult::Unknown;
            }
            ProbeResult::Sample(OriginSample {
                latency_ms,
                throughput_bps: throughput,
                bytes_read,
            })
        })
    }
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let prefix = &bytes[..bytes.len().min(64)];
    let trimmed = prefix
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .map_or(prefix, |start| &prefix[start..]);
    trimmed.starts_with(b"<!doctype") || trimmed.starts_with(b"<html") || trimmed.starts_with(b"<HTML")
}

#[derive(Debug, Clone)]
struct CachedSample {
    recorded_ms: u64,
    sample: OriginSample,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    origin_key: String,
    network_epoch: String,
    catalog_revision: i64,
}

pub struct SelectionState {
    cache: Mutex<HashMap<CacheKey, Vec<CachedSample>>>,
    transport: Mutex<Arc<dyn ProbeTransport>>,
    clock: Mutex<Arc<dyn MonotonicClock>>,
    policy: Mutex<ConnectionPolicy>,
}

impl Default for SelectionState {
    fn default() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
            transport: Mutex::new(Arc::new(HttpProbeTransport)),
            clock: Mutex::new(Arc::new(SystemClock::default())),
            policy: Mutex::new(ConnectionPolicy {
                connection: ConnectionState::Unknown,
                measurement_enabled: true,
            }),
        }
    }
}

impl SelectionState {
    #[must_use]
    pub fn policy(&self) -> ConnectionPolicy {
        *self.policy.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn set_policy(&self, connection: ConnectionState, measurement_enabled: bool) {
        *self.policy.lock().unwrap_or_else(|error| error.into_inner()) = ConnectionPolicy {
            connection,
            measurement_enabled,
        };
    }

    pub fn replace_transport(&self, transport: Arc<dyn ProbeTransport>) {
        *self.transport.lock().unwrap_or_else(|error| error.into_inner()) = transport;
    }

    pub fn replace_clock(&self, clock: Arc<dyn MonotonicClock>) {
        *self.clock.lock().unwrap_or_else(|error| error.into_inner()) = clock;
    }

    fn transport(&self) -> Arc<dyn ProbeTransport> {
        Arc::clone(&self.transport.lock().unwrap_or_else(|error| error.into_inner()))
    }

    fn clock(&self) -> Arc<dyn MonotonicClock> {
        Arc::clone(&self.clock.lock().unwrap_or_else(|error| error.into_inner()))
    }

    fn recent_sample(&self, key: &CacheKey, now_ms: u64, max_age_ms: u64) -> Option<(OriginSample, u32)> {
        let cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
        let samples: Vec<&CachedSample> = cache
            .get(key)?
            .iter()
            .filter(|entry| entry.sample.is_valid() && now_ms.saturating_sub(entry.recorded_ms) <= max_age_ms)
            .collect();
        if samples.is_empty() {
            return None;
        }
        let mut latencies: Vec<u64> = samples.iter().map(|entry| entry.sample.latency_ms).collect();
        let mut throughputs: Vec<u64> = samples.iter().map(|entry| entry.sample.throughput_bps).collect();
        latencies.sort_unstable();
        throughputs.sort_unstable();
        let count = samples.len() as u32;
        Some((
            OriginSample {
                latency_ms: latencies[latencies.len() / 2],
                throughput_bps: throughputs[throughputs.len() / 2],
                bytes_read: samples.iter().map(|entry| entry.sample.bytes_read).max().unwrap_or(0),
            },
            count,
        ))
    }

    fn record_sample(&self, key: CacheKey, recorded_ms: u64, sample: OriginSample) {
        let mut cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
        let entries = cache.entry(key).or_default();
        entries.retain(|entry| recorded_ms.saturating_sub(entry.recorded_ms) <= SAMPLE_MAX_AGE_MS);
        entries.push(CachedSample { recorded_ms, sample });
        if entries.len() > MAX_RECENT_SAMPLES {
            let drop_count = entries.len() - MAX_RECENT_SAMPLES;
            entries.drain(0..drop_count);
        }
    }

    fn discard_origin(&self, origin_key: &str, network_epoch: &str, catalog_revision: i64) {
        let mut cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
        cache.retain(|key, _| {
            !(key.origin_key == origin_key
                && key.network_epoch == network_epoch
                && key.catalog_revision == catalog_revision)
        });
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CandidateIdentity {
    pub app_key: String,
    pub offer_key: String,
    pub generation: String,
    pub source_key: String,
    pub source_label: String,
    pub source_revision: i64,
    pub provider: String,
    pub profile: String,
    pub native_id: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub display_name: String,
    pub artifact_pin: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginTask {
    pub origin_key: String,
    pub url: String,
    pub bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateTransfer {
    pub sizes_known: bool,
    pub fully_cached: bool,
    pub origins: Vec<OriginTask>,
    pub known_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub identity: CandidateIdentity,
    pub eligibility_reasons: Vec<String>,
    pub transfer: CandidateTransfer,
}

impl Candidate {
    #[must_use]
    pub fn eligible(identity: CandidateIdentity, transfer: CandidateTransfer) -> Self {
        Self {
            identity,
            eligibility_reasons: Vec::new(),
            transfer,
        }
    }

    #[must_use]
    pub fn ineligible(identity: CandidateIdentity, reason: impl Into<String>) -> Self {
        Self {
            identity,
            eligibility_reasons: vec![reason.into()],
            transfer: CandidateTransfer {
                sizes_known: false,
                fully_cached: false,
                origins: Vec::new(),
                known_bytes: None,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct SelectionContext {
    pub connection: ConnectionState,
    pub measurement_enabled: bool,
    pub network_epoch: String,
    pub catalog_revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CandidateEvidence {
    pub offer_key: String,
    pub source_key: String,
    pub provider: String,
    pub profile: String,
    pub version: String,
    pub arch: String,
    pub channel: String,
    pub state: String,
    pub reason_codes: Vec<String>,
    pub estimated_ms: Option<u64>,
    pub known_missing_bytes: Option<u64>,
    pub cached: bool,
    pub sample_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SelectionEvidence {
    pub policy: String,
    pub catalog_revision: i64,
    pub chosen_app_key: String,
    pub chosen_offer_key: String,
    pub chosen_generation: String,
    pub chosen_source_key: String,
    pub chosen_source_label: String,
    pub chosen_source_revision: i64,
    pub chosen_provider: String,
    pub chosen_profile: String,
    pub chosen_version: String,
    pub chosen_arch: String,
    pub chosen_channel: String,
    pub chosen_artifact_pin: String,
    pub chosen_display_name: String,
    pub measured_at: String,
    pub candidate_count: usize,
    pub eligible_count: usize,
    pub measured_origin_count: usize,
    pub probe_bytes: u64,
    pub cache_flag: bool,
    pub used_recent_measurements: bool,
    pub comparison: String,
    pub reason_code: String,
    pub explanation: String,
    pub candidates: Vec<CandidateEvidence>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum SelectionOutcome {
    Chosen {
        identity: CandidateIdentity,
        evidence: SelectionEvidence,
    },
    ConnectionRequired {
        code: String,
        message: String,
    },
    ManualChoice {
        code: String,
        message: String,
    },
}

impl SelectionOutcome {
    #[must_use]
    pub fn chosen(&self) -> Option<(&CandidateIdentity, &SelectionEvidence)> {
        match self {
            Self::Chosen { identity, evidence } => Some((identity, evidence)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
struct OriginNeed {
    origin_key: String,
    url: String,
}

#[derive(Debug, Clone)]
struct OriginResolution {
    sample: OriginSample,
    sample_count: u32,
    used_recent: bool,
}

#[derive(Debug, Clone)]
enum OriginState {
    Sample(OriginResolution),
    Unavailable,
    Unknown,
}

async fn choose_with(
    candidates: &[Candidate],
    context: &SelectionContext,
    transport: Arc<dyn ProbeTransport>,
    clock: Arc<dyn MonotonicClock>,
    state: &SelectionState,
) -> SelectionOutcome {
    let mut sorted: Vec<&Candidate> = candidates.iter().collect();
    sorted.sort_by(|left, right| compare_identity(&left.identity, &right.identity));
    let candidate_count = sorted.len();

    let mut evidence_map: HashMap<String, CandidateEvidence> = HashMap::new();
    let mut eligible: Vec<&Candidate> = Vec::new();
    for candidate in &sorted {
        if candidate.eligibility_reasons.is_empty() {
            eligible.push(candidate);
        } else {
            evidence_map.insert(
                candidate.identity.offer_key.clone(),
                evidence_for(
                    &candidate.identity,
                    "ineligible",
                    candidate.eligibility_reasons.clone(),
                    None,
                    candidate.transfer.known_bytes,
                    false,
                    0,
                ),
            );
        }
    }
    if eligible.is_empty() {
        let mut reasons: Vec<String> = Vec::new();
        for candidate in &sorted {
            for reason in &candidate.eligibility_reasons {
                if !reasons.contains(reason) {
                    reasons.push(reason.clone());
                }
            }
        }
        let detail = if reasons.is_empty() {
            String::new()
        } else {
            format!(" ({})", reasons.join(", "))
        };
        return SelectionOutcome::ManualChoice {
            code: "choose_source".to_owned(),
            message: format!("Choose a source: no verified offer is approved for automatic selection{detail}."),
        };
    }

    let cached: Vec<&Candidate> = eligible
        .iter()
        .copied()
        .filter(|candidate| is_complete_cache(candidate))
        .collect();
    if !cached.is_empty() {
        let chosen = choose_tie(
            &cached,
            |_| 0_u64,
            |candidate| candidate.transfer.known_bytes.or(Some(0)),
        );
        let explanation = if context.connection == ConnectionState::Offline {
            "Already downloaded; complete local availability verified offline."
        } else {
            "Already downloaded; transfer cost is zero."
        };
        for candidate in &sorted {
            if candidate.eligibility_reasons.is_empty() {
                let is_cached = is_complete_cache(candidate);
                evidence_map.insert(
                    candidate.identity.offer_key.clone(),
                    evidence_for(
                        &candidate.identity,
                        if candidate.identity.offer_key == chosen.identity.offer_key {
                            "selected"
                        } else if is_cached {
                            "eligible_tied"
                        } else {
                            "eligible"
                        },
                        Vec::new(),
                        is_cached.then_some(0),
                        candidate
                            .transfer
                            .known_bytes
                            .or(if is_cached { Some(0) } else { None }),
                        is_cached,
                        0,
                    ),
                );
            }
        }
        let candidates = final_candidate_evidence(&sorted, &mut evidence_map);
        let evidence = cached_evidence(
            chosen,
            context,
            candidate_count,
            eligible.len(),
            candidates,
            explanation,
        );
        return SelectionOutcome::Chosen {
            identity: chosen.identity.clone(),
            evidence,
        };
    }

    if context.connection == ConnectionState::Offline {
        return SelectionOutcome::ConnectionRequired {
            code: "connection_required".to_owned(),
            message: "Connection required: no verified offer is completely cached.".to_owned(),
        };
    }

    let now_ms = clock.now_ms();
    let cache_policy = state.policy();
    let measurement_enabled = context.measurement_enabled && cache_policy.measurement_enabled;
    let mut origin_bytes: BTreeMap<String, Option<u64>> = BTreeMap::new();
    let mut origin_urls: BTreeMap<String, String> = BTreeMap::new();
    for candidate in &eligible {
        for task in &candidate.transfer.origins {
            let entry = origin_bytes.entry(task.origin_key.clone()).or_insert(Some(0));
            if task.bytes.is_none() {
                *entry = None;
            } else if let (Some(total), Some(bytes)) = (entry.as_mut(), task.bytes) {
                *total = total.saturating_add(bytes);
            }
            origin_urls
                .entry(task.origin_key.clone())
                .or_insert_with(|| task.url.clone());
        }
    }
    origin_bytes.retain(|_, bytes| bytes.is_none_or(|value| value > 0));

    let mut origin_states: HashMap<String, OriginState> = HashMap::new();
    let mut missing_origins: Vec<OriginNeed> = Vec::new();
    for origin_key in origin_bytes.keys() {
        let key = CacheKey {
            origin_key: origin_key.clone(),
            network_epoch: context.network_epoch.clone(),
            catalog_revision: context.catalog_revision,
        };
        if let Some((sample, sample_count)) = state.recent_sample(&key, now_ms, SAMPLE_MAX_AGE_MS) {
            origin_states.insert(
                origin_key.clone(),
                OriginState::Sample(OriginResolution {
                    sample,
                    sample_count,
                    used_recent: true,
                }),
            );
        } else {
            missing_origins.push(OriginNeed {
                origin_key: origin_key.clone(),
                url: origin_urls.get(origin_key).cloned().unwrap_or_default(),
            });
        }
    }

    if !measurement_enabled && !missing_origins.is_empty() && context.connection == ConnectionState::Metered {
        return SelectionOutcome::ManualChoice {
            code: "metered_measurement_disabled".to_owned(),
            message: "Choose a source: measurement is disabled on this metered connection.".to_owned(),
        };
    }
    if !measurement_enabled && !missing_origins.is_empty() {
        return SelectionOutcome::ManualChoice {
            code: "measurement_disabled".to_owned(),
            message: "Choose a source: no fresh network measurement is available.".to_owned(),
        };
    }
    if missing_origins.len() > MAX_ORIGINS_PER_ACTION {
        return SelectionOutcome::ManualChoice {
            code: "too_many_origins".to_owned(),
            message: format!(
                "Choose a source: measuring this comparison needs {} origins, above the limit of {MAX_ORIGINS_PER_ACTION}.",
                missing_origins.len()
            ),
        };
    }

    let mut probe_bytes = 0_u64;
    let mut measured_origin_count = 0_usize;
    if !missing_origins.is_empty() {
        let issued: Vec<String> = missing_origins.iter().map(|origin| origin.origin_key.clone()).collect();
        let transport_arc = transport;
        let probes = laravel::task::map(missing_origins, MAX_CONCURRENT_PROBES, move |origin| {
            let transport = Arc::clone(&transport_arc);
            async move {
                let result = transport
                    .probe(ProbeRequest {
                        origin_key: origin.origin_key.clone(),
                        url: origin.url,
                        max_bytes: MAX_PROBE_BYTES_PER_ORIGIN,
                        timeout_ms: PROBE_TIMEOUT_MS,
                    })
                    .await;
                Ok::<_, ()>((origin.origin_key, result))
            }
        });
        let results = match laravel::task::timeout(
            ExactDuration::from(Duration::from_millis(COMPARISON_DEADLINE_MS)),
            probes,
        )
        .await
        {
            Ok(Ok(results)) => results,
            _ => Vec::new(),
        };
        for (origin_key, result) in results {
            measured_origin_count += 1;
            let key = CacheKey {
                origin_key: origin_key.clone(),
                network_epoch: context.network_epoch.clone(),
                catalog_revision: context.catalog_revision,
            };
            match result {
                ProbeResult::Sample(sample) if sample.is_valid() => {
                    probe_bytes = probe_bytes.saturating_add(sample.bytes_read);
                    state.record_sample(key, clock.now_ms(), sample);
                    origin_states.insert(
                        origin_key,
                        OriginState::Sample(OriginResolution {
                            sample,
                            sample_count: 1,
                            used_recent: false,
                        }),
                    );
                }
                ProbeResult::Sample(_) | ProbeResult::Unknown => {
                    state.discard_origin(&origin_key, &context.network_epoch, context.catalog_revision);
                    origin_states.insert(origin_key, OriginState::Unknown);
                }
                ProbeResult::Unavailable => {
                    state.discard_origin(&origin_key, &context.network_epoch, context.catalog_revision);
                    origin_states.insert(origin_key, OriginState::Unavailable);
                }
            }
        }
        for origin_key in issued {
            origin_states.entry(origin_key).or_insert(OriginState::Unavailable);
        }
    }

    let used_recent_measurements = origin_states
        .values()
        .any(|state| matches!(state, OriginState::Sample(resolution) if resolution.used_recent));
    let mut valid_reachable: Vec<(&Candidate, Option<u64>, u32)> = Vec::new();
    let mut reachable_unknown = false;
    let mut any_reachable = false;
    for candidate in &eligible {
        let mut unavailable = false;
        let mut unknown = false;
        let mut sample_count = 0_u32;
        for task in &candidate.transfer.origins {
            if task.bytes == Some(0) {
                continue;
            }
            match origin_states.get(&task.origin_key) {
                Some(OriginState::Unavailable) => {
                    unavailable = true;
                    break;
                }
                Some(OriginState::Unknown) | None => {
                    unknown = true;
                    break;
                }
                Some(OriginState::Sample(resolution)) => {
                    if !resolution.sample.is_valid() {
                        unknown = true;
                        break;
                    }
                    sample_count = sample_count.max(resolution.sample_count);
                }
            }
        }
        if unavailable {
            evidence_map.insert(
                candidate.identity.offer_key.clone(),
                evidence_for(
                    &candidate.identity,
                    "unavailable",
                    vec!["origin_unavailable".to_owned()],
                    None,
                    candidate.transfer.known_bytes,
                    false,
                    sample_count,
                ),
            );
            continue;
        }
        if unknown {
            reachable_unknown = true;
            any_reachable = true;
            evidence_map.insert(
                candidate.identity.offer_key.clone(),
                evidence_for(
                    &candidate.identity,
                    "unknown",
                    vec!["origin_unknown".to_owned()],
                    None,
                    candidate.transfer.known_bytes,
                    false,
                    sample_count,
                ),
            );
            continue;
        }
        any_reachable = true;
        let estimate = if candidate.transfer.sizes_known {
            match estimate_candidate(candidate, &origin_states) {
                Ok((value, _)) => Some(value),
                Err(reason) => {
                    reachable_unknown = true;
                    evidence_map.insert(
                        candidate.identity.offer_key.clone(),
                        evidence_for(
                            &candidate.identity,
                            "unknown",
                            vec![reason.to_owned()],
                            None,
                            candidate.transfer.known_bytes,
                            false,
                            sample_count,
                        ),
                    );
                    continue;
                }
            }
        } else {
            None
        };
        valid_reachable.push((candidate, estimate, sample_count));
    }

    if !any_reachable {
        return SelectionOutcome::ConnectionRequired {
            code: "connection_required".to_owned(),
            message: "Connection required: no verified source is reachable.".to_owned(),
        };
    }
    if valid_reachable.is_empty() || reachable_unknown {
        return SelectionOutcome::ManualChoice {
            code: "comparison_unavailable".to_owned(),
            message: "No reliable comparison—choose a source.".to_owned(),
        };
    }

    let any_unknown_sizes = valid_reachable
        .iter()
        .any(|(candidate, _, _)| !candidate.transfer.sizes_known);
    let mut scored: Vec<(&Candidate, u64, Option<u64>, u32)> = Vec::new();
    let mut comparison = "full_transfer";
    if any_unknown_sizes {
        let every_one_origin = valid_reachable
            .iter()
            .all(|(candidate, _, _)| single_origin_sample(candidate, &origin_states).is_some());
        if !every_one_origin {
            return SelectionOutcome::ManualChoice {
                code: "comparison_unavailable".to_owned(),
                message: "No reliable comparison—choose a source.".to_owned(),
            };
        }
        comparison = "equal_data_speed";
        for (candidate, _, sample_count) in &valid_reachable {
            let Some(sample) = single_origin_sample(candidate, &origin_states) else {
                return SelectionOutcome::ManualChoice {
                    code: "comparison_unavailable".to_owned(),
                    message: "No reliable comparison—choose a source.".to_owned(),
                };
            };
            let Some(estimate) = equal_data_estimate(&sample.sample) else {
                return SelectionOutcome::ManualChoice {
                    code: "comparison_unavailable".to_owned(),
                    message: "No reliable comparison—choose a source.".to_owned(),
                };
            };
            scored.push((*candidate, estimate, candidate.transfer.known_bytes, *sample_count));
        }
    } else {
        for (candidate, estimate, sample_count) in valid_reachable {
            let Some(estimate) = estimate else {
                return SelectionOutcome::ManualChoice {
                    code: "comparison_unavailable".to_owned(),
                    message: "No reliable comparison—choose a source.".to_owned(),
                };
            };
            scored.push((candidate, estimate, candidate.transfer.known_bytes, sample_count));
        }
    }
    if scored.is_empty() {
        return SelectionOutcome::ManualChoice {
            code: "comparison_unavailable".to_owned(),
            message: "No reliable comparison—choose a source.".to_owned(),
        };
    }
    let fastest = scored.iter().map(|entry| entry.1).min().unwrap_or(0);
    let window = (fastest.saturating_mul(5).saturating_add(99) / 100).max(50);
    let tied: Vec<&(&Candidate, u64, Option<u64>, u32)> = scored
        .iter()
        .filter(|entry| entry.1 <= fastest.saturating_add(window))
        .collect();
    let chosen_entry = {
        let mut sorted_tied = tied.clone();
        sorted_tied.sort_by(|left, right| {
            left.2
                .unwrap_or(u64::MAX)
                .cmp(&right.2.unwrap_or(u64::MAX))
                .then_with(|| compare_identity(&left.0.identity, &right.0.identity))
        });
        *sorted_tied[0]
    };
    let chosen = chosen_entry.0;
    let sole = scored.len() == 1;
    let (reason_code, explanation) = if sole {
        (
            "only_reachable_verified_source".to_owned(),
            "Only reachable verified source.".to_owned(),
        )
    } else if any_unknown_sizes {
        (
            "equal_data_speed".to_owned(),
            "Estimated speed for equal data; not a full-app ETA.".to_owned(),
        )
    } else if tied.len() > 1 {
        let mut sorted_tied = tied.clone();
        sorted_tied.sort_by(|left, right| {
            left.2
                .unwrap_or(u64::MAX)
                .cmp(&right.2.unwrap_or(u64::MAX))
                .then_with(|| compare_identity(&left.0.identity, &right.0.identity))
        });
        let chosen_bytes = chosen_entry.2.unwrap_or(u64::MAX);
        let next_bytes = sorted_tied.get(1).and_then(|entry| entry.2).unwrap_or(u64::MAX);
        if chosen_bytes < next_bytes {
            (
                "fewer_missing_bytes".to_owned(),
                "Tied estimated download time; fewer missing bytes.".to_owned(),
            )
        } else {
            (
                "stable_identity_tie".to_owned(),
                "Tied estimated download time; stable source order.".to_owned(),
            )
        }
    } else if used_recent_measurements {
        (
            "lowest_estimated_download_time".to_owned(),
            "Lowest estimated download time using recent measurements.".to_owned(),
        )
    } else {
        (
            "lowest_estimated_download_time".to_owned(),
            "Lowest estimated download time.".to_owned(),
        )
    };
    for (candidate, estimate, _, sample_count) in &scored {
        let state_label = if candidate.identity.offer_key == chosen.identity.offer_key {
            "selected"
        } else if tied
            .iter()
            .any(|entry| entry.0.identity.offer_key == candidate.identity.offer_key)
        {
            "eligible_tied"
        } else {
            "eligible"
        };
        evidence_map.insert(
            candidate.identity.offer_key.clone(),
            evidence_for(
                &candidate.identity,
                state_label,
                Vec::new(),
                Some(*estimate),
                candidate.transfer.known_bytes,
                false,
                *sample_count,
            ),
        );
    }
    for candidate in &sorted {
        evidence_map
            .entry(candidate.identity.offer_key.clone())
            .or_insert_with(|| {
                evidence_for(
                    &candidate.identity,
                    "eligible",
                    Vec::new(),
                    None,
                    candidate.transfer.known_bytes,
                    false,
                    0,
                )
            });
    }
    let final_candidates = final_candidate_evidence(&sorted, &mut evidence_map);
    let evidence = SelectionEvidence {
        policy: "auto".to_owned(),
        catalog_revision: context.catalog_revision,
        chosen_app_key: chosen.identity.app_key.clone(),
        chosen_offer_key: chosen.identity.offer_key.clone(),
        chosen_generation: chosen.identity.generation.clone(),
        chosen_source_key: chosen.identity.source_key.clone(),
        chosen_source_label: chosen.identity.source_label.clone(),
        chosen_source_revision: chosen.identity.source_revision,
        chosen_provider: chosen.identity.provider.clone(),
        chosen_profile: chosen.identity.profile.clone(),
        chosen_version: chosen.identity.version.clone(),
        chosen_arch: chosen.identity.arch.clone(),
        chosen_channel: chosen.identity.channel.clone(),
        chosen_artifact_pin: chosen.identity.artifact_pin.clone(),
        chosen_display_name: chosen.identity.display_name.clone(),
        measured_at: laravel::now().to_string(),
        candidate_count,
        eligible_count: eligible.len(),
        measured_origin_count,
        probe_bytes,
        cache_flag: false,
        used_recent_measurements,
        comparison: comparison.to_owned(),
        reason_code,
        explanation,
        candidates: final_candidates,
    };
    SelectionOutcome::Chosen {
        identity: chosen.identity.clone(),
        evidence,
    }
}

fn single_origin_sample(
    candidate: &Candidate,
    origin_states: &HashMap<String, OriginState>,
) -> Option<OriginResolution> {
    let origins: BTreeSet<&str> = candidate
        .transfer
        .origins
        .iter()
        .filter(|task| task.bytes != Some(0))
        .map(|task| task.origin_key.as_str())
        .collect();
    if origins.len() != 1 {
        return None;
    }
    let origin_key = *origins.iter().next()?;
    match origin_states.get(origin_key)? {
        OriginState::Sample(resolution) if resolution.sample.is_valid() => Some(resolution.clone()),
        _ => None,
    }
}

fn final_candidate_evidence(
    sorted: &[&Candidate],
    evidence_map: &mut HashMap<String, CandidateEvidence>,
) -> Vec<CandidateEvidence> {
    sorted
        .iter()
        .map(|candidate| {
            evidence_map.remove(&candidate.identity.offer_key).unwrap_or_else(|| {
                evidence_for(
                    &candidate.identity,
                    "eligible",
                    Vec::new(),
                    None,
                    candidate.transfer.known_bytes,
                    candidate.transfer.fully_cached,
                    0,
                )
            })
        })
        .collect()
}

fn evidence_for(
    identity: &CandidateIdentity,
    state: &str,
    reason_codes: Vec<String>,
    estimated_ms: Option<u64>,
    known_missing_bytes: Option<u64>,
    cached: bool,
    sample_count: u32,
) -> CandidateEvidence {
    CandidateEvidence {
        offer_key: identity.offer_key.clone(),
        source_key: identity.source_key.clone(),
        provider: identity.provider.clone(),
        profile: identity.profile.clone(),
        version: identity.version.clone(),
        arch: identity.arch.clone(),
        channel: identity.channel.clone(),
        state: state.to_owned(),
        reason_codes,
        estimated_ms,
        known_missing_bytes,
        cached,
        sample_count,
    }
}

#[allow(clippy::too_many_arguments)]
fn cached_evidence(
    chosen: &Candidate,
    context: &SelectionContext,
    candidate_count: usize,
    eligible_count: usize,
    candidates: Vec<CandidateEvidence>,
    explanation: &str,
) -> SelectionEvidence {
    SelectionEvidence {
        policy: "auto".to_owned(),
        catalog_revision: context.catalog_revision,
        chosen_app_key: chosen.identity.app_key.clone(),
        chosen_offer_key: chosen.identity.offer_key.clone(),
        chosen_generation: chosen.identity.generation.clone(),
        chosen_source_key: chosen.identity.source_key.clone(),
        chosen_source_label: chosen.identity.source_label.clone(),
        chosen_source_revision: chosen.identity.source_revision,
        chosen_provider: chosen.identity.provider.clone(),
        chosen_profile: chosen.identity.profile.clone(),
        chosen_version: chosen.identity.version.clone(),
        chosen_arch: chosen.identity.arch.clone(),
        chosen_channel: chosen.identity.channel.clone(),
        chosen_artifact_pin: chosen.identity.artifact_pin.clone(),
        chosen_display_name: chosen.identity.display_name.clone(),
        measured_at: laravel::now().to_string(),
        candidate_count,
        eligible_count,
        measured_origin_count: 0,
        probe_bytes: 0,
        cache_flag: true,
        used_recent_measurements: false,
        comparison: "cached".to_owned(),
        reason_code: "already_downloaded".to_owned(),
        explanation: explanation.to_owned(),
        candidates,
    }
}

fn is_complete_cache(candidate: &Candidate) -> bool {
    if candidate.transfer.fully_cached {
        return true;
    }
    candidate.transfer.sizes_known
        && !candidate.transfer.origins.is_empty()
        && candidate.transfer.origins.iter().all(|task| task.bytes == Some(0))
}

fn choose_tie<'a>(
    candidates: &[&'a Candidate],
    estimate: impl Fn(&Candidate) -> u64,
    bytes: impl Fn(&Candidate) -> Option<u64>,
) -> &'a Candidate {
    let fastest = candidates
        .iter()
        .map(|candidate| estimate(candidate))
        .min()
        .unwrap_or(0);
    let window = (fastest.saturating_mul(5).saturating_add(99) / 100).max(50);
    let mut tied: Vec<&'a Candidate> = candidates
        .iter()
        .copied()
        .filter(|candidate| estimate(candidate) <= fastest.saturating_add(window))
        .collect();
    tied.sort_by(|left, right| {
        bytes(left)
            .unwrap_or(u64::MAX)
            .cmp(&bytes(right).unwrap_or(u64::MAX))
            .then_with(|| compare_identity(&left.identity, &right.identity))
    });
    tied[0]
}

fn compare_identity(left: &CandidateIdentity, right: &CandidateIdentity) -> std::cmp::Ordering {
    left.provider
        .cmp(&right.provider)
        .then_with(|| left.profile.cmp(&right.profile))
        .then_with(|| left.source_key.cmp(&right.source_key))
        .then_with(|| left.offer_key.cmp(&right.offer_key))
}

fn equal_data_estimate(sample: &OriginSample) -> Option<u64> {
    if sample.throughput_bps == 0 {
        return None;
    }
    let transfer = checked_ceil_ms(EQUAL_DATA_BYTES, sample.throughput_bps)?;
    sample.latency_ms.checked_add(transfer)
}

fn estimate_candidate(
    candidate: &Candidate,
    origin_states: &HashMap<String, OriginState>,
) -> Result<(u64, &'static str), &'static str> {
    if !candidate.transfer.sizes_known {
        return Err("unknown_size");
    }
    let mut bytes_by_origin: BTreeMap<String, u64> = BTreeMap::new();
    for task in &candidate.transfer.origins {
        let Some(bytes) = task.bytes else {
            return Err("unknown_size");
        };
        if bytes == 0 {
            continue;
        }
        *bytes_by_origin.entry(task.origin_key.clone()).or_insert(0) = bytes_by_origin
            .get(&task.origin_key)
            .copied()
            .unwrap_or(0)
            .saturating_add(bytes);
    }
    let mut total = 0_u64;
    for (origin_key, bytes) in bytes_by_origin {
        let Some(OriginState::Sample(resolution)) = origin_states.get(&origin_key) else {
            return Err("origin_unknown");
        };
        if !resolution.sample.is_valid() {
            return Err("invalid_throughput");
        }
        let transfer = checked_ceil_ms(bytes, resolution.sample.throughput_bps).ok_or("invalid_estimate")?;
        total = total
            .checked_add(resolution.sample.latency_ms)
            .and_then(|value| value.checked_add(transfer))
            .ok_or("invalid_estimate")?;
    }
    Ok((total, "full_transfer"))
}

fn checked_ceil_ms(bytes: u64, throughput_bps: u64) -> Option<u64> {
    if throughput_bps == 0 {
        return None;
    }
    let products = u128::from(bytes).checked_mul(1000)?;
    let divisor = u128::from(throughput_bps);
    let quotient = products.checked_add(divisor.checked_sub(1)?)?.checked_div(divisor)?;
    u64::try_from(quotient).ok()
}

/// Recheck an auto-selected exact pin against current catalog state.
pub async fn recheck_plan(plan: &Plan) -> Result<(), String> {
    let Some(selection) = plan.selection.as_ref() else {
        return Ok(());
    };
    let plan_offer = plan_offer_key(plan);
    if plan_offer.as_deref() != Some(selection.chosen_offer_key.as_str()) {
        return Err("selection_offer_mismatch".to_owned());
    }
    let offer_key = selection.chosen_offer_key.clone();
    let generation = selection.chosen_generation.clone();
    let rows = db::query!(
        "SELECT o.offer_key, o.generation, o.provider, o.profile, o.version, o.arch, o.channel, o.artifact_pin, \
         o.app_key, s.public_key AS source_key, s.revision AS source_revision, s.enabled, s.retired_at, \
         s.active_generation \
         FROM offers o JOIN sources s ON s.id = o.source_id \
         WHERE o.offer_key = {offer_key} AND o.generation = {generation} LIMIT 1"
    )
    .select()
    .await
    .map_err(|_| "selection_check_failed".to_owned())?;
    let Some(row) = rows.first() else {
        return Err("selection_stale".to_owned());
    };
    let enabled: bool = row
        .try_get("enabled")
        .map_err(|_| "selection_check_failed".to_owned())?;
    let retired: Option<String> = row
        .try_get("retired_at")
        .map_err(|_| "selection_check_failed".to_owned())?;
    let active: Option<String> = row
        .try_get("active_generation")
        .map_err(|_| "selection_check_failed".to_owned())?;
    let source_key: String = row
        .try_get("source_key")
        .map_err(|_| "selection_check_failed".to_owned())?;
    let source_revision: i64 = row
        .try_get("source_revision")
        .map_err(|_| "selection_check_failed".to_owned())?;
    let pin: String = row
        .try_get("artifact_pin")
        .map_err(|_| "selection_check_failed".to_owned())?;
    let provider: String = row
        .try_get("provider")
        .map_err(|_| "selection_check_failed".to_owned())?;
    let profile: String = row
        .try_get("profile")
        .map_err(|_| "selection_check_failed".to_owned())?;
    let version: String = row
        .try_get("version")
        .map_err(|_| "selection_check_failed".to_owned())?;
    let arch: String = row.try_get("arch").map_err(|_| "selection_check_failed".to_owned())?;
    let channel: String = row
        .try_get("channel")
        .map_err(|_| "selection_check_failed".to_owned())?;
    if !enabled
        || retired.is_some()
        || active.as_deref() != Some(generation.as_str())
        || source_key != selection.chosen_source_key
        || source_revision != selection.chosen_source_revision
        || pin != selection.chosen_artifact_pin
        || provider != selection.chosen_provider
        || profile != selection.chosen_profile
        || version != selection.chosen_version
        || arch != selection.chosen_arch
        || channel != selection.chosen_channel
    {
        return Err("selection_stale".to_owned());
    }
    Ok(())
}

fn plan_offer_key(plan: &Plan) -> Option<String> {
    plan.install
        .as_ref()
        .and_then(|value| value.offer_key.clone())
        .or_else(|| plan.tar.as_ref().and_then(|value| value.offer_key.clone()))
        .or_else(|| plan.flatpak.as_ref().and_then(|value| value.source_key.clone()))
        .or_else(|| plan.deb.as_ref().and_then(|value| value.offer_key.clone()))
        .or_else(|| plan.dnf.as_ref().and_then(|value| value.offer_key.clone()))
        .or_else(|| plan.pacman.as_ref().and_then(|value| value.offer_key.clone()))
        .or_else(|| plan.apk.as_ref().and_then(|value| value.offer_key.clone()))
        .or_else(|| plan.xbps.as_ref().and_then(|value| value.offer_key.clone()))
        .or_else(|| plan.slackware.as_ref().and_then(|value| value.offer_key.clone()))
}

/// Inspect the generated portable download cache for a verified artifact.
fn portable_cache_contains(data_dir: Option<&Path>, pin: &str, expected_len: Option<u64>) -> bool {
    if pin.len() != 64
        || !pin
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return false;
    }
    let Some(path) = data_dir.map(|dir| dir.join("downloads").join(pin)) else {
        return false;
    };
    let Ok(metadata) = std::fs::metadata(&path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    if let Some(expected) = expected_len
        && metadata.len() != expected
    {
        return false;
    }
    crate::services::library::sha256_file(&path).is_ok_and(|digest| digest == pin)
}

/// Load all current offers for one app key and derive automatic eligibility.
pub async fn load_candidates(app_key: &str, data_dir: Option<&Path>) -> Result<Vec<Candidate>, laravel::Error> {
    let rows = db::query!(
        "SELECT o.offer_key, o.generation, o.provider, o.profile, o.native_id, o.version, o.arch, o.channel, \
         o.display_name, o.summary, o.canonical_id, o.edition, o.release_line, o.auto_allowed, \
         o.download_bytes, o.artifact_pin, o.metadata_json, s.public_key AS source_key, s.revision AS source_revision, \
         s.label AS source_label, s.kind AS source_kind, s.trust, s.endpoint_key, s.config_json, s.verification_json, \
         s.enabled, s.retired_at, s.active_generation, s.managed \
         FROM offers o JOIN sources s ON s.id = o.source_id WHERE o.app_key = {app_key} \
         ORDER BY s.public_key ASC, o.offer_key ASC"
    )
    .select()
    .await?;
    let installed = Installation::query()
        .filter(Installation::app_key.eq(app_key))
        .filter(Installation::state.ne("removed"))
        .first()
        .await?
        .is_some();
    let mut profile_checks: HashMap<String, bool> = HashMap::new();
    let mut candidates = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut reasons: Vec<String> = Vec::new();
        let offer_key: String = row.try_get("offer_key")?;
        let app_key_value: String = row.try_get("app_key").unwrap_or_else(|_| app_key.to_owned());
        let generation: String = row.try_get("generation")?;
        let provider: String = row.try_get("provider")?;
        let profile: String = row.try_get("profile")?;
        let native_id: String = row.try_get("native_id")?;
        let version: String = row.try_get("version")?;
        let arch: String = row.try_get("arch")?;
        let channel: String = row.try_get("channel")?;
        let display_name: String = row.try_get("display_name")?;
        let summary: Option<String> = row.try_get("summary")?;
        let canonical_id: Option<String> = row.try_get("canonical_id")?;
        let edition: Option<String> = row.try_get("edition")?;
        let release_line: Option<String> = row.try_get("release_line")?;
        let auto_allowed: bool = row.try_get("auto_allowed")?;
        let download_bytes: Option<u64> = row.try_get("download_bytes")?;
        let artifact_pin: String = row.try_get("artifact_pin")?;
        let metadata_json: String = row.try_get("metadata_json")?;
        let source_key: String = row.try_get("source_key")?;
        let source_revision: i64 = row.try_get("source_revision")?;
        let source_label: String = row.try_get("source_label")?;
        let source_kind: String = row.try_get("source_kind")?;
        let trust: String = row.try_get("trust")?;
        let endpoint_key: String = row.try_get("endpoint_key")?;
        let config_json: String = row.try_get("config_json")?;
        let verification_json: String = row.try_get("verification_json")?;
        let enabled: bool = row.try_get("enabled")?;
        let retired_at: Option<String> = row.try_get("retired_at")?;
        let active_generation: Option<String> = row.try_get("active_generation")?;
        let managed: bool = row.try_get("managed")?;

        if retired_at.is_some() {
            reasons.push("source_revoked".to_owned());
        } else if !enabled {
            reasons.push("source_disabled".to_owned());
        } else if active_generation.as_deref() != Some(generation.as_str()) {
            reasons.push("stale_generation".to_owned());
        }
        if !managed {
            reasons.push("unmanaged_source".to_owned());
        }
        if installed {
            reasons.push("installed_conflict".to_owned());
        }
        if provider == "aur" || source_kind == "aur" {
            reasons.push("recipe_manual".to_owned());
        }
        let identity = catalog_identity::classify(
            &endpoint_key,
            &source_key,
            &provider,
            &profile,
            &native_id,
            &arch,
            &channel,
            &display_name,
            summary.as_deref(),
        );
        if identity.canonical_id.is_none()
            || !identity.auto_allowed
            || identity.registry_version != catalog_identity::REGISTRY_VERSION
            || identity.app_key != app_key
            || identity.canonical_id != canonical_id
            || identity.edition != edition
            || identity.release_line != release_line
            || !auto_allowed
        {
            reasons.push("identity_unreviewed".to_owned());
        }
        if let Some(expected) =
            catalog_identity::approved_fingerprint(&endpoint_key, &profile, &native_id, &arch, &channel)
        {
            let verification: serde_json::Value = serde_json::from_str(&verification_json).unwrap_or_default();
            let actual = verification
                .get("fingerprint")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if actual != expected {
                reasons.push("unapproved_key".to_owned());
            }
        }
        if trust.trim().is_empty() {
            reasons.push("unverified_source".to_owned());
        }
        if !matches!(
            provider.as_str(),
            "appimage" | "tar" | "apt" | "dnf" | "pacman" | "apk" | "xbps" | "slackware"
        ) {
            reasons.push("unsupported_provider".to_owned());
        }
        let metadata: serde_json::Value = serde_json::from_str(&metadata_json).unwrap_or_default();
        let mut sizes_known = download_bytes.is_some();
        let mut has_pin = !artifact_pin.is_empty()
            || metadata.get("checksum").is_some_and(|value| value.is_string())
            || metadata.get("md5").is_some_and(|value| value.is_string())
            || metadata.get("sha256").is_some_and(|value| value.is_string());
        if matches!(provider.as_str(), "tar" | "appimage") {
            has_pin = artifact_pin.len() == 64
                && artifact_pin
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase());
        }
        if !has_pin {
            reasons.push("missing_pin".to_owned());
        }
        let config: serde_json::Value = serde_json::from_str(&config_json).unwrap_or_default();
        let base_url = config
            .get("base_url")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        let artifact_path = metadata
            .get("artifact_path")
            .or_else(|| metadata.get("location"))
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        let mut origin_task = None;
        let mut check_profile = false;
        let mut profile_id = String::new();
        match provider.as_str() {
            "tar" | "appimage" => {
                if source_kind != "portable" || profile != "portable" || arch != "x86_64" {
                    reasons.push("profile_unavailable".to_owned());
                }
                if provider == "appimage"
                    && !crate::services::packages::appimage::fuse_available(Path::new("/dev/fuse"))
                {
                    reasons.push("provider_unavailable".to_owned());
                }
            }
            "apt" => {
                if let Some(pinned) = apt::profile_for(&profile) {
                    let options = config.get("options").cloned().unwrap_or_default();
                    let components = string_array(options.get("components"));
                    let architectures = string_array(options.get("architectures"));
                    let suite = options
                        .get("suite")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default();
                    let target = apt::target_from_parts(pinned, suite, &components, &architectures);
                    let target_revision = metadata
                        .get("target_revision")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default();
                    if target_revision != target.revision() || pinned.guest_arch != arch {
                        reasons.push("target_mismatch".to_owned());
                    }
                    profile_id = pinned.id.clone();
                    check_profile = true;
                    if metadata
                        .get("depends")
                        .and_then(|value| value.as_array())
                        .is_some_and(|values| !values.is_empty())
                    {
                        sizes_known = false;
                    }
                } else {
                    reasons.push("profile_unavailable".to_owned());
                }
            }
            "dnf" | "pacman" | "apk" | "xbps" | "slackware" => {
                let guest_profile = match provider.as_str() {
                    "dnf" => guest::fedora_profile(),
                    "pacman" => guest::arch_profile(),
                    "apk" => guest::alpine_profile(),
                    "xbps" => guest::void_profile(),
                    _ => guest::slackware_profile(),
                };
                profile_id = guest_profile.id.clone();
                check_profile = true;
                let target_revision = metadata
                    .get("target_revision")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default();
                let expected = match provider.as_str() {
                    "dnf" => crate::services::packages::dnf::target_revision(),
                    "pacman" => crate::services::packages::pacman::target_revision(),
                    "apk" => crate::services::packages::apk::target_revision(),
                    "xbps" => crate::services::packages::xbps::target_revision(),
                    _ => crate::services::packages::slackware::target_revision(),
                };
                let arch_ok = arch == guest_profile.guest_arch
                    || matches!(arch.as_str(), "noarch" | "all")
                    || (provider == "pacman" && arch == "any");
                if target_revision != expected || !arch_ok {
                    reasons.push("target_mismatch".to_owned());
                }
                if metadata
                    .get("depends")
                    .and_then(|value| value.as_array())
                    .is_some_and(|values| !values.is_empty())
                {
                    sizes_known = false;
                }
                if matches!(provider.as_str(), "xbps" | "slackware") {
                    sizes_known = false;
                }
            }
            _ => {}
        }
        if check_profile {
            let available = if let Some(known) = profile_checks.get(&profile_id) {
                *known
            } else {
                let profile_ref = match provider.as_str() {
                    "apt" => apt::profile_for(&profile).map(|value| value.test_image_reference.clone()),
                    "dnf" => Some(guest::fedora_profile().test_image_reference.clone()),
                    "pacman" => Some(guest::arch_profile().test_image_reference.clone()),
                    "apk" => Some(guest::alpine_profile().test_image_reference.clone()),
                    "xbps" => Some(guest::void_profile().test_image_reference.clone()),
                    _ => Some(guest::slackware_profile().test_image_reference.clone()),
                };
                let ok = if let Some(reference) = profile_ref {
                    guest::inspect_image(&reference).await.is_ok_and(|image| {
                        let expected = match provider.as_str() {
                            "apt" => apt::profile_for(&profile)
                                .map(|value| value.verified_test_image_digest.clone())
                                .unwrap_or_default(),
                            "dnf" => guest::fedora_profile().verified_test_image_digest.clone(),
                            "pacman" => guest::arch_profile().verified_test_image_digest.clone(),
                            "apk" => guest::alpine_profile().verified_test_image_digest.clone(),
                            "xbps" => guest::void_profile().verified_test_image_digest.clone(),
                            _ => guest::slackware_profile().verified_test_image_digest.clone(),
                        };
                        image.id == expected
                    })
                } else {
                    false
                };
                profile_checks.insert(profile_id.clone(), ok);
                ok
            };
            if !available {
                reasons.push("profile_unavailable".to_owned());
            }
        }
        let cached = matches!(provider.as_str(), "tar" | "appimage")
            && portable_cache_contains(data_dir, &artifact_pin, download_bytes);
        if !cached {
            match Url::parse(base_url) {
                Ok(base) if base.scheme() == "https" => match base.join(artifact_path) {
                    Ok(url)
                        if url.scheme() == "https"
                            && url.host_str() == base.host_str()
                            && url.port_or_known_default() == base.port_or_known_default()
                            && url.path().starts_with(base.path()) =>
                    {
                        origin_task = Some(OriginTask {
                            origin_key: url.origin().ascii_serialization(),
                            url: url.to_string(),
                            bytes: download_bytes,
                        });
                    }
                    _ => reasons.push("invalid_origin".to_owned()),
                },
                _ => reasons.push("invalid_origin".to_owned()),
            }
        }
        let origins = origin_task.into_iter().collect();
        let known_bytes = if sizes_known {
            if cached { Some(0) } else { download_bytes }
        } else {
            None
        };
        let transfer = CandidateTransfer {
            sizes_known,
            fully_cached: cached,
            origins,
            known_bytes,
        };
        candidates.push(Candidate {
            identity: CandidateIdentity {
                app_key: app_key_value,
                offer_key,
                generation,
                source_key,
                source_label,
                source_revision,
                provider,
                profile,
                native_id,
                version,
                arch,
                channel,
                display_name,
                artifact_pin,
            },
            eligibility_reasons: reasons,
            transfer,
        });
    }
    Ok(candidates)
}

fn string_array(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Choose using the production transport, system monotonic clock and shared state.
pub async fn choose(candidates: &[Candidate], context: &SelectionContext, state: &SelectionState) -> SelectionOutcome {
    let transport = state.transport();
    let clock = state.clock();
    choose_with(candidates, context, transport, clock, state).await
}
