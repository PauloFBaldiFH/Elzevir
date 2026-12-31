// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's basket groups and baskets written by the switch
//! (docs/specs/acquisitions/orders.md, item 27). Koha's `aqbasket.basketno` stays in
//! `koha_keys`, kind 26, and `aqbasketgroups.id`, kind 27, never in the rows.
//!
//! The vendor and the contract come through the vendors switch's keys, the branches
//! through the switched branches and the staff through their logins. A basket whose
//! vendor did not come is left out and listed; so are its lines, by the lines' switch.

use elzevir_app::baskets::{BasketId, BasketOutput, BasketsSwitched};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::{KohaBasket, KohaBasketGroup, KohaBasketsBatch};
use elzevir_app::koha_verify::{FoundBasket, FoundGroup};
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::basket_group::Delivery;
use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};

use crate::koha_vendors::{CONTRACT_KEY, VENDOR_KEY};
use crate::next_id::next_id;
use crate::places::{Coded, by_code};
use crate::{CommandFailed, StoreError};

/// `koha_keys.kind` of a basket.
pub(crate) const BASKET_KEY: i64 = 26;
/// `koha_keys.kind` of a basket group.
pub(crate) const GROUP_KEY: i64 = 27;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The local row a Koha key of `kind` names, if it is still there.
fn local(connection: &Connection, kind: i64, table: Kept, koha_id: u64) -> Written<Option<i64>> {
    connection
        .query_row(table.sql(), params![kind, koha_id.to_string()], |row| {
            row.get(0)
        })
        .optional()
        .map_err(storage)
}

/// The tables a Koha key leads to.
#[derive(Debug, Clone, Copy)]
enum Kept {
    Vendors,
    Contracts,
    Baskets,
    Groups,
}

impl Kept {
    /// The constant SQL that finds the row a key names, still there.
    const fn sql(self) -> &'static str {
        match self {
            Self::Vendors => {
                "SELECT t.id FROM koha_keys k JOIN vendors t ON t.id = k.local_id
                 WHERE k.kind = ?1 AND k.koha_key = ?2"
            }
            Self::Contracts => {
                "SELECT t.id FROM koha_keys k JOIN vendor_contracts t ON t.id = k.local_id
                 WHERE k.kind = ?1 AND k.koha_key = ?2"
            }
            Self::Baskets => {
                "SELECT t.id FROM koha_keys k JOIN baskets t ON t.id = k.local_id
                 WHERE k.kind = ?1 AND k.koha_key = ?2"
            }
            Self::Groups => {
                "SELECT t.id FROM koha_keys k JOIN basket_groups t ON t.id = k.local_id
                 WHERE k.kind = ?1 AND k.koha_key = ?2"
            }
        }
    }
}

fn remember(connection: &Connection, kind: i64, koha_id: u64, local_id: i64) -> Written<()> {
    connection
        .execute(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![kind, koha_id.to_string(), local_id],
        )
        .map(drop)
        .map_err(storage)
}

/// The switched branch of a Koha code, counting one that did not come.
fn branch(
    connection: &Connection,
    code: Option<&str>,
    done: &mut BasketsSwitched,
) -> Written<Option<i64>> {
    let Some(code) = code else {
        return Ok(None);
    };
    let found = by_code(connection, Coded::Branch, code)?;
    done.branches_missing += usize::from(found.is_none());
    Ok(found)
}

/// The staff account of a login, counting one that is not here.
fn staff(connection: &Connection, login: &str, done: &mut BasketsSwitched) -> Written<Option<i64>> {
    let found = connection
        .query_row(
            "SELECT id FROM staff_accounts WHERE login = ?1",
            [login],
            |row| row.get::<_, i64>(0),
        )
        .optional()
        .map_err(storage)?;
    done.staff_missing += usize::from(found.is_none());
    Ok(found)
}

/// Writes Koha's groups, then its baskets, each once (item 27).
pub(crate) fn migrate(connection: &Connection, batch: &KohaBasketsBatch) -> Written<BasketOutput> {
    let mut done = BasketsSwitched::default();
    for group in &batch.groups {
        write_group(connection, group, &mut done)?;
    }
    for basket in &batch.baskets {
        write_basket(connection, basket, &mut done)?;
    }
    Ok(BasketOutput::Switched(Box::new(done)))
}

/// Writes one group, unless an earlier switch brought it or its vendor did not come.
fn write_group(
    connection: &Connection,
    koha: &KohaBasketGroup,
    done: &mut BasketsSwitched,
) -> Written<()> {
    if local(connection, GROUP_KEY, Kept::Groups, koha.koha_id)?.is_some() {
        done.groups_again += 1;
        return Ok(());
    }
    let Some(vendor) = local(connection, VENDOR_KEY, Kept::Vendors, koha.vendor)? else {
        done.groups_left.push(koha.koha_id);
        return Ok(());
    };
    let group = &koha.group;
    let billing = branch(connection, koha.billing.as_deref(), done)?;
    let delivery_branch = branch(connection, koha.delivery.as_deref(), done)?;
    let place = match &group.delivery {
        Delivery::Place(place) if delivery_branch.is_none() => Some(place.as_str()),
        Delivery::Branch(_) | Delivery::Place(_) | Delivery::Unsaid => None,
    };
    let id: i64 = connection
        .query_row(
            "INSERT INTO basket_groups (vendor_id, name, billing_branch_id, delivery_branch_id,
                 delivery_place, delivery_comment, closed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) RETURNING id",
            params![
                vendor,
                group.name,
                billing,
                delivery_branch,
                place,
                group.delivery_comment,
                koha.closed,
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    remember(connection, GROUP_KEY, koha.koha_id, id)?;
    done.groups += 1;
    Ok(())
}

/// Writes one basket with its users and group, unless an earlier switch brought it or
/// its vendor did not come.
fn write_basket(
    connection: &Connection,
    koha: &KohaBasket,
    done: &mut BasketsSwitched,
) -> Written<()> {
    if local(connection, BASKET_KEY, Kept::Baskets, koha.koha_id)?.is_some() {
        done.baskets_again += 1;
        return Ok(());
    }
    let Some(vendor) = local(connection, VENDOR_KEY, Kept::Vendors, koha.vendor)? else {
        done.baskets_left.push(koha.koha_id);
        return Ok(());
    };
    let contract = match koha.contract {
        Some(contract) => {
            let found = local(connection, CONTRACT_KEY, Kept::Contracts, contract)?;
            done.contracts_missing += usize::from(found.is_none());
            found
        }
        None => None,
    };
    let creator = match &koha.creator {
        Some(login) => staff(connection, login, done)?,
        None => None,
    };
    let basket = &koha.basket;
    let id: i64 = connection
        .query_row(
            concat!(
                "INSERT INTO baskets (id, vendor_id, name, note, vendor_note, billing_branch_id,
                 delivery_branch_id, managing_branch_id, standing, items_made, contract_id,
                 creator_id, created_on, closed_on)
             VALUES (",
                next_id!(baskets),
                ", ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) RETURNING id"
            ),
            params![
                vendor,
                basket.name,
                basket.note,
                basket.vendor_note,
                branch(connection, koha.billing.as_deref(), done)?,
                branch(connection, koha.delivery.as_deref(), done)?,
                branch(connection, koha.managing.as_deref(), done)?,
                basket.standing,
                basket.items_made.map(ItemsMade::as_str),
                contract,
                creator,
                koha.created_on.to_string(),
                koha.closed_on.map(|day| day.to_string()),
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    for login in &koha.users {
        if let Some(user) = staff(connection, login, done)? {
            connection
                .execute(
                    "INSERT OR IGNORE INTO basket_users (basket_id, staff_id) VALUES (?1, ?2)",
                    [id, user],
                )
                .map_err(storage)?;
        }
    }
    if let Some(group) = koha.group {
        put_in_group(
            connection,
            id,
            vendor,
            koha.closed_on.is_some(),
            group,
            done,
        )?;
    }
    remember(connection, BASKET_KEY, koha.koha_id, id)?;
    done.baskets += 1;
    Ok(())
}

/// Puts basket `id` in Koha's group `group` when the group came, is the same vendor's
/// and the basket is closed, as a group only takes closed baskets of its vendor (item 9).
fn put_in_group(
    connection: &Connection,
    id: i64,
    vendor: i64,
    closed: bool,
    group: u64,
    done: &mut BasketsSwitched,
) -> Written<()> {
    let found: Option<i64> = connection
        .query_row(
            "SELECT g.id FROM koha_keys k JOIN basket_groups g ON g.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2 AND g.vendor_id = ?3",
            params![GROUP_KEY, group.to_string(), vendor],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match found.filter(|_| closed) {
        Some(group) => {
            connection
                .execute(
                    "INSERT INTO basket_group_baskets (basket_id, group_id) VALUES (?1, ?2)",
                    [id, group],
                )
                .map_err(storage)?;
        }
        None => done.groups_not_kept += 1,
    }
    Ok(())
}

/// A day stored as text, read back.
fn day(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<jiff::civil::Date> {
    let text: String = row.get(index)?;
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, error.into())
    })
}

/// The basket groups the switch brought, by Koha `id`, for `verify-koha` (item 27).
pub(crate) fn koha_basket_groups(
    connection: &Connection,
) -> Result<BTreeMap<String, FoundGroup>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, g.name, g.closed,
                (SELECT v.koha_key FROM koha_keys v WHERE v.kind = ?2 AND v.local_id = g.vendor_id)
         FROM koha_keys k JOIN basket_groups g ON g.id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let rows = statement
        .query_map(params![GROUP_KEY, VENDOR_KEY], |row| {
            Ok((
                row.get(0)?,
                FoundGroup {
                    name: row.get(1)?,
                    closed: row.get(2)?,
                    vendor: row.get(3)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// The baskets the switch brought, by `basketno`, for `verify-koha` (item 27).
pub(crate) fn koha_baskets(
    connection: &Connection,
) -> Result<BTreeMap<String, FoundBasket>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, b.name, b.created_on, b.closed_on, b.standing,
                (SELECT v.koha_key FROM koha_keys v WHERE v.kind = ?2 AND v.local_id = b.vendor_id),
                (SELECT g.koha_key FROM basket_group_baskets gb
                 JOIN koha_keys g ON g.kind = ?3 AND g.local_id = gb.group_id
                 WHERE gb.basket_id = b.id)
         FROM koha_keys k JOIN baskets b ON b.id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let rows = statement
        .query_map(params![BASKET_KEY, VENDOR_KEY, GROUP_KEY], |row| {
            let closed_on = match row.get::<_, Option<String>>(3)? {
                Some(_) => Some(day(row, 3)?),
                None => None,
            };
            Ok((
                row.get(0)?,
                FoundBasket {
                    name: row.get(1)?,
                    created_on: day(row, 2)?,
                    closed_on,
                    standing: row.get(4)?,
                    vendor: row.get(5)?,
                    group: row.get(6)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

impl crate::ElzevirStore {
    /// The baskets the switch brought, by Koha's `basketno`, for their fields
    /// (purchase-fields.md, item 16).
    ///
    /// # Errors
    /// The database could not be read.
    pub fn koha_basket_numbers(&self) -> Result<BTreeMap<String, BasketId>, StoreError> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare(
                        "SELECT k.koha_key, b.id
                         FROM koha_keys k JOIN baskets b ON b.id = k.local_id
                         WHERE k.kind = ?1",
                    )?
                    .query_map([BASKET_KEY], |row| Ok((row.get(0)?, BasketId(row.get(1)?))))?
                    .collect::<rusqlite::Result<_>>()
            })
            .map_err(StoreError::from)
    }
}
