// SPDX-License-Identifier: GPL-3.0-or-later
//! `prepare_renewal`: what the renewal of a patron's loans would give
//! (docs/specs/interface/assistant.md, section 5.9). It renews nothing: what it leaves is
//! a proposal, which only a person's button confirms.

use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::Deserialize;
use serde_json::{Value, json};

use super::patron::{chosen, unavailable};
use super::tools::{Outcome, Refused, Stopped, Toolbox};
use super::{References, Shown};
use crate::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use crate::renewal_rehearsal::{RehearsalRefusal, RehearsedRenewal, RenewalRehearsal};

pub(super) const DESCRIPTION: &str = "Prepares the renewal of the loans of the patron chosen by \
the person: all of them, or only the ones due up to a day. It renews nothing. Elzevir shows the \
person a card with each loan, its new due date, any fine and what would not be renewed, and only \
the button of that card renews. It gives you numbers and dates only.";

pub(super) fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["patron"],
        "properties": {
            "patron": { "type": "string", "description": "A reference from this conversation, such as p1." },
            "due_until": { "type": "string", "description": "Only the loans due up to this day, as YYYY-MM-DD. For the overdue ones, the day before today. Leave it out for all of them." }
        }
    })
}

/// What the model asked.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    patron: String,
    due_until: Option<Date>,
}

/// The renewals of a patron as they would be, for the screen. No Debug, since it says who
/// the person is and what they have.
#[derive(Clone)]
pub struct RenewalShown {
    /// The patron.
    pub patron: PatronId,
    /// Surname.
    pub surname: String,
    /// First name.
    pub first_name: Option<String>,
    /// Library card number.
    pub cardnumber: String,
    /// Only the loans due up to this day entered.
    pub due_until: Option<Date>,
    /// The branch of the desk.
    pub desk: Option<BranchId>,
    /// Each loan, in the order it would be renewed.
    pub loans: Vec<RehearsedRenewal>,
    /// When it was read.
    pub read_at: Zoned,
}

impl RenewalShown {
    /// How many loans would be renewed.
    #[must_use]
    pub fn renewed(&self) -> usize {
        self.loans.iter().filter(|one| one.outcome.is_ok()).count()
    }

    /// The same rehearsal at another moment, to see whether anything changed.
    #[must_use]
    pub const fn rehearsal(&self, at: Zoned) -> RenewalRehearsal {
        RenewalRehearsal {
            patron: self.patron,
            due_until: self.due_until,
            desk: self.desk,
            at,
        }
    }

    /// What the model reads.
    fn told(&self, reference: &str) -> Value {
        let renewed = || {
            self.loans
                .iter()
                .filter_map(|one| one.outcome.as_ref().ok())
        };
        json!({
            "patron": reference,
            "loans": self.loans.len(),
            "would_renew": self.renewed(),
            "first_new_due": renewed().map(|one| one.after).min(),
            "last_new_due": renewed().map(|one| one.after).max(),
            "still_overdue": renewed().filter(|one| one.after < self.read_at.date()).count(),
            "with_a_fine": renewed().filter(|one| one.fine.is_some()).count(),
            "would_not_renew": self.loans.len() - self.renewed(),
            "renewed_so_far": 0,
        })
    }
}

pub(super) fn run(tools: &Toolbox<'_>, references: &References, asked: &Asked) -> Outcome {
    let side = tools.patrons.ok_or(Stopped::Unavailable)?;
    let reference = asked.patron.trim();
    let id = chosen(references, reference)?;
    let gone = || Refused::because("this patron is no longer registered");
    let patron = side
        .patrons
        .patron(id)
        .map_err(unavailable)?
        .ok_or_else(gone)?;
    let rehearsal = RenewalRehearsal {
        patron: id,
        due_until: asked.due_until,
        // The "Renew" button of the patron's record works from the same branch.
        desk: side.branch,
        at: side.now.clone(),
    };
    // Its audit entry is the record of the consultation (item 3).
    let command = CirculationCommand::RehearseRenewals(rehearsal);
    let loans = match side.loans.circulate(side.actor, command) {
        Ok(CirculationOutput::RenewalsRehearsed(loans)) => loans,
        Err(CirculationDeskError::Refused(CirculationRefusal::Rehearsal(
            RehearsalRefusal::TooMany { loans },
        ))) => {
            let refused = json!({
                "error": "too many loans to prepare at once: the patron's record renews them",
                "loans": loans,
            });
            return Err(Refused(refused).into());
        }
        Ok(_) | Err(_) => return Err(Stopped::Unavailable),
    };
    if loans.is_empty() {
        return Err(Refused::because("the patron has no loans that enter").into());
    }
    let shown = RenewalShown {
        patron: id,
        surname: patron.fields.surname,
        first_name: patron.fields.first_name,
        cardnumber: patron.fields.cardnumber,
        due_until: asked.due_until,
        desk: side.branch,
        loans,
        read_at: side.now.clone(),
    };
    Ok((shown.told(reference), Some(Shown::Renewal(Box::new(shown)))))
}
