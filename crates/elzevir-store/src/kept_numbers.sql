-- SPDX-License-Identifier: GPL-3.0-or-later
-- The call numbers the library chose to keep (CN-17; docs/specs/catalog/call-number.md,
-- section 44). A row counts while the Item has this very number. Every step can run again.
CREATE TABLE IF NOT EXISTS kept_call_numbers (
    item_id   INTEGER PRIMARY KEY,
    number    TEXT NOT NULL,
    author_id INTEGER,
    kept_at   INTEGER NOT NULL
) STRICT;
