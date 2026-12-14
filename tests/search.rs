use std::time::Instant;

use app::models::{Offer, Source};
use app::services::catalog::{self, CatalogQuery, SearchIndexState};
use app::services::catalog_identity;
use app::services::library::sha256_hex;
use app::services::search::{self, SearchableGroup};
use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;

fn group(app_key: &str, name: &str) -> SearchableGroup {
    SearchableGroup::new(app_key.to_owned(), name.to_owned(), &[], &[])
}

fn group_with(app_key: &str, name: &str, aliases: &[&str], ids: &[&str]) -> SearchableGroup {
    let aliases: Vec<String> = aliases.iter().map(|value| (*value).to_owned()).collect();
    let ids: Vec<String> = ids.iter().map(|value| (*value).to_owned()).collect();
    SearchableGroup::new(app_key.to_owned(), name.to_owned(), &aliases, &ids)
}

fn names<'a>(ranked: &'a [search::Ranked<'a>]) -> Vec<&'a str> {
    ranked.iter().map(|entry| entry.group.name.as_str()).collect()
}

#[test]
fn normalization_and_query_caps_preserve_unicode_and_punctuation() {
    let composed = search::parse_query("  Cafe\u{301}  ");
    let decomposed = search::parse_query(" CAFÉ ");
    assert_eq!(composed.literal, "café");
    assert_eq!(composed, decomposed);

    let punctuation = search::parse_query("C++");
    assert_eq!(punctuation.literal, "c++");
    assert_eq!(punctuation.tokens, vec!["c++".to_owned()]);

    let dotted = search::parse_query("A.B");
    assert_eq!(dotted.literal, "a.b");
    assert_eq!(dotted.tokens, vec!["a".to_owned(), "b".to_owned()]);

    let latin = search::parse_query("音乐播放器");
    assert_eq!(latin.literal, "音乐播放器");
    assert_eq!(latin.tokens, vec!["音乐播放器".to_owned()]);

    let repeated_spaces = search::parse_query("  \t alarm   clock \n");
    assert_eq!(repeated_spaces.literal, "alarm clock");
    assert_eq!(repeated_spaces.tokens, vec!["alarm".to_owned(), "clock".to_owned()]);

    let long = "a".repeat(200);
    let capped = search::parse_query(&long);
    assert_eq!(capped.literal.chars().count(), 128);
    assert_eq!(capped.tokens[0].chars().count(), 128);

    let many = search::parse_query("a b c d e f g h i j");
    assert_eq!(many.tokens.len(), 8);
}

#[test]
fn ranking_vectors_match_the_specified_order_and_scores() {
    let clock_set = vec![
        group("c-clock", "Clock"),
        group("c-clockwork", "Clockwork"),
        group("c-alarm", "Alarm Clock"),
    ];
    let ranked = search::ranked(&clock_set, &search::parse_query(" CLOCK "));
    assert_eq!(names(&ranked), vec!["Clock", "Alarm Clock", "Clockwork"]);
    assert_eq!(ranked[0].score, 1000);
    assert!(ranked[0].exact_name);
    assert_eq!(ranked[1].score, 900);
    assert_eq!(ranked[2].score, 800);

    let typo_set = vec![group("c-clock", "Clock"), group("c-cloud", "Cloud")];
    let ranked = search::ranked(&typo_set, &search::parse_query("clcok"));
    assert_eq!(names(&ranked), vec!["Clock"]);
    assert_eq!(ranked[0].score, 600);

    let edit_set = vec![group("c-clock", "Clock"), group("c-clocks", "Clocks")];
    let ranked = search::ranked(&edit_set, &search::parse_query("clok"));
    assert_eq!(names(&ranked), vec!["Clock", "Clocks"]);
    assert_eq!(ranked[0].score, 600);
    assert_eq!(ranked[1].score, 490);

    let short_typo_set = vec![group("g-gimp", "GIMP"), group("m-map", "Map")];
    let ranked = search::ranked(&short_typo_set, &search::parse_query("gmp"));
    assert_eq!(names(&ranked), vec!["GIMP"]);
    assert_eq!(ranked[0].score, 600);
    assert!(search::ranked(&short_typo_set, &search::parse_query("gp")).is_empty());

    let cpp_set = vec![
        group("c-plus-plus", "C++"),
        group("c-single", "C"),
        group("c-tools", "C++ Tools"),
    ];
    let ranked = search::ranked(&cpp_set, &search::parse_query("c++"));
    assert_eq!(names(&ranked), vec!["C++", "C++ Tools"]);
    assert_eq!(ranked[0].score, 1000);
    assert_eq!(ranked[1].score, 900);

    let cafe_set = vec![group("c-cafe-accent", "Café"), group("c-cafe-plain", "Cafe")];
    let ranked = search::ranked(&cafe_set, &search::parse_query("cafe\u{301}"));
    assert_eq!(names(&ranked), vec!["Café", "Cafe"]);
    assert_eq!(ranked[0].score, 1000);
    assert_eq!(ranked[1].score, 600);

    let multi_set = vec![group("q-paint-qt", "Qt Paint"), group("p-paint", "Paint")];
    let ranked = search::ranked(&multi_set, &search::parse_query("paint qt"));
    assert_eq!(names(&ranked), vec!["Qt Paint"]);

    let same_name = vec![
        group("a-second", "Clock"),
        group("z-first", "Clock"),
        group("m-third", "clock"),
    ];
    let first = search::ranked(&same_name, &search::parse_query("clock"));
    let second = search::ranked(&same_name, &search::parse_query("CLOCK"));
    let keys = |items: &[search::Ranked<'_>]| items.iter().map(|item| item.group.app_key.clone()).collect::<Vec<_>>();
    assert_eq!(keys(&first), vec!["a-second", "m-third", "z-first"]);
    assert_eq!(keys(&first), keys(&second));
}

#[test]
fn aliases_ids_punctuation_short_queries_repeats_and_non_latin_are_bounded() {
    let alias_doc = group_with(
        "g-gedit",
        "GNOME Text Editor",
        &["gedit", "text editor"],
        &["org.gnome.gedit"],
    );
    let alias_ranked = search::ranked(std::slice::from_ref(&alias_doc), &search::parse_query("gedit"));
    assert_eq!(alias_ranked[0].score, 950);
    assert!(!alias_ranked[0].exact_name);
    let alias_ranked = search::ranked(
        std::slice::from_ref(&alias_doc),
        &search::parse_query("org.gnome.gedit"),
    );
    assert_eq!(alias_ranked[0].score, 1000);
    assert!(!alias_ranked[0].exact_name);

    let limited = group_with(
        "g-limited",
        "Unrelated",
        &[
            "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india",
        ],
        &[],
    );
    assert!(search::ranked(std::slice::from_ref(&limited), &search::parse_query("india"),).is_empty());
    assert!(!search::ranked(std::slice::from_ref(&limited), &search::parse_query("hotel")).is_empty());

    let dotted = vec![group("a-dot", "A.B")];
    assert_eq!(search::ranked(&dotted, &search::parse_query("a.b"))[0].score, 1000);
    assert_eq!(search::ranked(&dotted, &search::parse_query("a-b"))[0].score, 900);
    assert!(search::ranked(&dotted, &search::parse_query("ab")).is_empty());

    let latin = vec![group("z-music", "音乐播放器")];
    assert_eq!(search::ranked(&latin, &search::parse_query("音乐"))[0].score, 800);
    assert_eq!(search::ranked(&latin, &search::parse_query("乐播"))[0].score, 700);
    let cyrillic = vec![group("z-clock", "Приложение Часы")];
    assert_eq!(search::ranked(&cyrillic, &search::parse_query("часы"))[0].score, 900);

    let repeats = vec![group("c-clock", "Clock"), group("c-alarm", "Alarm Clock")];
    let ranked = search::ranked(&repeats, &search::parse_query("clock clock"));
    assert_eq!(names(&ranked), vec!["Alarm Clock", "Clock"]);
    assert_eq!(ranked[0].score, 900);
    assert_eq!(ranked[1].score, 900);

    let subsequence = vec![
        group("s-one", "abxxcd"),
        group("s-two", "abxxxcd"),
        group("s-three", "abxxxxcd"),
    ];
    let ranked = search::ranked(&subsequence, &search::parse_query("abcd"));
    assert_eq!(names(&ranked), vec!["abxxcd", "abxxxcd"]);
    assert_eq!(ranked[0].score, 480);
    assert_eq!(ranked[1].score, 470);
}

async fn create_source(label: &str, generation: &str) -> Source {
    let generation = generation.to_owned();
    let label = label.to_owned();
    Source::factory()
        .state(move |source, _| {
            source
                .label(label.clone())
                .kind("portable".to_owned())
                .profile("portable".to_owned())
                .active_generation(Some(generation.clone()))
                .enabled(true)
        })
        .create()
        .await
        .unwrap()
}

#[allow(clippy::too_many_arguments)]
async fn create_offer(
    source: &Source,
    generation: &str,
    app_key: &str,
    name: &str,
    native_id: &str,
    aliases: &[&str],
    offer_key: &str,
) -> Offer {
    let aliases = serde_json::to_string(aliases).unwrap();
    let source_id = source.id;
    let generation = generation.to_owned();
    let app_key = app_key.to_owned();
    let name = name.to_owned();
    let native_id = native_id.to_owned();
    let offer_key = offer_key.to_owned();
    Offer::factory()
        .state(move |offer, _| {
            offer
                .source_id(source_id)
                .generation(generation.clone())
                .app_key(app_key.clone())
                .display_name(name.clone())
                .native_id(native_id.clone())
                .aliases_json(aliases.clone())
                .offer_key(offer_key.clone())
                .provider("portable".to_owned())
                .profile("portable".to_owned())
                .version("1.0".to_owned())
        })
        .create()
        .await
        .unwrap()
}

#[laravel::test]
async fn catalog_ranking_uses_name_alias_and_id_with_stable_group_order(_app: Application) -> laravel::Result<()> {
    let generation = "generation-one";
    let source = create_source("Fixture source", generation).await;
    for (index, name) in [
        "Clock",
        "Clockwork",
        "Alarm Clock",
        "Cloud",
        "Clocks",
        "GIMP",
        "Map",
        "C++",
        "C",
        "C++ Tools",
        "Café",
        "Cafe",
        "Qt Paint",
        "Paint",
    ]
    .iter()
    .enumerate()
    {
        create_offer(
            &source,
            generation,
            &format!("{index:032x}"),
            name,
            &format!("org.example.app{index}"),
            &[],
            &format!("{index:064x}"),
        )
        .await;
    }
    create_offer(
        &source,
        generation,
        "000000000000000000000000000000f1",
        "GNOME Text Editor",
        "org.gnome.gedit",
        &["gedit"],
        "00000000000000000000000000000000000000000000000000000000000000f1",
    )
    .await;

    let clock = catalog::visible_groups(CatalogQuery {
        q: Some(" CLOCK ".to_owned()),
        ..CatalogQuery::default()
    })
    .await?;
    let names: Vec<&str> = clock.groups.iter().map(|group| group.name.as_str()).collect();
    assert_eq!(&names[..2], &["Clock", "Alarm Clock"]);
    assert!(names.iter().position(|name| *name == "Clockwork").unwrap() > 1);
    assert!(names.contains(&"Clocks"));
    assert!(!names.contains(&"Cloud"));

    let typo = catalog::visible_groups(CatalogQuery {
        q: Some("clcok".to_owned()),
        ..CatalogQuery::default()
    })
    .await?;
    let typo_names: Vec<&str> = typo.groups.iter().map(|group| group.name.as_str()).collect();
    assert!(typo_names.contains(&"Clock"));
    assert!(!typo_names.contains(&"Cloud"));

    let gmp = catalog::visible_groups(CatalogQuery {
        q: Some("gmp".to_owned()),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(gmp.groups.len(), 1);
    assert_eq!(gmp.groups[0].name, "GIMP");

    let alias = catalog::visible_groups(CatalogQuery {
        q: Some("gedit".to_owned()),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(alias.groups[0].name, "GNOME Text Editor");

    let id = catalog::visible_groups(CatalogQuery {
        q: Some("org.gnome.gedit".to_owned()),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(id.groups[0].name, "GNOME Text Editor");

    Ok(())
}

#[laravel::test]
async fn pagination_filters_invalid_input_and_revision_restart_are_coherent(_app: Application) -> laravel::Result<()> {
    let generation_a = "generation-a";
    let generation_b = "generation-b";
    let source_a = create_source("Alpha source", generation_a).await;
    let source_b = create_source("Beta source", generation_b).await;
    for index in 0..35_u32 {
        create_offer(
            &source_a,
            generation_a,
            &format!("{index:032x}"),
            &format!("Group {index:02}"),
            &format!("org.example.group{index}"),
            &[],
            &format!("{index:064x}"),
        )
        .await;
    }
    for index in 0..3_u32 {
        create_offer(
            &source_b,
            generation_b,
            &format!("{index:032x}"),
            &format!("Zeta {index:02}"),
            &format!("org.example.zeta{index}"),
            &[],
            &format!("{:064x}", 1000 + index),
        )
        .await;
    }

    let page1 = catalog::visible_groups(CatalogQuery::default()).await?;
    assert_eq!(page1.total, 38);
    assert_eq!(page1.groups.len(), 30);
    assert!(page1.has_next);
    assert_eq!(page1.page, 1);
    assert_eq!(page1.groups[0].name, "Group 00");
    assert_eq!(page1.groups[0].source_count, 1);
    assert_eq!(page1.groups[0].offer_count, 1);

    let page2 = catalog::visible_groups(CatalogQuery {
        page: Some(2),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(page2.groups.len(), 8);
    assert!(!page2.has_next);
    assert_eq!(page2.page, 2);
    assert_eq!(page2.groups[0].name, "Group 30");

    let page0 = catalog::visible_groups(CatalogQuery {
        page: Some(0),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(page0.page, 1);

    let filtered = catalog::visible_groups(CatalogQuery {
        source_key: Some(source_b.public_key.clone()),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(filtered.total, 3);
    assert_eq!(filtered.groups.len(), 3);
    assert_eq!(filtered.groups[0].source_count, 1);
    assert_eq!(filtered.groups[0].offer_count, 1);

    let unknown = catalog::visible_groups(CatalogQuery {
        source_key: Some("not-a-source".to_owned()),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(unknown.total, 0);
    assert!(unknown.groups.is_empty());
    assert!(unknown.notice.as_deref().unwrap_or_default().contains("unavailable"));

    let long_query = "a".repeat(300);
    let capped = catalog::visible_groups(CatalogQuery {
        q: Some(long_query),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(capped.filters.q.as_deref().unwrap().chars().count(), 128);

    let revision = page1.catalog_revision;
    laravel::db::query!("UPDATE catalog_state SET revision = revision + 1 WHERE id = 1")
        .update()
        .await?;
    let stale = catalog::visible_groups(CatalogQuery {
        page: Some(2),
        catalog_revision: Some(revision),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(stale.page, 1);
    assert_eq!(stale.notice.as_deref(), Some("The catalog changed; showing page 1."));
    assert_eq!(stale.groups.len(), 30);

    let beta_key = source_b.public_key.clone();
    laravel::db::query!("UPDATE sources SET enabled = FALSE WHERE public_key = {beta_key}")
        .update()
        .await?;
    let disabled = catalog::visible_groups(CatalogQuery {
        source_key: Some(beta_key),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(disabled.total, 0);
    assert!(disabled.notice.as_deref().unwrap_or_default().contains("disabled"));
    let disabled_filter = disabled
        .source_filters
        .iter()
        .find(|source| source.label == "Beta source")
        .expect("disabled sources stay visible with a reason");
    assert!(!disabled_filter.enabled);
    assert_eq!(disabled_filter.reason_code.as_deref(), Some("source_disabled"));
    assert_eq!(disabled_filter.offer_count, 0);
    Ok(())
}

#[laravel::test]
async fn cached_index_rebuilds_once_per_catalog_revision(_app: Application) -> laravel::Result<()> {
    let generation = "generation-cache";
    let source = create_source("Cache source", generation).await;
    create_offer(
        &source,
        generation,
        "00000000000000000000000000000001",
        "First app",
        "org.example.first",
        &[],
        "0000000000000000000000000000000000000000000000000000000000000001",
    )
    .await;
    let state = SearchIndexState::default();
    let first = catalog::visible_groups_with_state(
        CatalogQuery {
            q: Some("first".to_owned()),
            ..CatalogQuery::default()
        },
        &state,
    )
    .await?;
    assert_eq!(first.total, 1);

    create_offer(
        &source,
        generation,
        "00000000000000000000000000000002",
        "Second app",
        "org.example.second",
        &[],
        "0000000000000000000000000000000000000000000000000000000000000002",
    )
    .await;
    laravel::db::query!("UPDATE catalog_state SET revision = revision + 1 WHERE id = 1")
        .update()
        .await?;
    let second = catalog::visible_groups_with_state(
        CatalogQuery {
            q: Some("second".to_owned()),
            ..CatalogQuery::default()
        },
        &state,
    )
    .await?;
    assert_eq!(second.total, 1);
    assert_eq!(second.groups[0].name, "Second app");
    assert_ne!(second.catalog_revision, first.catalog_revision);
    Ok(())
}

#[laravel::test]
async fn search_route_accepts_lenient_filters_and_returns_page_props(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let generation = "generation-http";
    let source = create_source("HTTP source", generation).await;
    create_offer(
        &source,
        generation,
        "00000000000000000000000000000003",
        "Clock",
        "org.example.clock",
        &[],
        "0000000000000000000000000000000000000000000000000000000000000003",
    )
    .await;
    app.get("/?q=clcok&page=bad&show_sources=1")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalog/Index")
        .equals("filters.q", "clcok")
        .equals("page", 1)
        .equals("groups.0.name", "Clock")
        .has("sourceFilters");
    app.get("/?source_key=missing")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Catalog/Index")
        .equals("total", 0)
        .has("notice");
    Ok(())
}

#[derive(Debug, Clone)]
struct SeedOffer {
    source_id: i64,
    generation: String,
    offer_key: String,
    app_key: String,
    provider: String,
    profile: String,
    native_id: String,
    version: String,
    arch: String,
    channel: String,
    display_name: String,
    summary: Option<String>,
    group_name: Option<String>,
    group_summary: Option<String>,
    canonical_id: Option<String>,
    edition: Option<String>,
    release_line: Option<String>,
    auto_allowed: bool,
    group_registry_version: i64,
    aliases_json: String,
    artifact_pin: String,
    download_bytes: Option<i64>,
    metadata_json: String,
    created_at: String,
}

impl SeedOffer {
    fn new(source_id: i64, generation: &str, app_key: String, name: String, index: u32) -> Self {
        Self {
            source_id,
            generation: generation.to_owned(),
            offer_key: sha256_hex(format!("fixture-offer:{index}:{source_id}")),
            app_key,
            provider: "portable".to_owned(),
            profile: "portable".to_owned(),
            native_id: format!("org.example.fixture{index}"),
            version: "1.0.0".to_owned(),
            arch: "x86_64".to_owned(),
            channel: "stable".to_owned(),
            display_name: name,
            summary: None,
            group_name: None,
            group_summary: None,
            canonical_id: None,
            edition: None,
            release_line: None,
            auto_allowed: false,
            group_registry_version: 1,
            aliases_json: "[]".to_owned(),
            artifact_pin: sha256_hex(format!("fixture-artifact:{index}:{source_id}")),
            download_bytes: Some(1024),
            metadata_json: "{}".to_owned(),
            created_at: laravel::now().to_string(),
        }
    }
}

#[laravel::test]
#[ignore = "budget: seeds a reproducible 100,000-offer, 50,000-group F06 catalog"]
async fn search_budget_100k(_app: Application) -> laravel::Result<()> {
    let generation_a = "budget-generation-a";
    let generation_b = "budget-generation-b";
    let source_a = create_source("Budget source A", generation_a).await;
    let source_b = create_source("Budget source B", generation_b).await;
    const GROUPS: u32 = 50_000;
    let named = [
        "Clock",
        "Clockwork",
        "Alarm Clock",
        "Cloud",
        "Clocks",
        "GIMP",
        "Map",
        "C++",
        "C",
        "C++ Tools",
        "Café",
        "Cafe",
        "Qt Paint",
        "Paint",
        "音乐播放器",
        "Приложение Часы",
    ];
    laravel::db::transaction(async |tx| {
        let mut batch = Vec::new();
        for index in 0..GROUPS {
            let name = if (index as usize) < named.len() {
                named[index as usize].to_owned()
            } else if index % 100 == 0 {
                format!("Приложение {index:05}")
            } else if index % 100 == 1 {
                format!("音乐应用 {index:05}")
            } else {
                format!("Catalog Application {index:05}")
            };
            let (source, generation) = if index < GROUPS / 2 {
                (&source_a, generation_a)
            } else {
                (&source_b, generation_b)
            };
            let native_id = format!("org.example.fixture{index}");
            let identity = catalog_identity::classify(
                &source.endpoint_key,
                &source.public_key,
                "portable",
                "portable",
                &native_id,
                "x86_64",
                "stable",
                &name,
                None,
            );
            let app_key = identity.app_key;
            for slot in 0..2_u32 {
                let mut seed = SeedOffer::new(
                    source.id as i64,
                    generation,
                    app_key.clone(),
                    name.clone(),
                    index * 2 + slot,
                );
                seed.native_id = native_id.clone();
                seed.version = format!("{}.0", slot + 1);
                seed.app_key = app_key.clone();
                batch.push(seed);
            }
            if batch.len() >= 200 {
                bulk_insert(tx, &batch).await?;
                batch.clear();
            }
        }
        if !batch.is_empty() {
            bulk_insert(tx, &batch).await?;
        }
        Ok(())
    })
    .await?;
    laravel::db::query!("UPDATE catalog_state SET revision = revision + 1 WHERE id = 1")
        .update()
        .await?;

    let state = SearchIndexState::default();
    let started = Instant::now();
    let first = catalog::visible_groups_with_state(
        CatalogQuery {
            q: Some("Clock".to_owned()),
            ..CatalogQuery::default()
        },
        &state,
    )
    .await?;
    let cold_build_ms = started.elapsed().as_millis();
    assert!(first.total >= 1);
    assert_eq!(first.groups[0].name, "Clock");
    let empty = catalog::visible_groups_with_state(
        CatalogQuery {
            page: Some(1000),
            ..CatalogQuery::default()
        },
        &state,
    )
    .await?;
    assert_eq!(empty.total, GROUPS as u64);
    let first_page_groups = first.groups.len();

    let query_count: u32 = std::env::var("AIO_SEARCH_BENCH_QUERIES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(500);
    let mut queries = Vec::with_capacity(query_count as usize);
    for index in 0..query_count {
        let query = match index % 25 {
            0 => "Clock".to_owned(),
            1 => "clcok".to_owned(),
            2 => "gmp".to_owned(),
            3 => "c++".to_owned(),
            4 => "Cafe\u{301}".to_owned(),
            5 => "paint qt".to_owned(),
            6 => "clok".to_owned(),
            7 => "Clockwork".to_owned(),
            8 => "Приложение".to_owned(),
            9 => "музыка".to_owned(),
            10 => "音乐".to_owned(),
            11 => "Catalog Application 123".to_owned(),
            12 => "Catalog Aplication 456".to_owned(),
            13 => "Catalog".to_owned(),
            14 => "Application 499".to_owned(),
            15 => "Aplication".to_owned(),
            16 => "Alarm".to_owned(),
            17 => "Clocks".to_owned(),
            18 => "GIMP".to_owned(),
            19 => "Qt".to_owned(),
            20 => "Café".to_owned(),
            21 => "Приложение 020".to_owned(),
            22 => "音乐应用 001".to_owned(),
            23 => "Catalog Application 009".to_owned(),
            _ => "zzzz-no-match".to_owned(),
        };
        queries.push(query);
    }
    let mut timings_ms = Vec::with_capacity(queries.len());
    for query in &queries {
        let started = Instant::now();
        let page = catalog::visible_groups_with_state(
            CatalogQuery {
                q: Some(query.clone()),
                ..CatalogQuery::default()
            },
            &state,
        )
        .await?;
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        timings_ms.push(elapsed);
        let _ = page.total;
    }
    let mut sorted = timings_ms.clone();
    sorted.sort_by(f64::total_cmp);
    let rank = |percentile: f64| {
        let index = ((percentile * sorted.len() as f64).ceil() as usize).saturating_sub(1);
        sorted[index.min(sorted.len() - 1)]
    };
    let p50 = rank(0.50);
    let p95 = rank(0.95);
    println!(
        "SEARCH_BUDGET groups={GROUPS} offers={} queries={} cold_build_ms={cold_build_ms} p50_ms={p50:.2} p95_ms={p95:.2} first_page_groups={}",
        GROUPS * 2,
        queries.len(),
        first_page_groups
    );
    assert!(p95 <= 100.0, "backend search p95 exceeded 100 ms: {p95:.2}");
    assert!(
        queries
            .iter()
            .filter(|query| *query == "clcok" || *query == "Aplication")
            .count()
            >= 20
    );
    Ok(())
}

async fn bulk_insert(tx: &mut laravel::db::Transaction<'_>, rows: &[SeedOffer]) -> laravel::Result<()> {
    let prepared: Vec<SeedOffer> = rows.to_vec();
    laravel::db::query!(
        tx,
        "INSERT INTO offers (source_id, generation, offer_key, app_key, provider, profile, native_id, version, arch, channel, display_name, summary, group_name, group_summary, canonical_id, edition, release_line, auto_allowed, group_registry_version, aliases_json, artifact_pin, download_bytes, metadata_json, created_at) VALUES {...prepared(source_id, generation, offer_key, app_key, provider, profile, native_id, version, arch, channel, display_name, summary, group_name, group_summary, canonical_id, edition, release_line, auto_allowed, group_registry_version, aliases_json, artifact_pin, download_bytes, metadata_json, created_at)}"
    )
    .insert()
    .await?;
    Ok(())
}
