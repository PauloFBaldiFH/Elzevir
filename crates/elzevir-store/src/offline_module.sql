-- SPDX-License-Identifier: GPL-3.0-or-later
-- The permission to send and decide what was done without the server
-- (docs/specs/circulation/offline.md, item 28). It goes to who had the one asked for until
-- then. Running the step again gives nothing twice.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'offline_operations' FROM staff_permissions
    WHERE permission = 'desk_exception';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'offline_operations' FROM staff_profile_permissions
    WHERE permission = 'desk_exception';
-- The page of a file reads its lines in the order of time (item 31).
CREATE INDEX IF NOT EXISTS offline_lines_by_file ON offline_lines (file_id, made_at, id);
