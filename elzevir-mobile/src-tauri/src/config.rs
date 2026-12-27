// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the server is, and the access key.

use std::path::Path;

use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::files;

const FILE: &str = "config.json";

/// What the connection screen asks for.
#[derive(Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    /// The address of the server.
    pub base_url: String,
    /// The access key. It lives in memory only: it is never written to the
    /// phone's storage, so it is typed again when the app opens.
    #[serde(default)]
    pub api_token: Option<String>,
    /// The branch the inventory is for.
    #[serde(default)]
    pub unit_id: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            base_url: "http://192.168.0.10:7398".to_owned(),
            api_token: None,
            unit_id: None,
        }
    }
}

impl ServerConfig {
    /// Reads the saved connection. An older version of the app wrote the access
    /// key in this file; if one is there, it is erased from it.
    pub fn load(folder: &Path) -> Result<Self, AppError> {
        let Some(content) = files::read(&folder.join(FILE))? else {
            return Ok(Self::default());
        };
        // A damaged file costs retyping an address, which the screen shows.
        let mut config: Self = serde_json::from_slice(&content).unwrap_or_default();
        if config.api_token.take().is_some() {
            config.save(folder)?;
        }
        Ok(config)
    }

    /// Writes everything but the access key.
    pub fn save(&self, folder: &Path) -> Result<(), AppError> {
        let kept = Self {
            api_token: None,
            ..self.clone()
        };
        let content = serde_json::to_vec_pretty(&kept).map_err(|error| AppError::Storage {
            reason: error.to_string(),
        })?;
        Ok(files::replace(&folder.join(FILE), &content)?)
    }

    /// Trims what was typed, and refuses an address that cannot be a server.
    pub fn checked(self) -> Result<Self, AppError> {
        let filled = |text: Option<String>| {
            text.map(|text| text.trim().to_owned())
                .filter(|text| !text.is_empty())
        };
        let config = Self {
            base_url: self.base_url.trim().trim_end_matches('/').to_owned(),
            api_token: filled(self.api_token),
            unit_id: filled(self.unit_id),
        };
        config.address(&[])?;
        Ok(config)
    }

    /// The address of a route, each segment escaped.
    pub fn address(&self, segments: &[&str]) -> Result<Url, AppError> {
        let mut url = Url::parse(&self.base_url).map_err(|_| AppError::InvalidAddress)?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err(AppError::InvalidAddress);
        }
        url.set_query(None);
        url.set_fragment(None);
        url.path_segments_mut()
            .map_err(|()| AppError::InvalidAddress)?
            .pop_if_empty()
            .extend(segments);
        Ok(url)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests may unwrap")]
mod tests {
    use super::*;

    fn at(base_url: &str) -> ServerConfig {
        ServerConfig {
            base_url: base_url.to_owned(),
            api_token: Some(" secret ".to_owned()),
            unit_id: Some(" ".to_owned()),
        }
    }

    #[test]
    fn the_key_is_never_written() {
        let folder = tempfile::tempdir().unwrap();
        at("http://library.test").save(folder.path()).unwrap();
        let written = std::fs::read_to_string(folder.path().join(FILE)).unwrap();
        assert!(!written.contains("secret"));
        let loaded = ServerConfig::load(folder.path()).unwrap();
        assert_eq!(loaded.base_url, "http://library.test");
        assert_eq!(loaded.api_token, None);
    }

    #[test]
    fn a_key_left_by_the_first_version_is_erased() {
        let folder = tempfile::tempdir().unwrap();
        let old =
            r#"{"base_url":"http://a.test","api_token":"secret","unit_id":null,"staff_mode":true}"#;
        std::fs::write(folder.path().join(FILE), old).unwrap();
        assert_eq!(
            ServerConfig::load(folder.path()).unwrap().base_url,
            "http://a.test"
        );
        let written = std::fs::read_to_string(folder.path().join(FILE)).unwrap();
        assert!(!written.contains("secret"));
    }

    #[test]
    fn what_was_typed_is_trimmed_and_checked() {
        let config = at(" https://library.test/elzevir/ ").checked().unwrap();
        assert_eq!(config.base_url, "https://library.test/elzevir");
        assert_eq!(config.api_token.as_deref(), Some("secret"));
        assert_eq!(config.unit_id, None);
        for wrong in ["", "library", "ftp://library.test", "javascript:alert(1)"] {
            assert_eq!(at(wrong).checked().err(), Some(AppError::InvalidAddress));
        }
    }

    #[test]
    fn a_code_cannot_change_the_route() {
        let url = at("http://a.test/x")
            .address(&["api", "v1", "items", "barcode", "12/../3 ?#"])
            .unwrap();
        assert_eq!(
            url.as_str(),
            "http://a.test/x/api/v1/items/barcode/12%2F..%2F3%20%3F%23"
        );
    }
}
