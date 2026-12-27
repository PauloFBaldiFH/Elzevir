mod api;
mod commands;
mod cover;
mod queue;
mod state;

use state::AppState;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_barcode_scanner::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("falha ao resolver diretório de dados do app");
            app.manage(AppState::new(data_dir));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::save_config,
            commands::test_connection,
            commands::lookup_barcode,
            commands::upload_book_cover,
            commands::queue_inventory_scan,
            commands::list_inventory_queue,
            commands::sync_inventory,
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar elzevir-mobile");
}
