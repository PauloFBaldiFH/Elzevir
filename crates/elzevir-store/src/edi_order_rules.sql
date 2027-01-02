-- SPDX-License-Identifier: GPL-3.0-or-later
-- The rules that a connection with a vendor has for its MARC files of orders
-- (docs/specs/acquisitions/order-files.md, items 7 to 9).
CREATE TABLE IF NOT EXISTS edi_order_rules (
    id            INTEGER PRIMARY KEY,
    connection_id INTEGER NOT NULL REFERENCES edi_connections (id) ON DELETE CASCADE,
    description   TEXT NOT NULL CHECK (length(description) BETWEEN 1 AND 100),
    -- It goes by its code, in the budget that is open.
    fund_id       INTEGER REFERENCES funds (id) ON DELETE SET NULL,
    -- The files it takes, by the first record; both empty for every file.
    match_field   TEXT NOT NULL CHECK (length(match_field) <= 5),
    match_value   TEXT NOT NULL CHECK (length(match_value) <= 200),
    -- Where the name of the basket is; empty for the name of the file.
    name_field    TEXT NOT NULL CHECK (length(name_field) <= 5),
    -- How a title is found in the catalog; none for a new record each time.
    finds_by      TEXT CHECK (finds_by IN ('control', 'isbn', 'issn')),
    -- The account of Koha it came from, so that it comes once.
    koha_account  INTEGER UNIQUE,
    CHECK ((match_field = '') = (match_value = ''))
) STRICT;

CREATE INDEX IF NOT EXISTS edi_order_rules_by_connection ON edi_order_rules (connection_id);
CREATE INDEX IF NOT EXISTS edi_order_rules_by_fund ON edi_order_rules (fund_id)
    WHERE fund_id IS NOT NULL;
