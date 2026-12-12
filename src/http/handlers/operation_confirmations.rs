use laravel::prelude::*;

use super::operations::OperationKey;
use crate::services::operations;

#[laravel::input]
#[validate(anyone)]
pub struct ConfirmationInput {
    #[validate(required, min_value(1))]
    pub revision: i64,
    #[validate(required, max_length(64))]
    pub plan_digest: String,
    pub acknowledgements: Option<Vec<String>>,
}

pub async fn store(
    Params(key): Params<OperationKey>,
    Valid(input): Valid<ConfirmationInput>,
) -> laravel::Result<Redirect> {
    let acknowledgements = input.acknowledgements.unwrap_or_default();
    match operations::confirm(&key.key, input.revision, &input.plan_digest, &acknowledgements).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
