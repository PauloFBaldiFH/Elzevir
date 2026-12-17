-- SPDX-License-Identifier: GPL-3.0-or-later
-- 200: claims of late order lines (docs/specs/acquisitions/late-orders.md, items 8 and 13).
-- Each claim of a line is one row with its day in the library's time zone, as Koha keeps a
-- row of `aqorders_claims` with `claimed_on` for each; the claims go with their line. The
-- permission `receive` goes to every account and profile with administration, as the
-- ordering permissions did. Created only if missing, so the step can run again for fixtures
-- that rebuild an older schema.
CREATE TABLE IF NOT EXISTS order_line_claims (
    id         INTEGER PRIMARY KEY,
    line_id    INTEGER NOT NULL REFERENCES order_lines (id) ON DELETE CASCADE,
    claimed_on TEXT NOT NULL
        CHECK (claimed_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]')
) STRICT;
CREATE INDEX IF NOT EXISTS order_line_claims_by_line ON order_line_claims (line_id);
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'receive' FROM staff_permissions WHERE permission = 'administration';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'receive' FROM staff_profile_permissions
    WHERE permission = 'administration';
