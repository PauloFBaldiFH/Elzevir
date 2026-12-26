-- SPDX-License-Identifier: GPL-3.0-or-later
-- 327: the problems the public reports in the pages of the OPAC
-- (docs/specs/opac/page-problems.md). Moments are in milliseconds. One that names a patron
-- loses the name when the patron is anonymized. Who may report is a column of
-- `catalog_settings`, added by `page_problems::add_choice` when missing.
CREATE TABLE IF NOT EXISTS page_problems (
    id          INTEGER PRIMARY KEY,
    page        TEXT CHECK (page LIKE '/%' AND length(page) <= 300),
    note        TEXT NOT NULL CHECK (length(note) BETWEEN 5 AND 1000),
    patron_id   INTEGER REFERENCES patrons (id) ON DELETE SET NULL,
    reported_at INTEGER NOT NULL,
    solved_at   INTEGER,
    told        INTEGER NOT NULL DEFAULT 0 CHECK (told IN (0, 1))
) STRICT;
CREATE INDEX IF NOT EXISTS page_problems_by_patron
    ON page_problems (patron_id) WHERE patron_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS page_problems_waiting
    ON page_problems (reported_at, id) WHERE solved_at IS NULL;
