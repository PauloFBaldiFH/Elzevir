// SPDX-License-Identifier: GPL-3.0-or-later
//! A bounded, explicitly enabled catalog photograph exchange.

use std::{io::Cursor, sync::Arc};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{
    DynamicImage, ImageDecoder, ImageError, Limits,
    codecs::jpeg::{JpegDecoder, JpegEncoder},
};
use serde_json::{Value, json};
use thiserror::Error;

use super::{HttpsProvider, Protocol, TextReply, TransportError};
use crate::provider::{valid_model, validate_input};

const PER_PHOTO: usize = 2 * 1024 * 1024;
const PER_REQUEST: usize = 2 * PER_PHOTO;
const BODY_LIMIT: usize = 6 * 1024 * 1024;

/// Failures safe to display without echoing photographic evidence.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum PhotoError {
    /// This institution has not selected a vision model.
    #[error("vision model not enabled")]
    NotEnabled,
    /// No photograph, or a malformed or unsupported input.
    #[error("invalid JPEG photograph")]
    InvalidPhoto,
    /// An image count, size, pixel, or encoded request limit was exceeded.
    #[error("photographic evidence exceeds its limit")]
    TooLarge,
    /// The local preparation task could not complete.
    #[error("photo preparation interrupted")]
    Interrupted,
    /// The ordinary provider exchange failed.
    #[error(transparent)]
    Exchange(#[from] TransportError),
}

impl PhotoError {
    /// Whether it is certain that no request left this server.
    #[must_use]
    pub const fn nothing_sent(self) -> bool {
        match self {
            Self::NotEnabled | Self::InvalidPhoto | Self::TooLarge | Self::Interrupted => true,
            Self::Exchange(error) => error.nothing_sent(),
        }
    }
}

impl HttpsProvider {
    /// Enables photos for the named model at this client's existing destination.
    ///
    /// # Errors
    ///
    /// Refuses an invalid free-text model identifier.
    pub fn with_vision_model(mut self, model: &str) -> Result<Self, TransportError> {
        if !valid_model(model) {
            return Err(TransportError::Configuration);
        }
        self.vision_model = Some(model.to_owned());
        Ok(self)
    }

    /// Sends ordered, sanitized JPEGs with the user evidence. Preparation and
    /// transmission share the institution slot with ordinary text exchanges.
    ///
    /// # Errors
    ///
    /// Refuses unconfigured vision, invalid input and excessive resource use.
    pub async fn photos(
        &self,
        instructions: &str,
        evidence: &str,
        photos: Vec<Vec<u8>>,
        output_tokens: u32,
    ) -> Result<TextReply, PhotoError> {
        let model = self.vision_model.as_deref().ok_or(PhotoError::NotEnabled)?;
        self.photos_with(model, instructions, evidence, photos, output_tokens)
            .await
    }

    pub(super) async fn photos_with(
        &self,
        model: &str,
        instructions: &str,
        evidence: &str,
        photos: Vec<Vec<u8>>,
        output_tokens: u32,
    ) -> Result<TextReply, PhotoError> {
        tokio::time::timeout(
            self.timeout,
            self.exchange_photos(model, instructions, evidence, photos, output_tokens),
        )
        .await
        .map_err(|_| PhotoError::Exchange(TransportError::Timeout))?
    }

    async fn exchange_photos(
        &self,
        model: &str,
        instructions: &str,
        evidence: &str,
        photos: Vec<Vec<u8>>,
        output_tokens: u32,
    ) -> Result<TextReply, PhotoError> {
        validate_input(model, instructions, evidence, output_tokens)
            .map_err(TransportError::from)?;
        check_batch(&photos)?;
        let permit = Arc::clone(&self.slot)
            .try_acquire_owned()
            .map_err(|_| TransportError::Busy)?;
        let (protocol, dialect) = (self.protocol, self.dialect);
        let (model, instructions, evidence) = (
            model.to_owned(),
            instructions.to_owned(),
            evidence.to_owned(),
        );
        // A cancelled caller cannot release the slot while its blocking work still runs.
        let (worker, _caller) = tokio::sync::oneshot::channel::<()>();
        let (body, _permit) = tokio::task::spawn_blocking(move || {
            let mut parts = vec![json!({"type":"text","text":evidence})];
            let mut remaining = PER_REQUEST;
            for photo in photos {
                if worker.is_closed() {
                    return Err(PhotoError::Interrupted);
                }
                let normalized = normalize(&photo, remaining.min(PER_PHOTO))?;
                remaining -= normalized.len();
                parts.push(image_part(protocol, &normalized));
            }
            let body = protocol
                .encode_request(
                    dialect,
                    &model,
                    &instructions,
                    Value::Array(parts),
                    output_tokens,
                )
                .map_err(TransportError::from)?;
            if body.len() > BODY_LIMIT {
                return Err(PhotoError::TooLarge);
            }
            Ok((body, permit))
        })
        .await
        .map_err(|_| PhotoError::Interrupted)??;
        Ok(self.send(body).await?)
    }
}

fn check_batch(photos: &[Vec<u8>]) -> Result<(), PhotoError> {
    if photos.is_empty() {
        return Err(PhotoError::InvalidPhoto);
    }
    if photos.len() > 3
        || photos.iter().any(|p| p.len() > PER_PHOTO)
        || photos.iter().map(Vec::len).sum::<usize>() > PER_REQUEST
    {
        return Err(PhotoError::TooLarge);
    }
    Ok(())
}

fn normalize(bytes: &[u8], budget: usize) -> Result<Vec<u8>, PhotoError> {
    let mut decoder = JpegDecoder::new(Cursor::new(bytes)).map_err(|_| PhotoError::InvalidPhoto)?;
    let (width, height) = decoder.dimensions();
    if width > 3072 || height > 3072 || width.saturating_mul(height) > 4_000_000 {
        return Err(PhotoError::TooLarge);
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(32 * 1024 * 1024);
    decoder
        .set_limits(limits)
        .map_err(|_| PhotoError::TooLarge)?;
    let orientation = decoder
        .orientation()
        .map_err(|_| PhotoError::InvalidPhoto)?;
    let mut pixels = DynamicImage::from_decoder(decoder).map_err(|_| PhotoError::InvalidPhoto)?;
    pixels.apply_orientation(orientation);
    // A fixed-size writer stops noisy photographs from expanding beyond the remaining budget.
    let mut out = vec![0; budget];
    let mut writer = Cursor::new(out.as_mut_slice());
    JpegEncoder::new_with_quality(&mut writer, 85)
        .encode_image(&pixels)
        .map_err(|error| match error {
            ImageError::IoError(e) if e.kind() == std::io::ErrorKind::WriteZero => {
                PhotoError::TooLarge
            }
            _ => PhotoError::InvalidPhoto,
        })?;
    let len = usize::try_from(writer.position()).map_err(|_| PhotoError::TooLarge)?;
    out.truncate(len);
    Ok(out)
}

fn image_part(protocol: Protocol, bytes: &[u8]) -> Value {
    match protocol {
        Protocol::ChatCompletions => {
            let mut url = String::from("data:image/jpeg;base64,");
            STANDARD.encode_string(bytes, &mut url);
            json!({"type":"image_url","image_url":{"url":url}})
        }
        Protocol::AnthropicMessages => {
            json!({"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":STANDARD.encode(bytes)}})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_area_and_normalized_output_are_separately_bounded() {
        let mut bytes = Vec::new();
        JpegEncoder::new(&mut bytes)
            .encode_image(&image::GrayImage::new(4, 4))
            .unwrap();
        assert_eq!(normalize(&bytes, 1).unwrap_err(), PhotoError::TooLarge);
        // Change just the size in the baseline SOF header to 2001 by 2000.
        let sof = bytes.windows(2).position(|s| s == [0xff, 0xc0]).unwrap();
        bytes[sof + 5..sof + 9].copy_from_slice(&[0x07, 0xd1, 0x07, 0xd0]);
        assert_eq!(
            normalize(&bytes, PER_PHOTO).unwrap_err(),
            PhotoError::TooLarge
        );
    }
}
