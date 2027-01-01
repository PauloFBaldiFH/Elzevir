-- SPDX-License-Identifier: GPL-3.0-or-later
-- 514: the library's own style for the public pages (docs/specs/interface/library-style.md,
-- item 15). The text is kept as it was written; the server reads it again each time it
-- starts, so a stricter reading reaches the styles of before.
CREATE TABLE IF NOT EXISTS library_style_versions (
    id           INTEGER PRIMARY KEY,
    source       TEXT NOT NULL CHECK (length(CAST(source AS BLOB)) BETWEEN 1 AND 65536),
    author_id    INTEGER REFERENCES staff_accounts (id),
    published_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS library_style (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    draft       TEXT CHECK (length(CAST(draft AS BLOB)) <= 65536),
    shown_id    INTEGER REFERENCES library_style_versions (id),
    row_version INTEGER NOT NULL DEFAULT 1
);

INSERT OR IGNORE INTO library_style (id) VALUES (1);

-- Whoever runs the portal and hands out the permissions could give this one to themselves.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
SELECT a.staff_id, 'opac_style' FROM staff_permissions a
JOIN staff_permissions b ON b.staff_id = a.staff_id AND b.permission = 'staff_accounts'
WHERE a.permission = 'opac_appearance';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
SELECT a.profile_id, 'opac_style' FROM staff_profile_permissions a
JOIN staff_profile_permissions b ON b.profile_id = a.profile_id AND b.permission = 'staff_accounts'
WHERE a.permission = 'opac_appearance';
