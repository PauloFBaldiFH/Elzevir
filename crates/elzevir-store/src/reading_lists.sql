-- SPDX-License-Identifier: GPL-3.0-or-later
-- The titles a period of a course asks for (docs/specs/circulation/course-reserves.md,
-- item 25): an edition, any edition of a Work, or a text. The title is kept, so an entry whose
-- record is deleted goes on as a text, and `had_record` says that there was one.
-- A number is never given twice, for a record in the bin remembers its entries by it.
CREATE TABLE IF NOT EXISTS course_entries (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    offering_id   INTEGER NOT NULL REFERENCES course_offerings (id) ON DELETE CASCADE,
    complementary INTEGER NOT NULL DEFAULT 0 CHECK (complementary IN (0, 1)),
    position      INTEGER NOT NULL,
    instance_id   INTEGER REFERENCES instances (id) ON DELETE SET NULL,
    work_id       INTEGER REFERENCES works (id) ON DELETE SET NULL,
    title         TEXT NOT NULL CHECK (trim(title) <> ''),
    had_record    INTEGER NOT NULL CHECK (had_record IN (0, 1)),
    staff_note    TEXT NOT NULL DEFAULT '',
    public_note   TEXT NOT NULL DEFAULT '',
    CHECK (instance_id IS NULL OR work_id IS NULL)
) STRICT;
CREATE INDEX IF NOT EXISTS course_entries_by_offering
    ON course_entries (offering_id, complementary, position);
CREATE INDEX IF NOT EXISTS course_entries_by_instance
    ON course_entries (instance_id) WHERE instance_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS course_entries_by_work
    ON course_entries (work_id) WHERE work_id IS NOT NULL;
