// SPDX-License-Identifier: GPL-3.0-or-later
//! Serials: frequencies, numbering patterns and, from task 10.2, prediction
//! (docs/specs/serials/frequencies-and-patterns.md).

pub mod cover_code;
pub mod frequency;
pub mod history;
pub mod names;
pub mod numbering;
pub mod prediction;
pub mod receiving;
pub mod renewal;
pub mod routing;
pub mod subscription;

/// Most characters of a frequency's or a pattern's name (item 3 and item 10.1).
pub const MAX_NAME_CHARS: usize = 100;

/// Whether a frequency or a pattern is offered for new subscriptions (item 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum RowState {
    /// Offered when a subscription is created or changed.
    InUse,
    /// Still works for the subscriptions that use it, but is not offered.
    Retired,
}

impl RowState {
    /// The state as stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InUse => "in_use",
            Self::Retired => "retired",
        }
    }

    /// The state stored as `text`.
    #[must_use]
    pub fn from_name(text: &str) -> Option<Self> {
        match text {
            "in_use" => Some(Self::InUse),
            "retired" => Some(Self::Retired),
            _ => None,
        }
    }
}

/// Whether `name`, trimmed, is a usable name: 1 to [`MAX_NAME_CHARS`] characters.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    let count = name.trim().chars().count();
    (1..=MAX_NAME_CHARS).contains(&count)
}
