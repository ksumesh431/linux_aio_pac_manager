use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use app::services::flatpak_offers::{FlatpakOffer, FlatpakOffersState, FlatpakSource};
use tempfile::tempdir;

fn offer(name: &str) -> FlatpakOffer {
    FlatpakOffer {
        reference: format!("app/{name}/x86_64/stable"),
        download_size: 1024,
        installed_size: 2048,
    }
}

/// As many apps as Flathub lists.
fn large_list() -> Vec<FlatpakOffer> {
    (0..3_600)
        .rev()
        .map(|number| offer(&format!("org.example.App{number:04}")))
        .chain([offer("org.gnome.Calculator")])
        .collect()
}

fn source(key: &str, remote: &str) -> FlatpakSource {
    FlatpakSource {
        key: key.to_owned(),
        revision: 1,
        label: remote.to_owned(),
        remote: remote.to_owned(),
    }
}

async fn settled(state: &FlatpakOffersState, sources: &[FlatpakSource]) {
    for _ in 0..200 {
        let page = state.page(sources, None, None, 1).await;
        if page.sources.iter().all(|source| !source.refreshing) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the refresh never finished");
}

#[tokio::test]
async fn a_large_remote_is_paged_in_name_order() {
    let state = FlatpakOffersState::new(None, |_| Ok(large_list()));
    let sources = [source("one", "flathub")];

    let first = state.page(&sources, None, None, 1).await;
    assert_eq!((first.total, first.offers.len(), first.has_next), (3_601, 30, true));
    assert_eq!(first.offers[0].name, "org.example.App0000");
    assert_eq!(first.offers[0].branch, "stable");
    assert_eq!(first.offers[0].arch, "x86_64");
    assert_eq!(first.offers[0].installed_bytes, 2048);
    let second = state.page(&sources, None, None, 2).await;
    assert_eq!(second.offers[0].name, "org.example.App0030");
    let last = state.page(&sources, None, None, 121).await;
    assert_eq!((last.offers.len(), last.has_next), (1, false));
    assert!(state.page(&sources, None, None, 122).await.offers.is_empty());
}

#[tokio::test]
async fn search_finds_an_app_by_part_of_its_id_and_despite_a_typo() {
    let state = FlatpakOffersState::new(None, |_| Ok(large_list()));
    let sources = [source("one", "flathub")];
    for query in ["calculator", "org.gnome.Calculator", "calcualtor"] {
        let found = state.page(&sources, Some(query), None, 1).await;
        assert_eq!(found.offers[0].name, "org.gnome.Calculator", "{query}");
    }
    assert_eq!(state.page(&sources, Some("nothing-like-this"), None, 1).await.total, 0);
}

#[tokio::test]
async fn a_source_filter_shows_only_that_remote() {
    let state = FlatpakOffersState::new(None, |remote| Ok(vec![offer(&format!("org.example.{remote}"))]));
    let sources = [source("one", "alpha"), source("two", "beta")];
    settled(&state, &sources).await;

    assert_eq!(state.page(&sources, None, None, 1).await.total, 2);
    let beta = state.page(&sources, None, Some("two"), 1).await;
    assert_eq!(beta.total, 1);
    assert_eq!(beta.offers[0].source_key, "two");
    assert_eq!(state.page(&sources, None, Some("portable"), 1).await.total, 0);
    assert_eq!(
        state.page(&sources[..1], None, None, 1).await.total,
        1,
        "a disabled remote is hidden"
    );
}

#[tokio::test]
async fn visits_share_one_fetch_until_the_source_changes() {
    let fetches = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&fetches);
    let state = FlatpakOffersState::new(None, move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(30));
        Ok(large_list())
    });
    let mut sources = [source("one", "flathub")];
    tokio::join!(
        state.page(&sources, None, None, 1),
        state.page(&sources, None, None, 2),
        state.page(&sources, Some("calculator"), None, 1),
    );
    state.page(&sources, None, None, 3).await;
    assert_eq!(fetches.load(Ordering::SeqCst), 1);

    sources[0].revision = 2;
    settled(&state, &sources).await;
    assert_eq!(fetches.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_slow_remote_does_not_hold_the_page_back() {
    let state = FlatpakOffersState::new(None, |_| {
        std::thread::sleep(Duration::from_millis(1_500));
        Ok(large_list())
    });
    let sources = [source("one", "flathub")];
    let started = std::time::Instant::now();
    let page = state.page(&sources, None, None, 1).await;
    assert!(started.elapsed() < Duration::from_millis(1_400));
    assert!(page.offers.is_empty() && page.sources[0].refreshing && page.sources[0].error_code.is_none());
}

#[tokio::test]
async fn the_saved_list_of_a_large_remote_works_offline_after_a_restart() {
    let folder = tempdir().unwrap();
    let online = Arc::new(AtomicBool::new(true));
    let start = || {
        let online = Arc::clone(&online);
        FlatpakOffersState::new(Some(folder.path().to_owned()), move |_| {
            if online.load(Ordering::SeqCst) {
                // Longer names make the saved copy larger than the 1 MiB that used to be the limit.
                Ok((0..9_000)
                    .map(|number| offer(&format!("org.example.{}{number}", "Long".repeat(15))))
                    .collect())
            } else {
                Err("remote_unreachable".to_owned())
            }
        })
    };
    let sources = [source("one", "flathub")];
    start().refresh("flathub", 1).await.unwrap();
    let saved = std::fs::read_dir(folder.path().join("flatpak-offers"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert!(saved.metadata().unwrap().len() > 1024 * 1024);

    online.store(false, Ordering::SeqCst);
    let restarted = start();
    settled(&restarted, &sources).await;
    let page = restarted.page(&sources, None, None, 1).await;
    assert_eq!(page.total, 9_000);
    assert!(page.sources[0].stale);
    assert_eq!(page.sources[0].error_code.as_deref(), Some("remote_unreachable"));
}
