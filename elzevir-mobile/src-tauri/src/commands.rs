use crate::api::{self, HealthStatus, ItemLookup, SyncResult};
use crate::cover::compress_cover_jpeg;
use crate::queue::{InventoryQueue, InventoryScan};
use crate::state::{AppState, ServerConfig};
use tauri::State;

#[tauri::command]
pub async fn get_config(state: State<'_, AppState>) -> Result<ServerConfig, String> {
    Ok(state.config.read().await.clone())
}

#[tauri::command]
pub async fn save_config(state: State<'_, AppState>, config: ServerConfig) -> Result<(), String> {
    state.save_config(config).await
}

#[tauri::command]
pub async fn test_connection(state: State<'_, AppState>) -> Result<HealthStatus, String> {
    let cfg = state.config.read().await.clone();
    api::check_health(&state.http, &cfg).await
}

#[tauri::command]
pub async fn lookup_barcode(
    state: State<'_, AppState>,
    barcode: String,
) -> Result<ItemLookup, String> {
    let cfg = state.config.read().await.clone();
    api::lookup_by_barcode(&state.http, &cfg, &barcode).await
}

#[tauri::command]
pub async fn upload_book_cover(
    state: State<'_, AppState>,
    record_id: String,
    raw_image_bytes: Vec<u8>,
) -> Result<(), String> {
    let jpeg = tokio::task::spawn_blocking(move || compress_cover_jpeg(&raw_image_bytes))
        .await
        .map_err(|e| e.to_string())??;

    let cfg = state.config.read().await.clone();
    api::upload_cover(&state.http, &cfg, &record_id, jpeg).await
}

#[tauri::command]
pub async fn queue_inventory_scan(
    state: State<'_, AppState>,
    barcode: String,
    shelf_location: Option<String>,
) -> Result<Vec<InventoryScan>, String> {
    let mut queue = InventoryQueue::load(&state.data_dir);
    queue.push_unique(barcode, shelf_location);
    queue.save(&state.data_dir)?;
    Ok(queue.items)
}

#[tauri::command]
pub async fn list_inventory_queue(state: State<'_, AppState>) -> Result<Vec<InventoryScan>, String> {
    Ok(InventoryQueue::load(&state.data_dir).items)
}

#[tauri::command]
pub async fn sync_inventory(state: State<'_, AppState>) -> Result<SyncResult, String> {
    let mut queue = InventoryQueue::load(&state.data_dir);
    if queue.items.is_empty() {
        return Ok(SyncResult {
            accepted: 0,
            duplicates: 0,
        });
    }

    let cfg = state.config.read().await.clone();
    let result = api::sync_inventory_batch(&state.http, &cfg, &queue.items).await?;

    queue.items.clear();
    queue.save(&state.data_dir)?;
    Ok(result)
}
