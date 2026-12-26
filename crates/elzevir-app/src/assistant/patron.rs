// SPDX-License-Identifier: GPL-3.0-or-later
//! `patron_situation`: how one patron stands (docs/specs/interface/assistant.md, section
//! 5.6). The model receives only numbers and dates. Who the patron is, and why something
//! stops, stays on the server and goes to the screen by a route of its own.

use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::hold::Found;
use elzevir_domain::patron::PatronId;
use elzevir_domain::situation::{CheckoutLine, SituationLine};
use jiff::Zoned;
use jiff::civil::Date;
use serde::Deserialize;
use serde_json::{Value, json};

use super::tools::{Outcome, Refused, Stopped, Toolbox};
use super::{References, Shown};
use crate::loans::{LoanDesk, LoanUrgency, PatronLoan};
use crate::patrons::{PatronCommand, PatronDesk, PatronDeskError, PatronRefusal};
use crate::restrictions::HeldRestriction;
use crate::staff::StaffId;

pub(super) const DESCRIPTION: &str = "Reads how the patron chosen by the person stands now: how \
many loans, overdue loans, holds and unpaid charges, the dates, and how many reasons stop a \
checkout, a renewal or a hold. It gives numbers and dates only. Elzevir shows the person a card \
with the patron's name, the amount owed and each reason with its next step.";

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["patron"],
        "properties": {
            "patron": { "type": "string", "description": "A reference from this conversation, such as p1." }
        }
    })
}

/// What the model asked.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    patron: String,
}

/// The desk that reads a patron, for the operator who asks.
#[derive(Clone, Copy)]
pub struct PatronSide<'a> {
    /// Who the patrons are.
    pub patrons: &'a dyn PatronDesk,
    /// Their loans, holds and account.
    pub loans: &'a dyn LoanDesk,
    /// The operator, for the audit.
    pub actor: StaffId,
    /// The branch where the operator works. Without one, the patron's own.
    pub branch: Option<BranchId>,
    /// Now, in the time zone of the library.
    pub now: &'a Zoned,
}

/// A patron for the screen. No Debug, since it says who the person is.
#[derive(Clone)]
pub struct PatronShown {
    /// The patron.
    pub id: PatronId,
    /// Surname.
    pub surname: String,
    /// The name the patron is called by: the preferred one, or the first.
    pub first_name: Option<String>,
    /// Library card number.
    pub cardnumber: String,
    /// Name of the category.
    pub category: String,
    /// What the model also received.
    pub numbers: Numbers,
    /// What the patron owes.
    pub owed: Money,
    /// What stops or conditions serving the patron.
    pub situation: Vec<SituationLine>,
    /// The restrictions in force.
    pub restrictions: Vec<HeldRestriction>,
    /// When it was read.
    pub read_at: Zoned,
}

/// The numbers and dates of a patron. Nothing here says who the person is, what they read
/// or how much they owe: it is all that may leave the library.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Numbers {
    /// Last day of the enrolment.
    pub enrolment_ends: Option<Date>,
    /// Loans.
    pub loans: usize,
    /// Loans past due.
    pub overdue: usize,
    /// The first day anything was or is due.
    pub earliest_due: Option<Date>,
    /// The first day still to come that something is due.
    pub next_due: Option<Date>,
    /// Loans the limit of renewals still allows.
    pub with_renewals_left: usize,
    /// Loans that a hold of someone else stops from being renewed.
    pub waited_for: usize,
    /// Holds.
    pub holds: usize,
    /// Holds waiting for the patron.
    pub holds_ready: usize,
    /// Charges not paid in full.
    pub open_charges: usize,
}

impl Numbers {
    fn count(&mut self, loans: &[PatronLoan], now: &Zoned) {
        let late = |loan: &&PatronLoan| loan.urgency(now) == LoanUrgency::Overdue;
        self.loans = loans.len();
        self.overdue = loans.iter().filter(late).count();
        self.earliest_due = loans.iter().map(|loan| loan.due.date()).min();
        let to_come = loans.iter().filter(|loan| !late(loan));
        self.next_due = to_come.map(|loan| loan.due.date()).min();
        self.with_renewals_left = loans.iter().filter(|loan| loan.renewals_left > 0).count();
    }

    /// What the model reads.
    fn told(&self, reference: &str, today: Date, situation: &[SituationLine]) -> Value {
        let many =
            |which: fn(&SituationLine) -> bool| situation.iter().filter(|line| which(line)).count();
        json!({
            "patron": reference,
            "today": today,
            "enrolment_ends": self.enrolment_ends,
            "loans": self.loans,
            "overdue": self.overdue,
            "earliest_due": self.earliest_due,
            "next_due": self.next_due,
            "loans_with_renewals_left": self.with_renewals_left,
            "loans_waited_for": self.waited_for,
            "holds": self.holds,
            "holds_ready": self.holds_ready,
            "open_charges": self.open_charges,
            "stops_checkout": many(|line| {
                matches!(line, SituationLine::Checkout(CheckoutLine::Impossible(_)))
            }),
            "asks_at_checkout": many(|line| matches!(
                line,
                SituationLine::Checkout(CheckoutLine::Confirm(_) | CheckoutLine::Alert(_))
            )),
            "stops_renewal": many(|line| matches!(line, SituationLine::Renewal(_))),
            "stops_hold": many(|line| matches!(line, SituationLine::Hold(_))),
        })
    }
}

pub(super) fn unavailable<E>(_: E) -> Stopped {
    Stopped::Unavailable
}

/// The patron of `reference`, whom only the person can have chosen.
pub(super) fn chosen(references: &References, reference: &str) -> Result<PatronId, Refused> {
    references.patron(reference).ok_or_else(|| {
        Refused::because(
            "no patron of this conversation has this reference: the person chooses one with \"Choose a patron\"",
        )
    })
}

pub(super) fn run(tools: &Toolbox<'_>, references: &References, asked: &Asked) -> Outcome {
    // A tool the model was not offered is refused before it comes here.
    let side = tools.patrons.ok_or(Stopped::Unavailable)?;
    let reference = asked.patron.trim();
    let id = chosen(references, reference)?;
    let gone = || Stopped::from(Refused::because("this patron is no longer registered"));
    // The consultation is on record before anything is read.
    match side.patrons.apply(side.actor, PatronCommand::Consult(id)) {
        Ok(_) => {}
        Err(PatronDeskError::Refused(PatronRefusal::UnknownPatron)) => return Err(gone()),
        Err(_) => return Err(Stopped::Unavailable),
    }
    let patron = side
        .patrons
        .patron(id)
        .map_err(unavailable)?
        .ok_or_else(gone)?;
    let (loans, now) = (side.loans, side.now);
    let branch = side.branch.unwrap_or(patron.fields.branch);
    let situation = loans
        .situation(id, branch, now)
        .map_err(unavailable)?
        .unwrap_or_default();
    let holds = loans.holds(id, now.date()).map_err(unavailable)?;
    let account = loans.account(id).map_err(unavailable)?;
    let mut numbers = Numbers {
        enrolment_ends: patron.fields.expires,
        waited_for: loans
            .loans_held_by_others(id, now)
            .map_err(unavailable)?
            .len(),
        holds: holds.len(),
        holds_ready: holds
            .iter()
            .filter(|hold| hold.found == Some(Found::Waiting))
            .count(),
        open_charges: account.iter().filter(|line| line.outstanding.0 > 0).count(),
        ..Numbers::default()
    };
    numbers.count(
        &loans
            .loans(id, Some(branch), now.date())
            .map_err(unavailable)?,
        now,
    );
    let told = numbers.told(reference, now.date(), &situation);
    let shown = PatronShown {
        id,
        first_name: patron.fields.called().map(str::to_owned),
        surname: patron.fields.surname,
        cardnumber: patron.fields.cardnumber,
        category: patron.category_name,
        numbers,
        owed: loans.owed(id).map_err(unavailable)?,
        situation,
        restrictions: loans.restrictions(id, now.date()).map_err(unavailable)?,
        read_at: now.clone(),
    };
    Ok((told, Some(Shown::Patron(Box::new(shown)))))
}
