use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("installations", |table| {
            table.text("update_binding_json").nullable();
        })
        .await?;

    tx.schema()
        .create("installation_updates", |table| {
            table.id();
            table.string("installation_key").unique();
            table.integer("receipt_generation").default(0);
            table.string("receipt_digest").nullable();
            table.string("stream_digest").nullable();
            table.timestamp("checked_at").nullable();
            table.timestamp("verified_at").nullable();
            table.timestamp("valid_until").nullable();
            table.string("status").default("not_checked");
            table.string("reason_code").nullable();
            table.string("last_error_code").nullable();
            table.string("source_key").nullable();
            table.integer("source_revision").nullable();
            table.string("generation").nullable();
            table.string("offer_key").nullable();
            table.string("candidate_version").nullable();
            table.string("artifact_pin").nullable();
            table.string("decision_digest").nullable();
            table.timestamps();

            table.index(["status"]);
            table.index(["source_key"]);
        })
        .await?;

    tx.query("CREATE INDEX offers_source_generation_native_index ON offers (source_id, generation, native_id)")
        .statement()
        .await?;

    Ok(())
}
