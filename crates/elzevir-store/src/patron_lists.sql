-- SPDX-License-Identifier: GPL-3.0-or-later
-- 160: the patrons a patron list is shared with (docs/specs/opac/lists.md, items 2, 16 to
-- 18 and 24; Koha: `virtualshelfshares` once accepted). Only patron lists are shared, which
-- the commands keep; deleting the list deletes its shares.
CREATE TABLE record_list_sharees (
    list_id     INTEGER NOT NULL REFERENCES record_lists (id) ON DELETE CASCADE,
    patron_id   INTEGER NOT NULL REFERENCES patrons (id),
    accepted_at INTEGER NOT NULL,
    PRIMARY KEY (list_id, patron_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX record_list_sharees_by_patron ON record_list_sharees (patron_id);
