-- SPDX-License-Identifier: GPL-3.0-or-later
-- 350: the column models of the baskets' spreadsheets
-- (docs/specs/acquisitions/order-sheets.md, items 7 and 8; Koha: `csv_profiles` used for
-- `export_basket`). `columns` is the JSON list of columns with their headings, read and
-- written whole. Created only if missing, so the step can run again.
CREATE TABLE IF NOT EXISTS order_sheet_models (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    format      TEXT NOT NULL CHECK (format IN ('xlsx', 'ods', 'semicolon', 'comma', 'tab')),
    columns     TEXT NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
