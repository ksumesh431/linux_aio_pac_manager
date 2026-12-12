//! Run AIO PAC Manager as a native macOS, Windows, or Linux desktop application using Tauri v2.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use laravel_rust_tauri::{Desktop, TraySpec};

fn main() {
    Desktop::new(app::configure)
        .title("AIO PAC Manager")
        .size(1180.0, 780.0)
        .min_size(800.0, 560.0)
        .sqlite("aio-pac-manager.sqlite")
        .auto_migrate(true)
        .default_menu()
        .tray(TraySpec::new().tooltip("AIO PAC Manager").menu(|menu| {
            menu.show_main_window("show", "Show Window")
                .separator()
                .quit("quit", "Quit")
        }))
        .run(tauri::generate_context!())
        .expect("failed to launch AIO PAC Manager desktop app");
}
