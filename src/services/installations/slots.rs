//! One app, one copy: which installation holds an ownership slot.
//!
//! The slot of an app without its own ID contains the file's digest, so an
//! update can move the app to another slot. That slot is reserved until the
//! update ends. Otherwise the same file could be installed as a second app
//! while an interrupted update still needs it.

use super::*;

/// The app that holds or has reserved this slot.
async fn holder(ownership: &str) -> Result<Option<Installation>, laravel::Error> {
    if let Some(installation) = Installation::query()
        .filter(Installation::ownership_key.eq(ownership))
        .filter(Installation::state.ne("removed"))
        .first()
        .await?
    {
        return Ok(Some(installation));
    }
    let reserved =
        db::query!("SELECT installation_key FROM installation_slot_reservations WHERE ownership_key = {ownership}")
            .select()
            .await?;
    match reserved.first() {
        Some(row) => load_installation(&row.try_get::<String>("installation_key")?).await,
        None => Ok(None),
    }
}

pub(super) async fn require_free_to_plan(ownership: &str) -> Result<(), PlanFailure> {
    match holder(ownership).await.map_err(database_failure)? {
        Some(existing) => Err(PlanFailure::new(
            "already_installed",
            format!("{} is already installed", existing.display_name),
        )),
        None => Ok(()),
    }
}

pub(super) async fn require_free(ownership: &str) -> Result<(), Failure> {
    match holder(ownership).await {
        Ok(None) => Ok(()),
        Ok(Some(_)) => Err(Failure::Known("already_installed".to_owned())),
        Err(error) => Err(Failure::Known(format!("database:{error}"))),
    }
}
