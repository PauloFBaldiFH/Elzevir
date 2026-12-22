-- SPDX-License-Identifier: GPL-3.0-or-later
-- A patron's request to erase their data, one per patron, until the staff carry it out (the
-- row goes with the anonymization) or decline it with a reason the patron reads
-- (docs/specs/opac/patron-account.md, items 80 to 83).
CREATE TABLE IF NOT EXISTS patron_erasure_requests (
    patron_id   INTEGER PRIMARY KEY REFERENCES patrons (id),
    asked_at    INTEGER NOT NULL,
    answered_at INTEGER,
    answer      TEXT CHECK (answer <> ''),
    CHECK ((answered_at IS NULL) = (answer IS NULL))
) STRICT;
