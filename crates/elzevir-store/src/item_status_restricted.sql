-- SPDX-License-Identifier: GPL-3.0-or-later
-- The names of the numbers of "restricted" (docs/specs/circulation/lost-items.md, item 2).
-- SQLite does not change the kinds a table takes: a new one is filled from the old one.
CREATE TABLE item_status_names_now (
    kind   TEXT NOT NULL
        CHECK (kind IN ('lost', 'damaged', 'withdrawn', 'not_for_loan', 'restricted')),
    number INTEGER NOT NULL CHECK (number BETWEEN 1 AND 99),
    label  TEXT NOT NULL,
    PRIMARY KEY (kind, number),
    UNIQUE (kind, label)
) STRICT;
INSERT INTO item_status_names_now (kind, number, label)
    SELECT kind, number, label FROM item_status_names;
DROP TABLE item_status_names;
ALTER TABLE item_status_names_now RENAME TO item_status_names;
