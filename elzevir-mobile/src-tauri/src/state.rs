use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::sync::RwLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub base_url: String,
    pub api_token: Option<String>,
    pub unit_id: Option<String>,
    pub staff_mode: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            base_url: "http://192.168.0.10:7398".to_string(),
            api_token: None,
            unit_id: None,
            staff_mode: false,
        }
    }
}

pub struct AppState {
    pub config: RwLock<ServerConfig>,
    pub http: reqwest::Client,
    pub data_dir: PathBuf,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .expect("falha ao inicializar cliente HTTP");

        let config = Self::load_config(&data_dir).unwrap_or_default();

        Self {
            config: RwLock::new(config),
            http,
            data_dir,
        }
    }

    fn config_path(data_dir: &PathBuf) -> PathBuf {
        data_dir.join("config.json")
    }

    fn load_config(data_dir: &PathBuf) -> Option<ServerConfig> {
        let raw = std::fs::read_to_string(Self::config_path(data_dir)).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub async fn save_config(&self, cfg: ServerConfig) -> Result<(), String> {
        std::fs::create_dir_all(&self.data_dir).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
        std::fs::write(Self::config_path(&self.data_dir), json).map_err(|e| e.to_string())?;
        *self.config.write().await = cfg;
        Ok(())
    }
}
