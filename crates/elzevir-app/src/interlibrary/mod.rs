// SPDX-License-Identifier: GPL-3.0-or-later
//! Interlibrary loan: books and copies exchanged with libraries outside this installation
//! (docs/specs/circulation/interlibrary-loan.md, ADR 0040).

pub mod batches;
pub mod own;
pub mod partner_mail;
pub mod partner_system;
pub mod partners;
pub mod requests;

use elzevir_domain::catalog::ItemId;
use serde::{Deserialize, Serialize};

use crate::staff::Permission;
use batches::{BatchCommand, BatchId, BatchRefusal};
use partners::{PartnerCommand, PartnerId, PartnerRefusal};
use requests::{RequestCommand, RequestId, RequestRefusal};

/// A change of the interlibrary loans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InterlibraryCommand {
    /// Of the registry of partners (section 2).
    Partner(PartnerCommand),
    /// Of a request (section 3).
    Request(RequestCommand),
    /// Of a patron with their own request (section 6).
    Own(own::OwnCommand),
    /// Of a batch of requests (section 13).
    Batch(BatchCommand),
}

impl InterlibraryCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Partner(command) => command.kind(),
            Self::Request(command) => command.kind(),
            Self::Own(command) => command.kind(),
            Self::Batch(command) => command.kind(),
        }
    }

    /// The partner it asks for a book or a copy, or whose answer it keeps.
    #[must_use]
    pub const fn asked(&self) -> Option<PartnerId> {
        match self {
            Self::Request(RequestCommand::Act {
                act: requests::Act::Ask { partner, .. },
                ..
            }) => Some(*partner),
            Self::Request(RequestCommand::Act {
                act:
                    requests::Act::PartnerAccepts { partner, .. }
                    | requests::Act::PartnerRefuses { partner, .. },
                ..
            }) => *partner,
            Self::Request(_) | Self::Partner(_) | Self::Own(_) | Self::Batch(_) => None,
        }
    }

    /// The permission it needs (items 11 and 26).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Partner(_) => Permission::InterlibraryPartners,
            // A member of the staff who does it on the OPAC does it as a patron.
            Self::Request(_) | Self::Own(_) | Self::Batch(_) => Permission::InterlibraryRequests,
        }
    }
}

/// What a command did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterlibraryOutput {
    /// A partner was added, changed or deleted.
    Partner(PartnerId),
    /// A request was made, changed, or commented on.
    Request(RequestId),
    /// A request entered a batch or left one, with those it left and entered.
    Placed(RequestId, Vec<BatchId>),
    /// A batch was made, changed or deleted, with the requests that entered it or left it.
    Batch(BatchId, Vec<RequestId>),
    /// Our book went to a partner, with what the desk is told of it, or was lost there.
    Ours(RequestId, ItemId, Vec<elzevir_domain::checkout::Alert>),
}

/// Why a command did not happen. Nothing was written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InterlibraryRefusal {
    /// A partner was not changed.
    #[error(transparent)]
    Partner(#[from] PartnerRefusal),
    /// A request was not written.
    #[error(transparent)]
    Request(#[from] RequestRefusal),
    /// A batch was not written.
    #[error(transparent)]
    Batch(#[from] BatchRefusal),
}
