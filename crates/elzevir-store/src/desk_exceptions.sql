-- SPDX-License-Identifier: GPL-3.0-or-later
-- 225: the desk exception (docs/specs/circulation/desk-exceptions.md, items 1 to 7). The
-- permission `desk_exception` goes to every account and profile with circulation, so that
-- nobody loses the confirmations they made before the block matrix (item 2). The register
-- of exception reasons keeps a retired reason, so that the exceptions that gave it keep
-- its name; its name is unique only among the reasons the desk offers (items 4 and 5).
-- Created only if missing, so the step can run again for fixtures that rebuild an older
-- schema.
CREATE TABLE IF NOT EXISTS desk_exception_reasons (
    id      INTEGER PRIMARY KEY,
    name    TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    retired INTEGER NOT NULL DEFAULT 0 CHECK (retired IN (0, 1))
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS desk_exception_reasons_offered
    ON desk_exception_reasons (name COLLATE NOCASE) WHERE retired = 0;
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'desk_exception' FROM staff_permissions
    WHERE permission = 'circulation';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'desk_exception' FROM staff_profile_permissions
    WHERE permission = 'circulation';
