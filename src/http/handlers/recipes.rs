use laravel::inertia::{self, Page, props};

use crate::services::catalog;

pub async fn index() -> laravel::Result<Page> {
    let recipes = catalog::visible_recipes(1, 100).await?;
    Ok(inertia::render("Recipes/Index", props! { recipes }))
}
