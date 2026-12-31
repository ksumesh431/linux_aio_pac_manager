#![cfg(feature = "flatpak")]
//! One real app from Flathub. Needs the network and Flatpak folders of its own:
//!
//!   AIO_FLATHUB_REF    an app that is not installed yet, app/ID/x86_64/stable
//!   XDG_DATA_HOME      with a user remote named `flathub`

use app::models::{Installation, InstallationUpdate, Operation};
use app::services::installations::AppImageProvider;
use app::services::library::generate_key;
use app::services::operations::{
    self, Intent, KIND_CHECK, KIND_INSTALL, KIND_REMOVE, KIND_UPDATE, KIND_UPDATE_CHECK, Plan,
};
use app::services::packages::flatpak;
use app::services::updates::UpdateTarget;
use laravel::testing::prelude::*;
use std::process::Command;
use tempfile::tempdir;

async fn app_row() -> Installation {
    Installation::query().first().await.unwrap().unwrap()
}

async fn done(provider: &AppImageProvider, kind: &str, intent: Intent) -> Operation {
    let load = async |key: &str| {
        Operation::query()
            .filter(Operation::public_key.eq(key))
            .first()
            .await
            .unwrap()
            .unwrap()
    };
    let started = std::time::Instant::now();
    let operation = operations::submit(&generate_key(), kind, "App", intent).await.unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    let planned = load(&operation.public_key).await;
    assert_eq!(planned.state, "awaiting_review", "{kind}: {:?}", planned.error_code);
    let plan: Plan = serde_json::from_str(planned.plan_json.as_deref().unwrap()).unwrap();
    if let Some(update) = &plan.update {
        eprintln!("review: {:#?} {:#?}", update.details, update.warnings);
    }
    let digest = planned.plan_digest.clone().unwrap();
    operations::confirm(
        &planned.public_key,
        planned.revision,
        &digest,
        &plan.required_acknowledgements,
    )
    .await
    .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    let ended = load(&operation.public_key).await;
    assert_eq!(
        ended.state, "succeeded",
        "{kind}: {:?} {:?}",
        ended.error_code, ended.error_detail_json
    );
    eprintln!("{kind}: {:.1?}", started.elapsed());
    ended
}

fn change(mode: &str, app: Installation) -> Intent {
    Intent {
        marker: mode.to_owned(),
        installation_key: Some(app.public_key),
        expected_revision: Some(app.revision),
        mode: Some(mode.to_owned()),
        ..Intent::default()
    }
}

fn output(args: &[&str]) -> String {
    let output = Command::new("flatpak").args(args).output().unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[ignore = "needs the network and a user remote named flathub"]
#[laravel::test]
async fn a_real_flathub_app_updates_after_an_outside_change(_app: Application) -> laravel::Result<()> {
    let reference = std::env::var("AIO_FLATHUB_REF").expect("AIO_FLATHUB_REF");
    let temp = tempdir().unwrap();
    let provider = AppImageProvider::new(temp.path().join("data"), temp.path().join("applications"));
    let install = Intent {
        marker: "flatpak".to_owned(),
        mode: Some("remote".to_owned()),
        flatpak_remote: Some("flathub".to_owned()),
        flatpak_ref: Some(reference.clone()),
        installation_key: Some(generate_key()),
        ..Intent::default()
    };
    done(&provider, KIND_INSTALL, install).await;
    let newest = flatpak::observe(&reference).unwrap().unwrap().commit;

    let log = output(&["--user", "remote-info", "--log", "flathub", &reference]);
    let older = log
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Commit: "))
        .find(|commit| *commit != newest)
        .expect("an older commit")
        .to_owned();
    let pin = format!("--commit={older}");
    output(&["--user", "update", "--noninteractive", &pin, &reference]);
    assert_eq!(flatpak::observe(&reference).unwrap().unwrap().commit, older);
    done(&provider, KIND_CHECK, change("check", app_row().await)).await;
    assert_eq!(app_row().await.version, older[..12]);

    let app = app_row().await;
    let check = Intent {
        marker: "update_check".to_owned(),
        update_targets: vec![UpdateTarget {
            installation_key: app.public_key.clone(),
            revision: app.revision,
        }],
        ..Intent::default()
    };
    done(&provider, KIND_UPDATE_CHECK, check).await;
    let found = InstallationUpdate::query().first().await?.unwrap();
    assert_eq!(
        found.status, "available",
        "{:?} {:?}",
        found.reason_code, found.last_error_code
    );
    let others = |reference: &str| {
        flatpak::installed_refs()
            .unwrap()
            .into_iter()
            .filter(|found| found.reference != reference && !found.reference.contains(".Locale/"))
            .map(|found| (found.reference, found.commit))
            .collect::<Vec<_>>()
    };
    let before = others(&reference);
    let mut update = change("update", app);
    update.mode = None;
    update.candidate_digest = found.decision_digest;
    done(&provider, KIND_UPDATE, update).await;
    assert_eq!(flatpak::observe(&reference).unwrap().unwrap().commit, newest);
    assert_eq!(app_row().await.version, newest[..12]);
    assert_eq!(others(&reference), before, "runtimes and other apps stay as they were");
    done(&provider, KIND_REMOVE, change("remove", app_row().await)).await;
    assert!(flatpak::observe(&reference).unwrap().is_none());
    Ok(())
}
