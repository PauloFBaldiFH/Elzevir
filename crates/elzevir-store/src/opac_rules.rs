// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules that hide copies from the public, on SQLite (docs/specs/catalog/
//! opac-visibility.md, items 8 to 17). `opac_rules.sql` holds the views that decide; this
//! module changes the set and announces what the change hides or shows.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::opac_rules::{
    HiddenCount, ItemRule, MAX_RULES, OpacRules, OpacRulesCommand, OpacRulesError,
    OpacRulesRefusal, OpacRulesStore, OpacSight,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use rusqlite::types::Type;
use rusqlite::{Connection, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// Keeps whether the public sees `instance` before the command takes its Items away without
/// deleting them, for the bin to say so (docs/specs/catalog/record-bin.md, item 58). The
/// triggers do it for an Item that is deleted.
pub(crate) fn remember_visibility(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "INSERT OR IGNORE INTO opac_record_changes (instance_id, was_hidden)
             SELECT ?1, EXISTS (SELECT 1 FROM opac_hidden_instances WHERE id = ?1)
             WHERE EXISTS (SELECT 1 FROM opac_item_rules)",
        )?
        .execute([instance.0])
        .map(|_| ())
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

fn check(
    connection: &Connection,
    rules: &[ItemRule],
    exempt: &[PatronCategoryId],
) -> Result<(), CommandFailed<WriteRefusal>> {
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
    let category = "SELECT 1 FROM patron_categories WHERE id = ?1";
    for &id in exempt {
        if !crate::catalog::exists(connection, category, id.0)? {
            return Err(refused(OpacRulesRefusal::UnknownCategory(id)));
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
        exempt_categories,
        row_version,
    } = command;
    check(connection, rules, exempt_categories)?;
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
    exempt(connection, exempt_categories).map_err(StoreError::from)?;
    Ok(WriteOutput::OpacRules)
}

fn replace(connection: &Connection, rules: &[ItemRule]) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM opac_item_rules", [])?;
    let mut insert =
        connection.prepare("INSERT INTO opac_item_rules (criterion, value) VALUES (?1, ?2)")?;
    for rule in rules.iter().collect::<BTreeSet<_>>() {
        let (criterion, value) = rule.parts();
        insert.execute(params![criterion, value])?;
    }
    Ok(())
}

/// Keeps the patron categories that see what the rules hide. They change what no one
/// else sees, so no datestamp moves. The first ones reindex what the rules hide, since a
/// document written before there were such categories says that only the staff finds it.
fn exempt(connection: &Connection, categories: &[PatronCategoryId]) -> rusqlite::Result<()> {
    let had = connection.execute("DELETE FROM opac_exempt_categories", [])?;
    let mut insert = connection
        .prepare("INSERT OR IGNORE INTO opac_exempt_categories (category_id) VALUES (?1)")?;
    for category in categories {
        insert.execute([category.0])?;
    }
    if had == 0 && !categories.is_empty() {
        connection.execute(
            "INSERT OR IGNORE INTO availability_changes (instance_id)
             SELECT id FROM opac_hidden_instances UNION
             SELECT instance_id FROM opac_hidden_items",
            [],
        )?;
    }
    Ok(())
}

/// Has the index read again every Instance hidden by its own flag: a computer that shows
/// them finds one only through a document that says so
/// (docs/specs/catalog/opac-visibility.md, item 31).
pub(crate) fn flagged_again(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT OR IGNORE INTO availability_changes (instance_id)
         SELECT id FROM instances WHERE opac_hidden = 1",
        [],
    )?;
    Ok(())
}

/// Runs `change`, which may change what the public finds, and announces every Instance it
/// hid or showed.
pub(crate) fn with_records_turned<T>(
    connection: &Connection,
    change: impl FnOnce() -> rusqlite::Result<T>,
) -> Result<T, StoreError> {
    let before = hidden(connection)?;
    let changed = change()?;
    announce(connection, &before, &hidden(connection)?)?;
    Ok(changed)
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
            ItemRule::from_parts(&criterion, row.get(1)?).ok_or_else(|| {
                rusqlite::Error::InvalidColumnType(0, "criterion".to_owned(), Type::Text)
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rules.sort_unstable();
    let exempt_categories = connection
        .prepare_cached("SELECT category_id FROM opac_exempt_categories ORDER BY category_id")?
        .query_map([], |row| row.get(0).map(PatronCategoryId))?
        .collect::<Result<_, _>>()?;
    connection.query_row(
        "SELECT hide_emptied_records, row_version FROM opac_settings WHERE id = 1",
        [],
        |row| {
            Ok(OpacRules {
                rules,
                hide_emptied_records: row.get(0)?,
                exempt_categories,
                row_version: row.get(1)?,
            })
        },
    )
}

/// A `count(*)`, never negative.
fn counted(count: i64) -> u64 {
    u64::try_from(count).unwrap_or(0)
}

/// The query of a view, as the database holds it.
pub(crate) fn view(connection: &Connection, name: &str) -> rusqlite::Result<String> {
    let sql: String = connection.query_row(
        "SELECT sql FROM sqlite_schema WHERE type = 'view' AND name = ?1",
        [name],
        |row| row.get(0),
    )?;
    sql.split_once(" AS\n")
        .map(|(_, query)| query.to_owned())
        .ok_or_else(|| rusqlite::Error::InvalidColumnName(name.to_owned()))
}

/// What `rules` would hide (item 18). The queries of the two views read these rules in
/// place of the saved ones, since a name of the `WITH` hides the table or view of the same
/// name: the preview cannot say other than what saving does. The rules are parameters;
/// the text comes from this program's own schema.
fn hidden_by(
    connection: &Connection,
    rules: &[ItemRule],
    hide_emptied_records: Option<bool>,
) -> rusqlite::Result<HiddenCount> {
    let rules: Vec<_> = rules.iter().map(|rule| rule.parts()).collect();
    let rules = serde_json::to_string(&rules)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    let items = view(connection, "opac_hidden_items")?;
    let instances = view(connection, "opac_hidden_instances")?;
    connection.query_row(
        &format!(
            "WITH opac_item_rules (criterion, value) AS MATERIALIZED (
                 SELECT value ->> 0, value ->> 1 FROM json_each(?1)),
             opac_settings (hide_emptied_records) AS (SELECT ?2),
             opac_hidden_items (id, instance_id) AS MATERIALIZED ({items}),
             opac_hidden_instances (id) AS ({instances})
             SELECT (SELECT count(*) FROM opac_hidden_items),
                    (SELECT count(*) FROM opac_hidden_instances h
                     JOIN instances i ON i.id = h.id WHERE i.opac_hidden = 0)"
        ),
        params![rules, hide_emptied_records],
        |row| {
            Ok(HiddenCount {
                copies: counted(row.get(0)?),
                records: counted(row.get(1)?),
            })
        },
    )
}

/// How many Items have each status number, branch, place, collection and policy.
fn copies_by_rule(connection: &Connection) -> rusqlite::Result<BTreeMap<ItemRule, u64>> {
    let mut found = BTreeMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT 'lost', lost, count(*) FROM items WHERE lost <> 0 GROUP BY lost
         UNION ALL
         SELECT 'damaged', damaged, count(*) FROM items WHERE damaged <> 0 GROUP BY damaged
         UNION ALL
         SELECT 'withdrawn', withdrawn, count(*) FROM items
             WHERE withdrawn <> 0 GROUP BY withdrawn
         UNION ALL
         SELECT 'not_for_loan', not_for_loan, count(*) FROM items
             WHERE not_for_loan <> 0 GROUP BY not_for_loan
         UNION ALL
         SELECT 'restricted', restricted, count(*) FROM items
             WHERE restricted <> 0 GROUP BY restricted
         UNION ALL
         SELECT 'home_branch', home_branch, count(*) FROM items GROUP BY home_branch
         UNION ALL
         SELECT 'holding_branch', holding_branch, count(*) FROM items GROUP BY holding_branch
         UNION ALL
         SELECT 'sublocation', sublocation_id, count(*) FROM items GROUP BY sublocation_id
         UNION ALL
         SELECT 'collection', collection_id, count(*) FROM items GROUP BY collection_id
         UNION ALL
         SELECT 'policy', policy_id, count(*) FROM items GROUP BY policy_id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let (criterion, value): (String, Option<i64>) = (row.get(0)?, row.get(1)?);
        let count = counted(row.get(2)?);
        // Items without a place or a collection match no rule.
        if value.is_none() {
            continue;
        }
        let Some(rule) = ItemRule::from_parts(&criterion, value) else {
            continue;
        };
        found.insert(rule, count);
        if let ItemRule::Status { status, .. } = rule {
            let any = ItemRule::Status {
                status,
                number: None,
            };
            *found.entry(any).or_default() += count;
        }
    }
    Ok(found)
}

impl OpacRulesStore for ElzevirStore {
    fn opac_rules(&self) -> Result<OpacRules, OpacRulesError> {
        self.readers().read(read).map_err(|e| unavailable(&e))
    }

    fn hidden_by(
        &self,
        rules: &[ItemRule],
        hide_emptied_records: Option<bool>,
    ) -> Result<HiddenCount, OpacRulesError> {
        self.readers()
            .read(|c| hidden_by(c, rules, hide_emptied_records))
            .map_err(|e| unavailable(&e))
    }

    fn copies_by_rule(&self) -> Result<BTreeMap<ItemRule, u64>, OpacRulesError> {
        self.readers()
            .read(copies_by_rule)
            .map_err(|e| unavailable(&e))
    }

    fn sight_of(&self, patron: PatronId) -> Result<OpacSight, OpacRulesError> {
        let exempt: bool = self
            .readers()
            .read(|c| {
                c.query_row_cached(
                    "SELECT EXISTS (SELECT 1 FROM patrons p
                         JOIN opac_exempt_categories e ON e.category_id = p.category_id
                         WHERE p.id = ?1)",
                    [patron.0],
                    |row| row.get(0),
                )
            })
            .map_err(|e: rusqlite::Error| unavailable(&e))?;
        Ok(if exempt {
            OpacSight::Exempt
        } else {
            OpacSight::Public
        })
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
