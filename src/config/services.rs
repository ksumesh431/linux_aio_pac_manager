use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

/// Release-configured Popular directory publisher and trust roots.
#[derive(Debug, Clone, Section)]
pub struct Directory {
    #[env("AIO_DIRECTORY_URL")]
    pub url: Option<String>,
    #[env("AIO_DIRECTORY_KEY_ID")]
    pub key_id: Option<String>,
    #[env("AIO_DIRECTORY_PUBLIC_KEY")]
    pub public_key: Option<String>,
    #[env("AIO_DIRECTORY_NEXT_KEY_ID")]
    pub next_key_id: Option<String>,
    #[env("AIO_DIRECTORY_NEXT_PUBLIC_KEY")]
    pub next_public_key: Option<String>,
    #[env("AIO_DIRECTORY_REVOKED_KEY_IDS", separator = ",")]
    pub revoked_key_ids: Vec<String>,
}
