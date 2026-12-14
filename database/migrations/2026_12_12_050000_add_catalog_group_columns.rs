use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("offers", |table| {
            table.string("group_name").nullable();
            table.text("group_summary").nullable();
            table.string("canonical_id").nullable();
            table.string("edition").nullable();
            table.string("release_line").nullable();
            table.boolean("auto_allowed").default(false);
            table.integer("group_registry_version").default(0);
        })
        .await?;

    tx.schema()
        .alter("catalog_state", |table| {
            table.integer("identity_version").default(0);
        })
        .await?;

    Ok(())
}
