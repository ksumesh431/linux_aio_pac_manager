use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("sources", |table| {
            table.id();
            table.string("public_key").unique();
            table.string("kind");
            table.string("profile");
            table.string("label");
            table.string("endpoint_key");
            table.text("config_json");
            table.integer("revision").default(1);
            table.boolean("enabled").default(false);
            table.timestamp("retired_at").nullable();
            table.string("trust");
            table.text("verification_json");
            table.boolean("managed").default(true);
            table.string("preset_id").nullable();
            table.integer("preset_sequence").nullable();
            table.boolean("locally_edited").default(false);
            table.string("active_generation").nullable();
            table.timestamp("last_attempt_at").nullable();
            table.timestamp("last_success_at").nullable();
            table.string("last_error_code").nullable();
            table.string("etag").nullable();
            table.timestamps();

            table.index(["profile", "enabled", "retired_at"]);
        })
        .await?;

    tx.query(
        "CREATE UNIQUE INDEX sources_active_endpoint \
         ON sources (endpoint_key) WHERE retired_at IS NULL",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE UNIQUE INDEX sources_active_preset \
         ON sources (preset_id) WHERE retired_at IS NULL AND preset_id IS NOT NULL",
    )
    .statement()
    .await?;

    Ok(())
}
