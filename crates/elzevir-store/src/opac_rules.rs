// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules that hide copies from the public, on SQLite (docs/specs/catalog/
//! opac-visibility.md, items 8 to 17). `opac_rules.sql` holds the views that decide; this
//! module changes the set and announces what the change hides or shows.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::opac_rules::{
    ItemRule, MAX_RULES, OpacRules, OpacRulesCommand, OpacRulesError, OpacRulesRefusal,
    OpacRulesStore, RuleStatus,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};
use rusqlite::types::Type;
use rusqlite::{Connection, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

const fn status_name(status: RuleStatus) -> &'static str {
    match status {
        RuleStatus::Lost => "lost",
        RuleStatus::Damaged => "damaged",
        RuleStatus::Withdrawn => "withdrawn",
        RuleStatus::NotForLoan => "not_for_loan",
        RuleStatus::Restricted => "restricted",
    }
}

/// The two columns of `rule` in `opac_item_rules`.
const fn columns(rule: ItemRule) -> (&'static str, Option<i64>) {
    match rule {
        ItemRule::Status { status, number } => (status_name(status), number),
        ItemRule::HomeBranch(id) => ("home_branch", Some(id.0)),
        ItemRule::HoldingBranch(id) => ("holding_branch", Some(id.0)),
        ItemRule::Sublocation(id) => ("sublocation", Some(id.0)),
        ItemRule::Collection(id) => ("collection", Some(id.0)),
        ItemRule::Policy(id) => ("policy", Some(id.0)),
    }
}

/// The rule of a stored row; `None` for a criterion of a newer build.
fn rule(criterion: &str, value: Option<i64>) -> Option<ItemRule> {
    let status = |status| {
        Some(ItemRule::Status {
            status,
            number: value,
        })
    };
    match criterion {
        "lost" => status(RuleStatus::Lost),
        "damaged" => status(RuleStatus::Damaged),
        "withdrawn" => status(RuleStatus::Withdrawn),
        "not_for_loan" => status(RuleStatus::NotForLoan),
        "restricted" => status(RuleStatus::Restricted),
        "home_branch" => value.map(|id| ItemRule::HomeBranch(BranchId(id))),
        "holding_branch" => value.map(|id| ItemRule::HoldingBranch(BranchId(id))),
        "sublocation" => value.map(|id| ItemRule::Sublocation(SublocationId(id))),
        "collection" => value.map(|id| ItemRule::Collection(CollectionId(id))),
        "policy" => value.map(|id| ItemRule::Policy(PolicyId(id))),
        _ => None,
    }
}

/// The registry a rule names a row of, if any.
const fn registry(rule: ItemRule) -> Option<(&'static str, i64)> {
    match rule {
        ItemRule::Status { .. } => None,
        ItemRule::HomeBranch(id) | ItemRule::HoldingBranch(id) => {
            Some(("SELECT 1 FROM branches WHERE id = ?1", id.0))
        }
        ItemRule::Sublocation(id) => Some(("SELECT 1 FROM sublocations WHERE id = ?1", id.0)),
        ItemRule::Collection(id) => Some(("SELECT 1 FROM collections WHERE id = ?1", id.0)),
        ItemRule::Policy(id) => Some(("SELECT 1 FROM circulation_policies WHERE id = ?1", id.0)),
    }
}

fn check(connection: &Connection, rules: &[ItemRule]) -> Result<(), CommandFailed<WriteRefusal>> {
    let refused = |refusal| CommandFailed::Rejected(WriteRefusal::OpacRules(refusal));
    if rules.len() > MAX_RULES {
        return Err(refused(OpacRulesRefusal::TooMany {
            given: rules.len(),
            limit: MAX_RULES,
        }));
    }
    for &rule in rules {
        if let ItemRule::Status {
            status,
            number: Some(0),
        } = rule
        {
            return Err(refused(OpacRulesRefusal::NoStatus(status)));
        }
        if let Some((sql, id)) = registry(rule)
            && !crate::catalog::exists(connection, sql, id)?
        {
            return Err(refused(OpacRulesRefusal::Unregistered(rule)));
        }
    }
    Ok(())
}

/// What the public does not see at one moment.
struct Hidden {
    /// The hidden Items, each with its Instance.
    items: BTreeMap<i64, i64>,
    instances: BTreeSet<i64>,
}

fn hidden(connection: &Connection) -> rusqlite::Result<Hidden> {
    Ok(Hidden {
        items: connection
            .prepare_cached("SELECT id, instance_id FROM opac_hidden_items")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?,
        instances: connection
            .prepare_cached("SELECT id FROM opac_hidden_instances")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?,
    })
}

/// Applies an OPAC rules command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &OpacRulesCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let OpacRulesCommand::Save {
        rules,
        hide_emptied_records,
        row_version,
    } = command;
    check(connection, rules)?;
    let before = hidden(connection).map_err(StoreError::from)?;
    let changed = connection
        .execute(
            "UPDATE opac_settings SET hide_emptied_records = ?1, row_version = row_version + 1
             WHERE id = 1 AND row_version = ?2",
            params![hide_emptied_records, row_version],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(CommandFailed::Rejected(WriteRefusal::OpacRules(
            OpacRulesRefusal::Stale,
        )));
    }
    replace(connection, rules).map_err(StoreError::from)?;
    let after = hidden(connection).map_err(StoreError::from)?;
    announce(connection, &before, &after).map_err(StoreError::from)?;
    Ok(WriteOutput::OpacRules)
}

fn replace(connection: &Connection, rules: &[ItemRule]) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM opac_item_rules", [])?;
    let mut insert =
        connection.prepare("INSERT INTO opac_item_rules (criterion, value) VALUES (?1, ?2)")?;
    for rule in rules.iter().collect::<BTreeSet<_>>() {
        let (criterion, value) = columns(*rule);
        insert.execute(params![criterion, value])?;
    }
    Ok(())
}

/// Notes every Instance whose visible Items or whose own visibility changed, for the
/// index (item 13) and for OAI-PMH (item 14).
fn announce(connection: &Connection, before: &Hidden, after: &Hidden) -> rusqlite::Result<()> {
    let hid = |from: &Hidden, to: &Hidden| -> BTreeSet<i64> {
        to.items
            .iter()
            .filter(|(item, _)| !from.items.contains_key(item))
            .map(|(_, instance)| *instance)
            .collect()
    };
    let newly_hidden = hid(before, after);
    let turned: BTreeSet<i64> = before
        .instances
        .symmetric_difference(&after.instances)
        .copied()
        .collect();
    let mut reindexed = connection
        .prepare("INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (?1)")?;
    for instance in hid(after, before)
        .iter()
        .chain(&newly_hidden)
        .chain(&turned)
    {
        reindexed.execute([instance])?;
    }
    let mut copies =
        connection.prepare("INSERT OR IGNORE INTO opac_copy_changes (instance_id) VALUES (?1)")?;
    for instance in &newly_hidden {
        copies.execute([instance])?;
    }
    let mut dated = connection.prepare(
        "UPDATE instance_datestamps SET changed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE instance_id = ?1",
    )?;
    for instance in &turned {
        dated.execute([instance])?;
    }
    Ok(())
}

fn unavailable(error: &rusqlite::Error) -> OpacRulesError {
    OpacRulesError::Unavailable(error.to_string())
}

fn read(connection: &Connection) -> rusqlite::Result<OpacRules> {
    let mut rules = connection
        .prepare_cached("SELECT criterion, value FROM opac_item_rules")?
        .query_map([], |row| {
            let criterion: String = row.get(0)?;
            rule(&criterion, row.get(1)?).ok_or_else(|| {
                rusqlite::Error::InvalidColumnType(0, "criterion".to_owned(), Type::Text)
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rules.sort_unstable();
    connection.query_row(
        "SELECT hide_emptied_records, row_version FROM opac_settings WHERE id = 1",
        [],
        |row| {
            Ok(OpacRules {
                rules,
                hide_emptied_records: row.get(0)?,
                row_version: row.get(1)?,
            })
        },
    )
}

impl OpacRulesStore for ElzevirStore {
    fn opac_rules(&self) -> Result<OpacRules, OpacRulesError> {
        self.readers().read(read).map_err(|e| unavailable(&e))
    }

    fn change_opac_rules(
        &self,
        actor: StaffId,
        command: OpacRulesCommand,
    ) -> Result<(), OpacRulesError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::OpacRules(command))
            .map_err(|error| match error {
                SubmitError::Busy => OpacRulesError::Busy,
                SubmitError::Closed => OpacRulesError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(_) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::OpacRules(refusal))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(OpacRulesError::Denied)
            }
            Err(failure) => Err(OpacRulesError::Unavailable(failure.to_string())),
        }
    }
}
