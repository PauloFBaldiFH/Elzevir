// SPDX-License-Identifier: GPL-3.0-or-later
//! The conversation between the screens and the app behind them.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_wasm_bindgen::Serializer;
use wasm_bindgen::prelude::*;

use crate::text::{t, t_with};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"], catch)]
    async fn invoke(command: &str, arguments: JsValue) -> Result<JsValue, JsValue>;
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct ServerConfig {
    pub(crate) base_url: String,
    pub(crate) api_token: Option<String>,
    pub(crate) unit_id: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Start {
    pub(crate) config: ServerConfig,
    pub(crate) camera: bool,
}

#[derive(Deserialize)]
pub(crate) struct Connection {
    pub(crate) latency_ms: u32,
    pub(crate) lookup: bool,
    pub(crate) cover: bool,
    pub(crate) inventory: bool,
}

#[derive(Clone, Deserialize)]
pub(crate) struct ItemLookup {
    pub(crate) record_id: String,
    pub(crate) barcode: String,
    pub(crate) title: String,
    pub(crate) author: Option<String>,
    pub(crate) call_number: Option<String>,
    pub(crate) status: String,
}

#[derive(Clone, PartialEq, Deserialize)]
pub(crate) struct InventoryScan {
    pub(crate) idempotency_key: String,
    pub(crate) barcode: String,
    pub(crate) scanned_at: String,
    pub(crate) shelf_location: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Queued {
    pub(crate) added: bool,
    pub(crate) items: Vec<InventoryScan>,
}

#[derive(Deserialize)]
pub(crate) struct SyncResult {
    pub(crate) accepted: u32,
    pub(crate) duplicates: u32,
}

/// Why a command failed, as `src-tauri/src/error.rs` tells it.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Refusal {
    InvalidAddress,
    Unreachable,
    TooSlow,
    NotElzevir,
    NotOffered,
    NotFound,
    AccessRefused,
    Server { status: u16 },
    UnexpectedAnswer,
    EmptyBarcode,
    UnreadableImage,
    ImageTooLarge,
    QueueDamaged { file: String },
    Storage { reason: String },
    AlreadySending,
    Unconfirmed { sent: u32, confirmed: u32 },
}

impl Refusal {
    fn text(self) -> String {
        match self {
            Self::InvalidAddress => t("error-invalid-address"),
            Self::Unreachable => t("error-unreachable"),
            Self::TooSlow => t("error-too-slow"),
            Self::NotElzevir => t("error-not-elzevir"),
            Self::NotOffered => t("error-not-offered"),
            Self::NotFound => t("error-not-found"),
            Self::AccessRefused => t("error-access-refused"),
            Self::Server { status } => t_with("error-server", [("status", status.into())]),
            Self::UnexpectedAnswer => t("error-unexpected-answer"),
            Self::EmptyBarcode => t("error-empty-barcode"),
            Self::UnreadableImage => t("error-unreadable-image"),
            Self::ImageTooLarge => t("error-image-too-large"),
            Self::QueueDamaged { file } => t_with("error-queue-damaged", [("file", file.into())]),
            Self::Storage { reason } => t_with("error-storage", [("reason", reason.into())]),
            Self::AlreadySending => t("error-already-sending"),
            Self::Unconfirmed { sent, confirmed } => t_with(
                "error-unconfirmed",
                [("sent", sent.into()), ("confirmed", confirmed.into())],
            ),
        }
    }
}

/// Calls a command. The error is a sentence ready for the person.
pub(crate) async fn call<T: DeserializeOwned>(
    command: &str,
    arguments: serde_json::Value,
) -> Result<T, String> {
    let other = |reason: String| t_with("error-other", [("reason", reason.into())]);
    // Tauri reads plain objects; the default would hand it JavaScript `Map`s,
    // whose fields it cannot see.
    let arguments = arguments
        .serialize(&Serializer::json_compatible())
        .map_err(|error| other(error.to_string()))?;
    match invoke(command, arguments).await {
        Ok(answer) => {
            serde_wasm_bindgen::from_value(answer).map_err(|error| other(error.to_string()))
        }
        Err(error) => Err(
            serde_wasm_bindgen::from_value::<Refusal>(error.clone()).map_or_else(
                |_| other(error.as_string().unwrap_or_else(|| format!("{error:?}"))),
                Refusal::text,
            ),
        ),
    }
}
