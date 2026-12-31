//! The real provider, stopped at one point of an update.

use std::path::Path;

use app::services::installations::AppImageProvider;
use app::services::operations::{self, Failure, Observation, OperationProvider, Plan};
use app::services::update_operation::{UpdateDetails, UpdateObservation, UpdatePlan, UpdateRequest};
use tokio::sync::Notify;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stop {
    BeforePrepare,
    AfterPrepare,
    BeforeSwap,
    AfterSwap,
    BeforeCleanup,
    AfterCleanup,
}

/// The real provider, which the test can stop at one point.
pub struct Stopping {
    inner: AppImageProvider,
    stop: Stop,
    stopped: Notify,
}

impl Stop {
    pub const ALL: [Self; 6] = [
        Self::BeforePrepare,
        Self::AfterPrepare,
        Self::BeforeSwap,
        Self::AfterSwap,
        Self::BeforeCleanup,
        Self::AfterCleanup,
    ];

    /// The new version was already in place.
    pub fn swapped(self) -> bool {
        matches!(self, Self::AfterSwap | Self::BeforeCleanup | Self::AfterCleanup)
    }
}

impl Stopping {
    /// Work until the stop, as if the manager was killed there.
    pub async fn run(inner: AppImageProvider, stop: Stop) {
        let provider = Self {
            inner,
            stop,
            stopped: Notify::new(),
        };
        tokio::select! {
            _ = operations::run_until_idle(&provider, 8) => panic!("{stop:?} was not reached"),
            () = provider.stopped.notified() => {}
        }
    }

    async fn at(&self, stop: Stop) {
        if self.stop == stop {
            self.stopped.notify_one();
            std::future::pending::<()>().await;
        }
    }
}

impl OperationProvider for Stopping {
    async fn apply(&self, plan: &Plan) -> Result<Observation, Failure> {
        self.inner.apply(plan).await
    }
    async fn observe(&self, plan: &Plan) -> Observation {
        self.inner.observe(plan).await
    }
    async fn plan_update(&self, request: &UpdateRequest) -> Result<UpdateDetails, Failure> {
        self.inner.plan_update(request).await
    }
    async fn prepare_update(&self, plan: &UpdatePlan) -> Result<(), Failure> {
        self.at(Stop::BeforePrepare).await;
        self.inner.prepare_update(plan).await?;
        self.at(Stop::AfterPrepare).await;
        Ok(())
    }
    async fn apply_update(&self, plan: &UpdatePlan) -> Result<(), Failure> {
        self.at(Stop::BeforeSwap).await;
        self.inner.apply_update(plan).await?;
        self.at(Stop::AfterSwap).await;
        Ok(())
    }
    async fn observe_update(&self, plan: &UpdatePlan) -> UpdateObservation {
        self.inner.observe_update(plan).await
    }
    async fn discard_update(&self, plan: &UpdatePlan) -> Result<(), Failure> {
        self.inner.discard_update(plan).await
    }
    async fn retire_update(&self, plan: &UpdatePlan) -> Result<(), Failure> {
        self.at(Stop::BeforeCleanup).await;
        self.inner.retire_update(plan).await?;
        self.at(Stop::AfterCleanup).await;
        Ok(())
    }
    fn workspace(&self) -> Option<&Path> {
        self.inner.workspace()
    }
    fn applications(&self) -> Option<&Path> {
        self.inner.applications()
    }
}
