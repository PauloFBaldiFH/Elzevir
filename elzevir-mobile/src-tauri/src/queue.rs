use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InventoryScan {
    pub idempotency_key: String,
    pub barcode: String,
    pub scanned_at: DateTime<Utc>,
    pub shelf_location: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct InventoryQueue {
    pub items: Vec<InventoryScan>,
}

impl InventoryQueue {
    fn queue_path(data_dir: &PathBuf) -> PathBuf {
        data_dir.join("inventory_queue.json")
    }

    pub fn load(data_dir: &PathBuf) -> Self {
        let path = Self::queue_path(data_dir);
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &PathBuf) -> Result<(), String> {
        std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(Self::queue_path(data_dir), json).map_err(|e| e.to_string())
    }

    pub fn push_unique(&mut self, barcode: String, shelf_location: Option<String>) -> bool {
        let normalized = barcode.trim().to_string();
        if normalized.is_empty() || self.items.iter().any(|i| i.barcode == normalized) {
            return false;
        }
        self.items.push(InventoryScan {
            idempotency_key: Uuid::new_v4().to_string(),
            barcode: normalized,
            scanned_at: Utc::now(),
            shelf_location,
        });
        true
    }
}
