use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use laravel_rust_tauri::Tauri;
use serde::Serialize;

use crate::http::middleware::desktop::manager_mode;
use crate::services::operations::{OperationsState, visible_counts};
use crate::services::packages::appimage::{FUSE_DEVICE, fuse_available};

pub struct HandleInertiaRequests;

/// Runtime state shared with every Inertia page.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagerProps {
    pub mode: &'static str,
    pub readiness: &'static str,
    pub capabilities: Vec<serde_json::Value>,
    pub active_count: u64,
    pub attention_count: u64,
    pub connection: &'static str,
}

impl HandleInertiaRequests {
    async fn manager(&self) -> ManagerProps {
        let tauri = laravel::resolve::<Tauri>().await.ok();
        let mode = tauri.as_ref().map_or("preview", |handle| manager_mode(handle).as_str());
        let readiness = laravel::resolve::<OperationsState>()
            .await
            .map_or("ready", |state| state.readiness());
        let (active_count, attention_count) = visible_counts().await.unwrap_or((0, 0));
        let fuse = fuse_available(std::path::Path::new(FUSE_DEVICE));
        let connection = laravel::resolve::<crate::services::selection::SelectionState>()
            .await
            .map_or("unknown", |state| state.policy().connection.as_str());

        ManagerProps {
            mode,
            readiness,
            capabilities: vec![serde_json::json!({
                "provider": "appimage",
                "profile": "portable",
                "available": fuse,
                "reasonCode": if fuse { None } else { Some("missing_runtime") },
            })],
            active_count,
            attention_count,
            connection,
        }
    }
}

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        Ok(props! {
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
            manager => self.manager().await,
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
