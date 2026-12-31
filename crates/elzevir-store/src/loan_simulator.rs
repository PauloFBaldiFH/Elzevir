// SPDX-License-Identifier: GPL-3.0-or-later
//! What a checkout would give, read through the pool by what the checkout itself reads in the
//! writer (docs/specs/circulation/loan-simulator.md).

use elzevir_app::circulation_rules::CirculationRefusal;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::loan_simulator::{
    Answer, Borrower, Lent, NothingToSimulate, Simulated, SimulatedLoan,
};
use elzevir_app::loans::{CheckoutRefusal, CheckoutRequest};
use elzevir_app::staff::StaffId;
use elzevir_domain::calendar::Calendar;
use elzevir_domain::checkout::{LimitQuery, loan_rule, too_many};
use elzevir_domain::circulation::checkout_due;
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::due_date::LibraryHours;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rule_branch::{ItemPlaces, Places};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::Connection;

use crate::CommandFailed;
use crate::calendar::{read_calendar, read_hours};
use crate::circulation_rules::read_rules;
use crate::loans::{USE_DAYS_MODE, find_item, find_patron, would_be_due};

/// What simulating `loan` finds, or why there is nothing to simulate.
pub(crate) fn read(
    connection: &Connection,
    loan: &SimulatedLoan,
    choices: &CirculationPolicy,
) -> rusqlite::Result<Result<Simulated, NothingToSimulate>> {
    let (category, expires) = match loan.borrower {
        Borrower::Category(category) => (category, None),
        Borrower::Patron(patron) => match find_patron(connection, patron)? {
            Some((category, expires)) => (category, Some(expires)),
            None => return Ok(Err(NothingToSimulate::UnknownPatron)),
        },
    };
    // The rules are those a checkout would follow (branch-rules.md, item 3). Without a patron,
    // it is one of the desk's branch; without an Item, one on the shelf there.
    let patron_branch = match loan.borrower {
        Borrower::Category(_) => loan.desk,
        Borrower::Patron(patron) => crate::loan_branch::of_patron(connection, patron)?,
    };
    let branches = choices.loan_branches();
    let (branch, policy) = match &loan.lent {
        Lent::Policy(policy) => {
            let there = Places {
                item: ItemPlaces {
                    home: loan.desk,
                    holding: loan.desk,
                },
                patron: patron_branch,
                desk: Some(loan.desk),
            };
            (branches.now(&there), *policy)
        }
        Lent::Item(barcode) => match find_item(connection, barcode.trim(), loan.at.date())? {
            Some(item) => {
                let rules = item.rules_branch(branches, patron_branch, loan.desk);
                (rules, item.policy)
            }
            None => return Ok(Err(NothingToSimulate::UnknownBarcode)),
        },
    };
    let scope = RuleScopeKey {
        branch: Some(branch),
        category: Some(category),
        policy: Some(policy),
    };
    let rules = read_rules(connection)?;
    let calendar = read_calendar(connection, branch.0)?;
    let hours = read_hours(connection, branch.0)?;
    let by_rules = |calendar: &Calendar| {
        let when = (calendar, &hours);
        due_by_the_rules(&rules, &scope, (when, expires), (&loan.at, choices))
    };
    let regular = by_rules(&calendar);
    let (answer, due) =
        if let (Borrower::Patron(patron), Lent::Item(barcode)) = (loan.borrower, &loan.lent) {
            let request = CheckoutRequest {
                patron,
                barcode: barcode.clone(),
                desk: loan.desk,
                on_site: false,
                confirmed: false,
                exception: None,
                keep_loan_period: false,
                chosen_due: None,
                automatic_renewal: false,
                later_in_list: false,
                at: loan.at.clone(),
            };
            let (answer, due) = of_the_desk(connection, (request, loan.by), choices)?;
            (answer, due.or_else(|| regular.clone()))
        } else {
            let query = LimitQuery {
                branch,
                category,
                policy,
                on_site: false,
                switching_on_site: false,
                on_site_counts_as_normal: choices.on_site_counts_in_limit().value,
            };
            // Without a loan, only a limit of none is reached.
            let answer = if too_many(&rules, &query, &[]).is_some() {
                Answer::NoLoans
            } else {
                Answer::ByTheRules
            };
            (answer, regular.clone())
        };
    let open = by_rules(&Calendar::always_open());
    Ok(Ok(Simulated {
        scope,
        answer,
        due,
        without_closed_days: open.filter(|open| regular.as_ref() != Some(open)),
    }))
}

/// The due date of the period, as the checkout computes it.
fn due_by_the_rules(
    rules: &[CirculationRule],
    scope: &RuleScopeKey,
    (when, expires): ((&Calendar, &LibraryHours), Option<Date>),
    (at, choices): (&Zoned, &CirculationPolicy),
) -> Option<Zoned> {
    let rule = loan_rule(rules, scope, USE_DAYS_MODE);
    checkout_due(at, &choices.due_date(&rule, when, expires)).ok()
}

/// What the desk would answer to `request`, and the due date once whatever it asks to confirm
/// is confirmed; none where it refuses or asks for an exception, which only a person opens.
fn of_the_desk(
    connection: &Connection,
    (mut request, by): (CheckoutRequest, Option<StaffId>),
    choices: &CirculationPolicy,
) -> rusqlite::Result<(Answer, Option<Zoned>)> {
    let actor = by.map(|staff| staff.0);
    let refusal = match would_be_due(connection, (&request, actor), choices) {
        Ok(due) => return Ok((Answer::Lends, Some(due))),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => refusal,
        Err(failed) => return Err(unexpected(&failed)),
    };
    let asks = matches!(
        refusal,
        CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(_))
    );
    let due = if asks {
        request.confirmed = true;
        match would_be_due(connection, (&request, actor), choices) {
            Ok(due) => Some(due),
            Err(CommandFailed::Rejected(_)) => None,
            Err(failed) => return Err(unexpected(&failed)),
        }
    } else {
        None
    };
    Ok((Answer::Stops(refusal), due))
}

/// A failure that is not of a rule, as the reader's own.
fn unexpected(failed: &CommandFailed<WriteRefusal>) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(failed.to_string().into())
}
