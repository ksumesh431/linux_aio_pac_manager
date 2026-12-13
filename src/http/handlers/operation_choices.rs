use laravel::prelude::*;

use super::operations::OperationKey;
use crate::services::operations;

#[laravel::input]
#[validate(anyone)]
pub struct ChoiceInput {
    #[validate(required, min_value(1))]
    pub revision: i64,
    #[validate(required, max_length(160))]
    pub choice_id: String,
}

pub async fn store(Params(key): Params<OperationKey>, Valid(input): Valid<ChoiceInput>) -> laravel::Result<Redirect> {
    match operations::choose(&key.key, input.revision, &input.choice_id).await {
        Ok(operation) => Ok(Redirect::to(format!("/activity/{}", operation.public_key))),
        Err(error) => super::operations::conflict(error),
    }
}
