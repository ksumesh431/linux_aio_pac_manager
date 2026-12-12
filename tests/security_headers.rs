use app::http::middleware::policy;
use laravel::testing::prelude::*;

#[test]
fn the_release_policy_is_restrictive_and_debug_skips_it() {
    assert!(policy(true).is_none());

    let csp = policy(false).expect("release policy");
    assert!(csp.contains("default-src 'self'"));
    assert!(csp.contains("script-src 'self'"));
    assert!(csp.contains("object-src 'none'"));
    assert!(csp.contains("frame-ancestors 'none'"));
    assert!(!csp.contains("script-src 'self' 'unsafe-inline'"));
}

#[laravel::test]
async fn debug_pages_do_not_send_the_release_csp(app: Application) {
    app.get("/")
        .await
        .assert_ok()
        .assert_header_missing("content-security-policy");
}
