// SPDX-License-Identifier: GPL-3.0-or-later
//! Interlibrary loan: books and copies exchanged with libraries outside this installation
//! (docs/specs/circulation/interlibrary-loan.md, ADR 0040).

pub mod partners;

use serde::{Deserialize, Serialize};

use crate::staff::Permission;
use partners::{PartnerCommand, PartnerId, PartnerRefusal};

/// A change of the interlibrary loans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InterlibraryCommand {
    /// Of the registry of partners (section 2).
    Partner(PartnerCommand),
}

impl InterlibraryCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Partner(command) => command.kind(),
        }
    }

    /// The permission it needs (item 11).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Partner(_) => Permission::InterlibraryPartners,
        }
    }
}

/// What a command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterlibraryOutput {
    /// A partner was added, changed or deleted.
    Partner(PartnerId),
}

/// Why a command did not happen. Nothing was written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InterlibraryRefusal {
    /// A partner was not changed.
    #[error(transparent)]
    Partner(#[from] PartnerRefusal),
}
