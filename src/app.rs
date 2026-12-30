use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia, model};

use crate::http::middleware::{HandleInertiaRequests, content_security_policy};
use crate::models::User;
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_providers(|providers| {
            providers.add(laravel_rust_tauri::TauriServiceProvider);
        })
        .with_services(|services| {
            services.instance(crate::services::operations::OperationsState::default());
            services.instance(crate::services::intake::IntakeRegistry::default());
            services.instance(crate::services::catalog::SearchIndexState::default());
            services.instance(crate::services::flatpak_offers::FlatpakOffersState::default());
            services.instance(crate::services::selection::SelectionState::default());
        })
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests))
                    .append(content_security_policy);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
