// SPDX-License-Identifier: GPL-3.0-or-later
//! Statements that many patrons owe nothing, issued at once
//! (docs/specs/circulation/discharge.md, items 24 to 24d).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::discharge::{DischargeKind, DischargeObstacle};
use elzevir_domain::patron::PatronId;
use jiff::{Timestamp, Zoned};
use serde::{Deserialize, Serialize};

use crate::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use crate::discharges::{DischargeId, DischargeRefusal};
use crate::loans::LoanDesk;
use crate::patron_batches::BatchId;
use crate::staff::StaffId;

/// Most patrons of one slice, which is one transaction of the writer (item 24b): a closing
/// writes on several tables, so a slice is smaller than the one of a change.
pub const SLICE: usize = 50;

/// What the staff do with a class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DischargeClassCommand {
    /// Opens the class in the register, which gives its number.
    Open {
        /// Which of the two kinds.
        kind: DischargeKind,
        /// How many patrons it is for.
        asked: u32,
        /// The desk.
        desk: BranchId,
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// Issues the statements of one slice.
    Issue {
        /// The class.
        class: BatchId,
        /// The patrons, at most [`SLICE`].
        patrons: Vec<PatronId>,
        /// Whether it is the last slice.
        last: bool,
        /// The desk.
        desk: BranchId,
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// Reverses the next statements of the class that still stand, at most [`SLICE`].
    Reverse {
        /// The class.
        class: BatchId,
        /// Why, for the staff.
        reason: String,
        /// The desk.
        desk: BranchId,
        /// When, in the library's time zone.
        at: Zoned,
    },
}

impl DischargeClassCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Open { .. } => "circ.open_discharge_class",
            Self::Issue { .. } => "circ.issue_discharge_class",
            Self::Reverse { .. } => "circ.reverse_discharge_class",
        }
    }

    /// The desk that sends it.
    #[must_use]
    pub const fn desk(&self) -> BranchId {
        match self {
            Self::Open { desk, .. } | Self::Issue { desk, .. } | Self::Reverse { desk, .. } => {
                *desk
            }
        }
    }
}

/// What one command of a class did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassSlice {
    /// The class.
    pub class: BatchId,
    /// The patrons whose statement was issued, or reversed.
    pub changed: Vec<PatronId>,
    /// Whether the class, or its reversal, has ended.
    pub finished: bool,
}

/// Why a patron of a class was left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassObstacle {
    /// Loans or debts (item 1).
    Stopped(Vec<DischargeObstacle>),
    /// The record is closed already (item 16).
    Closed,
}

/// A patron of a class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassPatron {
    /// The patron.
    pub patron: PatronId,
    /// Their name, first name first.
    pub name: String,
    /// Their card number.
    pub cardnumber: String,
}

/// What a class would do, with nothing written (item 24a).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassPreview {
    /// Who can have the statement, by name.
    pub can: Vec<ClassPatron>,
    /// Who cannot, by name, and why.
    pub cannot: Vec<(ClassPatron, ClassObstacle)>,
    /// How many holds the ones who can have, which a closing cancels.
    pub holds: usize,
    /// The numbers of the list that are nobody's.
    pub not_found: Vec<String>,
}

/// A class, as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassRow {
    /// Its number, in the register of batches.
    pub id: BatchId,
    /// The kind of its statements.
    pub kind: DischargeKind,
    /// Who asked, while the account exists.
    pub author: Option<String>,
    /// When.
    pub started_at: Timestamp,
    /// Whether every slice ended.
    pub finished: bool,
    /// How many patrons it was for.
    pub asked: u64,
    /// How many statements it issued.
    pub issued: u64,
    /// When the whole class was reversed and by whom.
    pub reversed: Option<(Timestamp, Option<String>)>,
}

/// A statement of a class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassStatement {
    /// Whose.
    pub patron: ClassPatron,
    /// The statement.
    pub discharge: DischargeId,
    /// Whether it was reversed.
    pub reversed: bool,
}

/// One class, with a page of its statements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassPage {
    /// The class.
    pub class: ClassRow,
    /// The statements of the page, by name.
    pub statements: Vec<ClassStatement>,
    /// How many statements it still has.
    pub total: usize,
    /// How many of them stand.
    pub standing: usize,
    /// Who was left out, by name, with the reason of then.
    pub left_out: Vec<(ClassPatron, ClassObstacle)>,
}

/// Issues the statements of `preview`, slice by slice, each sent after the one before ended.
/// Who cannot have one goes along, so that the class keeps the reason; `None` when there is
/// nobody.
///
/// # Errors
/// [`CirculationDeskError`] when a slice is refused or not written; the ones before it stay.
pub fn issue_all(
    desk: &dyn LoanDesk,
    actor: StaffId,
    kind: DischargeKind,
    preview: &ClassPreview,
    (branch, at): (BranchId, &Zoned),
) -> Result<Option<BatchId>, CirculationDeskError> {
    let patrons: Vec<PatronId> = (preview.can.iter())
        .chain(preview.cannot.iter().map(|(patron, _)| patron))
        .map(|patron| patron.patron)
        .collect();
    if patrons.is_empty() {
        return Ok(None);
    }
    let open = DischargeClassCommand::Open {
        kind,
        asked: u32::try_from(patrons.len()).unwrap_or(u32::MAX),
        desk: branch,
        at: at.clone(),
    };
    let class = one_slice(desk, actor, open)?.class;
    let slices = patrons.len().div_ceil(SLICE);
    for (slice, number) in patrons.chunks(SLICE).zip(1..) {
        let command = DischargeClassCommand::Issue {
            class,
            patrons: slice.to_vec(),
            last: number == slices,
            desk: branch,
            at: at.clone(),
        };
        one_slice(desk, actor, command)?;
    }
    Ok(Some(class))
}

/// Reverses every statement of a class that stands (item 24d).
///
/// # Errors
/// [`CirculationDeskError`] when a slice is refused or not written; the ones before it stay.
pub fn reverse_all(
    desk: &dyn LoanDesk,
    actor: StaffId,
    class: BatchId,
    reason: &str,
    (branch, at): (BranchId, &Zoned),
) -> Result<(), CirculationDeskError> {
    loop {
        let command = DischargeClassCommand::Reverse {
            class,
            reason: reason.to_owned(),
            desk: branch,
            at: at.clone(),
        };
        if one_slice(desk, actor, command)?.finished {
            return Ok(());
        }
    }
}

fn one_slice(
    desk: &dyn LoanDesk,
    actor: StaffId,
    command: DischargeClassCommand,
) -> Result<ClassSlice, CirculationDeskError> {
    match desk.circulate(actor, CirculationCommand::DischargeClass(command))? {
        CirculationOutput::DischargeClass(slice) => Ok(slice),
        _ => Err(CirculationDeskError::Unavailable(
            "the writer answered with another result".to_owned(),
        )),
    }
}

impl TryFrom<DischargeRefusal> for ClassObstacle {
    type Error = DischargeRefusal;

    /// The refusal of one patron, which leaves the others of the class as they were; the
    /// error is the refusal of the whole class.
    fn try_from(refusal: DischargeRefusal) -> Result<Self, DischargeRefusal> {
        match refusal {
            DischargeRefusal::Obstacles(obstacles) => Ok(Self::Stopped(obstacles)),
            DischargeRefusal::ClosedAlready { .. } => Ok(Self::Closed),
            other => Err(other),
        }
    }
}
