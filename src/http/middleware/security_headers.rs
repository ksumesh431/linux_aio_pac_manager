use laravel::http::{Next, Request, Response, middleware};

/// Content policy for release pages served from the loopback origin.
///
/// Debug builds skip it because the Vite development client relies on inline bootstrap
/// code and a separate HMR connection. Production pages load only same-origin assets and
/// use no inline scripts.
pub const PRODUCTION_CSP: &str = concat!(
    "default-src 'self'; ",
    "base-uri 'self'; ",
    "object-src 'none'; ",
    "frame-ancestors 'none'; ",
    "form-action 'self'; ",
    "img-src 'self' data:; ",
    "font-src 'self'; ",
    "style-src 'self' 'unsafe-inline'; ",
    "script-src 'self'; ",
    "connect-src 'self'"
);

#[must_use]
pub const fn policy(debug: bool) -> Option<&'static str> {
    if debug { None } else { Some(PRODUCTION_CSP) }
}

#[middleware]
pub async fn content_security_policy(request: Request, next: Next) -> Response {
    let response = next.run(request).await;

    match policy(laravel::config().app.debug) {
        Some(value) => response.with_header("content-security-policy", value),
        None => response,
    }
}
