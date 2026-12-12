use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("operations", |table| {
            table.id();
            table.string("public_key").unique();
            table.string("request_key").unique();
            table.string("request_digest");
            table.string("kind");
            table.string("state");
            table.integer("revision").default(1);
            table.string("phase").nullable();
            table.boolean("cancel_requested").default(false);
            table.string("installation_key").nullable();
            table.string("source_key").nullable();
            table.string("display_label");
            table.text("intent_json");
            table.text("plan_json").nullable();
            table.string("plan_digest").nullable();
            table.timestamp("expires_at").nullable();
            table.timestamp("confirmed_at").nullable();
            table.text("checkpoint_json").nullable();
            table.integer("progress_permille").nullable();
            table.string("error_code").nullable();
            table.text("error_detail_json").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();

            table.index(["state", "created_at"]);
            table.index(["installation_key"]);
            table.index(["updated_at"]);
        })
        .await?;

    tx.schema()
        .create("operation_events", |table| {
            table.id();
            table.foreign_id("operation_id").constrained().cascade_on_delete();
            table.integer("seq");
            table.string("event");
            table.string("state");
            table.string("phase").nullable();
            table.text("data_json").nullable();
            table.timestamp("recorded_at");

            table.unique(["operation_id", "seq"]);
            table.index(["operation_id"]);
        })
        .await
}
