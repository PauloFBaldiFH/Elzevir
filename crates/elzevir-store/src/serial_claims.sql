-- SPDX-License-Identifier: GPL-3.0-or-later
-- 158: claims of serial issues (docs/specs/serials/late-issues.md, items 13 and 15). Each
-- issue keeps how many times it was claimed and the day of its last claim (Koha:
-- `serial.claims_count`, `claimdate`), and staff who receive issues may claim them.
ALTER TABLE serial_issues ADD COLUMN claims INTEGER NOT NULL DEFAULT 0 CHECK (claims >= 0);
ALTER TABLE serial_issues ADD COLUMN claimed_on TEXT;
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'claim_issues' FROM staff_permissions
    WHERE permission = 'receive_issues';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'claim_issues' FROM staff_profile_permissions
    WHERE permission = 'receive_issues';
