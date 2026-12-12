pub mod desktop;
mod handle_inertia_requests;
mod security_headers;

pub use handle_inertia_requests::{HandleInertiaRequests, ManagerProps};
pub use security_headers::{PRODUCTION_CSP, content_security_policy, policy};
