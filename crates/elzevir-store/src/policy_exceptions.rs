// SPDX-License-Identifier: GPL-3.0-or-later
//! The exceptions of a circulation choice for a branch or a patron category (ADR 0021,
//! item 5; docs/specs/operations/policy-choices.md, items 109 to 113): the table, its two
//! commands, and the policy of an operation.

use elzevir_app::circulation_settings::{
    Choice, ChoiceException, ChoiceKey, ChoiceValue, CirculationSettingsRefusal, Impact,
    MoneyLimit, OptionName, PolicyLevel, level_value,
};
use elzevir_data::policy_choice::ChoiceType;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::policy::{CirculationPolicy, LevelException};
use elzevir_domain::rule_branch::{ItemPlaces, Places};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;
use crate::accounts::counts_to_loans;

/// Every exception, by choice, the branches before the categories, each by name.
pub(crate) fn all(connection: &Connection) -> rusqlite::Result<Vec<ChoiceException>> {
    let mut statement = connection.prepare_cached(
        "SELECT e.choice, e.branch_id, e.category_id, e.value, e.row_version
           FROM circulation_exceptions e
           LEFT JOIN branches b ON b.id = e.branch_id
           LEFT JOIN patron_categories c ON c.id = e.category_id
          ORDER BY e.choice, e.branch_id IS NULL, coalesce(b.name, c.name) COLLATE NAMES, e.id",
    )?;
    let rows = statement.query_map([], |row| {
        let key: String = row.get(0)?;
        let branch: Option<i64> = row.get(1)?;
        let category: Option<i64> = row.get(2)?;
        let level = branch
            .map(|id| PolicyLevel::Branch(BranchId(id)))
            .or_else(|| category.map(|id| PolicyLevel::Category(PatronCategoryId(id))));
        // A choice that a later version knows and this one does not is left alone.
        let Some((choice, level)) = ChoiceKey::from_key(&key).zip(level) else {
            return Ok(None);
        };
        Ok(Some(ChoiceException {
            choice,
            level,
            value: read_value(choice, row.get(3)?)?,
            row_version: row.get(4)?,
        }))
    })?;
    rows.filter_map(Result::transpose).collect()
}

/// The value kept for `choice`, in the form its column in `circulation_settings` has.
fn read_value(choice: ChoiceKey, kept: Value) -> rusqlite::Result<ChoiceValue> {
    match (choice.info().value, kept) {
        (ChoiceType::Boolean { .. }, Value::Integer(on)) => Some(ChoiceValue::Boolean(on != 0)),
        (ChoiceType::MoneyLimit { .. }, Value::Integer(cents)) => {
            Some(ChoiceValue::MoneyLimit(crate::policy::money_limit(cents)))
        }
        (ChoiceType::Options { .. }, Value::Text(name)) => OptionName::declared(&name)
            .map(ChoiceValue::Option)
            .filter(|value| value.fits(choice)),
        _ => None,
    }
    .ok_or(rusqlite::Error::InvalidQuery)
}

/// `policy` for an operation whose rules `branch` supplies, for a patron of `category`.
pub(crate) fn at(
    connection: &Connection,
    policy: &CirculationPolicy,
    branch: Option<BranchId>,
    category: Option<PatronCategoryId>,
) -> rusqlite::Result<CirculationPolicy> {
    let exceptions: Vec<LevelException> = all(connection)?
        .into_iter()
        .filter_map(|one| {
            Some(LevelException {
                level: one.level,
                value: level_value(one.choice, one.value)?,
                row_version: one.row_version,
            })
        })
        .collect();
    Ok(policy.at(&exceptions, branch, category))
}

/// `policy` for what a desk of `desk` does with `patron` before any Item is read: the branch
/// is the one an Item of the desk's would give.
pub(crate) fn for_patron(
    connection: &Connection,
    policy: &CirculationPolicy,
    patron: PatronId,
    desk: Option<BranchId>,
) -> rusqlite::Result<CirculationPolicy> {
    let found = connection
        .prepare_cached("SELECT branch_id, category_id FROM patrons WHERE id = ?1")?
        .query_row([patron.0], |row| {
            Ok((BranchId(row.get(0)?), PatronCategoryId(row.get(1)?)))
        })
        .optional()?;
    let Some((home, category)) = found else {
        return Ok(*policy);
    };
    let desk = desk.unwrap_or(home);
    let there = Places {
        item: ItemPlaces {
            home: desk,
            holding: desk,
        },
        patron: home,
        desk: Some(desk),
    };
    let branch = policy.loan_branches().now(&there);
    at(connection, policy, Some(branch), Some(category))
}

/// The two columns of a level.
const fn columns(level: PolicyLevel) -> (Option<i64>, Option<i64>) {
    match level {
        PolicyLevel::Branch(id) => (Some(id.0), None),
        PolicyLevel::Category(id) => (None, Some(id.0)),
    }
}

/// Saves the exception of `choice` for `level`, or with no `value` removes it, over the
/// version of the row of the choices, which goes up.
pub(crate) fn change(
    connection: &Connection,
    (choice, level): (Choice, PolicyLevel),
    value: Option<Value>,
    row_version: i64,
) -> Result<Result<(), CirculationSettingsRefusal>, StoreError> {
    let raised = connection.execute(
        "UPDATE circulation_settings SET row_version = row_version + 1
          WHERE id = 1 AND row_version = ?1",
        [row_version],
    )?;
    if raised != 1 {
        return Ok(Err(CirculationSettingsRefusal::Stale));
    }
    let (branch, category) = columns(level);
    let changed = match value {
        Some(value) => connection.execute(
            "INSERT INTO circulation_exceptions (choice, branch_id, category_id, value, row_version)
             SELECT ?1, ?2, ?3, ?4, ?5
              WHERE EXISTS (SELECT 1 FROM branches WHERE id = ?2)
                 OR EXISTS (SELECT 1 FROM patron_categories WHERE id = ?3)
             ON CONFLICT (choice, coalesce(branch_id, 0), coalesce(category_id, 0))
             DO UPDATE SET value = excluded.value, row_version = excluded.row_version",
            params![choice.0.key(), branch, category, value, row_version + 1],
        )?,
        None => connection.execute(
            "DELETE FROM circulation_exceptions
              WHERE choice = ?1 AND branch_id IS ?2 AND category_id IS ?3",
            params![choice.0.key(), branch, category],
        )?,
    };
    Ok(if changed == 1 {
        Ok(())
    } else {
        Err(CirculationSettingsRefusal::ExceptionGone(choice))
    })
}

/// The switch: Koha's debt limit of `category` (item 113). The same limit again changes
/// nothing, so a second run leaves the version as it is.
pub(crate) fn from_koha(
    connection: &Connection,
    category: PatronCategoryId,
    limit: Money,
) -> Result<(), StoreError> {
    let choice = ChoiceKey::CheckoutDebtLimit;
    let kept: Option<i64> = connection
        .prepare_cached(
            "SELECT value FROM circulation_exceptions WHERE choice = ?1 AND category_id = ?2",
        )?
        .query_row(params![choice.key(), category.0], |row| row.get(0))
        .optional()?;
    if kept == Some(limit.0) {
        return Ok(());
    }
    let version: i64 = connection.query_row(
        "UPDATE circulation_settings SET row_version = row_version + 1 WHERE id = 1
         RETURNING row_version",
        [],
        |row| row.get(0),
    )?;
    connection.execute(
        "INSERT INTO circulation_exceptions (choice, category_id, value, row_version)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (choice, coalesce(branch_id, 0), coalesce(category_id, 0))
         DO UPDATE SET value = excluded.value, row_version = excluded.row_version",
        params![choice.key(), category.0, limit.0, version],
    )?;
    Ok(())
}

/// How many patrons owe more than the limit in force for `level` now, and more than `after`:
/// those of the category or, for a branch, all, since any of them may borrow there.
pub(crate) fn debt_impact(
    connection: &Connection,
    policy: &CirculationPolicy,
    level: PolicyLevel,
    after: MoneyLimit,
) -> rusqlite::Result<Impact> {
    let (branch, category) = match level {
        PolicyLevel::Branch(id) => (Some(id), None),
        PolicyLevel::Category(id) => (None, Some(id)),
    };
    let now = at(connection, policy, branch, category)?
        .checkout_debt_limit()
        .value;
    let spared = policy.debts_not_counted().value.between_commas();
    let over = |limit: MoneyLimit| -> rusqlite::Result<u64> {
        let Some(limit) = limit.amount() else {
            return Ok(0);
        };
        connection
            .prepare_cached(concat!(
                "SELECT count(*) FROM (
                     SELECT patron_id FROM account_lines JOIN patrons ON patrons.id = patron_id
                      WHERE (?3 IS NULL OR category_id = ?3) AND ",
                counts_to_loans!(),
                " GROUP BY patron_id HAVING sum(outstanding) > ?1)"
            ))?
            .query_row(params![limit.0, spared, category.map(|id| id.0)], |row| {
                row.get::<_, i64>(0)
            })
            .map(|count| u64::try_from(count).unwrap_or(0))
    };
    Ok(Impact::PatronsOverLimit {
        now: over(now)?,
        after: over(after)?,
    })
}
