use crate::queue::InventoryScan;
use crate::state::ServerConfig;
use reqwest::multipart;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Serialize, Deserialize)]
pub struct HealthStatus {
    pub ok: bool,
    pub latency_ms: u128,
    pub server_url: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ItemLookup {
    pub record_id: String,
    pub barcode: String,
    pub title: String,
    pub author: Option<String>,
    pub call_number: Option<String>,
    pub status: String,
}

#[derive(Debug, Serialize)]
struct InventoryBatchPayload<'a> {
    unit_id: Option<&'a str>,
    scans: &'a [InventoryScan],
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SyncResult {
    pub accepted: usize,
    pub duplicates: usize,
}

fn build_url(cfg: &ServerConfig, path: &str) -> String {
    format!("{}/{}", cfg.base_url.trim_end_matches('/'), path.trim_start_matches('/'))
}

fn apply_auth(req: reqwest::RequestBuilder, cfg: &ServerConfig) -> reqwest::RequestBuilder {
    match &cfg.api_token {
        Some(token) if !token.trim().is_empty() => req.bearer_auth(token.trim()),
        _ => req,
    }
}

pub async fn check_health(http: &reqwest::Client, cfg: &ServerConfig) -> Result<HealthStatus, String> {
    let url = build_url(cfg, "/api/health");
    let started = Instant::now();
    let resp = apply_auth(http.get(&url), cfg)
        .send()
        .await
        .map_err(|e| format!("sem conexão com o servidor: {e}"))?;

    Ok(HealthStatus {
        ok: resp.status().is_success(),
        latency_ms: started.elapsed().as_millis(),
        server_url: cfg.base_url.clone(),
    })
}

pub async fn lookup_by_barcode(
    http: &reqwest::Client,
    cfg: &ServerConfig,
    barcode: &str,
) -> Result<ItemLookup, String> {
    let url = build_url(cfg, &format!("/api/v1/items/barcode/{}", barcode.trim()));
    let resp = apply_auth(http.get(&url), cfg)
        .send()
        .await
        .map_err(|e| format!("erro na consulta: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("servidor respondeu {}", resp.status()));
    }

    resp.json::<ItemLookup>()
        .await
        .map_err(|e| format!("resposta inesperada do servidor: {e}"))
}

pub async fn upload_cover(
    http: &reqwest::Client,
    cfg: &ServerConfig,
    record_id: &str,
    jpeg_bytes: Vec<u8>,
) -> Result<(), String> {
    let url = build_url(cfg, &format!("/api/v1/records/{}/cover", record_id.trim()));
    let part = multipart::Part::bytes(jpeg_bytes)
        .file_name("cover.jpg")
        .mime_str("image/jpeg")
        .map_err(|e| e.to_string())?;

    let form = multipart::Form::new().part("file", part);

    let resp = apply_auth(http.post(&url).multipart(form), cfg)
        .send()
        .await
        .map_err(|e| format!("erro ao enviar capa: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("upload recusado: {}", resp.status()));
    }
    Ok(())
}

pub async fn sync_inventory_batch(
    http: &reqwest::Client,
    cfg: &ServerConfig,
    scans: &[InventoryScan],
) -> Result<SyncResult, String> {
    let url = build_url(cfg, "/api/v1/inventory/batch");
    let payload = InventoryBatchPayload {
        unit_id: cfg.unit_id.as_deref(),
        scans,
    };

    let resp = apply_auth(http.post(&url).json(&payload), cfg)
        .send()
        .await
        .map_err(|e| format!("erro ao sincronizar inventário: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("lote recusado: {}", resp.status()));
    }

    resp.json::<SyncResult>()
        .await
        .map_err(|e| format!("resposta inválida no sync: {e}"))
}
