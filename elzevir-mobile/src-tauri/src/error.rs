// SPDX-License-Identifier: GPL-3.0-or-later
//! What can go wrong, as data. The screens turn each case into a sentence in
//! the language of the phone.

use serde::Serialize;

/// A refusal or failure told to the screens as `{"kind": ..., ...}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AppError {
    /// The address is not an `http` or `https` one with a host.
    #[error("invalid server address")]
    InvalidAddress,
    /// No answer from the address.
    #[error("cannot reach the server")]
    Unreachable,
    /// The server took too long.
    #[error("the server took too long")]
    TooSlow,
    /// Something answers at the address, and it is not Elzevir.
    #[error("the address is not of an Elzevir server")]
    NotElzevir,
    /// This server has no route for the feature yet.
    #[error("the server does not offer this yet")]
    NotOffered,
    /// The server has the route and knows no such item or record.
    #[error("not found")]
    NotFound,
    /// The access key is missing or refused.
    #[error("access refused")]
    AccessRefused,
    /// Any other answer that is not a success.
    #[error("the server answered {status}")]
    Server {
        /// The HTTP status.
        status: u16,
    },
    /// A success whose content is not what the contract says.
    #[error("unexpected answer from the server")]
    UnexpectedAnswer,
    /// The code to look up or to queue is empty.
    #[error("empty barcode")]
    EmptyBarcode,
    /// The photograph cannot be read as an image.
    #[error("unreadable image")]
    UnreadableImage,
    /// The photograph is over the limit of size.
    #[error("the image is too large")]
    ImageTooLarge,
    /// The file of readings was damaged. It was set aside, not erased.
    #[error("the inventory file was damaged and kept as {file}")]
    QueueDamaged {
        /// The name the damaged file has now.
        file: String,
    },
    /// The phone could not read or write its own files.
    #[error("storage failed: {reason}")]
    Storage {
        /// What the system said.
        reason: String,
    },
    /// Another send of the batch has not ended.
    #[error("a batch is already being sent")]
    AlreadySending,
    /// The server accounted for fewer readings than were sent.
    #[error("the server confirmed {confirmed} of {sent} readings")]
    Unconfirmed {
        /// How many readings were sent.
        sent: usize,
        /// How many the server accepted or already had.
        confirmed: usize,
    },
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::Storage {
            reason: error.to_string(),
        }
    }
}

impl From<reqwest::Error> for AppError {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::TooSlow
        } else if error.is_decode() || error.is_body() {
            Self::UnexpectedAnswer
        } else {
            Self::Unreachable
        }
    }
}
