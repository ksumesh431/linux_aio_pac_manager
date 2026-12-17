//! Run AIO PAC Manager as a native macOS, Windows, or Linux desktop application using Tauri v2.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use laravel_rust_tauri::{Desktop, DesktopPaths, Tauri, TraySpec};
use tauri::{DragDropEvent, Manager, WindowEvent};

fn main() {
    // This local 2D shell does not need GTK's GL stack; keeping it out saves
    // roughly 20 MiB of process-tree PSS on the reference session.
    #[cfg(target_os = "linux")]
    unsafe {
        std::env::set_var("GDK_GL", "disable");
        std::env::set_var("GALLIUM_DRIVER", "softpipe");
    }
    if version_argument() {
        println!("AIO PAC Manager {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if let Some((installation_key, arguments)) = launch_argument() {
        std::process::exit(app::services::launch::run_cli(&installation_key, &arguments));
    }
    if diagnostics_argument() {
        let data_dir = app::services::library::desktop_data_dir().unwrap_or_else(|error| exit(error));
        let summary = app::services::support::diagnostics(&data_dir);
        println!(
            "{}",
            serde_json::to_string_pretty(&summary).unwrap_or_else(|_| "{}".to_owned())
        );
        return;
    }

    let executable = std::env::current_exe().unwrap_or_else(|error| exit_message(&error.to_string()));
    let resource_base = app::services::runtime::resolve_resource_base(&executable)
        .unwrap_or_else(|error| exit_message(&error.to_string()));
    let data_dir = app::services::library::desktop_data_dir().unwrap_or_else(|error| exit(error));
    let _guard = app::services::library::prepare(&data_dir).unwrap_or_else(|error| exit(error));
    let desktop_paths = DesktopPaths::prepare(&data_dir, Some(app::services::library::DATABASE_FILE))
        .unwrap_or_else(|error| exit_message(&error.to_string()));
    app::services::support::trim_logs(&desktop_paths.logs_dir, 5, 2 * 1024 * 1024);
    let app_key = desktop_paths
        .load_or_create_app_key()
        .unwrap_or_else(|error| exit_message(&error.to_string()));
    let production_env = app::services::runtime::production_env(std::env::vars(), &resource_base, &app_key);
    let log_dir = desktop_paths.logs_dir.clone();
    let session_dir = desktop_paths.storage_dir.join("framework/sessions");

    let desktop = Desktop::new(app::configure)
        .data_dir(data_dir)
        .title("AIO PAC Manager")
        .size(1180.0, 780.0)
        .min_size(800.0, 560.0)
        .sqlite(app::services::library::DATABASE_FILE)
        .auto_migrate(true)
        .default_menu()
        .tray(TraySpec::new().tooltip("AIO PAC Manager").menu(|menu| {
            menu.show_main_window("show", "Show Window")
                .separator()
                .quit("quit", "Quit")
        }));
    #[cfg(target_os = "linux")]
    let desktop = desktop.configure_main_webview(|window| {
        use webkit2gtk::{CacheModel, HardwareAccelerationPolicy, SettingsExt, WebContextExt, WebViewExt};

        window.with_webview(|webview| {
            let view = webview.inner();
            if let Some(settings) = view.settings() {
                // This local 2D UI does not need an accelerated compositor or its software GPU fallback.
                settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
            }
            if let Some(context) = view.context() {
                // Inertia owns navigation state; the embedded server can serve assets directly from disk.
                context.set_cache_model(CacheModel::DocumentViewer);
            }
        })
    });

    desktop
        .configure_laravel(move |builder| {
            builder.replace_env(production_env).with_config(move |config, _| {
                config.logging.path = log_dir.clone();
                config.session.files = session_dir.clone();
            })
        })
        .configure_tauri(|builder| {
            builder.on_window_event(|window, event| {
                if window.label() != "main" {
                    return;
                }
                match event {
                    WindowEvent::DragDrop(DragDropEvent::Enter { .. }) => {
                        drag_overlay(window, true);
                    }
                    WindowEvent::DragDrop(DragDropEvent::Leave) => {
                        drag_overlay(window, false);
                    }
                    WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                        let paths = paths.clone();
                        drag_overlay(window, false);
                        let Ok(application) = laravel_rust_tauri::laravel_app(window.app_handle()) else {
                            return;
                        };
                        tauri::async_runtime::spawn(async move {
                            let result = application
                                .scope(async || {
                                    let registry = laravel::resolve::<app::services::intake::IntakeRegistry>().await?;
                                    let tauri = laravel::resolve::<Tauri>().await?;
                                    let data_dir = tauri.data_dir()?;
                                    let _ = tauri.main_window().navigate("/intake/preparing");
                                    match app::services::intake::accept_or_reuse(&registry, &data_dir, paths).await {
                                        Ok(batch) => {
                                            tauri.main_window().navigate(&format!("/intake/{}", batch.key))?;
                                        }
                                        Err(error) => {
                                            tracing::warn!(%error, "native drop intake failed");
                                            tauri.main_window().navigate("/intake/error")?;
                                        }
                                    }
                                    Ok::<(), laravel::Error>(())
                                })
                                .await;
                            if let Err(error) = result {
                                tracing::warn!(%error, "native drop task failed");
                            }
                        });
                    }
                    _ => {}
                }
            })
        })
        .on_ready(|app, _tauri| async move {
            let result = app
                .scope(async || {
                    let state = laravel::resolve::<app::services::operations::OperationsState>().await?;
                    let tauri = laravel::resolve::<Tauri>().await?;
                    let data_dir = tauri.data_dir()?;
                    state.begin();
                    let recovered = app::services::operations::recover_pending(Some(&data_dir)).await;
                    if recovered.is_ok() {
                        let _ = app::services::operations::prune_stale_staging(&data_dir).await;
                    }
                    app::services::operation_log::prune(&data_dir, 100);
                    state.finish(recovered.is_ok());
                    recovered?;
                    let applications = app::services::installations::applications_dir()
                        .map_err(|error| laravel::Error::msg(error.to_string()))?;
                    let provider = app::services::installations::AppImageProvider::new(data_dir, applications);
                    app::services::operations::spawn(state, provider)?;
                    Ok::<(), laravel::Error>(())
                })
                .await;

            if let Err(error) = result {
                tracing::error!(%error, "operation recovery failed");
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to launch AIO PAC Manager desktop app");
}

fn launch_argument() -> Option<(String, Vec<String>)> {
    let mut args = std::env::args().skip(1);
    while let Some(argument) = args.next() {
        if argument == "--launch" {
            let installation_key = args.next()?;
            let overflow: Vec<String> = args.collect();
            return Some((installation_key, overflow));
        }
    }
    None
}

fn version_argument() -> bool {
    std::env::args().skip(1).any(|argument| argument == "--version")
}

fn diagnostics_argument() -> bool {
    std::env::args().skip(1).any(|argument| argument == "--diagnostics")
}

fn drag_overlay(window: &tauri::Window, visible: bool) {
    if let Some(webview) = window.app_handle().get_webview_window("main") {
        let event = if visible { "aio:drag-enter" } else { "aio:drag-leave" };
        let _ = webview.eval(format!("window.dispatchEvent(new Event('{event}'))"));
    }
}

fn exit(error: app::services::library::LibraryError) -> ! {
    exit_message(&error.to_string())
}

fn exit_message(message: &str) -> ! {
    eprintln!("AIO PAC Manager: {message}");
    std::process::exit(1);
}
