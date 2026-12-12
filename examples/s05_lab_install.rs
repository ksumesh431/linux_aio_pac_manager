//! Lab helper: install one real AppImage into a persistent XDG root.
//!
//! ```sh
//! AIO_S05_LAB_ROOT=/tmp/aio-s05/lab \
//! AIO_S05_LAB_APPIMAGE=/tmp/aio-s05/ClockProbe-1.2.3.AppImage \
//! cargo run --example s05_lab_install
//! ```
//!
//! This is a provider/lab aid, not part of the shipped application.

use std::path::PathBuf;

use app::services::installations::{self, AppImageProvider};
use app::services::intake::{IntakeRegistry, accept_paths};
use app::services::library::generate_key;
use app::services::operations::{self, Intent, KIND_INSTALL};

fn main() {
    let root = PathBuf::from(std::env::var("AIO_S05_LAB_ROOT").expect("AIO_S05_LAB_ROOT"));
    let source = PathBuf::from(std::env::var("AIO_S05_LAB_APPIMAGE").expect("AIO_S05_LAB_APPIMAGE"));
    let data = root.join("data/com.kp.aiopacmanager");
    let applications = root.join("data/applications");
    std::fs::create_dir_all(&data).unwrap();

    let application = app::configure().create();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let key = runtime
        .block_on(application.scope(async || {
            let registry = IntakeRegistry::default();
            let batch = accept_paths(&registry, &data, vec![source.clone()])
                .await
                .map_err(|error| laravel::Error::msg(error.to_string()))?;
            let item = batch.items.into_iter().next().expect("one item");
            if !item.provider_available {
                return Err(laravel::Error::msg(format!(
                    "preview rejected the image: {:?} {}",
                    item.reason_code, item.message
                )));
            }
            let provider = AppImageProvider::new(&data, &applications);
            let provider_name = match item.family {
                "appimage" => "appimage",
                "tar" => "tar",
                other => return Err(laravel::Error::msg(format!("unsupported lab family {other}"))),
            };
            let intent = Intent {
                marker: "install".to_owned(),
                provider: Some(provider_name.to_owned()),
                intake_key: Some(item.intake_key),
                source_name: Some(item.safe_name),
                source_sha256: Some(item.sha256),
                installation_key: Some(generate_key()),
                ..Intent::default()
            };
            let operation = operations::submit(&generate_key(), KIND_INSTALL, "Clock Probe", intent).await?;
            operations::run_until_idle(&provider, 8).await?;
            let reviewed = load(&operation.public_key).await?;
            let digest = reviewed
                .plan_digest
                .clone()
                .ok_or_else(|| laravel::Error::msg("the plan was not built"))?;
            operations::confirm(&reviewed.public_key, reviewed.revision, &digest, &[]).await?;
            operations::run_until_idle(&provider, 8).await?;
            let finished = load(&reviewed.public_key).await?;
            if finished.state != operations::STATE_SUCCEEDED {
                return Err(laravel::Error::msg(format!(
                    "install failed: {:?} {:?}",
                    finished.error_code, finished.error_detail_json
                )));
            }
            let installation = app::models::Installation::query()
                .first()
                .await?
                .ok_or_else(|| laravel::Error::msg("the installation row is missing"))?;
            Ok::<_, laravel::Error>(installation.public_key)
        }))
        .unwrap();

    println!(
        "installed {key} under {}",
        installations::paths_for(&data).app_dir(&key).display()
    );
    println!("applications: {}", applications.display());
}

async fn load(public_key: &str) -> laravel::Result<app::models::Operation> {
    app::models::Operation::query()
        .filter(app::models::Operation::public_key.eq(public_key))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("the operation is missing"))
}
