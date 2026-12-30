use app::models::{Operation, OperationEvent};
use app::services::library::{generate_key, sha256_hex};
use app::services::operations::{self, Failure, Intent, Observation, OperationError, OperationProvider, Plan};
use app::testing::{TestProvider, TestProviderMode};
use laravel::testing::prelude::*;
use laravel_rust_tauri::testing::TauriFake;
use tempfile::tempdir;

fn intent(marker: &str) -> Intent {
    Intent {
        marker: marker.to_owned(),
        ..Intent::default()
    }
}

async fn find(key: &str) -> Operation {
    Operation::query()
        .filter(Operation::public_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

async fn review_operation(provider: &TestProvider, marker: &str) -> Operation {
    let operation = operations::submit(&generate_key(), "install", "Clock", intent(marker))
        .await
        .unwrap();
    operations::run_until_idle(provider, 8).await.unwrap();
    find(&operation.public_key).await
}

#[laravel::test]
async fn submitting_twice_with_the_same_intent_is_idempotent(_app: Application) -> laravel::Result<()> {
    let request = generate_key();
    let first = operations::submit(&request, "install", "Clock", intent("clock"))
        .await
        .unwrap();
    let second = operations::submit(&request, "install", "Clock", intent("clock"))
        .await
        .unwrap();
    assert_eq!(first.public_key, second.public_key);

    let conflict = operations::submit(&request, "install", "Clock", intent("other")).await;
    assert!(matches!(conflict, Err(OperationError::Conflict(_))));
    Ok(())
}

#[laravel::test]
async fn an_install_moves_from_review_to_verified_success(_app: Application) -> laravel::Result<()> {
    let root = tempdir().unwrap();
    let provider = TestProvider::new(root.path());
    let operation = review_operation(&provider, "clock").await;

    assert_eq!(operation.state, operations::STATE_AWAITING_REVIEW);
    let digest = operation.plan_digest.clone().expect("plan digest");
    let wrong = operations::confirm(&operation.public_key, operation.revision, &"0".repeat(64), &[]).await;
    assert!(matches!(wrong, Err(OperationError::Conflict(_))));

    let confirmed = operations::confirm(&operation.public_key, operation.revision, &digest, &[])
        .await
        .unwrap();
    assert_eq!(confirmed.state, operations::STATE_QUEUED_APPLY);
    operations::run_until_idle(&provider, 8).await.unwrap();

    let finished = find(&operation.public_key).await;
    assert_eq!(finished.state, operations::STATE_SUCCEEDED);
    assert!(root.path().join("clock").is_file());
    assert!(finished.finished_at.is_some());
    Ok(())
}

#[laravel::test]
async fn cancelling_before_apply_leaves_no_effect(_app: Application) -> laravel::Result<()> {
    let root = tempdir().unwrap();
    let provider = TestProvider::new(root.path());
    let operation = review_operation(&provider, "cancelled").await;

    let cancelled = operations::cancel(&operation.public_key, operation.revision, None)
        .await
        .unwrap();
    assert_eq!(cancelled.state, operations::STATE_CANCELLED);
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert!(!root.path().join("cancelled").exists());
    Ok(())
}

#[laravel::test]
async fn choices_are_selected_and_carried_into_the_plan(_app: Application) -> laravel::Result<()> {
    let root = tempdir().unwrap();
    let provider = TestProvider::new(root.path());
    let operation = operations::submit(
        &generate_key(),
        "install",
        "Choice",
        Intent {
            marker: "choice".to_owned(),
            choices: vec!["fast".to_owned(), "safe".to_owned()],
            ..Intent::default()
        },
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    let waiting = find(&operation.public_key).await;
    assert_eq!(waiting.state, operations::STATE_AWAITING_CHOICE);

    let invalid = operations::choose(&waiting.public_key, waiting.revision, "wrong").await;
    assert!(matches!(invalid, Err(OperationError::Invalid(_))));
    operations::choose(&waiting.public_key, waiting.revision, "safe")
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();

    let reviewed = find(&operation.public_key).await;
    let plan: Plan = serde_json::from_str(reviewed.plan_json.as_deref().unwrap()).unwrap();
    assert_eq!(plan.choice.as_deref(), Some("safe"));
    Ok(())
}

#[laravel::test]
async fn a_known_provider_failure_finishes_as_failed(_app: Application) -> laravel::Result<()> {
    let root = tempdir().unwrap();
    let provider = TestProvider::new(root.path()).mode(TestProviderMode::KnownFailure);
    let operation = review_operation(&provider, "broken").await;
    let digest = operation.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, operation.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();

    let failed = find(&operation.public_key).await;
    assert_eq!(failed.state, operations::STATE_FAILED);
    assert_eq!(failed.error_code.as_deref(), Some("test_failure"));
    assert!(!root.path().join("broken").exists());
    Ok(())
}

#[laravel::test]
async fn an_ambiguous_provider_result_requires_reconciliation(_app: Application) -> laravel::Result<()> {
    let root = tempdir().unwrap();
    let provider = TestProvider::new(root.path()).mode(TestProviderMode::Ambiguous);
    let operation = review_operation(&provider, "ambiguous").await;
    let digest = operation.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, operation.revision, &digest, &[])
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();

    let repairing = find(&operation.public_key).await;
    assert_eq!(repairing.state, operations::STATE_NEEDS_REPAIR);

    operations::reconcile(&repairing.public_key, repairing.revision)
        .await
        .unwrap();
    let healthy = TestProvider::new(root.path());
    operations::run_until_idle(&healthy, 8).await.unwrap();
    assert_eq!(find(&operation.public_key).await.state, operations::STATE_SUCCEEDED);
    Ok(())
}

#[laravel::test]
async fn preview_cannot_open_the_activity_pages(app: Application) {
    app.get("/activity").await.assert_not_found();
}

#[laravel::test]
async fn desktop_activity_lists_and_shows_operations(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let root = tempdir().unwrap();
    let provider = TestProvider::new(root.path());
    let operation = review_operation(&provider, "activity").await;

    app.get("/activity")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Activity/Index")
        .equals("operations.data.0.label", "Clock");

    app.get(format!("/activity/{}", operation.public_key))
        .await
        .assert_ok()
        .assert_inertia()
        .component("Activity/Show")
        .equals("operation.state", operations::STATE_AWAITING_REVIEW)
        .has("operation.review.planDigest");

    let digest = operation.plan_digest.clone().unwrap();
    app.post(format!("/activity/{}/confirmations", operation.public_key))
        .form([("revision", operation.revision.to_string()), ("plan_digest", digest)])
        .await
        .assert_redirect();

    operations::run_until_idle(&provider, 8).await.unwrap();
    app.get(format!("/activity/{}", operation.public_key))
        .await
        .assert_ok()
        .assert_inertia()
        .equals("operation.state", operations::STATE_SUCCEEDED);
    Ok(())
}

#[laravel::test]
async fn manager_counts_are_projected_for_the_shell(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());

    Operation::factory().create().await?;
    let plan = Plan {
        operation_key: generate_key(),
        kind: "install".to_owned(),
        marker: "repair".to_owned(),
        choices: Vec::new(),
        choice: None,
        required_acknowledgements: Vec::new(),
        install: None,
        tar: None,
        removal: None,
        check: None,
        source: None,
        catalog: None,
        directory: None,
        flatpak: None,
        deb: None,
        dnf: None,
        pacman: None,
        apk: None,
        xbps: None,
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    Operation::factory()
        .needs_repair(&serde_json::to_string(&plan).unwrap())
        .create()
        .await?;

    app.get("/")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("manager.activeCount", 1)
        .equals("manager.attentionCount", 1);
    Ok(())
}

#[laravel::test]
async fn confirmations_must_match_required_acknowledgements(_app: Application) -> laravel::Result<()> {
    let plan = Plan {
        operation_key: generate_key(),
        kind: "install".to_owned(),
        marker: "ack".to_owned(),
        choices: Vec::new(),
        choice: None,
        required_acknowledgements: vec!["reviewed_recipe".to_owned()],
        install: None,
        tar: None,
        removal: None,
        check: None,
        source: None,
        catalog: None,
        directory: None,
        flatpak: None,
        deb: None,
        dnf: None,
        pacman: None,
        apk: None,
        xbps: None,
        slackware: None,
        recipe: None,
        selection: None,
        update_check: None,
        update: None,
    };
    let plan_json = serde_json::to_string(&plan).unwrap();
    let digest = sha256_hex(plan_json.as_bytes());
    let operation = Operation::factory().review(&plan_json, &digest).create().await?;

    let missing = operations::confirm(&operation.public_key, operation.revision, &digest, &[]).await;
    assert!(matches!(missing, Err(OperationError::Invalid(_))), "got {missing:?}");

    let confirmed = operations::confirm(
        &operation.public_key,
        operation.revision,
        &digest,
        &["reviewed_recipe".to_owned()],
    )
    .await
    .unwrap();
    assert_eq!(confirmed.state, operations::STATE_QUEUED_APPLY);
    Ok(())
}

#[laravel::test]
async fn two_workers_cannot_apply_the_same_operation(_app: Application) -> laravel::Result<()> {
    let root = tempdir().unwrap();
    let first = TestProvider::new(root.path());
    let second = TestProvider::new(root.path());
    let operation = review_operation(&first, "parallel").await;
    let digest = operation.plan_digest.clone().unwrap();
    operations::confirm(&operation.public_key, operation.revision, &digest, &[])
        .await
        .unwrap();

    let (left, right) = tokio::join!(operations::run_once(&first), operations::run_once(&second));
    assert!(left.is_ok());
    assert!(right.is_ok());
    operations::run_until_idle(&first, 8).await.unwrap();

    assert_eq!(find(&operation.public_key).await.state, operations::STATE_SUCCEEDED);
    let applying = OperationEvent::query()
        .filter(OperationEvent::operation_id.eq(operation.id))
        .filter(OperationEvent::event.eq("applying"))
        .count()
        .await?;
    assert_eq!(applying, 1, "the effect must be applied exactly once");
    Ok(())
}

#[laravel::test]
async fn a_stale_confirmation_is_rejected(app: Application) -> laravel::Result<()> {
    let fake = TauriFake::new();
    let _tauri = app.swap(fake.handle());
    let root = tempdir().unwrap();
    let provider = TestProvider::new(root.path());
    let operation = review_operation(&provider, "stale").await;
    let digest = operation.plan_digest.clone().unwrap();

    operations::confirm(&operation.public_key, operation.revision, &digest, &[])
        .await
        .unwrap();
    let second = operations::confirm(&operation.public_key, operation.revision, &digest, &[]).await;
    assert!(matches!(second, Err(OperationError::Conflict(_))));
    Ok(())
}

#[laravel::test]
async fn a_pending_check_plan_is_superseded_by_removal(_app: Application) -> laravel::Result<()> {
    let installation = generate_key();
    let key = installation.clone();
    let check = Operation::factory()
        .state(move |operation, _| {
            operation
                .kind("check".to_owned())
                .state("awaiting_review".to_owned())
                .installation_key(Some(key.clone()))
        })
        .create()
        .await?;
    assert!(
        operations::supersede_pending_plan(&installation, "remove")
            .await?
            .is_none()
    );
    assert_eq!(find(&check.public_key).await.state, operations::STATE_CANCELLED);

    let installation = generate_key();
    let key = installation.clone();
    let remove = Operation::factory()
        .state(move |operation, _| {
            operation
                .kind("remove".to_owned())
                .state("awaiting_review".to_owned())
                .installation_key(Some(key.clone()))
        })
        .create()
        .await?;
    let existing = operations::supersede_pending_plan(&installation, "remove")
        .await?
        .expect("the same-kind pending plan is reused");
    assert_eq!(existing.public_key, remove.public_key);
    Ok(())
}

/// Presses Cancel while its own change is running.
struct CancelledWhileApplying(TestProvider);

impl OperationProvider for CancelledWhileApplying {
    async fn apply(&self, plan: &Plan) -> Result<Observation, Failure> {
        let operation = Operation::query()
            .filter(Operation::state.eq("applying"))
            .first()
            .await
            .unwrap()
            .unwrap();
        operations::cancel(&operation.public_key, operation.revision, None)
            .await
            .unwrap();
        self.0.apply(plan).await
    }

    async fn observe(&self, plan: &Plan) -> Observation {
        self.0.observe(plan).await
    }
}

#[laravel::test]
async fn cancelling_during_apply_does_not_leave_the_operation_stuck(_app: Application) -> laravel::Result<()> {
    let root = tempdir().unwrap();
    let provider = CancelledWhileApplying(TestProvider::new(root.path()));
    let reviewed = review_operation(&provider.0, "late-cancel").await;
    operations::confirm(
        &reviewed.public_key,
        reviewed.revision,
        reviewed.plan_digest.as_deref().unwrap(),
        &[],
    )
    .await
    .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&reviewed.public_key).await.state, operations::STATE_SUCCEEDED);
    Ok(())
}
