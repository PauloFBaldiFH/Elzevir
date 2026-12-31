-- SPDX-License-Identifier: GPL-3.0-or-later
-- 496: the list of titles of each package of electronic resources, and the files it comes
-- from (docs/specs/acquisitions/electronic-resources.md, section 7; Koha:
-- `erm_eholdings_titles`, `erm_eholdings_resources`). Created only if missing, so the step
-- can run again.
CREATE TABLE IF NOT EXISTS online_titles (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    package_id    INTEGER NOT NULL REFERENCES online_packages (id) ON DELETE RESTRICT,
    -- What finds it in next month's file, and which of the rows with that key it is.
    key           TEXT NOT NULL,
    place         INTEGER NOT NULL,
    -- The name without case and accents, for the search and the order.
    folded        TEXT NOT NULL,
    print_number  TEXT NOT NULL,
    online_number TEXT NOT NULL,
    -- The row of the file, as `ListedTitle`.
    listed        TEXT NOT NULL CHECK (json_valid(listed)),
    tie           TEXT NOT NULL DEFAULT 'missing'
                  CHECK (tie IN ('missing', 'found', 'doubt', 'chosen', 'no_record')),
    instance_id   INTEGER REFERENCES instances (id) ON DELETE SET NULL,
    left_on       TEXT,
    UNIQUE (package_id, key, place)
) STRICT;
CREATE INDEX IF NOT EXISTS online_titles_by_name ON online_titles (package_id, folded, id);
CREATE INDEX IF NOT EXISTS online_titles_by_instance ON online_titles (instance_id)
    WHERE instance_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS online_title_lists (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    package_id    INTEGER NOT NULL REFERENCES online_packages (id) ON DELETE CASCADE,
    file          TEXT NOT NULL,
    state         TEXT NOT NULL
                  CHECK (state IN ('reading', 'waiting', 'leaving', 'entering', 'done')),
    total         INTEGER NOT NULL,
    new           INTEGER NOT NULL DEFAULT 0,
    changed       INTEGER NOT NULL DEFAULT 0,
    same          INTEGER NOT NULL DEFAULT 0,
    gone          INTEGER NOT NULL DEFAULT 0,
    problems      TEXT NOT NULL CHECK (json_valid(problems)),
    problem_count INTEGER NOT NULL,
    sent_on       TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS online_title_lists_by_package ON online_title_lists (package_id, id);

-- The rows of a file that nobody used yet.
CREATE TABLE IF NOT EXISTS online_title_rows (
    list_id  INTEGER NOT NULL REFERENCES online_title_lists (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    key      TEXT NOT NULL,
    place    INTEGER NOT NULL,
    listed   TEXT NOT NULL CHECK (json_valid(listed)),
    fate     TEXT NOT NULL CHECK (fate IN ('new', 'changed', 'same')),
    title_id INTEGER REFERENCES online_titles (id) ON DELETE CASCADE,
    PRIMARY KEY (list_id, position)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS online_title_rows_by_title ON online_title_rows (title_id, list_id)
    WHERE title_id IS NOT NULL;
