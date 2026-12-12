use laravel::prelude::*;

use crate::http::handlers::{
    catalog, file_selections, installations, intake, operation_cancellations, operation_choices,
    operation_confirmations, operation_reconciliations, operations,
};
use crate::http::middleware::desktop::desktop_only;

pub fn routes(route: &mut Router) {
    route.get("/", catalog::index);
    route.get("/installed", installations::index).middleware(desktop_only);
    route.get("/activity", operations::index).middleware(desktop_only);
    route.get("/activity/{key}", operations::show).middleware(desktop_only);
    route.get("/intake/error", intake::error).middleware(desktop_only);
    route.get("/intake/{key}", intake::show).middleware(desktop_only);
    route
        .post("/file-selections", file_selections::store)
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
