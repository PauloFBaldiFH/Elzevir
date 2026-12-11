-- SPDX-License-Identifier: GPL-3.0-or-later
-- 162: the invitation links of patron lists (docs/specs/opac/lists.md, items 22 and 23;
-- Koha: `virtualshelfshares` before acceptance, with `invitekey` and `sharedate`). Only the
-- SHA-256 of a link's key is kept, with the moment it stops working; accepting deletes the
-- row, so a link works once, and deleting the list deletes its links.
CREATE TABLE record_list_invitations (
    key_hash   TEXT NOT NULL PRIMARY KEY CHECK (length(key_hash) = 64),
    list_id    INTEGER NOT NULL REFERENCES record_lists (id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX record_list_invitations_by_list ON record_list_invitations (list_id);
