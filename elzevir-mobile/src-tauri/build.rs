// SPDX-License-Identifier: GPL-3.0-or-later
//! Declares the app's own commands, so only the local screens granted them by a
//! capability may call them. The pages of the server, opened in the same web
//! view, get none.

/// Commands of the local screens; see `capabilities/main.json`.
const COMMANDS: &[&str] = &[
    "start",
    "save_config",
    "test_connection",
    "lookup_barcode",
    "upload_book_cover",
    "queue_inventory_scan",
    "remove_inventory_scan",
    "list_inventory_queue",
    "sync_inventory",
];

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))?;
    Ok(())
}
