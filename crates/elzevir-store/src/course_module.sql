-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the library says of each period of a course, and who works with them
-- (docs/specs/circulation/course-reserves.md, items 12 to 14 and 20). The columns of
-- `course_offerings` are added by `courses::add_columns` when missing.
CREATE TABLE IF NOT EXISTS course_instructors (
    offering_id INTEGER NOT NULL REFERENCES course_offerings (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    name        TEXT NOT NULL CHECK (trim(name) <> ''),
    PRIMARY KEY (offering_id, position)
) STRICT, WITHOUT ROWID;

-- The three permissions go to who moves Items between shelves today. Running it again gives
-- nothing twice.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT held.staff_id, given.permission FROM staff_permissions held
    CROSS JOIN (SELECT 'course_reserves' AS permission UNION ALL SELECT 'course_items_add'
                UNION ALL SELECT 'course_items_remove') given
    WHERE held.permission = 'circulation_back_office';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT held.profile_id, given.permission FROM staff_profile_permissions held
    CROSS JOIN (SELECT 'course_reserves' AS permission UNION ALL SELECT 'course_items_add'
                UNION ALL SELECT 'course_items_remove') given
    WHERE held.permission = 'circulation_back_office';
