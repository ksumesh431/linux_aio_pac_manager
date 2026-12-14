use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("directory_state", |table| {
            table.id();
            table.integer("highest_sequence").default(0);
            table.string("payload_digest").nullable();
            table.text("verified_envelope").nullable();
            table.string("key_id").nullable();
            table.timestamp("issued_at").nullable();
            table.timestamp("expires_at").nullable();
            table.timestamp("checked_at").nullable();
            table.string("etag").nullable();
            table.string("last_error_code").nullable();
        })
        .await?;
    tx.query(
        "INSERT INTO directory_state (id, highest_sequence) VALUES (1, 0)",
    )
    .statement()
    .await?;

    tx.schema()
        .alter("sources", |table| {
            table.string("preset_digest").nullable();
        })
        .await?;

    Ok(())
}
