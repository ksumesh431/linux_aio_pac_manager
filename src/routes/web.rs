use laravel::http::middleware::Timeout;
use laravel::prelude::*;

use crate::http::handlers::{
    catalog, diagnostics, directory_refreshes, file_selections, install_plans, installation_change_acceptances,
    installation_checks, installation_file_updates, installation_launches, installation_reveals, installations, intake,
    intake_installations, operation_cancellations, operation_choices, operation_confirmations,
    operation_reconciliations, operations, popular_repository_additions, recipes, removal_plans, repositories,
    update_checks, update_plans,
};
#[cfg(feature = "flatpak")]
use crate::http::handlers::{flatpak_install_plans, intake_flatpak};
use crate::http::middleware::desktop::desktop_only;

pub fn routes(route: &mut Router) {
    route.get("/", catalog::index);
    route.get("/installed", installations::index).middleware(desktop_only);
    route.get("/activity", operations::index).middleware(desktop_only);
    route.get("/diagnostics", diagnostics::show).middleware(desktop_only);
    route.get("/repositories", repositories::index).middleware(desktop_only);
    route.get("/recipes", recipes::index).middleware(desktop_only);
    route
        .post("/repositories", repositories::store)
        .middleware(desktop_only);
    route
        .post("/directory-refreshes", directory_refreshes::store)
        .middleware(desktop_only);
    route
        .post(
            "/popular-repositories/{preset}/additions",
            popular_repository_additions::store,
        )
        .middleware(desktop_only);
    route
        .patch("/repositories/{key}", repositories::update)
        .middleware(desktop_only);
    route
        .delete("/repositories/{key}", repositories::destroy)
        .middleware(desktop_only);
    route
        .post("/repositories/{key}/refreshes", repositories::refresh)
        .middleware(desktop_only);
    route
        .post("/install-plans", install_plans::store)
        .middleware(desktop_only);
    route
        .get("/activity/{key}/status", operations::status)
        .middleware(desktop_only);
    route
        .get("/activity/{key}/log", operations::log)
        .middleware(desktop_only);
    route.get("/activity/{key}", operations::show).middleware(desktop_only);
    route.get("/intake/error", intake::error).middleware(desktop_only);
    route
        .get("/intake/preparing", intake::preparing)
        .middleware(desktop_only);
    route.get("/intake/{key}", intake::show).middleware(desktop_only);
    route
        .post("/file-selections", file_selections::store)
        .middleware(desktop_only)
        .middleware(Timeout::none());
    route
        .post("/intake/{key}/installations", intake_installations::store)
        .middleware(desktop_only);
    #[cfg(feature = "flatpak")]
    route
        .post("/intake/{key}/flatpak", intake_flatpak::store)
        .middleware(desktop_only);
    #[cfg(feature = "flatpak")]
    route
        .post("/flatpak-install-plans", flatpak_install_plans::store)
        .middleware(desktop_only);
    route
        .post("/installations/{key}/launches", installation_launches::store)
        .middleware(desktop_only);
    route
        .post("/installations/{key}/reveals", installation_reveals::store)
        .middleware(desktop_only);
    route
        .post("/installations/{key}/checks", installation_checks::store)
        .middleware(desktop_only);
    route
        .post(
            "/installations/{key}/change-acceptances",
            installation_change_acceptances::store,
        )
        .middleware(desktop_only);
    route
        .post("/installations/{key}/file-updates", installation_file_updates::store)
        .middleware(desktop_only);
    route
        .post("/update-checks", update_checks::store)
        .middleware(desktop_only);
    route
        .post("/update-plans", update_plans::store)
        .middleware(desktop_only);
    route
        .post("/removal-plans", removal_plans::store)
        .middleware(desktop_only);
    route
        .post("/activity/{key}/choices", operation_choices::store)
        .middleware(desktop_only);
    route
        .post("/activity/{key}/confirmations", operation_confirmations::store)
        .middleware(desktop_only);
    route
        .post("/activity/{key}/cancellations", operation_cancellations::store)
        .middleware(desktop_only);
    route
        .post("/activity/{key}/reconciliations", operation_reconciliations::store)
        .middleware(desktop_only);

    route.fallback(async || laravel::abort(404));
}
