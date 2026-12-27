// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything the app asks of the Elzevir server, in one place.
//!
//! The server publishes its contract at `/api/v1/openapi.json`, which lists
//! every route it has. The three staff routes below are **proposed**: Elzevir
//! does not have them yet, and the app says so when they are missing.

use std::time::{Duration, Instant};

use reqwest::{Client, RequestBuilder, Response, StatusCode, multipart};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::ServerConfig;
use crate::error::AppError;
use crate::queue::InventoryScan;

const CONTRACT: &[&str] = &["api", "v1", "openapi.json"];
/// `GET`: the item that has a barcode.
const LOOKUP: &str = "/api/v1/items/barcode/{barcode}";
/// `POST`, multipart, part `file`: the picture of a cover.
const COVER: &str = "/api/v1/records/{id}/cover";
/// `POST`, JSON: a batch of inventory readings.
const INVENTORY: &str = "/api/v1/inventory/batch";

/// What the connection test found.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Connection {
    /// How long the server took to answer.
    pub latency_ms: u64,
    /// It has the route that finds an item by barcode.
    pub lookup: bool,
    /// It has the route that takes a cover.
    pub cover: bool,
    /// It has the route that takes the inventory.
    pub inventory: bool,
}

/// An item found by barcode.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLookup {
    /// The record the cover goes to.
    pub record_id: String,
    /// The barcode of the item.
    pub barcode: String,
    /// The title.
    pub title: String,
    /// The author, when there is one.
    pub author: Option<String>,
    /// The call number, when there is one.
    pub call_number: Option<String>,
    /// Where the item stands, in the words of the server.
    pub status: String,
}

/// How the server accounted for a batch.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncResult {
    /// Readings it recorded.
    pub accepted: usize,
    /// Readings it already had, by their keys.
    pub duplicates: usize,
}

#[derive(Serialize)]
struct Batch<'a> {
    unit_id: Option<&'a str>,
    scans: &'a [InventoryScan],
}

/// The HTTP client the whole app shares.
pub fn client() -> reqwest::Result<Client> {
    Client::builder().timeout(Duration::from_secs(20)).build()
}

/// Checks that the address is of an Elzevir server and what it offers.
pub async fn test_connection(http: &Client, config: &ServerConfig) -> Result<Connection, AppError> {
    let started = Instant::now();
    let contract = contract(http, config).await?;
    let latency = started.elapsed().as_millis();
    let has = |route| {
        contract
            .pointer("/paths")
            .and_then(|p| p.get(route))
            .is_some()
    };
    Ok(Connection {
        latency_ms: u64::try_from(latency).unwrap_or(u64::MAX),
        lookup: has(LOOKUP),
        cover: has(COVER),
        inventory: has(INVENTORY),
    })
}

/// Finds the item that has a barcode.
pub async fn lookup(
    http: &Client,
    config: &ServerConfig,
    barcode: &str,
) -> Result<ItemLookup, AppError> {
    let barcode = barcode.trim();
    if barcode.is_empty() {
        return Err(AppError::EmptyBarcode);
    }
    let url = config.address(&["api", "v1", "items", "barcode", barcode])?;
    let answer = send(http, config, http.get(url), LOOKUP).await?;
    Ok(answer.json().await?)
}

/// Sends the picture of a cover, already compressed.
pub async fn upload_cover(
    http: &Client,
    config: &ServerConfig,
    record_id: &str,
    jpeg: Vec<u8>,
) -> Result<(), AppError> {
    let url = config.address(&["api", "v1", "records", record_id.trim(), "cover"])?;
    let picture = multipart::Part::bytes(jpeg)
        .file_name("cover.jpg")
        .mime_str("image/jpeg")?;
    let form = multipart::Form::new().part("file", picture);
    send(http, config, http.post(url).multipart(form), COVER).await?;
    Ok(())
}

/// Sends a batch of inventory readings.
pub async fn sync_inventory(
    http: &Client,
    config: &ServerConfig,
    scans: &[InventoryScan],
) -> Result<SyncResult, AppError> {
    let url = config.address(&["api", "v1", "inventory", "batch"])?;
    let batch = Batch {
        unit_id: config.unit_id.as_deref(),
        scans,
    };
    let answer = send(http, config, http.post(url).json(&batch), INVENTORY).await?;
    Ok(answer.json().await?)
}

/// Sends a request with the access key and turns a refusal into its reason.
async fn send(
    http: &Client,
    config: &ServerConfig,
    request: RequestBuilder,
    route: &str,
) -> Result<Response, AppError> {
    let request = match &config.api_token {
        Some(key) => request.bearer_auth(key),
        None => request,
    };
    let answer = request.send().await?;
    match answer.status() {
        status if status.is_success() => Ok(answer),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(AppError::AccessRefused),
        // The server answers 404 both for an unknown item and for a route it
        // does not have. Its contract tells the two apart.
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => {
            let contract = contract(http, config).await?;
            if contract
                .pointer("/paths")
                .and_then(|p| p.get(route))
                .is_some()
            {
                Err(AppError::NotFound)
            } else {
                Err(AppError::NotOffered)
            }
        }
        status => Err(AppError::Server {
            status: status.as_u16(),
        }),
    }
}

/// Reads the public contract. The access key is not sent, so a mistyped
/// address never receives it from the connection test.
async fn contract(http: &Client, config: &ServerConfig) -> Result<Value, AppError> {
    let answer = http.get(config.address(CONTRACT)?).send().await?;
    match answer.status() {
        status if status.is_success() => {}
        StatusCode::NOT_FOUND => return Err(AppError::NotElzevir),
        status => {
            return Err(AppError::Server {
                status: status.as_u16(),
            });
        }
    }
    let contract: Value = answer.json().await.map_err(|_| AppError::NotElzevir)?;
    if contract.pointer("/info/title").and_then(Value::as_str) == Some("Elzevir API") {
        Ok(contract)
    } else {
        Err(AppError::NotElzevir)
    }
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
