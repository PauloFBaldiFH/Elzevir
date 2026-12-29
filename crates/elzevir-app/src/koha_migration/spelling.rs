// SPDX-License-Identifier: GPL-3.0-or-later
//! The codes of the dump written as the tables that declare them write them, before any
//! row is read (docs/specs/migration/koha-cutover.md, item 4a).

use std::collections::BTreeMap;

use super::dump::{Row, Table};
use super::text;
use crate::koha_spelling::{CodeKind, Respelled, Spellings};

/// The kind of code a column has, in any table that has the column.
fn kind(table: Table, column: &str) -> Option<CodeKind> {
    Some(match column {
        "branchcode" | "branch" | "holdingbranch" | "homebranch" | "tobranch" | "frombranch"
        | "library_id" | "checkin_library" | "deliveryplace" | "billingplace"
        | "freedeliveryplace" | "budget_branchcode" => CodeKind::Branch,
        "categorycode" | "category_code" => CodeKind::Category,
        "itemtype" | "itype" | "previousitemtype" => CodeKind::ItemType,
        // Of a page or a news item, `location` is where it shows.
        "location" if table == Table::Contents => return None,
        "location" | "permanent_location" | "location_storage" => CodeKind::Location,
        "ccode" => CodeKind::Collection,
        _ => return None,
    })
}

/// The codes the tables of the dump declare.
fn declared(tables: &BTreeMap<Table, Vec<Row>>) -> Spellings {
    let mut spellings = Spellings::default();
    let rows = |table| tables.get(&table).into_iter().flatten();
    for (table, column, kind) in [
        (Table::Branches, "branchcode", CodeKind::Branch),
        (Table::Categories, "categorycode", CodeKind::Category),
        (Table::ItemTypes, "itemtype", CodeKind::ItemType),
    ] {
        for code in rows(table).filter_map(|row| text(row, column)) {
            spellings.declare(kind, &code);
        }
    }
    for row in rows(Table::AuthorisedValues) {
        if let (Some(category), Some(code)) = (text(row, "category"), text(row, "authorised_value"))
        {
            spellings.declare_value(&category, &code);
        }
    }
    spellings
}

/// Writes every code as its table does, and says how many were written another way. Those of
/// the Items are counted by the reading of the catalog.
pub(super) fn correct(tables: &mut BTreeMap<Table, Vec<Row>>) -> Respelled {
    let spellings = declared(tables);
    let mut respelled = Respelled::new();
    for (table, rows) in tables {
        for (column, value) in rows.iter_mut().flatten() {
            let Some(kind) = kind(*table, column) else {
                continue;
            };
            let written = value
                .as_deref()
                .and_then(|value| std::str::from_utf8(value).ok());
            let Some(declared) = written.and_then(|code| spellings.corrected(kind, code)) else {
                continue;
            };
            *value = Some(declared.as_bytes().to_vec());
            if *table != Table::Items {
                *respelled.entry(kind).or_default() += 1;
            }
        }
    }
    respelled
}
