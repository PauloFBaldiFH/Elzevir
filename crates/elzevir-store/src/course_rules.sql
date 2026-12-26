-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the courses change about the Items set aside for them
-- (docs/specs/circulation/course-reserves.md, section 1; ADR 0039). The Item keeps its own
-- values in `items`; a row here holds from the first to the last day of its offering, and the
-- program compares those days with today, so nothing has to be put back when it ends.
CREATE TABLE IF NOT EXISTS courses (
    id          INTEGER PRIMARY KEY,
    department  TEXT CHECK (trim(department) <> ''),
    number      TEXT CHECK (trim(number) <> ''),
    name        TEXT NOT NULL CHECK (trim(name) <> ''),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;

-- A course in one period. Without a last day it goes on until the library gives it one.
-- A number is never given twice, for an Item in the bin remembers its offering by it.
CREATE TABLE IF NOT EXISTS course_offerings (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    course_id   INTEGER NOT NULL REFERENCES courses (id),
    first_day   TEXT NOT NULL,
    last_day    TEXT,
    row_version INTEGER NOT NULL DEFAULT 1,
    CHECK (last_day IS NULL OR first_day <= last_day)
) STRICT;
CREATE INDEX IF NOT EXISTS course_offerings_by_course ON course_offerings (course_id);

-- What is left out stays the Item's own, and a rule that changes nothing is no rule.
CREATE TABLE IF NOT EXISTS course_item_rules (
    item_id        INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    offering_id    INTEGER NOT NULL REFERENCES course_offerings (id) ON DELETE CASCADE,
    policy_id      INTEGER REFERENCES circulation_policies (id),
    sublocation_id INTEGER REFERENCES sublocations (id),
    collection_id  INTEGER REFERENCES collections (id),
    PRIMARY KEY (item_id, offering_id),
    CHECK (coalesce(policy_id, sublocation_id, collection_id) IS NOT NULL)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS course_item_rules_by_offering ON course_item_rules (offering_id);
