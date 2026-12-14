use app::models::{Installation, Offer, Source};
use app::services::catalog::{self, CatalogQuery};
use app::services::catalog_identity::{self, REGISTRY_VERSION};
use laravel::testing::prelude::*;

const DEBIAN: &str = "2d6f19b389eb989f13ac46fe9e1f6116652f3d32aa350dcf56b49e4cc8280ea6";
const UBUNTU: &str = "43403883f110a45a3e34bf2e4e19d52ddb9aa4c23f39ccb8e5ed157515493863";
const DEBIAN_OFFICIAL: &str = "c6dc152a2d6a23bd0eb2b26d8e96a9c9c337331340510de37dc2cdf97e217842";
const UBUNTU_OFFICIAL: &str = "e18530bc62d361b106ca9af4d99a3be5a9a63bf48c543c68e51d3032acd4a5d5";

async fn source(endpoint_key: &str, profile: &str, generation: &str) -> Source {
    Source::factory()
        .state({
            let endpoint_key = endpoint_key.to_owned();
            let profile = profile.to_owned();
            let generation = generation.to_owned();
            move |source, _| {
                source
                    .endpoint_key(endpoint_key.clone())
                    .profile(profile.clone())
                    .kind("apt".to_owned())
                    .active_generation(Some(generation.clone()))
                    .enabled(true)
            }
        })
        .create()
        .await
        .unwrap()
}

async fn offer(source: &Source, generation: &str, native_id: &str, channel: &str, arch: &str, version: &str) -> Offer {
    Offer::factory()
        .state({
            let source_id = source.id;
            let profile = source.profile.clone();
            let generation = generation.to_owned();
            let native_id = native_id.to_owned();
            let channel = channel.to_owned();
            let arch = arch.to_owned();
            let version = version.to_owned();
            move |offer, _| {
                offer
                    .source_id(source_id)
                    .generation(generation.clone())
                    .provider("apt".to_owned())
                    .profile(profile.clone())
                    .native_id(native_id.clone())
                    .channel(channel.clone())
                    .arch(arch.clone())
                    .version(version.clone())
                    .display_name(native_id.clone())
            }
        })
        .create()
        .await
        .unwrap()
}

fn query(show_sources: bool) -> CatalogQuery {
    CatalogQuery {
        show_sources: Some(show_sources),
        ..CatalogQuery::default()
    }
}

#[laravel::test]
async fn reviewed_fixture_and_real_pairs_share_a_group_key(_app: Application) {
    let debian = catalog_identity::classify(
        DEBIAN,
        "debian-source",
        "apt",
        "debian",
        "desk-clock",
        "amd64",
        "trixie",
        "desk-clock",
        None,
    );
    let ubuntu = catalog_identity::classify(
        UBUNTU,
        "ubuntu-source",
        "apt",
        "ubuntu",
        "desk-clock",
        "amd64",
        "noble",
        "desk-clock",
        None,
    );
    assert_eq!(debian.canonical_id.as_deref(), Some("org.example.desk-clock"));
    assert_eq!(debian.app_key, ubuntu.app_key);
    assert!(debian.auto_allowed);

    let real_debian = catalog_identity::classify(
        DEBIAN_OFFICIAL,
        "official-debian",
        "apt",
        "debian",
        "gedit",
        "amd64",
        "trixie",
        "gedit",
        None,
    );
    let real_ubuntu = catalog_identity::classify(
        UBUNTU_OFFICIAL,
        "official-ubuntu",
        "apt",
        "ubuntu",
        "gedit",
        "amd64",
        "noble",
        "gedit",
        None,
    );
    assert_eq!(real_debian.canonical_id.as_deref(), Some("org.gnome.gedit"));
    assert_eq!(real_debian.app_key, real_ubuntu.app_key);

    let custom = catalog_identity::classify(
        "custom-endpoint",
        "custom-source",
        "apt",
        "debian",
        "desk-clock",
        "amd64",
        "trixie",
        "Desk Clock",
        None,
    );
    assert_ne!(custom.app_key, debian.app_key);
    assert!(custom.canonical_id.is_none());
    assert!(!custom.auto_allowed);
}

#[laravel::test]
async fn proven_pairs_group_before_pagination_and_unproven_names_do_not(_app: Application) -> laravel::Result<()> {
    let debian_gen = "debian-generation";
    let ubuntu_gen = "ubuntu-generation";
    let custom_gen = "custom-generation";
    let debian = source(DEBIAN, "debian", debian_gen).await;
    let ubuntu = source(UBUNTU, "ubuntu", ubuntu_gen).await;
    let custom = source("custom-endpoint", "debian", custom_gen).await;
    offer(&debian, debian_gen, "desk-clock", "trixie", "amd64", "1:1.2.3-1").await;
    offer(&ubuntu, ubuntu_gen, "desk-clock", "noble", "amd64", "2:2.4.0-1ubuntu1").await;
    offer(&custom, custom_gen, "desk-clock", "trixie", "amd64", "9.9-1").await;

    let page = catalog::visible_groups(query(true)).await?;
    assert_eq!(page.total, 2);
    assert_eq!(page.groups.len(), 2);
    let grouped = page
        .groups
        .iter()
        .find(|group| group.source_count == 2)
        .expect("the reviewed pair is one group");
    assert_eq!(grouped.name, "Desk Clock");
    assert_eq!(grouped.offer_count, 2);
    assert_eq!(grouped.offers.as_ref().map(Vec::len), Some(2));
    let custom_group = page
        .groups
        .iter()
        .find(|group| group.source_count == 1)
        .expect("the unproven source stays separate");
    assert_ne!(custom_group.app_key, grouped.app_key);
    assert_eq!(custom_group.offers.as_ref().map(Vec::len), Some(1));
    assert_eq!(page.source_filters.len(), 3);
    Ok(())
}

#[laravel::test]
async fn beta_channel_and_foreign_arch_do_not_join_the_stable_group(_app: Application) -> laravel::Result<()> {
    let generation = "debian-generation";
    let source = source(DEBIAN, "debian", generation).await;
    offer(&source, generation, "desk-clock", "trixie", "amd64", "1:1.2.3-1").await;
    offer(&source, generation, "desk-clock", "beta", "amd64", "1:1.2.4-1").await;
    offer(&source, generation, "desk-clock", "trixie", "arm64", "1:1.2.3-1").await;

    let page = catalog::visible_groups(query(true)).await?;
    assert_eq!(page.total, 3);
    assert_eq!(page.groups.iter().filter(|group| group.source_count == 1).count(), 3);
    Ok(())
}

#[laravel::test]
async fn registry_rebuild_is_versioned_and_idempotent(_app: Application) -> laravel::Result<()> {
    let generation = "debian-generation";
    let source = source(DEBIAN, "debian", generation).await;
    let offer = offer(&source, generation, "desk-clock", "trixie", "amd64", "1:1.2.3-1").await;
    assert_eq!(offer.group_registry_version, 0);

    let first = catalog::visible_groups(query(false)).await?;
    let revision = first.catalog_revision;
    assert!(first.groups[0].can_auto_install);
    let updated = Offer::query().first().await?.unwrap();
    assert_eq!(updated.group_registry_version, REGISTRY_VERSION);
    assert_eq!(updated.group_name.as_deref(), Some("Desk Clock"));
    assert_eq!(updated.canonical_id.as_deref(), Some("org.example.desk-clock"));

    let second = catalog::visible_groups(query(false)).await?;
    assert_eq!(second.catalog_revision, revision);
    Ok(())
}

#[laravel::test]
async fn installed_associations_survive_source_disable_and_retire(_app: Application) -> laravel::Result<()> {
    let debian_gen = "debian-generation";
    let ubuntu_gen = "ubuntu-generation";
    let debian = source(DEBIAN, "debian", debian_gen).await;
    let ubuntu = source(UBUNTU, "ubuntu", ubuntu_gen).await;
    offer(&debian, debian_gen, "desk-clock", "trixie", "amd64", "1:1.2.3-1").await;
    offer(&ubuntu, ubuntu_gen, "desk-clock", "noble", "amd64", "2:2.4.0-1ubuntu1").await;

    let page = catalog::visible_groups(query(true)).await?;
    let grouped = page.groups.iter().find(|group| group.source_count == 2).unwrap();
    let app_key = grouped.app_key.clone();
    Installation::factory()
        .state(move |installation, _| installation.app_key(app_key.clone()).version("1.0".to_owned()))
        .create()
        .await?;

    let ubuntu_key = ubuntu.public_key.clone();
    laravel::db::query!("UPDATE sources SET enabled = FALSE WHERE public_key = {ubuntu_key}")
        .update()
        .await?;
    let page = catalog::visible_groups(query(true)).await?;
    let grouped = page.groups.iter().find(|group| group.source_count == 1).unwrap();
    assert_eq!(grouped.installed.len(), 1);
    assert_eq!(grouped.installed[0].version, "1.0");

    let debian_key = debian.public_key.clone();
    laravel::db::query!(
        "UPDATE sources SET enabled = FALSE, retired_at = CURRENT_TIMESTAMP WHERE public_key = {debian_key}"
    )
    .update()
    .await?;
    let page = catalog::visible_groups(query(true)).await?;
    assert!(page.groups.is_empty());
    assert_eq!(Installation::query().count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn query_and_source_filters_keep_the_group_projection_stable(_app: Application) -> laravel::Result<()> {
    let debian_gen = "debian-generation";
    let ubuntu_gen = "ubuntu-generation";
    let debian = source(DEBIAN, "debian", debian_gen).await;
    let ubuntu = source(UBUNTU, "ubuntu", ubuntu_gen).await;
    offer(&debian, debian_gen, "desk-clock", "trixie", "amd64", "1:1.2.3-1").await;
    offer(&ubuntu, ubuntu_gen, "desk-clock", "noble", "amd64", "2:2.4.0-1ubuntu1").await;

    let filtered = catalog::visible_groups(CatalogQuery {
        q: Some("desk".to_owned()),
        source_key: Some(debian.public_key.clone()),
        show_sources: Some(true),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.groups[0].source_count, 1);
    assert_eq!(filtered.groups[0].offers.as_ref().map(Vec::len), Some(1));

    let collapsed = catalog::visible_groups(query(false)).await?;
    assert!(collapsed.groups[0].offers.is_none());
    assert_eq!(collapsed.groups[0].source_count, 2);

    let by_name = catalog::visible_groups(CatalogQuery {
        q: Some("Desk Clock".to_owned()),
        show_sources: Some(false),
        ..CatalogQuery::default()
    })
    .await?;
    assert_eq!(by_name.total, 1);
    Ok(())
}

#[laravel::test]
async fn an_exact_offer_from_a_disabled_source_never_switches_to_the_other_copy(
    _app: Application,
) -> laravel::Result<()> {
    let debian_gen = "debian-generation";
    let ubuntu_gen = "ubuntu-generation";
    let debian = source(DEBIAN, "debian", debian_gen).await;
    let ubuntu = source(UBUNTU, "ubuntu", ubuntu_gen).await;
    let old = offer(&debian, debian_gen, "desk-clock", "trixie", "amd64", "1:1.2.3-1").await;
    let other = offer(&ubuntu, ubuntu_gen, "desk-clock", "noble", "amd64", "2:2.4.0-1ubuntu1").await;
    catalog::visible_groups(query(true)).await?;

    let debian_key = debian.public_key.clone();
    laravel::db::query!("UPDATE sources SET enabled = FALSE WHERE public_key = {debian_key}")
        .update()
        .await?;

    assert!(catalog::visible_offer(&old.offer_key, &old.generation).await?.is_none());
    let still = catalog::visible_offer(&other.offer_key, &other.generation)
        .await?
        .expect("the other source remains available");
    assert_eq!(still.source_key, ubuntu.public_key);
    assert_ne!(still.offer_key, old.offer_key);
    Ok(())
}
