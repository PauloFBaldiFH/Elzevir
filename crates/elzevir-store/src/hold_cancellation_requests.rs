// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.request_hold_cancellation`: a patron asks the library to cancel their hold waiting
//! for pickup, and the check-in of its Item cancels it (docs/specs/circulation/holds.md,
//! items 41 to 46).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::holds::{CancelledOnRequest, GivingUp, HoldCancellationRequest, HoldRefused};
use elzevir_domain::catalog::{BranchId, ItemId, PolicyId};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::hold::{Found, HoldId, may_ask_to_cancel};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rule_branch::HoldRules;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::circulation_rules::read_rules;
use crate::course_rules::current_policy;
use crate::holds::{end_hold, fix_priority};
use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: HoldRefused) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(refusal)))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies `circ.request_hold_cancellation`: keeps the patron's request, or the one they
/// already made.
///
/// Koha: `opac/opac-modrequest.pl`, `cud-request_cancellation`;
/// `Koha::Hold::add_cancellation_request`
pub(crate) fn request(
    connection: &Connection,
    request: &HoldCancellationRequest,
    policy: &CirculationPolicy,
) -> Applied {
    let rules = read_rules(connection).map_err(storage)?;
    let giving_up = connection
        .query_row(
            "SELECT h.found, r.hold_id IS NOT NULL, p.branch_id, p.category_id, i.policy_id,
                    i.home_branch, h.item_id
             FROM holds h
             JOIN patrons p ON p.id = h.patron_id
             LEFT JOIN items i ON i.id = h.item_id
             LEFT JOIN hold_cancellation_requests r ON r.hold_id = h.id
             WHERE h.id = ?1 AND h.patron_id = ?2",
            params![request.hold.0, request.patron.0],
            |row| {
                let rules = (&rules[..], policy.hold_rules_of().value);
                giving_up((connection, row), rules, 0, request.at.date())
            },
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(HoldRefused::UnknownHold))?;
    match giving_up {
        GivingUp::Ask | GivingUp::Asked => {}
        // The library chose which holds a terminal asks about (sip2.md, item 46).
        GivingUp::Cancel | GivingUp::AtTheDesk if request.at_terminal => {}
        GivingUp::Cancel => return Err(refused(HoldRefused::NotSetAside)),
        GivingUp::AtTheDesk => return Err(refused(HoldRefused::SetAside)),
    }
    // Asking again keeps the first request (item 43; DEV-0010).
    connection
        .execute(
            "INSERT INTO hold_cancellation_requests (hold_id, requested_at) VALUES (?1, ?2)
             ON CONFLICT (hold_id) DO NOTHING",
            params![request.hold.0, request.at.to_string()],
        )
        .map_err(storage)?;
    Ok(WriteOutput::Circulation(
        CirculationOutput::HoldCancellationRequested,
    ))
}

/// What the patron may do to give the hold up, from seven columns starting at `first`:
/// `found`, whether they asked, the patron's branch and category, and the Item's policy, home
/// branch and number, which a hold with no Item lacks. The policy is the one the Item is lent
/// by on `today`.
pub(crate) fn giving_up(
    (connection, row): (&Connection, &rusqlite::Row<'_>),
    (rules, rules_of): (&[CirculationRule], HoldRules),
    first: usize,
    today: Date,
) -> rusqlite::Result<GivingUp> {
    let found: Option<String> = row.get(first)?;
    let branch = row.get(first + 2).map(BranchId)?;
    let category = row.get(first + 3).map(PatronCategoryId)?;
    let own = row.get::<_, Option<i64>>(first + 4)?.map(PolicyId);
    let home = row.get::<_, Option<i64>>(first + 5)?.map(BranchId);
    let item = row.get::<_, Option<i64>>(first + 6)?.map(ItemId);
    let policy = item
        .zip(own)
        .map(|(item, own)| current_policy(connection, item, own, today))
        .transpose()?;
    let may_ask = policy.zip(home).is_some_and(|(policy, home)| {
        let at = RuleScopeKey {
            branch: Some(rules_of.branch(home, branch)),
            category: Some(category),
            policy: Some(policy),
        };
        may_ask_to_cancel(rules, &at)
    });
    Ok(GivingUp::of(
        found.as_deref().and_then(Found::from_code),
        row.get(first + 1)?,
        may_ask,
    ))
}

/// Cancels the hold that waits for `item` when its patron asked for that, before the
/// check-in looks for a hold the Item answers (holds.md, item 44).
///
/// Koha: `circ/returns.pl`; `C4::SIP::ILS::Transaction::Checkin::do_checkin`
pub(crate) fn cancel_at_checkin(
    connection: &Connection,
    item: i64,
    at: &Zoned,
) -> rusqlite::Result<Option<CancelledOnRequest>> {
    let asked: Option<(i64, i64, i64)> = connection
        .query_row(
            "SELECT h.id, h.patron_id, h.instance_id
             FROM holds h JOIN hold_cancellation_requests r ON r.hold_id = h.id
             WHERE h.item_id = ?1 AND h.found = 'W'",
            [item],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((hold, patron, instance)) = asked else {
        return Ok(None);
    };
    end_hold(connection, hold, &at.to_string(), ("CANCELLED", None))?;
    fix_priority(connection, instance)?;
    Ok(Some(CancelledOnRequest {
        hold: HoldId(hold),
        patron: PatronId(patron),
    }))
}
