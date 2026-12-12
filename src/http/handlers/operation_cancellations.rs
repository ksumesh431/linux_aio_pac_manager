use laravel::prelude::*;

use super::operations::OperationKey;
use crate::services::operations;

#[laravel::input]
#[validate(anyone)]
pub struct CancellationInput {
    #[validate(required, min_value(1))]
    pub revision: i64,
    #[validate(max_length(32))]
    pub destination: Option<String>,
}

pub async fn store(
    Params(key): Params<OperationKey>,
    Valid(input): Valid<CancellationInput>,
) -> laravel::Result<Redirect> {
    match operations::cancel(&key.key, input.revision).await {
        Ok(operation) => {
            if input.destination.as_deref() == Some("installed") {
                Ok(Redirect::to("/installed"))
            } else {
                Ok(Redirect::to(format!("/activity/{}", operation.public_key)))
            }
        }
        Err(error) => super::operations::conflict(error),
    }
}
