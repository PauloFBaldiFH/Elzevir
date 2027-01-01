// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices of the works authors send, and who sends them
//! (docs/specs/repository/academic-output.md, items 14 to 19).

use rusqlite::Connection;

use crate::circulation_columns::add_missing_to;

/// Migration 529: the choices, empty at first, and the mark of the categories that send,
/// which none has.
pub(crate) fn add(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "sent_work_kinds",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN sent_work_kinds TEXT CHECK (length(sent_work_kinds) <= 4100)",
            ),
            (
                "sent_embargo_months",
                "ALTER TABLE opac_account_settings ADD COLUMN sent_embargo_months INTEGER
                   CHECK (sent_embargo_months BETWEEN 0 AND 4294967295)",
            ),
            (
                "sent_file_megabytes",
                "ALTER TABLE opac_account_settings ADD COLUMN sent_file_megabytes INTEGER
                   CHECK (sent_file_megabytes BETWEEN 1 AND 4294967295)",
            ),
            (
                "sent_only_pdf",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN sent_only_pdf INTEGER CHECK (sent_only_pdf IN (0, 1))",
            ),
            (
                "sent_declaration",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN sent_declaration TEXT CHECK (length(sent_declaration) <= 2000)",
            ),
        ],
    )?;
    add_missing_to(
        connection,
        "patron_categories",
        &[(
            "sends_works",
            "ALTER TABLE patron_categories ADD COLUMN sends_works INTEGER NOT NULL DEFAULT 0
                CHECK (sends_works IN (0, 1))",
        )],
    )
}
