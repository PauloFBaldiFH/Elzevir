// SPDX-License-Identifier: GPL-3.0-or-later
//! `patrons.migrate_koha_rules`: Koha's circulation rules, each set as `circ.set_rules`
//! sets it, with its scope found by Koha's codes (docs/specs/migration/koha-cutover.md,
//! item 7a).

use elzevir_app::branch_groups::{GroupContent, MAX_NAME_CHARS};
use elzevir_app::circulation_rules::{OverdueNoticeRule, RuleChange};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::desk_statuses::DeskStatusRule;
use elzevir_app::koha_migration::{
    KohaDesk, KohaOverdueRule, KohaRule, KohaRulesBatch, KohaRulesMigrated, OverdueLeftover,
    RuleLeftover,
};
use elzevir_app::patrons::PatronOutput;
use elzevir_app::tasks::Task;
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::PatronCategoryId;
use rusqlite::Connection;

use crate::koha_migration::{Keyed, key};
use crate::places::{Coded, by_code};
use crate::{CommandFailed, StoreError};

/// The runs Koha's own daily cron makes in every library and that must not happen twice on
/// the day of the switch (koha-cutover.md, item 7h).
///
/// Koha: `automatic_renewals.pl`, `overdue_notices.pl`, `advance_notices.pl` and
/// `membership_expiry.pl` in `debian/koha-common.cron.daily`.
const KOHA_DAILY_RUNS: [Task; 4] = [
    Task::AutoRenewals,
    Task::OverdueNotices,
    Task::DueNotices,
    Task::ExpiryNotices,
];

/// Creates the desks Koha has, each at its branch; one of the same name there is kept.
fn desks(
    connection: &Connection,
    desks: &[KohaDesk],
    done: &mut KohaRulesMigrated,
) -> Result<(), CommandFailed<WriteRefusal>> {
    for desk in desks {
        let branch = by_code(connection, Coded::Branch, &desk.branch)?.map(BranchId);
        let made = match branch {
            Some(branch) => crate::branch_desks::create_new(connection, (&desk.name, branch))
                .map_err(StoreError::from)?,
            None => false,
        };
        if made {
            done.desks += 1;
        } else {
            done.desks_kept.push(desk.name.clone());
        }
    }
    Ok(())
}

/// Sets every rule whose scope the Elzevir has; a rule it cannot take is left out alone.
pub(crate) fn apply(
    connection: &Connection,
    batch: &KohaRulesBatch,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    // Nor would a choice of the profile the installation applied.
    crate::library_profiles::forget_origin(connection)?;
    let mut done = KohaRulesMigrated {
        // A general rule Koha does not have would decide loans Koha leaves without one.
        starting_rules_removed: crate::starting_rules::remove(connection)?,
        ..KohaRulesMigrated::default()
    };
    for rule in &batch.rules {
        let scope = match scope(connection, rule)? {
            Ok(scope) => scope,
            Err(why) => {
                done.left.push((rule.id, why));
                continue;
            }
        };
        let change = RuleChange {
            scope,
            values: vec![(rule.name.clone(), Some(rule.value.clone()))],
        };
        match crate::circulation_rules::set_rules(connection, &change) {
            Ok(_) => done.rules += 1,
            // The plan already checked the rule; a refusal here is the writer's own.
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(_))) => {
                done.left.push((rule.id, RuleLeftover::BadValue));
            }
            Err(other) => return Err(other),
        }
    }
    for limit in &batch.transfer_limits {
        let from = by_code(connection, Coded::Branch, &limit.from)?;
        let to = by_code(connection, Coded::Branch, &limit.to)?;
        let policy = by_code(connection, Coded::Policy, &limit.item_type)?;
        let (Some(from), Some(to), Some(policy)) = (from, to, policy) else {
            done.transfer_limits_unknown += 1;
            continue;
        };
        // A rerun finds the limit already there and keeps it.
        let added = connection
            .execute(
                "INSERT OR IGNORE INTO transfer_limits (policy_id, from_branch, to_branch)
                 VALUES (?1, ?2, ?3)",
                rusqlite::params![policy, from, to],
            )
            .map_err(StoreError::from)?;
        done.transfer_limits += added;
    }
    for group in &batch.branch_groups {
        if branch_group(connection, group)? {
            done.branch_groups += 1;
        } else {
            done.branch_groups_kept.push(group.name.clone());
        }
    }
    desks(connection, &batch.desks, &mut done)?;
    pull_order(connection, &batch.pull_order, &mut done)?;
    for loss in &batch.loss_charges {
        if let Some(policy) = by_code(connection, Coded::Policy, &loss.item_type)? {
            crate::loss_charges::write(connection, PolicyId(policy), &loss.charge)
                .map_err(StoreError::from)?;
            done.loss_charges += 1;
        }
    }
    for status in &batch.desk_statuses {
        let policy = match &status.item_type {
            Some(code) => by_code(connection, Coded::Policy, code)?.map(|id| Some(PolicyId(id))),
            None => Some(None),
        };
        if let Some(policy) = policy {
            let rule = DeskStatusRule {
                policy,
                ..status.rule
            };
            crate::desk_statuses::write(connection, &rule).map_err(StoreError::from)?;
            done.desk_statuses += 1;
        } else {
            done.desk_statuses_unknown += 1;
        }
    }
    for status in &batch.statuses_without_holds {
        crate::desk_statuses::write_fills(connection, *status, false).map_err(StoreError::from)?;
    }
    for status in &batch.statuses_read_here {
        crate::desk_statuses::write_read_here(connection, *status, true)
            .map_err(StoreError::from)?;
    }
    for rule in &batch.overdue_rules {
        match set_overdue_rule(connection, rule)? {
            Ok(()) => done.overdue_rules += 1,
            Err(why) => done.overdue_left.push((rule.id, why)),
        }
    }
    // Koha's cron already went through this day; the Elzevir's first run is tomorrow's.
    if let Some(day) = batch.notified_by_koha {
        for task in KOHA_DAILY_RUNS {
            // Without a rule from Koha, no overdue notice of the day is Koha's.
            if task != Task::OverdueNotices || done.overdue_rules > 0 {
                crate::notices::first_run_today(connection, task.as_str(), day)
                    .map_err(StoreError::from)?;
            }
        }
    }
    Ok(PatronOutput::KohaRulesMigrated(done))
}

/// Makes a group of branches of Koha's (branch-groups.md, item 19), unless a group has its
/// name, which a rerun or the staff made, or no branch of it is here. Says whether it did.
fn branch_group(
    connection: &Connection,
    group: &elzevir_app::koha_migration::KohaBranchGroup,
) -> Result<bool, CommandFailed<WriteRefusal>> {
    let mut branches = Vec::new();
    for code in &group.branches {
        branches.extend(by_code(connection, Coded::Branch, code)?.map(BranchId));
    }
    let content = GroupContent {
        name: group.name.chars().take(MAX_NAME_CHARS).collect(),
        holds: group.holds,
        returns: group.returns,
        public_search: group.public_search,
        staff_search: group.staff_search,
        patrons_seen: group.patrons_seen,
        items_changed: group.items_changed,
        branches,
    };
    crate::branch_groups::create_new(connection, &content)
        .map_err(|error| StoreError::from(error).into())
}

/// Gives the network Koha's order of who pulls, unless it already has one: an order put right
/// here is not undone by a second run (holds-to-pull.md, item 29).
fn pull_order(
    connection: &Connection,
    codes: &[String],
    done: &mut KohaRulesMigrated,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if codes.is_empty()
        || crate::hold_designations::has_order(connection).map_err(StoreError::from)?
    {
        return Ok(());
    }
    let mut order = Vec::new();
    for code in codes {
        match by_code(connection, Coded::Branch, code)? {
            Some(branch) => order.push(BranchId(branch)),
            None => done.pull_order_unknown.push(code.clone()),
        }
    }
    if order.is_empty() {
        return Ok(());
    }
    done.pull_order = order.len();
    done.pull_order_last =
        crate::hold_designations::store_order(connection, &order).map_err(StoreError::from)?;
    Ok(())
}

/// Sets one overdue notice rule as `circ.set_overdue_notice_rules` does, unless its scope
/// is unknown or has a rule (item 7d).
fn set_overdue_rule(
    connection: &Connection,
    rule: &KohaOverdueRule,
) -> Result<Result<(), OverdueLeftover>, CommandFailed<WriteRefusal>> {
    let branch = match &rule.branch {
        None => None,
        Some(code) => match by_code(connection, Coded::Branch, code)? {
            Some(id) => Some(BranchId(id)),
            None => return Ok(Err(OverdueLeftover::UnknownBranch)),
        },
    };
    let Some(category) = key(connection, Keyed::Category, &rule.category)? else {
        return Ok(Err(OverdueLeftover::UnknownCategory));
    };
    let there: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM overdue_notice_rules
                            WHERE branch_id IS ?1 AND category_id = ?2)",
            rusqlite::params![branch.map(|id| id.0), category],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if there {
        return Ok(Err(OverdueLeftover::AlreadyThere));
    }
    let rule = OverdueNoticeRule {
        branch,
        category: PatronCategoryId(category),
        levels: rule.levels.clone(),
        read: None,
    };
    match crate::notices::set_rule(connection, &rule) {
        Ok(_) => Ok(Ok(())),
        // The plan already checked the levels; a refusal here is the writer's own.
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(_))) => {
            Ok(Err(OverdueLeftover::Days))
        }
        Err(other) => Err(other),
    }
}

fn scope(
    connection: &Connection,
    rule: &KohaRule,
) -> Result<Result<RuleScopeKey, RuleLeftover>, StoreError> {
    let branch = match &rule.branch {
        None => None,
        Some(code) => match by_code(connection, Coded::Branch, code)? {
            Some(id) => Some(BranchId(id)),
            None => return Ok(Err(RuleLeftover::UnknownBranch)),
        },
    };
    let category = match &rule.category {
        None => None,
        Some(code) => match key(connection, Keyed::Category, code)? {
            Some(id) => Some(PatronCategoryId(id)),
            None => return Ok(Err(RuleLeftover::UnknownCategory)),
        },
    };
    let policy = match &rule.item_type {
        None => None,
        Some(code) => match by_code(connection, Coded::Policy, code)? {
            Some(id) => Some(PolicyId(id)),
            None => return Ok(Err(RuleLeftover::UnknownItemType)),
        },
    };
    Ok(Ok(RuleScopeKey {
        branch,
        category,
        policy,
    }))
}
