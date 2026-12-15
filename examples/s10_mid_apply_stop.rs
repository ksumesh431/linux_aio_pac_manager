//! Lab helper for the S10 mid-apply kill/reconcile test.
//!
//! Phases:
//! - `apply`: submit, review and start one Flatpak install, then keep applying.
//! - `recover`: run startup recovery, reconcile if needed, print the final state.
//!
//! The parent process kills `apply` while the operation is `applying`, then runs
//! `recover` twice against the same database and Flatpak user installation.

use std::path::PathBuf;

use app::models::Operation;
use app::services::installations::{self, AppImageProvider};
use app::services::library::generate_key;
use app::services::operations::{self, Intent, KIND_INSTALL};

async fn load(key: &str) -> laravel::Result<Operation> {
    Operation::query()
        .filter(Operation::public_key.eq(key))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("operation missing"))
}

fn value(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_owned())
}

fn main() {
    let phase = value("AIO_S10_PHASE", "apply");
    if phase == "migrate" {
        let _ = app::testing::configure().create();
        println!("MIGRATED");
        return;
    }
    let operation_file = PathBuf::from(value("AIO_S10_OPERATION_FILE", "/tmp/aio-s10-operation"));
    let application = app::configure().create();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime
        .block_on(application.scope(async || {
            let data_dir =
                app::services::library::desktop_data_dir().map_err(|error| laravel::Error::msg(error.to_string()))?;
            let applications =
                installations::applications_dir().map_err(|error| laravel::Error::msg(error.to_string()))?;
            let provider = AppImageProvider::new(&data_dir, applications);
            let key = if phase == "apply" {
                let intent = Intent {
                    marker: "mid-apply".to_owned(),
                    mode: Some("remote".to_owned()),
                    flatpak_remote: Some(value("AIO_S10_REMOTE", "slowfixture")),
                    flatpak_ref: Some(value("AIO_S10_REF", "app/org.example.Clock/x86_64/master")),
                    installation_key: Some(generate_key()),
                    ..Intent::default()
                };
                let operation = operations::submit(&generate_key(), KIND_INSTALL, "Clock slow", intent).await?;
                std::fs::write(&operation_file, &operation.public_key)
                    .map_err(|error| laravel::Error::msg(error.to_string()))?;
                operations::run_until_idle(&provider, 16).await?;
                let reviewed = load(&operation.public_key).await?;
                let digest = reviewed
                    .plan_digest
                    .clone()
                    .ok_or_else(|| laravel::Error::msg("plan digest missing"))?;
                operations::confirm(&reviewed.public_key, reviewed.revision, &digest, &[]).await?;
                operations::run_until_idle(&provider, 16).await?;
                reviewed.public_key
            } else {
                std::fs::read_to_string(&operation_file)
                    .map_err(|error| laravel::Error::msg(error.to_string()))?
                    .trim()
                    .to_owned()
            };

            operations::recover_pending(Some(&data_dir)).await?;
            operations::run_until_idle(&provider, 16).await?;
            let mut operation = load(&key).await?;
            for _ in 0..3 {
                if operation.state != operations::STATE_NEEDS_REPAIR {
                    break;
                }
                operations::reconcile(&operation.public_key, operation.revision).await?;
                operations::run_until_idle(&provider, 16).await?;
                operation = load(&key).await?;
            }
            println!(
                "STATE={} ERROR={:?} DETAIL={:?}",
                operation.state, operation.error_code, operation.error_detail_json
            );
            Ok::<(), laravel::Error>(())
        }))
        .unwrap();
}
