// SPDX-License-Identifier: GPL-3.0-or-later
//! What the screens may ask of the app.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jiff::Timestamp;
use reqwest::Client;
use serde::Serialize;
use std::path::PathBuf;
use tauri::State;
use tokio::sync::RwLock;

use crate::api::{self, Connection, ItemLookup, SyncResult};
use crate::config::ServerConfig;
use crate::cover;
use crate::error::AppError;
use crate::queue::{InventoryQueue, InventoryScan, Queued};

/// What the commands share.
pub struct AppState {
    /// The connection in use, with the access key.
    pub config: RwLock<ServerConfig>,
    /// The readings waiting to be sent.
    pub queue: InventoryQueue,
    /// The HTTP client.
    pub http: Client,
    /// Where the app keeps its files.
    pub folder: PathBuf,
}

/// What the screens need to open.
#[derive(Serialize)]
pub struct Start {
    config: ServerConfig,
    /// `false` on a computer, where codes are typed.
    camera: bool,
}

#[tauri::command]
pub async fn start(state: State<'_, AppState>) -> Result<Start, AppError> {
    Ok(Start {
        config: state.config.read().await.clone(),
        camera: cfg!(mobile),
    })
}

#[tauri::command]
pub async fn save_config(state: State<'_, AppState>, config: ServerConfig) -> Result<(), AppError> {
    let config = config.checked()?;
    config.save(&state.folder)?;
    *state.config.write().await = config;
    Ok(())
}

#[tauri::command]
pub async fn test_connection(state: State<'_, AppState>) -> Result<Connection, AppError> {
    let config = state.config.read().await.clone();
    api::test_connection(&state.http, &config).await
}

#[tauri::command]
pub async fn lookup_barcode(
    state: State<'_, AppState>,
    barcode: String,
) -> Result<ItemLookup, AppError> {
    let config = state.config.read().await.clone();
    api::lookup(&state.http, &config, &barcode).await
}

/// Takes the photograph as base64: Android hands commands over as text, where
/// a list of numbers would be three times as long.
#[tauri::command]
pub async fn upload_book_cover(
    state: State<'_, AppState>,
    record_id: String,
    photo: String,
) -> Result<(), AppError> {
    let jpeg = tauri::async_runtime::spawn_blocking(move || {
        let photo = STANDARD
            .decode(photo)
            .map_err(|_| AppError::UnreadableImage)?;
        cover::compress(&photo)
    })
    .await
    .map_err(|_| AppError::UnreadableImage)??;
    let config = state.config.read().await.clone();
    api::upload_cover(&state.http, &config, &record_id, jpeg).await
}

#[tauri::command]
pub async fn queue_inventory_scan(
    state: State<'_, AppState>,
    barcode: String,
    shelf_location: Option<String>,
) -> Result<Queued, AppError> {
    state
        .queue
        .push(&barcode, shelf_location, Timestamp::now())
        .await
}

#[tauri::command]
pub async fn remove_inventory_scan(
    state: State<'_, AppState>,
    idempotency_key: String,
) -> Result<Vec<InventoryScan>, AppError> {
    state.queue.remove(&idempotency_key).await
}

#[tauri::command]
pub async fn list_inventory_queue(
    state: State<'_, AppState>,
) -> Result<Vec<InventoryScan>, AppError> {
    state.queue.list().await
}

#[tauri::command]
pub async fn sync_inventory(state: State<'_, AppState>) -> Result<SyncResult, AppError> {
    let config = state.config.read().await.clone();
    state
        .queue
        .sync(async |scans| api::sync_inventory(&state.http, &config, scans).await)
        .await
}
