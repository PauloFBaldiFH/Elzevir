// SPDX-License-Identifier: GPL-3.0-or-later
//! The columns the migrations add to the rows of the choices about the catalog, as
//! `circulation_columns.rs` does for the others: each only when it is missing, so that a
//! migration may run twice.

use rusqlite::Connection;

use crate::circulation_columns::add_missing_to;

/// Migration 476: adds what the library asks of who catalogs
/// (docs/specs/operations/policy-choices.md, item 145), empty at first.
pub(crate) fn add_cataloging_choice_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "technical_settings",
        &[
            (
                "unique_inventory_number",
                "ALTER TABLE technical_settings ADD COLUMN unique_inventory_number INTEGER
                   CHECK (unique_inventory_number IN (0, 1))",
            ),
            (
                "existing_headings_only",
                "ALTER TABLE technical_settings ADD COLUMN existing_headings_only INTEGER
                   CHECK (existing_headings_only IN (0, 1))",
            ),
        ],
    )
}

/// Migration 478: adds the field of the files with the content warnings
/// (docs/specs/catalog/marc21-mapping.md, "Content warnings") and the address of the help for
/// the fields of the forms (docs/specs/catalog/editing.md, item 70), empty at first.
pub(crate) fn add_catalog_form_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "technical_settings",
        &[
            (
                "content_warning_field",
                "ALTER TABLE technical_settings ADD COLUMN content_warning_field TEXT
                   CHECK (length(content_warning_field) IN (0, 3))",
            ),
            (
                "field_help_address",
                "ALTER TABLE technical_settings ADD COLUMN field_help_address TEXT
                   CHECK (length(field_help_address) <= 500)",
            ),
        ],
    )
}

/// Migration 479: adds whether an authority shows its tree and whether a search follows its
/// links (docs/specs/catalog/authorities.md, items 78 to 80), and lets a link be to a
/// broader or a narrower term.
pub(crate) fn add_authority_relation_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "technical_settings",
        &[
            (
                "authority_hierarchy",
                "ALTER TABLE technical_settings ADD COLUMN authority_hierarchy INTEGER
                   CHECK (authority_hierarchy IN (0, 1))",
            ),
            (
                "related_terms_in_search",
                "ALTER TABLE technical_settings ADD COLUMN related_terms_in_search INTEGER
                   CHECK (related_terms_in_search IN (0, 1))",
            ),
        ],
    )?;
    connection.execute_batch(include_str!("authority_relation_kinds.sql"))
}

/// Migration 480: adds what an authority record says of the uses of its heading and of a
/// person or an organization, and whether the catalog and the OPAC follow and show it
/// (docs/specs/catalog/authorities.md, items 81 to 89).
pub(crate) fn add_authority_record_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "authority_nodes",
        &[(
            "heading_use",
            "ALTER TABLE authority_nodes ADD COLUMN heading_use INTEGER
               CHECK (heading_use BETWEEN 0 AND 7)",
        )],
    )?;
    add_missing_to(
        connection,
        "technical_settings",
        &[
            (
                "consider_heading_use",
                "ALTER TABLE technical_settings ADD COLUMN consider_heading_use INTEGER
                   CHECK (consider_heading_use IN (0, 1))",
            ),
            (
                "show_heading_use",
                "ALTER TABLE technical_settings ADD COLUMN show_heading_use INTEGER
                   CHECK (show_heading_use IN (0, 1))",
            ),
        ],
    )?;
    add_missing_to(
        connection,
        "opac_account_settings",
        &[(
            "author_information",
            "ALTER TABLE opac_account_settings ADD COLUMN author_information TEXT
               CHECK (length(author_information) <= 200)",
        )],
    )?;
    connection.execute_batch(include_str!("author_facts.sql"))
}

/// The groups of fields an import treats apart when it replaces a record.
const OVERLAY_COLUMNS: [(&str, &str); 4] = [
    (
        "import_protected",
        "ALTER TABLE technical_settings ADD COLUMN import_protected TEXT
           CHECK (length(import_protected) <= 400)",
    ),
    (
        "import_fills",
        "ALTER TABLE technical_settings ADD COLUMN import_fills TEXT
           CHECK (length(import_fills) <= 400)",
    ),
    (
        "import_joins",
        "ALTER TABLE technical_settings ADD COLUMN import_joins TEXT
           CHECK (length(import_joins) <= 400)",
    ),
    (
        "import_keeps_missing",
        "ALTER TABLE technical_settings ADD COLUMN import_keeps_missing TEXT
           CHECK (length(import_keeps_missing) <= 400)",
    ),
];

/// Migration 482: adds what an import that replaces a record does to each group of fields
/// (docs/specs/catalog/record-matching.md, item 18), nothing apart at first.
pub(crate) fn add_overlay_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(connection, "technical_settings", &OVERLAY_COLUMNS)
}
