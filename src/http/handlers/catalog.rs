use laravel::db;
use laravel::inertia::{self, Page, props};
use serde::Serialize;

#[cfg(feature = "flatpak")]
use crate::models::Source;
use crate::services::catalog;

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
    pub commit: String,
    pub download_bytes: u64,
    pub installed_bytes: u64,
    pub stale: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatpakSourceStatus {
    pub source_key: String,
    pub source_label: String,
    pub remote: String,
    pub error_code: Option<String>,
    pub stale: bool,
}

pub async fn index() -> laravel::Result<Page> {
    let offers = catalog::visible_offers(1, 50).await?;
    let revision: i64 = db::query!("SELECT revision FROM catalog_state WHERE id = 1")
        .select()
        .await?
        .first()
        .and_then(|row| row.try_get("revision").ok())
        .unwrap_or(1);
    let (flatpak_offers, flatpak_status) = flatpak_offers().await;
    Ok(inertia::render(
        "Catalog/Index",
        props! {
            offers,
            catalogRevision => revision,
            flatpakOffers => flatpak_offers,
            flatpakStatus => flatpak_status
        },
    ))
}

#[cfg(feature = "flatpak")]
async fn flatpak_offers() -> (Vec<FlatpakOfferRow>, Vec<FlatpakSourceStatus>) {
    let sources = match Source::query()
        .filter(Source::kind.eq("flatpak"))
        .filter(Source::enabled.eq(true))
        .filter(Source::retired_at.is_null())
        .get()
        .await
    {
        Ok(sources) => sources,
        Err(_) => return (Vec::new(), Vec::new()),
    };
    let data_dir = crate::services::library::desktop_data_dir().ok();
    let mut rows = Vec::new();
    let mut statuses = Vec::new();
    for source in sources {
        let config: serde_json::Value = serde_json::from_str(&source.config_json).unwrap_or_default();
        let Some(remote) = config.get("remote").and_then(|value| value.as_str()) else {
            continue;
        };
        let cached = crate::services::catalog::flatpak_offers_cached(data_dir.as_deref(), remote);
        statuses.push(FlatpakSourceStatus {
            source_key: source.public_key.clone(),
            source_label: source.label.clone(),
            remote: remote.to_owned(),
            error_code: cached.error_code.clone(),
            stale: cached.stale,
        });
        let stale = cached.stale;
        rows.extend(cached.offers.into_iter().map(|offer| FlatpakOfferRow {
            source_key: source.public_key.clone(),
            source_revision: source.revision,
            source_label: source.label.clone(),
            remote: offer.remote,
            reference: offer.reference,
            name: offer.name,
            arch: offer.arch,
            branch: offer.branch,
            commit: offer.commit,
            download_bytes: offer.download_size,
            installed_bytes: offer.installed_size,
            stale,
        }));
    }
    rows.sort_by(|left, right| left.name.cmp(&right.name).then(left.branch.cmp(&right.branch)));
    (rows, statuses)
}

#[cfg(not(feature = "flatpak"))]
async fn flatpak_offers() -> (Vec<FlatpakOfferRow>, Vec<FlatpakSourceStatus>) {
    (Vec::new(), Vec::new())
}
