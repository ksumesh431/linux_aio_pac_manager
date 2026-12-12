use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("catalog_state", |table| {
            table.id();
            table.integer("revision").default(1);
            table.timestamp("updated_at");
        })
        .await?;
    tx.query("INSERT INTO catalog_state (id, revision, updated_at) VALUES (1, 1, CURRENT_TIMESTAMP)")
        .statement()
        .await?;

    tx.schema()
        .create("offers", |table| {
            table.id();
            table.foreign_id("source_id").constrained().cascade_on_delete();
            table.string("generation");
            table.string("offer_key");
            table.string("app_key");
            table.string("provider");
            table.string("profile");
            table.string("native_id");
            table.string("version");
            table.string("arch");
            table.string("channel");
            table.string("display_name");
            table.text("summary").nullable();
            table.text("aliases_json");
            table.string("icon_digest").nullable();
            table.string("artifact_pin");
            table.big_integer("download_bytes").nullable();
            table.big_integer("installed_bytes").nullable();
            table.text("metadata_json");
            table.timestamp("created_at");

            table.unique(["source_id", "generation", "offer_key"]);
            table.index(["source_id", "generation", "app_key"]);
            table.index(["app_key", "offer_key"]);
            table.index(["offer_key", "generation"]);
        })
        .await?;

    Ok(())
}
