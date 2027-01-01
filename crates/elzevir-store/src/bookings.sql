-- SPDX-License-Identifier: GPL-3.0-or-later
-- Items kept for a patron between two days (docs/specs/circulation/bookings.md).

-- The circulation policies whose Items are for booking.
CREATE TABLE IF NOT EXISTS booking_policies (
    policy_id INTEGER PRIMARY KEY REFERENCES circulation_policies (id) ON DELETE CASCADE
) STRICT;

-- The Items that are, or are not, for booking whatever their policy says.
CREATE TABLE IF NOT EXISTS booking_items (
    item_id  INTEGER PRIMARY KEY REFERENCES items (id) ON DELETE CASCADE,
    bookable INTEGER NOT NULL CHECK (bookable IN (0, 1))
) STRICT;

-- The open bookings. `item_id` is the Item each has now, none when no copy is left for it;
-- `asked_item_id` the one the patron asked for, none for any copy.
CREATE TABLE IF NOT EXISTS bookings (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    patron_id     INTEGER NOT NULL REFERENCES patrons (id),
    instance_id   INTEGER NOT NULL REFERENCES instances (id),
    asked_item_id INTEGER REFERENCES items (id),
    item_id       INTEGER REFERENCES items (id),
    pickup_id     INTEGER NOT NULL REFERENCES branches (id),
    starts        TEXT NOT NULL,
    ends          TEXT NOT NULL,
    made_at       TEXT NOT NULL,
    row_version   INTEGER NOT NULL DEFAULT 1,
    CHECK (starts <= ends)
) STRICT;
CREATE INDEX IF NOT EXISTS bookings_by_item ON bookings (item_id);
CREATE INDEX IF NOT EXISTS bookings_by_asked_item ON bookings (asked_item_id);
CREATE INDEX IF NOT EXISTS bookings_by_instance ON bookings (instance_id);
CREATE INDEX IF NOT EXISTS bookings_by_patron ON bookings (patron_id);
CREATE INDEX IF NOT EXISTS bookings_by_start ON bookings (starts);

-- Those that ended; `asked_item` says whether the patron had asked for that Item. The title and
-- the Item may be gone, and the patron is forgotten when a
-- returned loan of that day would be.
CREATE TABLE IF NOT EXISTS ended_bookings (
    id          INTEGER PRIMARY KEY,
    patron_id   INTEGER REFERENCES patrons (id),
    instance_id INTEGER NOT NULL,
    item_id     INTEGER,
    asked_item  INTEGER NOT NULL CHECK (asked_item IN (0, 1)),
    pickup_id   INTEGER NOT NULL REFERENCES branches (id),
    starts      TEXT NOT NULL,
    ends        TEXT NOT NULL,
    made_at     TEXT NOT NULL,
    ended_at    TEXT NOT NULL,
    outcome     TEXT NOT NULL CHECK (outcome IN ('collected', 'cancelled', 'not_collected')),
    reason      TEXT,
    loan_id     INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS ended_bookings_by_patron ON ended_bookings (patron_id, ended_at);
CREATE INDEX IF NOT EXISTS ended_bookings_by_loan ON ended_bookings (loan_id) WHERE loan_id IS NOT NULL;
