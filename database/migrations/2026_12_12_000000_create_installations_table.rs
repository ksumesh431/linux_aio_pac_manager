use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("installations", |table| {
            table.id();
            table.string("public_key").unique();
            table.string("ownership_key");
            table.string("app_key");
            table.string("provider");
            table.string("profile");
            table.string("native_id");
            table.string("version");
            table.string("arch");
            table.string("channel");
            table.string("display_name");
            table.string("state");
            table.integer("revision").default(1);
            table.string("source_key").nullable();
            table.integer("source_revision").nullable();
            table.text("origin_json");
            table.string("artifact_pin");
            table.string("created_by_operation_key").unique();
            table.text("locator_json").nullable();
            table.text("receipt_json").nullable();
            table.string("receipt_digest").nullable();
            table.timestamp("installed_at").nullable();
            table.timestamp("removed_at").nullable();
            table.timestamp("last_observed_at").nullable();
            table.string("problem_code").nullable();
            table.timestamps();

            table.index(["state", "display_name"]);
            table.index(["app_key", "state"]);
            table.index(["source_key", "state"]);
        })
        .await?;

    tx.query(
        "CREATE UNIQUE INDEX installations_active_ownership \
         ON installations (ownership_key) WHERE state <> 'removed'",
    )
    .statement()
    .await?;

    Ok(())
}
