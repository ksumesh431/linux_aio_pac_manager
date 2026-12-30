//! Apps offered by the user's Flatpak remotes.
//!
//! A remote such as Flathub lists thousands of apps. The list is fetched in the
//! background, kept in memory and on disk, and served one page at a time
//! through the catalog's search index.

use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::services::library::{desktop_data_dir, generate_key, sha256_hex};
use crate::services::search::{CompactIndex, CompactIndexBuilder, normalize, parse_query};

pub const PER_PAGE: u64 = 30;
const REFRESH_AFTER: Duration = Duration::from_secs(10 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(60);
/// How long the first page waits for a list that was never fetched before.
const FIRST_WAIT: Duration = Duration::from_secs(1);
const MAX_CACHE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakOffer {
    pub reference: String,
    pub download_size: u64,
    pub installed_size: u64,
}

#[derive(Serialize, Deserialize)]
struct CachedOffers {
    remote: String,
    offers: Vec<FlatpakOffer>,
}

/// One enabled Flatpak source, in the order its apps are listed.
#[derive(Debug, Clone)]
pub struct FlatpakSource {
    pub key: String,
    pub revision: i64,
    pub label: String,
    pub remote: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakOfferRow {
    pub source_key: String,
    pub source_revision: i64,
    pub source_label: String,
    pub remote: String,
    pub reference: String,
    pub name: String,
    pub arch: String,
    pub branch: String,
    pub download_bytes: u64,
    pub installed_bytes: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakSourceStatus {
    pub source_key: String,
    pub source_label: String,
    pub remote: String,
    pub error_code: Option<String>,
    pub stale: bool,
    pub refreshing: bool,
    pub offer_count: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakPage {
    pub offers: Vec<FlatpakOfferRow>,
    pub sources: Vec<FlatpakSourceStatus>,
    pub total: u64,
    pub page: u64,
    pub per_page: u64,
    pub has_next: bool,
}

type Fetch = dyn Fn(&str) -> Result<Vec<FlatpakOffer>, String> + Send + Sync;

#[derive(Default)]
struct Remote {
    offers: Option<Arc<Vec<FlatpakOffer>>>,
    /// Changes whenever `offers` does, so an index knows when it is outdated.
    version: u64,
    source_revision: i64,
    checked_at: Option<Instant>,
    error_code: Option<String>,
    refreshing: bool,
}

impl Remote {
    fn is_due(&self, source_revision: i64) -> bool {
        let wait = if self.error_code.is_some() {
            RETRY_AFTER
        } else {
            REFRESH_AFTER
        };
        !self.refreshing
            && (self.source_revision != source_revision || self.checked_at.is_none_or(|at| at.elapsed() >= wait))
    }

    fn replace(&mut self, offers: Vec<FlatpakOffer>) {
        if self.offers.as_deref() != Some(&offers) {
            self.offers = Some(Arc::new(offers));
            self.version += 1;
        }
    }
}

struct Index {
    built_from: Vec<(String, String, u64)>,
    compact: CompactIndex,
    sizes: Vec<(u64, u64)>,
}

struct Inner {
    fetch: Box<Fetch>,
    data_dir: Option<PathBuf>,
    remotes: Mutex<HashMap<String, Remote>>,
    index: Mutex<Option<Arc<Index>>>,
    changed: Notify,
}

#[derive(Clone)]
pub struct FlatpakOffersState(Arc<Inner>);

impl Default for FlatpakOffersState {
    fn default() -> Self {
        Self::new(desktop_data_dir().ok(), fetch_offers)
    }
}

impl FlatpakOffersState {
    pub fn new(
        data_dir: Option<PathBuf>,
        fetch: impl Fn(&str) -> Result<Vec<FlatpakOffer>, String> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Inner {
            fetch: Box::new(fetch),
            data_dir,
            remotes: Mutex::default(),
            index: Mutex::default(),
            changed: Notify::new(),
        }))
    }

    /// One page of apps. A list that is due is refreshed in the background, so
    /// only the very first visit to a new remote waits, and only briefly.
    pub async fn page(
        &self,
        sources: &[FlatpakSource],
        q: Option<&str>,
        source_key: Option<&str>,
        page: u64,
    ) -> FlatpakPage {
        for source in self.due(sources) {
            let state = self.clone();
            tokio::spawn(async move { state.refresh(&source.remote, source.revision).await });
        }
        self.wait_for_first_list(sources).await;

        let index = self.index(sources);
        let terms = parse_query(q.unwrap_or_default());
        let selected = source_key.map(|key| sources.iter().position(|source| source.key == key));
        let page = page.max(1);
        let (total, matches) = index
            .compact
            .page(&terms, (page - 1).saturating_mul(PER_PAGE), PER_PAGE, |entry| {
                selected.is_none_or(|selected| selected == Some(index.source(entry)))
            });
        FlatpakPage {
            offers: matches
                .into_iter()
                .map(|entry| index.row(entry, &sources[index.source(entry)]))
                .collect(),
            sources: self.statuses(sources),
            total,
            page,
            per_page: PER_PAGE,
            has_next: page.saturating_mul(PER_PAGE) < total,
        }
    }

    /// Fetch a remote's list now and report why it failed, if it did.
    pub async fn refresh(&self, remote: &str, source_revision: i64) -> Result<(), String> {
        let state = self.clone();
        let name = remote.to_owned();
        let fetched = tokio::task::spawn_blocking(move || state.load(&name))
            .await
            .unwrap_or_else(|_| Err("provider_unavailable".to_owned()));
        {
            let mut remotes = self.remotes();
            let entry = remotes.entry(remote.to_owned()).or_default();
            entry.refreshing = false;
            entry.source_revision = source_revision;
            entry.checked_at = Some(Instant::now());
            entry.error_code = fetched.as_ref().err().cloned();
        }
        self.0.changed.notify_waiters();
        fetched
    }

    fn load(&self, remote: &str) -> Result<(), String> {
        let data_dir = self.0.data_dir.as_deref();
        if self.offers(remote).is_none()
            && let Some(offers) = read_cache(data_dir, remote)
        {
            self.remotes().entry(remote.to_owned()).or_default().replace(offers);
            self.0.changed.notify_waiters();
        }
        let offers = (self.0.fetch)(remote)?;
        if self.offers(remote).as_deref() != Some(&offers) {
            write_cache(data_dir, remote, &offers);
        }
        self.remotes().entry(remote.to_owned()).or_default().replace(offers);
        Ok(())
    }

    fn due(&self, sources: &[FlatpakSource]) -> Vec<FlatpakSource> {
        let mut remotes = self.remotes();
        remotes.retain(|name, _| sources.iter().any(|source| &source.remote == name));
        sources
            .iter()
            .filter(|source| {
                let entry = remotes.entry(source.remote.clone()).or_default();
                let due = entry.is_due(source.revision);
                entry.refreshing |= due;
                due
            })
            .cloned()
            .collect()
    }

    async fn wait_for_first_list(&self, sources: &[FlatpakSource]) {
        let ready = async {
            loop {
                let changed = self.0.changed.notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                let waiting = {
                    let remotes = self.remotes();
                    sources
                        .iter()
                        .filter_map(|source| remotes.get(&source.remote))
                        .any(|remote| remote.refreshing && remote.offers.is_none())
                };
                if !waiting {
                    return;
                }
                changed.await;
            }
        };
        let _ = tokio::time::timeout(FIRST_WAIT, ready).await;
    }

    fn index(&self, sources: &[FlatpakSource]) -> Arc<Index> {
        let (built_from, lists): (Vec<_>, Vec<_>) = {
            let remotes = self.remotes();
            sources
                .iter()
                .map(|source| {
                    let remote = remotes.get(&source.remote);
                    (
                        (
                            source.key.clone(),
                            source.remote.clone(),
                            remote.map_or(0, |remote| remote.version),
                        ),
                        remote.and_then(|remote| remote.offers.clone()).unwrap_or_default(),
                    )
                })
                .unzip()
        };
        let mut current = lock(&self.0.index);
        if let Some(index) = current.as_ref()
            && index.built_from == built_from
        {
            return Arc::clone(index);
        }
        let index = Arc::new(Index::build(built_from, &lists));
        *current = Some(Arc::clone(&index));
        index
    }

    fn statuses(&self, sources: &[FlatpakSource]) -> Vec<FlatpakSourceStatus> {
        let remotes = self.remotes();
        sources
            .iter()
            .map(|source| {
                let remote = remotes.get(&source.remote);
                let error_code = remote.and_then(|remote| remote.error_code.clone());
                FlatpakSourceStatus {
                    source_key: source.key.clone(),
                    source_label: source.label.clone(),
                    remote: source.remote.clone(),
                    stale: error_code.is_some() && remote.is_some_and(|remote| remote.offers.is_some()),
                    error_code,
                    refreshing: remote.is_some_and(|remote| remote.refreshing),
                    offer_count: remote
                        .and_then(|remote| remote.offers.as_ref())
                        .map_or(0, |offers| offers.len() as u64),
                }
            })
            .collect()
    }

    fn offers(&self, remote: &str) -> Option<Arc<Vec<FlatpakOffer>>> {
        self.remotes().get(remote).and_then(|remote| remote.offers.clone())
    }

    fn remotes(&self) -> MutexGuard<'_, HashMap<String, Remote>> {
        lock(&self.0.remotes)
    }
}

impl Index {
    fn build(built_from: Vec<(String, String, u64)>, lists: &[Arc<Vec<FlatpakOffer>>]) -> Self {
        let mut entries: Vec<(String, &str, u32, &FlatpakOffer)> = lists
            .iter()
            .enumerate()
            .flat_map(|(source, offers)| {
                offers.iter().map(move |offer| {
                    let (name, _, _) = parts(&offer.reference);
                    (normalize(name), offer.reference.as_str(), source as u32, offer)
                })
            })
            .collect();
        entries.sort_unstable_by(|left, right| (&left.0, left.1, left.2).cmp(&(&right.0, right.1, right.2)));
        let mut builder = CompactIndexBuilder::with_capacity(entries.len());
        let mut sizes = Vec::with_capacity(entries.len());
        for (_, reference, source, offer) in entries {
            let (name, _, _) = parts(reference);
            builder.push_group(reference, name, None, &[], &[], &[(source, 1)], false, false);
            sizes.push((offer.download_size, offer.installed_size));
        }
        Self {
            built_from,
            compact: builder.finish(),
            sizes,
        }
    }

    fn source(&self, entry: usize) -> usize {
        self.compact.source_offers(entry)[0].0 as usize
    }

    fn row(&self, entry: usize, source: &FlatpakSource) -> FlatpakOfferRow {
        let reference = self.compact.app_key(entry);
        let (name, arch, branch) = parts(reference);
        let (download_bytes, installed_bytes) = self.sizes[entry];
        FlatpakOfferRow {
            source_key: source.key.clone(),
            source_revision: source.revision,
            source_label: source.label.clone(),
            remote: source.remote.clone(),
            reference: reference.to_owned(),
            name: name.to_owned(),
            arch: arch.to_owned(),
            branch: branch.to_owned(),
            download_bytes,
            installed_bytes,
        }
    }
}

impl FlatpakPage {
    #[must_use]
    pub fn counts(&self) -> BTreeMap<&str, u64> {
        self.sources
            .iter()
            .map(|source| (source.source_key.as_str(), source.offer_count))
            .collect()
    }
}

#[cfg(feature = "flatpak")]
fn fetch_offers(remote: &str) -> Result<Vec<FlatpakOffer>, String> {
    crate::services::packages::flatpak::remote_offers(remote).map_err(|error| error.code.to_owned())
}

#[cfg(not(feature = "flatpak"))]
fn fetch_offers(_remote: &str) -> Result<Vec<FlatpakOffer>, String> {
    Err("provider_unavailable".to_owned())
}

/// Split `app/<name>/<arch>/<branch>`.
fn parts(reference: &str) -> (&str, &str, &str) {
    let mut parts = reference.splitn(4, '/').skip(1);
    let mut next = || parts.next().unwrap_or_default();
    (next(), next(), next())
}

fn cache_path(data_dir: Option<&Path>, remote: &str) -> Option<PathBuf> {
    data_dir.map(|folder| {
        folder
            .join("flatpak-offers")
            .join(format!("{}.json", sha256_hex(remote.as_bytes())))
    })
}

fn read_cache(data_dir: Option<&Path>, remote: &str) -> Option<Vec<FlatpakOffer>> {
    let path = cache_path(data_dir, remote)?;
    if std::fs::metadata(&path).ok()?.len() > MAX_CACHE_BYTES {
        return None;
    }
    let cached: CachedOffers = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (cached.remote == remote).then_some(cached.offers)
}

/// The saved copy only helps offline, so a failed write is not an error.
fn write_cache(data_dir: Option<&Path>, remote: &str, offers: &[FlatpakOffer]) {
    #[derive(Serialize)]
    struct Saved<'a> {
        remote: &'a str,
        offers: &'a [FlatpakOffer],
    }
    let Some(path) = cache_path(data_dir, remote) else {
        return;
    };
    let Some(folder) = path.parent() else { return };
    let Ok(bytes) = serde_json::to_vec(&Saved { remote, offers }) else {
        return;
    };
    let temporary = folder.join(format!(".{}.tmp", generate_key()));
    let written = std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)))
        .and_then(|()| {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temporary)
        })
        .and_then(|mut file| {
            file.write_all(&bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temporary, &path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
