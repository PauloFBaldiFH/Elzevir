// SPDX-License-Identifier: GPL-3.0-or-later
//! Interlibrary loan: books and copies exchanged with libraries outside this installation
//! (docs/specs/circulation/interlibrary-loan.md, ADR 0040).

pub mod batches;
pub mod copies;
pub mod own;
pub mod partner_answers;
pub mod partner_mail;
pub mod partner_system;
pub mod partner_told;
pub mod partners;
pub mod requests;

use elzevir_domain::catalog::ItemId;
use elzevir_domain::interlibrary::Step;
use serde::{Deserialize, Serialize};

use crate::staff::Permission;
use batches::{BatchCommand, BatchId, BatchRefusal};
use copies::CopyCommand;
use partner_answers::{Heard, NotKept};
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
    /// What a partner says by its system (section 16).
    Heard(Box<Heard>),
    /// Of a copy from our own shelves (docs/specs/circulation/article-copies.md).
    Copy(CopyCommand),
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
            Self::Heard(_) => Heard::KIND,
            Self::Copy(command) => command.kind(),
        }
    }

    /// The partner it asks for a book or a copy, whose answer it keeps, or that it tells
    /// something.
    #[must_use]
    pub fn asked(&self) -> Option<PartnerId> {
        match self {
            Self::Request(
                RequestCommand::Act {
                    act: requests::Act::Ask { partner, .. },
                    ..
                }
                | RequestCommand::TellPartner { partner, .. },
            ) => Some(*partner),
            Self::Request(RequestCommand::Act {
                act:
                    requests::Act::PartnerAccepts { partner, .. }
                    | requests::Act::PartnerRefuses { partner, .. },
                ..
            }) => *partner,
            Self::Heard(heard) => Some(heard.partner),
            Self::Request(_) | Self::Partner(_) | Self::Own(_) | Self::Batch(_) | Self::Copy(_) => {
                None
            }
        }
    }

    /// The permission it needs (items 11 and 26).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Partner(_) => Permission::InterlibraryPartners,
            // A member of the staff who does it on the OPAC does it as a patron.
            // A partner has no account here: what it says is of who handles the requests.
            Self::Request(_) | Self::Own(_) | Self::Batch(_) | Self::Heard(_) => {
                Permission::InterlibraryRequests
            }
            Self::Copy(_) => Permission::ArticleCopies,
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
    /// What a partner said was kept, and took this step when there is one.
    Heard(RequestId, Option<Step>),
    /// Our book went to a partner, with what the desk is told of it, or was lost there.
    Ours(RequestId, ItemId, Vec<elzevir_domain::checkout::Alert>),
    /// A copy from our own shelves was asked for, or changed.
    Copy(RequestId),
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
    /// What a partner said was not kept.
    #[error(transparent)]
    Heard(#[from] NotKept),
}
