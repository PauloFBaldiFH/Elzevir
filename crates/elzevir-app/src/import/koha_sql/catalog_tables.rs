// SPDX-License-Identifier: GPL-3.0-or-later
//! Which tables a partial Koha dump declares, so a dump that holds more than the
//! catalog is staged only by staff with mixed-source access (audit finding B-04).

use std::io::BufRead;

use super::{DumpError, DumpProblem, Target};

/// Koha tables a partial dump may declare and still be staged as a catalog batch by
/// staff with the cataloguing permission alone: bibliographic, item and authority
/// records, and the configuration that describes them. None of them holds patron
/// data. The list is closed on purpose (Paulo, 2026-12-16): any other table, known or
/// not, needs mixed-source access. Names from Koha 26.05.05 `kohastructure.sql`.
const CATALOG_TABLES: &[&str] = &[
    "auth_header",
    "auth_subfield_structure",
    "auth_tag_structure",
    "auth_types",
    "authorised_value_categories",
    "authorised_values",
    "authorised_values_branches",
    "biblio",
    "biblio_framework",
    "biblio_metadata",
    "biblioitems",
    "branches",
    "class_sort_rules",
    "class_sources",
    "class_split_rules",
    "deletedauth_header",
    "deletedbiblio",
    "deletedbiblio_metadata",
    "deletedbiblioitems",
    "deleteditems",
    "item_group_items",
    "item_groups",
    "items",
    "itemtypes",
    "itemtypes_branches",
    "marc_subfield_structure",
    "marc_tag_structure",
];

/// Whether every table that `input` declares (`CREATE TABLE` or `INSERT INTO`) is a
/// catalog table. Row values are read only as far as the grammar needs and are not
/// kept.
///
/// # Errors
/// Returns a located, value-free grammar or budget failure.
pub fn declares_only_catalog_tables(input: impl BufRead) -> Result<bool, DumpError> {
    Ok(!super::read(input, TableScan::default())?.other)
}

/// Notes declared tables and keeps no rows.
#[derive(Default)]
struct TableScan {
    other: bool,
}

/// No table or column is kept, so neither type has a value.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Nothing {}

impl Target for TableScan {
    type Table = Nothing;
    type Column = Nothing;
    const WHOLE_DATABASE: bool = false;
    const MAX_BYTES: u64 = crate::import::preview::MAX_IMPORT_FILE_BYTES as u64;

    fn table(&mut self, name: &str, declared: bool) -> Result<Option<Nothing>, DumpProblem> {
        if declared && CATALOG_TABLES.binary_search(&name).is_err() {
            self.other = true;
        }
        Ok(None)
    }

    fn column(&self, table: Nothing, _name: &str) -> Option<Nothing> {
        match table {}
    }

    fn has_keys(&self, table: Nothing, _layout: &[Option<Nothing>]) -> bool {
        match table {}
    }

    fn push(
        &mut self,
        table: Nothing,
        _offset: u64,
        _cells: Vec<(Nothing, Option<Vec<u8>>)>,
    ) -> Result<(), DumpError> {
        match table {}
    }

    fn finish(&self, _any: bool) -> Result<(), DumpProblem> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only_catalog(sql: &str) -> bool {
        declares_only_catalog_tables(sql.as_bytes()).unwrap()
    }

    #[test]
    fn the_list_is_sorted_for_binary_search() {
        assert!(CATALOG_TABLES.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn catalog_records_and_their_configuration_pass() {
        assert!(only_catalog(
            "DROP TABLE IF EXISTS `items`;\n\
             CREATE TABLE `Biblio_Metadata` (`id` int, `metadata` longtext);\n\
             INSERT INTO `biblio_metadata` VALUES (1,'<record/>');\n\
             LOCK TABLES `itemtypes` WRITE;\n\
             INSERT INTO itemtypes VALUES ('BK','Book');\n\
             UNLOCK TABLES;"
        ));
        assert!(only_catalog(""));
    }

    #[test]
    fn any_other_declared_table_is_reported() {
        // Fictional values; the scan never keeps them.
        for sql in [
            "INSERT INTO `borrower_attributes` VALUES (1,'CODE','private');",
            "CREATE TABLE `borrowers` (`borrowernumber` int);",
            "INSERT INTO `biblio_metadata` VALUES (1,'x');\n\
             INSERT INTO `issues` VALUES (1,2);",
            "CREATE TABLE `koha`.`unknown_local_table` (`a` int);",
        ] {
            assert!(!only_catalog(sql), "{sql}");
        }
    }

    #[test]
    fn dropping_or_locking_a_table_does_not_declare_it() {
        assert!(only_catalog(
            "DROP TABLE IF EXISTS `borrowers`;\nLOCK TABLES `issues` WRITE;\nUNLOCK TABLES;"
        ));
    }

    #[test]
    fn an_unreadable_dump_is_an_error() {
        assert!(declares_only_catalog_tables(b"GRANT ALL ON x TO y;".as_slice()).is_err());
    }
}
