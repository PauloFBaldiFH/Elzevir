// SPDX-License-Identifier: GPL-3.0-or-later
//! The due date before the checkout (docs/specs/circulation/checkout.md, items 30 to 32),
//! read through the pool by the same rule, calendar and choices the checkout reads in the
//! writer.

use elzevir_app::loans::DuePreview;
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::checkout::loan_rule;
use elzevir_domain::circulation::checkout_due;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rule_branch::{ItemPlaces, Places};
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension};

use crate::calendar::{read_calendar, read_hours};
use crate::circulation_rules::read_rules;
use crate::loans::{USE_DAYS_MODE, find_item, find_patron};
use crate::rental_fees::LentBy;

/// The policy of most of the latest 200 loans or, before the first loan, of most of the
/// first 200 Items: a bounded read, however large the collection.
fn usual_policy(connection: &Connection) -> rusqlite::Result<Option<PolicyId>> {
    for latest in [
        "SELECT items.policy_id FROM (SELECT item_id FROM loans ORDER BY id DESC LIMIT 200) latest
         JOIN items ON items.id = latest.item_id
         GROUP BY items.policy_id ORDER BY count(*) DESC, items.policy_id LIMIT 1",
        "SELECT policy_id FROM (SELECT policy_id FROM items ORDER BY id LIMIT 200)
         GROUP BY policy_id ORDER BY count(*) DESC, policy_id LIMIT 1",
    ] {
        let found = connection
            .prepare_cached(latest)?
            .query_row([], |row| row.get(0).map(PolicyId))
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// The due date a checkout to `patron` at `now` would give.
pub(crate) fn read(
    connection: &Connection,
    (patron, desk): (PatronId, BranchId),
    barcode: Option<&str>,
    (now, choices): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<DuePreview>> {
    let Some((category, expires)) = find_patron(connection, patron)? else {
        return Ok(None);
    };
    // The rules are those a checkout would follow (branch-rules.md, item 3).
    let patron_branch = crate::loan_branch::of_patron(connection, patron)?;
    let branches = choices.loan_branches();
    let lent = match barcode {
        Some(barcode) => find_item(connection, barcode.trim(), now.date())?.map(|item| {
            let rules = item.rules_branch(branches, patron_branch, desk);
            (rules, item.policy)
        }),
        None => usual_policy(connection)?.map(|policy| {
            // No Item yet: one of the desk's branch, on its shelf.
            let there = Places {
                item: ItemPlaces {
                    home: desk,
                    holding: desk,
                },
                patron: patron_branch,
                desk: Some(desk),
            };
            (branches.now(&there), policy)
        }),
    };
    let Some((branch, policy)) = lent else {
        return Ok(None);
    };
    let scope = RuleScopeKey {
        branch: Some(branch),
        category: Some(category),
        policy: Some(policy),
    };
    let rules = read_rules(connection)?;
    let rule = loan_rule(&rules, &scope, USE_DAYS_MODE);
    let calendar = read_calendar(connection, branch.0)?;
    let hours = read_hours(connection, branch.0)?;
    let period = choices.due_date(&rule, (&calendar, &hours), Some(expires));
    let Ok(due) = checkout_due(now, &period) else {
        return Ok(None);
    };
    let lent = LentBy {
        rules: &rules,
        at: scope,
        desk: Some(desk),
        calendar: &calendar,
    };
    let rental = lent.fees((now, &due), choices);
    let policy = connection.query_row(
        "SELECT name FROM circulation_policies WHERE id = ?1",
        [policy.0],
        |row| row.get(0),
    )?;
    Ok(Some(DuePreview {
        policy,
        due,
        rental,
    }))
}
