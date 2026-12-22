// SPDX-License-Identifier: GPL-3.0-or-later
//! The names of Koha's shelving locations (`LOC`) and collections (`CCODE`) in
//! `authorised_values` (docs/specs/migration/koha-cutover.md, item 8a).

use std::collections::BTreeMap;

use crate::codes::{CodeTable, MAX_CODE, MAX_NAME, NamedCode};

use super::dump::{Row, Table};
use super::{KohaPlan, text};

/// Reads the names into the plan, in Koha's order. A code without a name, or a code or
/// name longer than the Elzevir keeps, is only counted.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    for row in tables
        .get(&Table::AuthorisedValues)
        .map_or(&[][..], Vec::as_slice)
    {
        let table = match text(row, "category").as_deref() {
            Some("LOC") => CodeTable::Location,
            Some("CCODE") => CodeTable::Collection,
            _ => continue,
        };
        let fitting =
            |column, most| text(row, column).filter(|value: &String| value.chars().count() <= most);
        match (
            fitting("authorised_value", MAX_CODE),
            fitting("lib", MAX_NAME),
        ) {
            (Some(code), Some(name)) => plan.place_names.push(NamedCode { table, code, name }),
            _ => plan.place_names_left += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_locations_and_collections_come_and_no_other_list() {
        let dump = format!(
            "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
             CREATE TABLE `authorised_values` (`id` int, `category` varchar(32), \
             `authorised_value` varchar(80), `lib` varchar(300));\n\
             INSERT INTO `authorised_values` VALUES (1,'LOC','EST',' Shelves '),\
             (2,'CCODE','EST','Local history'),(3,'LOC','X',''),(4,'LOC','Y',NULL),\
             (5,'BAIRRO','EST','Fictional'),(6,'LOC','{long}','Long code'),\
             (7,'CCODE','Z','{name}');\n",
            long = "x".repeat(MAX_CODE + 1),
            name = "x".repeat(MAX_NAME + 1),
        );
        let zone = jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap();
        let plan =
            super::super::plan(dump.as_bytes(), jiff::civil::date(2026, 12, 3), &zone).unwrap();
        let named = |table, name: &str| NamedCode {
            table,
            code: "EST".to_owned(),
            name: name.to_owned(),
        };
        assert_eq!(
            plan.place_names,
            [
                named(CodeTable::Location, "Shelves"),
                named(CodeTable::Collection, "Local history"),
            ]
        );
        assert_eq!(plan.place_names_left, 4);
    }
}
