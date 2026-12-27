// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading barcodes with the camera of the phone.

use serde::Deserialize;
use serde_json::json;

use crate::bridge::call;
use crate::text::t;

/// The codes on books (EAN, UPC) and on library labels.
const FORMATS: [&str; 6] = ["EAN_13", "EAN_8", "UPC_A", "CODE_39", "CODE_128", "CODABAR"];

#[derive(Deserialize)]
struct Permission {
    camera: String,
}

#[derive(Deserialize)]
struct Reading {
    content: String,
    format: Option<String>,
}

/// Asks for the camera if the person has not allowed it yet.
pub(crate) async fn allow() -> Result<(), String> {
    for command in ["check_permissions", "request_permissions"] {
        let answer: Permission =
            call(&format!("plugin:barcode-scanner|{command}"), json!({})).await?;
        if answer.camera == "granted" {
            return Ok(());
        }
    }
    Err(t("camera-denied"))
}

/// Waits for the next barcode. `None` is a code of another kind: the scanner
/// always reads QR codes too. The camera shows behind the page, so the page has
/// to be transparent meanwhile (`body.camera`).
pub(crate) async fn read() -> Result<Option<String>, String> {
    let reading: Reading = call(
        "plugin:barcode-scanner|scan",
        json!({ "formats": FORMATS, "windowed": true, "cameraDirection": "back" }),
    )
    .await?;
    let wanted = reading
        .format
        .is_some_and(|format| FORMATS.contains(&format.as_str()));
    let content = reading.content.trim();
    Ok((wanted && !content.is_empty()).then(|| content.to_owned()))
}

/// Closes the camera; the reading that was waiting ends.
pub(crate) async fn stop() {
    // With the camera already closed there is nothing to tell the person.
    let _ = call::<()>("plugin:barcode-scanner|cancel", json!({})).await;
}

/// The short vibration of a reading taken.
pub(crate) async fn vibrate() {
    // A phone that cannot vibrate still beeps and shows the reading.
    let _ = call::<()>("plugin:barcode-scanner|vibrate", json!({})).await;
}
