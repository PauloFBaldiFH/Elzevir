// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules a connection has for its MARC files of orders
//! (docs/specs/acquisitions/order-files.md, items 7 to 9).

use elzevir_app::edi::{
    EdiConnectionId, EdiOutput, EdiRefusal, FindsBy, MAX_RULES, OrderRule, OrderRuleId, StoredRule,
};
use elzevir_domain::acquisitions::fund::FundId;
use rusqlite::{Connection, params};

use super::{Failed, codes, connection_version, read, refused, storage};
use crate::cached::CachedStatements;

/// The rules of `connection`, in the order they take its files.
pub(super) fn of(
    db: &Connection,
    connection: EdiConnectionId,
) -> rusqlite::Result<Vec<StoredRule>> {
    db.prepare_cached(
        "SELECT r.id, r.description, r.fund_id, r.match_field, r.match_value, r.name_field,
                r.finds_by, coalesce(f.code || ' · ' || f.name, '')
         FROM edi_order_rules r LEFT JOIN funds f ON f.id = r.fund_id
         WHERE r.connection_id = ?1 ORDER BY r.id",
    )?
    .query_map([connection.0], |row| {
        let finds: Option<String> = row.get(6)?;
        let finds = finds
            .map(|finds| FindsBy::of(&finds).ok_or_else(|| read::unknown(6, &finds)))
            .transpose()?;
        Ok(StoredRule {
            id: OrderRuleId(row.get(0)?),
            rule: OrderRule {
                description: row.get(1)?,
                fund: row.get::<_, Option<i64>>(2)?.map(FundId),
                field: row.get(3)?,
                value: row.get(4)?,
                name_field: row.get(5)?,
                finds,
            },
            fund_name: row.get(7)?,
        })
    })?
    .collect()
}

/// Adds `rule` to a connection, or puts it in the place of `id`.
pub(super) fn set(
    db: &Connection,
    (connection, version): (EdiConnectionId, i64),
    id: Option<OrderRuleId>,
    rule: &OrderRule,
) -> Result<EdiOutput, Failed> {
    connection_version(db, connection, version)?;
    if let Some(fund) = rule.fund
        && codes::code_of_fund(db, fund).map_err(storage)?.is_none()
    {
        return Err(refused(EdiRefusal::UnknownFund));
    }
    match id {
        None => add(db, connection, rule, None)?,
        Some(id) => {
            let changed = db
                .execute_cached(
                    "UPDATE edi_order_rules
                     SET description = ?3, fund_id = ?4, match_field = ?5, match_value = ?6,
                         name_field = ?7, finds_by = ?8
                     WHERE id = ?1 AND connection_id = ?2",
                    params![
                        id.0,
                        connection.0,
                        rule.description,
                        rule.fund.map(|fund| fund.0),
                        rule.field,
                        rule.value,
                        rule.name_field,
                        rule.finds.map(FindsBy::stored),
                    ],
                )
                .map_err(storage)?;
            if changed == 0 {
                return Err(refused(EdiRefusal::UnknownRule));
            }
        }
    }
    touch(db, connection)
}

/// Adds `rule`, while there is room for it.
///
/// `koha` is the account it comes from, in the switch.
pub(super) fn add(
    db: &Connection,
    connection: EdiConnectionId,
    rule: &OrderRule,
    koha: Option<u32>,
) -> Result<(), Failed> {
    let kept: i64 = db
        .query_row_cached(
            "SELECT count(*) FROM edi_order_rules WHERE connection_id = ?1",
            [connection.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_RULES) {
        return Err(refused(EdiRefusal::TooManyRules));
    }
    db.execute_cached(
        "INSERT INTO edi_order_rules
             (connection_id, description, fund_id, match_field, match_value, name_field, finds_by,
              koha_account)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            connection.0,
            rule.description,
            rule.fund.map(|fund| fund.0),
            rule.field,
            rule.value,
            rule.name_field,
            rule.finds.map(FindsBy::stored),
            koha,
        ],
    )
    .map_err(storage)?;
    Ok(())
}

/// Removes a rule of a connection.
pub(super) fn remove(
    db: &Connection,
    (connection, version): (EdiConnectionId, i64),
    id: OrderRuleId,
) -> Result<EdiOutput, Failed> {
    connection_version(db, connection, version)?;
    let removed = db
        .execute_cached(
            "DELETE FROM edi_order_rules WHERE id = ?1 AND connection_id = ?2",
            params![id.0, connection.0],
        )
        .map_err(storage)?;
    if removed == 0 {
        return Err(refused(EdiRefusal::UnknownRule));
    }
    touch(db, connection)
}

/// The connection is another one now.
fn touch(db: &Connection, connection: EdiConnectionId) -> Result<EdiOutput, Failed> {
    db.execute_cached(
        "UPDATE edi_connections SET row_version = row_version + 1 WHERE id = ?1",
        [connection.0],
    )
    .map_err(storage)?;
    Ok(EdiOutput::Connection(connection))
}
