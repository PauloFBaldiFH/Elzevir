// SPDX-License-Identifier: GPL-3.0-or-later
//! Holding any edition of a Work: one request with a hold in the queue of each edition that
//! serves (docs/specs/circulation/any-edition.md).

use elzevir_domain::catalog::{BranchId, InstanceId, Money, WorkId};
use elzevir_domain::hold::{HoldId, HoldRefusal, RequestId};
use elzevir_domain::hold_fee::HoldFeeDue;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

pub use elzevir_domain::any_edition::AnyEditionRefusal;

/// A patron wants any edition of a Work (item 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnyEditionHold {
    /// Who asks.
    pub patron: PatronId,
    /// The Work whose editions serve.
    pub work: WorkId,
    /// Where it is picked up, whichever edition comes.
    pub pickup: BranchId,
    /// The day it enters the queues, when one was given (holds.md, item 3b).
    #[serde(default)]
    pub from: Option<Date>,
    /// The last day the patron still wants it, when one was given (holds.md, item 9a).
    #[serde(default)]
    pub until: Option<Date>,
    /// What the patron or the desk wrote for whoever fills it (holds.md, item 7a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// When, in the library's time zone.
    pub at: Zoned,
    /// The patron asks on the OPAC or the API, under the limits a patron is held to.
    #[serde(default)]
    pub by_patron: bool,
}

/// A request placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnyEditionHeld {
    /// The request.
    pub request: RequestId,
    /// Its hold in the queue of each edition that serves.
    pub holds: Vec<EditionHeld>,
    /// The editions the patron sees and may not hold, each with why.
    pub left_out: Vec<(InstanceId, HoldRefusal)>,
    /// The one fee of the request, and when the patron pays it (item 5a).
    pub fee: Option<(HoldFeeDue, Money)>,
}

/// The hold of a request on one edition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditionHeld {
    /// The edition.
    pub instance: InstanceId,
    /// The hold.
    pub hold: HoldId,
    /// Its place in the queue of that edition.
    pub priority: u32,
}

/// One edition taken out of a request that goes on with the others (item 14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditionRemoval {
    /// Whose request: a hold of another patron is refused.
    pub patron: PatronId,
    /// The hold on that edition.
    pub hold: HoldId,
}
