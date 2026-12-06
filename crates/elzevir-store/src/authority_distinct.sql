-- SPDX-License-Identifier: GPL-3.0-or-later
-- 134: pairs of authorities a cataloger marked "Not the same", so the list of likely
-- duplicates leaves them apart (docs/specs/catalog/authority-merge.md, item 18). A pair is
-- stored once, the lower id first.
CREATE TABLE authority_distinct (
    class TEXT NOT NULL CHECK (class IN ('agent', 'subject')),
    low   INTEGER NOT NULL,
    high  INTEGER NOT NULL,
    CHECK (low < high),
    PRIMARY KEY (class, low, high)
) STRICT, WITHOUT ROWID;
