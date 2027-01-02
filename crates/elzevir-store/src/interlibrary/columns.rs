// SPDX-License-Identifier: GPL-3.0-or-later
//! The columns the migrations add to the requests between libraries
//! (docs/specs/circulation/interlibrary-loan.md). Each is added only when it is missing, so
//! that a migration may run twice.

use rusqlite::Connection;

use crate::circulation_columns::add_missing_to;

/// The migration that adds how each partner was asked.
const ASKS_VERSION: i64 = 463;

/// The migration that adds the terms to accept and what a request costs.
const TERMS_VERSION: i64 = 466;

/// The migration of the names of the library for where a request is (W6-03, part 11).
const LABELS_VERSION: i64 = 470;

/// The migration of the batches of requests (W6-03, part 12).
const BATCHES_VERSION: i64 = 472;

/// The migration of the systems of the partners (W6-03, part 14).
const PARTNER_SYSTEMS_VERSION: i64 = 484;

/// The migration of the copies from our own shelves (W7-11).
const COPIES_VERSION: i64 = 534;

/// Adds the columns of the migration `version`, when it is one of these.
pub(crate) fn add(connection: &Connection, version: i64) -> rusqlite::Result<()> {
    match version {
        ASKS_VERSION => add_ask_columns(connection),
        TERMS_VERSION => add_terms_columns(connection),
        LABELS_VERSION => add_label_columns(connection),
        BATCHES_VERSION => add_batch_column(connection),
        PARTNER_SYSTEMS_VERSION => add_system_number_column(connection),
        COPIES_VERSION => add_copies_columns(connection),
        _ => Ok(()),
    }
}

/// Migration 534: that a request is for a copy from our own shelves, and what the library
/// chooses about those (docs/specs/circulation/article-copies.md). `direction` lists its two
/// values in a check, so the third is kept apart, in `shelf`.
fn add_copies_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "interlibrary_requests",
        &[(
            "shelf",
            "ALTER TABLE interlibrary_requests
               ADD COLUMN shelf INTEGER NOT NULL DEFAULT 0 CHECK (shelf IN (0, 1))",
        )],
    )?;
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "copies_wanted",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN copies_wanted TEXT CHECK (length(copies_wanted) <= 64)",
            ),
            (
                "copies_wanted_of_title",
                "ALTER TABLE opac_account_settings ADD COLUMN copies_wanted_of_title TEXT
                   CHECK (length(copies_wanted_of_title) <= 64)",
            ),
            (
                "copies_wanted_of_item",
                "ALTER TABLE opac_account_settings ADD COLUMN copies_wanted_of_item TEXT
                   CHECK (length(copies_wanted_of_item) <= 64)",
            ),
            (
                "copies_formats",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN copies_formats TEXT CHECK (length(copies_formats) <= 64)",
            ),
            (
                "copies_follow_host",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN copies_follow_host INTEGER CHECK (copies_follow_host IN (0, 1))",
            ),
            (
                "copies_link",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN copies_link TEXT CHECK (copies_link IN ('calc', 'always'))",
            ),
        ],
    )
}

/// Migration 484: the number by which a partner's system was asked (interlibrary-loan.md, item 118).
fn add_system_number_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "interlibrary_asks",
        &[(
            "system_number",
            "ALTER TABLE interlibrary_asks ADD COLUMN system_number TEXT NOT NULL DEFAULT ''",
        )],
    )
}

/// Migration 463: the address a partner was asked at, and the number it gave the request
/// (interlibrary-loan.md, items 69 and 72). The number a request has is of the partner asked
/// last, and an answer nobody gave before the request ended is awaited no more.
fn add_ask_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "interlibrary_asks",
        &[
            (
                "mailed_to",
                "ALTER TABLE interlibrary_asks ADD COLUMN mailed_to TEXT NOT NULL DEFAULT ''",
            ),
            (
                "reference",
                "ALTER TABLE interlibrary_asks ADD COLUMN reference TEXT NOT NULL DEFAULT ''",
            ),
        ],
    )?;
    connection.execute_batch(
        "UPDATE interlibrary_asks SET reference = r.reference
         FROM interlibrary_requests r
         WHERE r.id = request_id AND interlibrary_asks.reference = '' AND r.reference <> ''
           AND position = (SELECT max(position) FROM interlibrary_asks a
                           WHERE a.request_id = r.id);
         UPDATE interlibrary_asks SET answered_on = r.finished_on, accepted = 0
         FROM interlibrary_requests r
         WHERE r.id = request_id AND answered_on IS NULL AND r.finished_on IS NOT NULL",
    )
}

/// Migration 466: the terms to accept and what a request costs (interlibrary-loan.md,
/// section 9), empty at first.
fn add_terms_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "loan_terms",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN loan_terms TEXT CHECK (length(loan_terms) <= 2000)",
            ),
            (
                "loan_terms_answers",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN loan_terms_answers TEXT CHECK (length(loan_terms_answers) <= 4100)",
            ),
            (
                "copy_terms",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN copy_terms TEXT CHECK (length(copy_terms) <= 2000)",
            ),
            (
                "copy_terms_answers",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN copy_terms_answers TEXT CHECK (length(copy_terms_answers) <= 4100)",
            ),
        ],
    )?;
    add_missing_to(
        connection,
        "interlibrary_requests",
        &[
            (
                "terms_id",
                "ALTER TABLE interlibrary_requests
                   ADD COLUMN terms_id INTEGER REFERENCES interlibrary_terms(id)",
            ),
            (
                "terms_answer",
                "ALTER TABLE interlibrary_requests
                   ADD COLUMN terms_answer TEXT NOT NULL DEFAULT ''",
            ),
            (
                "terms_on",
                "ALTER TABLE interlibrary_requests ADD COLUMN terms_on TEXT",
            ),
            (
                "cost",
                "ALTER TABLE interlibrary_requests ADD COLUMN cost INTEGER CHECK (cost >= 0)",
            ),
            (
                "paid",
                "ALTER TABLE interlibrary_requests ADD COLUMN paid INTEGER CHECK (paid >= 0)",
            ),
        ],
    )
}

/// Migration 470: the library's own names for where a request is, the one a request has, and
/// the address of a branch for the messages about requests (interlibrary-loan.md, section
/// 12), empty at first.
fn add_label_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[(
            "status_names",
            "ALTER TABLE opac_account_settings
               ADD COLUMN status_names TEXT CHECK (length(status_names) <= 4100)",
        )],
    )?;
    add_missing_to(
        connection,
        "interlibrary_requests",
        &[
            (
                "label",
                "ALTER TABLE interlibrary_requests ADD COLUMN label TEXT NOT NULL DEFAULT ''",
            ),
            (
                "public_label",
                "ALTER TABLE interlibrary_requests
                   ADD COLUMN public_label TEXT NOT NULL DEFAULT ''",
            ),
        ],
    )?;
    add_missing_to(
        connection,
        "branches",
        &[(
            "requests_email",
            "ALTER TABLE branches
               ADD COLUMN requests_email TEXT CHECK (length(requests_email) <= 254)",
        )],
    )
}

/// Migration 472: the batch a request is in (interlibrary-loan.md, section 13).
fn add_batch_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "interlibrary_requests",
        &[(
            "batch_id",
            "ALTER TABLE interlibrary_requests ADD COLUMN batch_id INTEGER
               REFERENCES interlibrary_batches(id) ON DELETE SET NULL",
        )],
    )?;
    connection.execute_batch(
        "CREATE INDEX IF NOT EXISTS interlibrary_requests_by_batch
             ON interlibrary_requests(batch_id) WHERE batch_id IS NOT NULL;",
    )
}
