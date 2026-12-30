use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::models::Source;
use crate::services::catalog::{self, SearchIndexState};
use crate::services::flatpak_offers::{FlatpakOffersState, FlatpakSource};
use crate::services::sources::{KIND_FLATPAK, flatpak_remote_name};

#[laravel::query]
pub struct CatalogQueryInput {
    pub q: Option<String>,
    pub source_key: Option<String>,
    pub page: Option<u64>,
    pub flatpak_page: Option<u64>,
    pub show_sources: Option<String>,
    pub catalog_revision: Option<i64>,
}

pub async fn index(
    Query(query): Query<CatalogQueryInput>,
    index_state: laravel::container::Inject<SearchIndexState>,
    flatpak_state: laravel::container::Inject<FlatpakOffersState>,
) -> laravel::Result<Page> {
    let mut page = catalog::visible_groups_with_state(
        catalog::CatalogQuery {
            q: query.q,
            source_key: query.source_key,
            page: query.page,
            show_sources: Some(matches!(query.show_sources.as_deref(), Some("1" | "true" | "on"))),
            catalog_revision: query.catalog_revision,
        },
        &index_state,
    )
    .await?;
    let flatpak = flatpak_state
        .page(
            &flatpak_sources().await?,
            page.filters.q.as_deref(),
            page.filters.source_key.as_deref(),
            query.flatpak_page.unwrap_or(1),
        )
        .await;
    let counts = flatpak.counts();
    for filter in &mut page.source_filters {
        if let Some(count) = counts.get(filter.source_key.as_str()) {
            filter.offer_count = *count;
        }
    }
    Ok(inertia::render(
        "Catalog/Index",
        props! {
            groups => page.groups,
            filters => page.filters,
            sourceFilters => page.source_filters,
            catalogRevision => page.catalog_revision,
            total => page.total,
            page => page.page,
            perPage => page.per_page,
            hasNext => page.has_next,
            notice => page.notice,
            flatpak
        },
    ))
}

async fn flatpak_sources() -> laravel::Result<Vec<FlatpakSource>> {
    if !cfg!(feature = "flatpak") {
        return Ok(Vec::new());
    }
    let sources = Source::query()
        .filter(Source::kind.eq(KIND_FLATPAK))
        .filter(Source::enabled.eq(true))
        .filter(Source::retired_at.is_null())
        .order_by(Source::label.asc())
        .order_by(Source::public_key.asc())
        .get()
        .await?;
    Ok(sources
        .into_iter()
        .filter_map(|source| {
            Some(FlatpakSource {
                remote: flatpak_remote_name(&source)?,
                key: source.public_key,
                revision: source.revision,
                label: source.label,
            })
        })
        .collect())
}
