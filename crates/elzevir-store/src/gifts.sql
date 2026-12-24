-- SPDX-License-Identifier: GPL-3.0-or-later
-- 307: what enters the library without a purchase (docs/specs/acquisitions/gifts.md, items
-- 17 to 26): the entries, their titles with what became of each, and how the library came
-- to have an Item. A title keeps the number of a record that was deleted as none.
CREATE TABLE IF NOT EXISTS gift_entries (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    row_version INTEGER NOT NULL DEFAULT 1,
    kind        TEXT NOT NULL CHECK (kind IN ('gift', 'exchange')),
    donor_id    INTEGER REFERENCES donors (id),
    branch_id   INTEGER NOT NULL REFERENCES branches (id),
    received_on TEXT NOT NULL
        CHECK (received_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    note        TEXT CHECK (length(note) BETWEEN 1 AND 2000),
    CHECK (kind = 'gift' OR donor_id IS NOT NULL)
) STRICT;
CREATE INDEX IF NOT EXISTS gift_entries_by_donor ON gift_entries (donor_id)
    WHERE donor_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS gift_entries_by_day ON gift_entries (received_on, id);

-- The note of an entry may name who gave the material, so it goes whenever the donor's data
-- does: erased by staff, by its period or with the patron.
CREATE TRIGGER IF NOT EXISTS gift_notes_erased AFTER UPDATE ON donors
WHEN NEW.name IS NULL AND NEW.patron_id IS NULL
BEGIN
    UPDATE gift_entries SET note = NULL, row_version = row_version + 1
    WHERE donor_id = NEW.id AND note IS NOT NULL;
END;

CREATE TABLE IF NOT EXISTS gift_titles (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    entry_id    INTEGER NOT NULL REFERENCES gift_entries (id) ON DELETE CASCADE,
    row_version INTEGER NOT NULL DEFAULT 1,
    title       TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 500),
    author      TEXT NOT NULL DEFAULT '' CHECK (length(author) <= 200),
    isbn        TEXT NOT NULL DEFAULT '' CHECK (length(isbn) <= 40),
    year        TEXT NOT NULL DEFAULT '' CHECK (length(year) <= 40),
    copies      INTEGER NOT NULL CHECK (copies BETWEEN 1 AND 1000),
    decision    TEXT NOT NULL DEFAULT 'waiting'
        CHECK (decision IN ('waiting', 'accepted', 'refused')),
    decided_on  TEXT CHECK (decided_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    destination TEXT CHECK (destination IN ('returned', 'passed_on', 'discarded')),
    instance_id INTEGER REFERENCES instances (id) ON DELETE SET NULL,
    CHECK ((decision = 'waiting') = (decided_on IS NULL)),
    CHECK ((decision = 'refused') = (destination IS NOT NULL)),
    CHECK (instance_id IS NULL OR decision = 'accepted')
) STRICT;
CREATE INDEX IF NOT EXISTS gift_titles_by_entry ON gift_titles (entry_id, id);
CREATE INDEX IF NOT EXISTS gift_titles_by_instance ON gift_titles (instance_id)
    WHERE instance_id IS NOT NULL;

-- How the library came to have an Item (`bf:immediateAcquisition`). An Item without a row
-- has no known source: nothing is guessed from what Koha or a file wrote in free text.
CREATE TABLE IF NOT EXISTS item_sources (
    item_id  INTEGER PRIMARY KEY REFERENCES items (id) ON DELETE CASCADE,
    source   TEXT NOT NULL CHECK (source IN ('purchase', 'gift', 'exchange')),
    title_id INTEGER REFERENCES gift_titles (id) ON DELETE SET NULL,
    CHECK (title_id IS NULL OR source <> 'purchase')
) STRICT;
CREATE INDEX IF NOT EXISTS item_sources_by_title ON item_sources (title_id)
    WHERE title_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS item_sources_by_source ON item_sources (source, item_id);
