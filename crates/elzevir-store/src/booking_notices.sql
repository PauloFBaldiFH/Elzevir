-- SPDX-License-Identifier: GPL-3.0-or-later
-- What a message says of its booking, until it goes (docs/specs/circulation/bookings.md,
-- item 27).
CREATE TABLE IF NOT EXISTS notice_bookings (
    notice_id INTEGER PRIMARY KEY REFERENCES notices (id) ON DELETE CASCADE,
    title     TEXT NOT NULL,
    starts    TEXT NOT NULL,
    ends      TEXT NOT NULL,
    reason    TEXT
) STRICT;

-- The numbers the bookings had in Koha, so that a second switch adds none twice
-- (docs/specs/migration/koha-circulation.md, item 31). An ended booking keeps its row number.
CREATE TABLE IF NOT EXISTS koha_booking_keys (
    booking_id INTEGER PRIMARY KEY,
    local_id   INTEGER NOT NULL
) STRICT;
