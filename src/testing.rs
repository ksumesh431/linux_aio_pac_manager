use std::path::PathBuf;

use laravel::Application;
use laravel::foundation::ApplicationBuilder;

use crate::services::operations::{Failure, Observation, OperationProvider, Plan};

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}

/// Deterministic external effect for executor tests: one file per plan marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestProviderMode {
    Normal,
    KnownFailure,
    Ambiguous,
}

#[derive(Debug, Clone)]
pub struct TestProvider {
    pub root: PathBuf,
    pub mode: TestProviderMode,
}

impl TestProvider {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            mode: TestProviderMode::Normal,
        }
    }

    #[must_use]
    pub fn mode(mut self, mode: TestProviderMode) -> Self {
        self.mode = mode;
        self
    }

    fn marker(&self, plan: &Plan) -> PathBuf {
        self.root.join(&plan.marker)
    }
}

impl OperationProvider for TestProvider {
    async fn apply(&self, plan: &Plan) -> Result<Observation, Failure> {
        match self.mode {
            TestProviderMode::KnownFailure => Err(Failure::Known("test_failure".to_owned())),
            TestProviderMode::Ambiguous => {
                let _ = std::fs::write(self.marker(plan), b"ambiguous");
                Err(Failure::Unknown("test_ambiguous".to_owned()))
            }
            TestProviderMode::Normal => {
                if plan.kind == "remove" {
                    let _ = std::fs::remove_file(self.marker(plan));
                    Ok(Observation::Absent)
                } else {
                    std::fs::write(self.marker(plan), b"installed")
                        .map_err(|error| Failure::Known(error.to_string()))?;
                    Ok(Observation::Exact)
                }
            }
        }
    }

    async fn observe(&self, plan: &Plan) -> Observation {
        if self.marker(plan).is_file() {
            Observation::Exact
        } else {
            Observation::Absent
        }
    }
}
