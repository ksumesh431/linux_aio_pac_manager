use laravel::container::Inject;
use laravel::http::{Next, Request, Response, middleware};
use laravel_rust_tauri::Tauri;

/// Where the current page is being rendered: the native desktop app or the browser preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagerMode {
    Desktop,
    Preview,
}

impl ManagerMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Preview => "preview",
        }
    }
}

#[must_use]
pub fn manager_mode(tauri: &Tauri) -> ManagerMode {
    if tauri.is_desktop() {
        ManagerMode::Desktop
    } else {
        ManagerMode::Preview
    }
}

/// Reject management requests that did not come through the native desktop runtime.
///
/// Attach this to every route that reads or changes the local library. A test that wants
/// desktop behavior must inject a `TauriFake` explicitly.
#[middleware]
pub async fn desktop_only(tauri: Inject<Tauri>, request: Request, next: Next) -> laravel::Result<Response> {
    if !tauri.is_desktop() {
        laravel::abort!(404);
    }

    Ok(next.run(request).await)
}
