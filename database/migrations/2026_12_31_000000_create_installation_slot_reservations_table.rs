use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("installation_slot_reservations", |table| {
            table.id();
            table.string("ownership_key").unique();
            table.string("installation_key");
            table.string("operation_key");
            table.timestamps();

            table.index(["operation_key"]);
        })
        .await?;

    Ok(())
}
