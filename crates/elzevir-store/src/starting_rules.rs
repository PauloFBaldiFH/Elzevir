// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules a new library starts with (docs/specs/circulation/rules.md, items 20 to 24):
//! `circ.set_starting_rules` writes them, and the switch from Koha takes them out.

use elzevir_app::circulation_rules::{CirculationOutput, RuleChange};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_domain::circulation_rules::RuleScopeKey;
use rusqlite::Connection;

use crate::{CommandFailed, StoreError};

/// Writes the rules for any branch, category and policy, unless the library has any rule.
pub(crate) fn set(
    connection: &Connection,
    values: &[(String, String)],
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let has_rules: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM circulation_rules)",
            [],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if has_rules {
        return Ok(WriteOutput::Circulation(CirculationOutput::RulesSet {
            stored: 0,
            removed: 0,
        }));
    }
    let change = RuleChange {
        scope: RuleScopeKey::default(),
        values: values
            .iter()
            .map(|(name, value)| (name.clone(), Some(value.clone())))
            .collect(),
    };
    crate::circulation_rules::set_rules(connection, &change)
}

/// Removes the starting rules nobody changed since, and says how many. A rule the staff
/// saved for any branch, category and policy is the library's own and stays: the audit log
/// tells the two apart, even when the staff came back to the same value.
pub(crate) fn remove(connection: &Connection) -> Result<usize, StoreError> {
    Ok(connection.execute(
        "DELETE FROM circulation_rules
         WHERE branch_id IS NULL AND category_id IS NULL AND policy_id IS NULL
           AND kind IN (
             SELECT json_extract(rule.value, '$[0]')
             FROM audit_log, json_each(command, '$.Circulation.SetStartingRules.values') AS rule
             WHERE audit_log.kind = 'circ.set_starting_rules')
           AND kind NOT IN (
             SELECT json_extract(rule.value, '$[0]')
             FROM audit_log, json_each(command, '$.Circulation.SetRules.values') AS rule
             WHERE audit_log.kind = 'circ.set_rules'
               AND json_extract(command, '$.Circulation.SetRules.scope.branch') IS NULL
               AND json_extract(command, '$.Circulation.SetRules.scope.category') IS NULL
               AND json_extract(command, '$.Circulation.SetRules.scope.policy') IS NULL)",
        [],
    )?)
}
