use app::models::{Operation, OperationEvent};
use app::services::library::generate_key;
use app::services::operations::{self, Plan};
use app::testing::TestProvider;
use laravel::testing::prelude::*;
use tempfile::tempdir;

async fn find(key: &str) -> Operation {
    Operation::query()
        .filter(Operation::public_key.eq(key))
        .first()
        .await
        .unwrap()
        .unwrap()
}

#[laravel::test]
async fn planning_and_queued_apply_are_cleared_on_restart(_app: Application) -> laravel::Result<()> {
    let plan = Plan {
        operation_key: generate_key(),
        kind: "install".to_owned(),
        marker: "restart".to_owned(),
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
    }
    .to_json();

    let planning = Operation::factory()
        .state(move |operation, _| operation.state("planning".to_owned()))
        .create()
        .await?;
    let queued = Operation::factory()
        .state({
            let plan = plan.clone();
            move |operation, _| {
                operation
                    .state("queued_apply".to_owned())
                    .plan_json(plan.clone())
                    .plan_digest("a".repeat(64))
            }
        })
        .create()
        .await?;

    operations::recover_pending(None).await.unwrap();

    assert_eq!(find(&planning.public_key).await.state, operations::STATE_QUEUED_PLAN);
    let cleared = find(&queued.public_key).await;
    assert_eq!(cleared.state, operations::STATE_QUEUED_PLAN);
    assert!(cleared.plan_json.is_none());
    assert!(cleared.plan_digest.is_none());
    assert!(cleared.confirmed_at.is_none());
    Ok(())
}

#[laravel::test]
async fn an_interrupted_apply_becomes_repair_and_reconciles(_app: Application) -> laravel::Result<()> {
    let root = tempdir().unwrap();
    let provider = TestProvider::new(root.path());
    let plan = Plan {
        operation_key: generate_key(),
        kind: "install".to_owned(),
        marker: "interrupted".to_owned(),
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
    }
    .to_json();

    let operation = Operation::factory()
        .state({
            let plan = plan.clone();
            move |operation, _| operation.state("applying".to_owned()).plan_json(plan.clone())
        })
        .create()
        .await?;

    operations::recover_pending(None).await.unwrap();
    let repairing = find(&operation.public_key).await;
    assert_eq!(repairing.state, operations::STATE_NEEDS_REPAIR);
    let events = OperationEvent::query()
        .filter(OperationEvent::operation_id.eq(operation.id))
        .get()
        .await?;
    assert!(events.iter().any(|event| event.event == "recovered_uncertain"));

    let marker = root.path().join("interrupted");
    std::fs::write(&marker, b"present").unwrap();
    operations::reconcile(&repairing.public_key, repairing.revision)
        .await
        .unwrap();
    operations::run_until_idle(&provider, 8).await.unwrap();
    assert_eq!(find(&operation.public_key).await.state, operations::STATE_SUCCEEDED);
    Ok(())
}

trait PlanJson {
    fn to_json(self) -> String;
}

impl PlanJson for Plan {
    fn to_json(self) -> String {
        serde_json::to_string(&self).unwrap()
    }
}
