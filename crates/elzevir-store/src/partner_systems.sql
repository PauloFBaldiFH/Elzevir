-- SPDX-License-Identifier: GPL-3.0-or-later
-- Migration 484: the system of a partner library, by which it is asked for a book or a copy
-- (docs/specs/circulation/interlibrary-loan.md, section 15). The security code is in a file
-- of its own; `code_file` is its name. The number each request went by is the column
-- `interlibrary_asks.system_number`, added by `interlibrary/columns.rs`.
CREATE TABLE IF NOT EXISTS partner_systems (
    partner_id   INTEGER PRIMARY KEY REFERENCES partner_libraries(id) ON DELETE CASCADE,
    address      TEXT NOT NULL CHECK (length(address) BETWEEN 1 AND 2000),
    our_list     TEXT NOT NULL,
    our_symbol   TEXT NOT NULL CHECK (length(our_symbol) BETWEEN 1 AND 50),
    their_list   TEXT NOT NULL,
    their_symbol TEXT NOT NULL CHECK (length(their_symbol) BETWEEN 1 AND 50),
    account      TEXT NOT NULL CHECK (length(account) BETWEEN 1 AND 80),
    own_network  INTEGER NOT NULL DEFAULT 0 CHECK (own_network IN (0, 1)),
    code_file    TEXT NOT NULL CHECK (code_file <> '')
) STRICT;
