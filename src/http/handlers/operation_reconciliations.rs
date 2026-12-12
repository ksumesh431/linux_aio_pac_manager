use laravel::prelude::*;

use super::operations::OperationKey;
use crate::services::operations;

#[laravel::input]
#[validate(anyone)]
pub struct ReconciliationInput {
    #[validate(required, min_value(1))]
    pub revision: i64,
}

pub async fn store(
    Params(key): Params<OperationKey>,
    Valid(input): Valid<ReconciliationInput>,
) -> laravel::Result<Redirect> {
    match operations::reconcile(&key.key, input.revision).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
