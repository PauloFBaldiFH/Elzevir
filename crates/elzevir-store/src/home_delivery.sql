-- SPDX-License-Identifier: GPL-3.0-or-later
-- 539: books taken to patrons at home (docs/specs/circulation/home-delivery.md): who is in the
-- service, who helps, and the visits. Nothing here says why a patron is visited. Everything goes
-- when the service of the patron ends, and no later than `until`.
CREATE TABLE IF NOT EXISTS home_delivery_profiles (
    patron_id   INTEGER PRIMARY KEY REFERENCES patrons (id),
    row_version INTEGER NOT NULL DEFAULT 1,
    -- From 1, Monday; NULL is any day.
    weekday     INTEGER CHECK (weekday BETWEEN 1 AND 7),
    -- Every so many weeks; 0 is only when the patron asks.
    weeks       INTEGER NOT NULL CHECK (weeks BETWEEN 0 AND 52),
    materials   TEXT NOT NULL,
    subjects    TEXT NOT NULL,
    authors     TEXT NOT NULL,
    note        TEXT NOT NULL,
    -- NULL while a patron who came from Koha was not asked.
    agreed_on   TEXT,
    -- The last day all this is kept.
    until       TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS home_delivery_helpers (
    patron_id   INTEGER PRIMARY KEY REFERENCES patrons (id),
    chooses     INTEGER NOT NULL CHECK (chooses IN (0, 1)),
    delivers    INTEGER NOT NULL CHECK (delivers IN (0, 1)),
    CHECK (chooses = 1 OR delivers = 1)
) STRICT;

CREATE TABLE IF NOT EXISTS home_delivery_visits (
    id          INTEGER PRIMARY KEY,
    row_version INTEGER NOT NULL DEFAULT 1,
    patron_id   INTEGER NOT NULL REFERENCES patrons (id),
    day         TEXT NOT NULL,
    part        TEXT NOT NULL CHECK (part IN ('morning', 'afternoon', 'evening')),
    UNIQUE (patron_id, day, part)
) STRICT;
CREATE INDEX IF NOT EXISTS home_delivery_visits_by_day ON home_delivery_visits (day);

-- Who chooses the books of a visit, and who takes them.
CREATE TABLE IF NOT EXISTS home_delivery_visit_helpers (
    visit_id    INTEGER NOT NULL REFERENCES home_delivery_visits (id) ON DELETE CASCADE,
    task        TEXT NOT NULL CHECK (task IN ('choose', 'deliver')),
    patron_id   INTEGER NOT NULL REFERENCES patrons (id),
    PRIMARY KEY (visit_id, task)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS home_delivery_visit_helpers_by_patron ON home_delivery_visit_helpers (patron_id);
