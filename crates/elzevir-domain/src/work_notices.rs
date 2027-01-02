// SPDX-License-Identifier: GPL-3.0-or-later
//! What is told to who sent a work to the repository
//! (docs/specs/repository/academic-output.md, item 21).

use serde::{Deserialize, Serialize};

/// A message to the author of a work that was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum WorkNotice {
    /// The library has it.
    Received,
    /// The library asks for a correction.
    ToCorrect,
    /// It is in the catalog.
    Approved,
    /// The library refused it.
    Refused,
    /// Its embargo ended, and it is open to the public.
    Opened,
}

impl WorkNotice {
    /// Its name where it is stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Received => "WORK_RECEIVED",
            Self::ToCorrect => "WORK_TO_CORRECT",
            Self::Approved => "WORK_APPROVED",
            Self::Refused => "WORK_REFUSED",
            Self::Opened => "WORK_OPENED",
        }
    }
}
