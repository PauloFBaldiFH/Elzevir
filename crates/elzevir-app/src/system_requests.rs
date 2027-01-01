// SPDX-License-Identifier: GPL-3.0-or-later
//! What another system asks to write by the staff API, once however many times it asks
//! (docs/specs/operations/staff-api.md, item 15).
//!
//! The key of the request is kept in the transaction of the write, so that a connection that
//! falls, or a server that stops, in between leaves both or neither.

use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::hold::HoldId;
use elzevir_domain::hold_fee::HoldFeeDue;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use crate::commands::{WriteCommand, WriteOutput};
use crate::patron_enrolment::EnrolmentOutput;
use crate::patrons::{PatronCommand, PatronOutput, PatronRefusal};
use crate::staff::StaffId;

/// How many hours a key gives the first answer again.
pub const HOURS_KEPT: i64 = 24;

/// Longest key of a request.
pub const MAX_REQUEST_KEY: usize = 100;

/// The key that the other system gives a request, the same each time it asks for the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestKey(String);

impl RequestKey {
    /// The key in `text`: 1 to [`MAX_REQUEST_KEY`] visible ASCII characters.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let fits = (1..=MAX_REQUEST_KEY).contains(&text.len())
            && text.bytes().all(|byte| byte.is_ascii_graphic());
        fits.then(|| Self(text.to_owned()))
    }

    /// The key as it came.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A write with the key of the request that asked for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Once {
    /// The account that asks; another one may use the same key.
    pub by: StaffId,
    /// The key.
    pub key: RequestKey,
    /// SHA-256 of what was asked, in hexadecimal, to tell a repetition from another request
    /// with the key of this one.
    pub content: String,
    /// When it was asked.
    pub at: Timestamp,
    /// The write.
    pub command: WriteCommand,
}

/// What a write made, which is what its answer says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Made {
    /// A new patron.
    Patron(PatronId),
    /// An enrolment that now ends on another day.
    Enrolment {
        /// The patron.
        patron: PatronId,
        /// The last day.
        expires: Date,
        /// What was charged for it, if anything.
        fee: Option<Money>,
    },
    /// A new hold.
    Hold {
        /// Whose it is.
        patron: PatronId,
        /// The hold.
        hold: HoldId,
        /// Its place in the queue when it was placed.
        position: u32,
        /// Where it is picked up.
        pickup: BranchId,
        /// What it costs, and when the patron pays.
        fee: Option<(HoldFeeDue, Money)>,
    },
}

impl Made {
    /// The patron it is about.
    #[must_use]
    pub const fn patron(&self) -> PatronId {
        match self {
            Self::Patron(patron) | Self::Enrolment { patron, .. } | Self::Hold { patron, .. } => {
                *patron
            }
        }
    }

    /// The same of `patron`, whose record took in the one it was about.
    #[must_use]
    pub fn now_of(self, patron: PatronId) -> Self {
        match self {
            Self::Patron(_) => Self::Patron(patron),
            Self::Enrolment { expires, fee, .. } => Self::Enrolment {
                patron,
                expires,
                fee,
            },
            Self::Hold {
                hold,
                position,
                pickup,
                fee,
                ..
            } => Self::Hold {
                patron,
                hold,
                position,
                pickup,
                fee,
            },
        }
    }

    /// What `command` made; `None` for a command that no request sends once.
    #[must_use]
    pub fn by(command: &WriteCommand, output: &WriteOutput) -> Option<Self> {
        if let (
            WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed)),
            WriteCommand::Circulation(CirculationCommand::PlaceHold(request)),
        ) = (output, command)
        {
            return Some(Self::Hold {
                patron: request.patron,
                hold: placed.hold,
                position: placed.priority,
                pickup: placed.pickup,
                fee: placed.fee,
            });
        }
        let WriteOutput::Patrons(output) = output else {
            return None;
        };
        match (output, command) {
            (PatronOutput::Added(patron), _) => Some(Self::Patron(*patron)),
            (
                PatronOutput::Enrolment(EnrolmentOutput::Renewed {
                    patron,
                    expires,
                    fee,
                }),
                _,
            ) => Some(Self::Enrolment {
                patron: *patron,
                expires: *expires,
                fee: *fee,
            }),
            (
                PatronOutput::Updated(patron),
                WriteCommand::Patrons(PatronCommand::Update(update)),
            ) => update.fields.expires.map(|expires| Self::Enrolment {
                patron: *patron,
                expires,
                fee: None,
            }),
            _ => None,
        }
    }
}

/// A request that wrote before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earlier {
    /// See [`Once::content`].
    pub content: String,
    /// What it made.
    pub made: Made,
}

/// Why a request wrote nothing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OnceError {
    /// One with the same key wrote in the meantime: [`SystemRequests::earlier`] has it.
    #[error("a request with this key was already done")]
    Repeated,
    /// The library refuses the write.
    #[error(transparent)]
    Refused(#[from] PatronRefusal),
    /// The rules of circulation refuse it.
    #[error(transparent)]
    Circulation(#[from] CirculationRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("requests unavailable: {0}")]
    Unavailable(String),
}

/// The writes of other systems.
pub trait SystemRequests: Send + Sync {
    /// The request of `by` with `key` that wrote in the last [`HOURS_KEPT`] before `now`.
    ///
    /// # Errors
    ///
    /// [`OnceError::Unavailable`] when storage fails.
    fn earlier(
        &self,
        by: StaffId,
        key: &RequestKey,
        now: Timestamp,
    ) -> Result<Option<Earlier>, OnceError>;

    /// Writes as the account that asks.
    ///
    /// # Errors
    ///
    /// The refusal, or why storage failed.
    fn write(&self, once: Once) -> Result<Made, OnceError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_plain_and_short() {
        assert!(RequestKey::read("8f14e45f-ceea-467f-9d1c").is_some());
        assert!(RequestKey::read(&"k".repeat(MAX_REQUEST_KEY)).is_some());
        for wrong in ["", "a key", "matrícula", &"k".repeat(MAX_REQUEST_KEY + 1)] {
            assert_eq!(RequestKey::read(wrong), None, "{wrong}");
        }
    }
}
