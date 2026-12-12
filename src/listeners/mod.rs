use laravel::container::Inject;
use laravel::event::{Event, listener};
use laravel_rust_tauri::events::AppExiting;

use crate::services::operations::OperationsState;

#[listener]
pub async fn stop_operations(_event: Event<AppExiting>, state: Inject<OperationsState>) {
    state.stop();
}
