// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items whose loans are not renewed (docs/specs/circulation/renewal.md, item 9b).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaNoRenewal, KohaNoRenewalField};
use elzevir_app::no_renewal::{NoRenewal, NoRenewalChange, NoRenewalRefusal, checked};
use elzevir_domain::catalog::{CollectionId, ItemId, PolicyId, SublocationId};
use elzevir_domain::course_rule::ItemValues;
use elzevir_domain::no_renewal::{RenewalItem, left_out};
use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::course_rules::current_values;
use crate::places::Coded;
use crate::{CommandFailed, StoreError};

/// A condition as stored: `reads`, then the location, the collection, the policy and the
/// status.
type Stored = (i64, Option<i64>, Option<i64>, Option<i64>, Option<i64>);

fn stored(items: NoRenewal) -> Stored {
    match items {
        NoRenewal::Location(place) => (0, place.map(|place| place.0), None, None, None),
        NoRenewal::Collection(collection) => (
            1,
            None,
            collection.map(|collection| collection.0),
            None,
            None,
        ),
        NoRenewal::Policy(policy) => (2, None, None, Some(policy.0), None),
        NoRenewal::Lost(status) => (3, None, None, None, Some(status)),
        NoRenewal::Damaged(status) => (4, None, None, None, Some(status)),
        NoRenewal::Withdrawn(status) => (5, None, None, None, Some(status)),
        NoRenewal::NotForLoan(status) => (6, None, None, None, Some(status)),
    }
}

/// The list, in the order it is stored in: locations, collections, policies, statuses.
pub(crate) fn read(connection: &Connection) -> rusqlite::Result<Vec<NoRenewal>> {
    connection
        .prepare_cached(
            "SELECT r.reads, r.sublocation_id, r.collection_id, r.policy_id, r.status
             FROM items_without_renewal r
             LEFT JOIN sublocations s ON s.id = r.sublocation_id
             LEFT JOIN collections c ON c.id = r.collection_id
             LEFT JOIN circulation_policies p ON p.id = r.policy_id
             ORDER BY r.reads, coalesce(s.name, c.name, p.name) COLLATE NAMES, r.status, s.id, c.id",
        )?
        .query_map([], |row| {
            let status = row.get::<_, Option<i64>>(4)?.unwrap_or(0);
            Ok(match row.get(0)? {
                0 => NoRenewal::Location(row.get::<_, Option<i64>>(1)?.map(SublocationId)),
                1 => NoRenewal::Collection(row.get::<_, Option<i64>>(2)?.map(CollectionId)),
                2 => NoRenewal::Policy(PolicyId(row.get(3)?)),
                3 => NoRenewal::Lost(status),
                4 => NoRenewal::Damaged(status),
                5 => NoRenewal::Withdrawn(status),
                _ => NoRenewal::NotForLoan(status),
            })
        })?
        .collect()
}

/// What the Item has on `today` that stops its renewal, if anything.
pub(crate) fn stops(
    connection: &Connection,
    item: ItemId,
    today: Date,
) -> rusqlite::Result<Option<NoRenewal>> {
    let listed = read(connection)?;
    if listed.is_empty() {
        return Ok(None);
    }
    let own = connection
        .prepare_cached(
            "SELECT sublocation_id, collection_id, policy_id, lost, damaged, withdrawn,
                    not_for_loan
             FROM items WHERE id = ?1",
        )?
        .query_row([item.0], |row| {
            Ok(RenewalItem {
                location: row.get::<_, Option<i64>>(0)?.map(SublocationId),
                collection: row.get::<_, Option<i64>>(1)?.map(CollectionId),
                policy: PolicyId(row.get(2)?),
                lost: row.get(3)?,
                damaged: row.get(4)?,
                withdrawn: row.get(5)?,
                not_for_loan: row.get(6)?,
            })
        })?;
    let current = current_values(
        connection,
        item,
        ItemValues {
            policy: own.policy,
            location: own.location,
            collection: own.collection,
        },
        today,
    )?;
    let item = RenewalItem {
        policy: current.policy,
        location: current.location,
        collection: current.collection,
        ..own
    };
    Ok(left_out(&listed, &item))
}

/// Puts a condition on the list, or takes it out.
fn write(connection: &Connection, items: NoRenewal, renews: bool) -> rusqlite::Result<usize> {
    let (reads, place, collection, policy, status) = stored(items);
    if renews {
        return connection
            .prepare_cached(
                "DELETE FROM items_without_renewal
                 WHERE reads = ?1 AND sublocation_id IS ?2 AND collection_id IS ?3
                   AND policy_id IS ?4 AND status IS ?5",
            )?
            .execute(params![reads, place, collection, policy, status]);
    }
    connection
        .prepare_cached(
            "INSERT OR IGNORE INTO items_without_renewal
                 (reads, sublocation_id, collection_id, policy_id, status)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?
        .execute(params![reads, place, collection, policy, status])
}

/// Whether the location, the collection or the policy exists.
fn known(connection: &Connection, items: NoRenewal) -> rusqlite::Result<bool> {
    let (sql, id) = match items {
        NoRenewal::Location(Some(place)) => (
            "SELECT EXISTS (SELECT 1 FROM sublocations WHERE id = ?1)",
            place.0,
        ),
        NoRenewal::Collection(Some(collection)) => (
            "SELECT EXISTS (SELECT 1 FROM collections WHERE id = ?1)",
            collection.0,
        ),
        NoRenewal::Policy(policy) => (
            "SELECT EXISTS (SELECT 1 FROM circulation_policies WHERE id = ?1)",
            policy.0,
        ),
        _ => return Ok(true),
    };
    connection.query_row(sql, [id], |row| row.get(0))
}

/// Applies `circ.change_no_renewal`.
pub(crate) fn change(
    connection: &Connection,
    change: &NoRenewalChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let refused = |refusal: NoRenewalRefusal| {
        CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::NoRenewal(
            refusal,
        )))
    };
    if !change.renews {
        checked(change.items).map_err(refused)?;
        if !known(connection, change.items).map_err(StoreError::from)? {
            return Err(refused(NoRenewalRefusal::Unknown));
        }
    }
    write(connection, change.items, change.renews).map_err(StoreError::from)?;
    Ok(WriteOutput::Circulation(
        CirculationOutput::NoRenewalChanged,
    ))
}

/// Writes a condition of Koha for every branch that has its location or collection, and
/// says how many were written: none for a code the library does not have.
pub(crate) fn write_koha(
    connection: &Connection,
    condition: &KohaNoRenewal,
) -> Result<usize, StoreError> {
    let coded = |coded: Coded, code: &str| -> rusqlite::Result<Vec<i64>> {
        connection
            .prepare(
                "SELECT local_id FROM koha_codes WHERE kind = ?1 AND code = ?2 ORDER BY local_id",
            )?
            .query_map(params![coded as i64, code], |row| row.get(0))?
            .collect()
    };
    let value = condition.value.as_deref();
    let status = value.and_then(|value| value.parse().ok());
    let items: Vec<NoRenewal> = match (condition.field, value) {
        (KohaNoRenewalField::Location, None) => vec![NoRenewal::Location(None)],
        (KohaNoRenewalField::Collection, None) => vec![NoRenewal::Collection(None)],
        (KohaNoRenewalField::Location, Some(code)) => coded(Coded::Sublocation, code)?
            .into_iter()
            .map(|id| NoRenewal::Location(Some(SublocationId(id))))
            .collect(),
        (KohaNoRenewalField::Collection, Some(code)) => coded(Coded::Collection, code)?
            .into_iter()
            .map(|id| NoRenewal::Collection(Some(CollectionId(id))))
            .collect(),
        (KohaNoRenewalField::ItemType, Some(code)) => coded(Coded::Policy, code)?
            .into_iter()
            .map(|id| NoRenewal::Policy(PolicyId(id)))
            .collect(),
        (KohaNoRenewalField::Lost, _) => status.map(NoRenewal::Lost).into_iter().collect(),
        (KohaNoRenewalField::Damaged, _) => status.map(NoRenewal::Damaged).into_iter().collect(),
        (KohaNoRenewalField::Withdrawn, _) => {
            status.map(NoRenewal::Withdrawn).into_iter().collect()
        }
        (KohaNoRenewalField::NotForLoan, _) => {
            status.map(NoRenewal::NotForLoan).into_iter().collect()
        }
        (KohaNoRenewalField::ItemType, None) => Vec::new(),
    };
    let mut written = 0;
    for items in items.into_iter().filter(|items| checked(*items).is_ok()) {
        write(connection, items, false)?;
        written += 1;
    }
    Ok(written)
}
