// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item came from, the day of its replacement price, and its own address, on
//! `SQLite` (docs/specs/catalog/items.md, items 49 to 55).

use std::collections::BTreeMap;

use elzevir_app::catalog::ItemData;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::item_origin::{ADDRESS, address_of, with_address};
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;
use crate::circulation_columns::add_missing_to;
use crate::koha_vendors::VENDOR_KEY;
use crate::{CommandFailed, StoreError};

const fn subject(item: ItemId) -> EntityRef {
    EntityRef {
        entity: EntityKind::Item,
        id: item.0,
    }
}

/// Gives `item` the address a record brought, in the place of its first one; without one,
/// its addresses stay.
pub(crate) fn store_address(
    connection: &Connection,
    item: ItemId,
    address: Option<&str>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(address) = address else {
        return Ok(());
    };
    let current = crate::statements::read_statements(connection, subject(item))?;
    if address_of(&current) == Some(address) {
        return Ok(());
    }
    let addresses = with_address(&current, address);
    crate::statements::replace_property(connection, subject(item), ADDRESS, &addresses)
}

/// The first address of each Item of `instance` that has one of its own.
pub(crate) fn addresses(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<BTreeMap<ItemId, String>> {
    let mut statement = connection.prepare_cached(
        "SELECT s.subject_id, s.iri FROM statements s
         JOIN items i ON i.id = s.subject_id
         JOIN ontology_names p ON p.id = s.property AND p.name = 'electronicLocator'
         WHERE s.subject_kind = 4 AND s.parent IS NULL AND s.iri IS NOT NULL
           AND i.instance_id = ?1
         ORDER BY s.subject_id, s.position",
    )?;
    let rows = statement.query_map([instance.0], |row| Ok((ItemId(row.get(0)?), row.get(1)?)))?;
    let mut first = BTreeMap::new();
    for row in rows {
        let (item, address) = row?;
        first.entry(item).or_insert(address);
    }
    Ok(first)
}

/// Writes the name of a vendor in the Items that came with its Koha number in the place of
/// who they came from, as Koha shows it; says how many.
///
/// Koha: `Koha::Item::_unique_item_columns_display`, with `booksellerid`.
pub(crate) fn name_vendors(connection: &Connection) -> rusqlite::Result<usize> {
    connection.execute_cached(
        "UPDATE items SET came_from = v.name
         FROM koha_keys k JOIN vendors v ON v.id = k.local_id
         WHERE k.kind = ?1 AND k.koha_key = items.came_from",
        [VENDOR_KEY],
    )
}

/// The migration of these columns: adds each one when missing, with the one of the choice
/// about an Item's prices, and reads again, in the record each Item came in, what they say
/// of it.
pub(crate) fn migrate(connection: &Connection) -> Result<(), StoreError> {
    for table in ["items", "deleted_items"] {
        for column in ["came_from", "replacement_price_on"] {
            let present: bool = connection.query_row(
                "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
                [table, column],
                |row| row.get(0),
            )?;
            if !present {
                connection
                    .execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} TEXT;"))?;
            }
        }
    }
    add_missing_to(
        connection,
        "technical_settings",
        &[(
            "koha_item_prices",
            "ALTER TABLE technical_settings ADD COLUMN koha_item_prices INTEGER
               CHECK (koha_item_prices IN (0, 1))",
        )],
    )?;
    let mut sources = connection.prepare("SELECT instance_id, record FROM source_records")?;
    let mut rows = sources.query([])?;
    while let Some(row) = rows.next()? {
        let bytes: Vec<u8> = row.get(1)?;
        backfill(connection, InstanceId(row.get(0)?), &bytes)?;
    }
    name_vendors(connection)?;
    Ok(())
}

/// The migration of the choice of the classification that numbers an Item without a call
/// number: adds its column when missing.
pub(crate) fn add_call_number_choice(connection: &Connection) -> Result<(), StoreError> {
    add_missing_to(
        connection,
        "technical_settings",
        &[(
            "call_number_from",
            "ALTER TABLE technical_settings ADD COLUMN call_number_from TEXT
               CHECK (call_number_from IN ('dewey', 'udc', 'nothing'))",
        )],
    )?;
    Ok(())
}

/// Gives the Items of `instance` what the `952`s of their record say of their origin.
fn backfill(
    connection: &Connection,
    instance: InstanceId,
    record: &[u8],
) -> Result<(), StoreError> {
    let came = elzevir_app::marc_mapping::source_items(record);
    for item in came.iter().filter(|item| !item.origin.is_empty()) {
        let Some(id) = holder(connection, instance, item, &came)? else {
            continue;
        };
        connection.execute_cached(
            "UPDATE items SET came_from = coalesce(came_from, ?2),
                 replacement_price_on = coalesce(replacement_price_on, ?3)
             WHERE id = ?1",
            params![
                id.0,
                item.origin.came_from,
                item.origin.replacement_price_on
            ],
        )?;
        let current = crate::statements::read_statements(connection, subject(id))?;
        if address_of(&current).is_none() {
            store_address(connection, id, item.origin.address.as_deref()).map_err(|failed| {
                match failed {
                    CommandFailed::Storage(error) => error,
                    other => StoreError::Sqlite(format!("Item {} address: {other}", id.0)),
                }
            })?;
        }
    }
    Ok(())
}

/// The stored Item that `item` became: the one with its barcode, or else with its
/// inventory number, or else with its call number, when only one came with it and only one
/// has it. A doubt leaves the Item as it is: the record still says what it said.
fn holder(
    connection: &Connection,
    instance: InstanceId,
    item: &ItemData,
    came: &[ItemData],
) -> Result<Option<ItemId>, StoreError> {
    type Field = fn(&ItemData) -> Option<&str>;
    let fields: [(&str, Field); 3] = [
        ("barcode", |item| item.barcode.as_deref()),
        ("inventory_number", |item| item.inventory_number.as_deref()),
        ("call_number", |item| item.call_number.as_deref()),
    ];
    for (column, of) in fields {
        let Some(value) = of(item) else {
            continue;
        };
        if came.iter().filter(|other| of(other) == Some(value)).count() != 1 {
            continue;
        }
        let held: Option<(i64, i64)> = connection
            .prepare_cached(&format!(
                "SELECT min(id), count(*) FROM items WHERE instance_id = ?1 AND {column} = ?2
                 HAVING count(*) > 0"
            ))?
            .query_row(params![instance.0, value], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?;
        if let Some((id, 1)) = held {
            return Ok(Some(ItemId(id)));
        }
    }
    Ok(None)
}
