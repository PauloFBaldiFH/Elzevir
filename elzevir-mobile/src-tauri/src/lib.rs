// SPDX-License-Identifier: GPL-3.0-or-later
//! The Elzevir phone app: opens the library's own pages, reads barcodes with
//! the camera, sends covers and keeps inventory readings until they are sent.

mod api;
mod commands;
mod config;
mod cover;
mod error;
mod files;
mod queue;
mod way_back;

use tauri::{Manager, WebviewWindowBuilder};

use commands::AppState;
use config::ServerConfig;
use queue::InventoryQueue;

/// Builds the app and runs it until it closes.
///
/// # Errors
///
/// When the system refuses the window or the app's folder.
pub fn start() -> tauri::Result<()> {
    let builder = tauri::Builder::default();
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    builder
        .setup(|app| {
            let folder = app.path().app_data_dir()?;
            app.manage(AppState {
                config: tokio::sync::RwLock::new(ServerConfig::load(&folder)?),
                queue: InventoryQueue::new(&folder),
                http: api::client()?,
                folder,
            });
            let script = way_back::script(app.config())?;
            for window in &app.config().app.windows {
                WebviewWindowBuilder::from_config(app, window)?
                    .initialization_script(&script)
                    .build()?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::start,
            commands::save_config,
            commands::test_connection,
            commands::lookup_barcode,
            commands::upload_book_cover,
            commands::queue_inventory_scan,
            commands::remove_inventory_scan,
            commands::list_inventory_queue,
            commands::sync_inventory,
        ])
        .run(tauri::generate_context!())
}

/// Where the phone enters the app.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Err(error) = start() {
        // Nothing is on the screen yet; the system log is the only place left.
        eprintln!("elzevir-mobile: {error}");
    }
}
