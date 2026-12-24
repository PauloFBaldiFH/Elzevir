-- SPDX-License-Identifier: GPL-3.0-or-later
-- 335: the statements that a patron owes nothing (docs/specs/circulation/discharge.md;
-- evolution roadmap item Q-01).
--
-- One row goes from the request to the reversal. A row with no `requested_at` was issued by
-- the staff with no request, and one with no `requested_by` was asked by the patron. It waits
-- while it has neither `issued_at` nor `closed_at`: `closed_as` says whether the patron
-- withdrew the request or the staff declined it. `code` is empty on the statements that came
-- from Koha, which has none.
--
-- What the closing changed is kept to be given back: `restriction_id` is the restriction it
-- placed, and `former_expires` the end of the enrolment, with `enrolment_ended` saying that
-- it was changed, because an enrolment may have had no end.
CREATE TABLE IF NOT EXISTS patron_discharges (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    patron_id       INTEGER NOT NULL REFERENCES patrons (id),
    kind            TEXT NOT NULL CHECK (kind IN ('on_date', 'closing')),
    requested_at    TEXT,
    requested_by    INTEGER,
    closed_as       TEXT CHECK (closed_as IN ('withdrawn', 'declined')),
    closed_at       TEXT,
    closed_by       INTEGER,
    closed_reason   TEXT,
    issued_at       TEXT,
    issued_by       INTEGER,
    branch_id       INTEGER,
    code            TEXT UNIQUE,
    batch_id        INTEGER,
    restriction_id  INTEGER,
    enrolment_ended INTEGER NOT NULL DEFAULT 0 CHECK (enrolment_ended IN (0, 1)),
    former_expires  TEXT,
    reversed_at     TEXT,
    reversed_by     INTEGER,
    reversal_reason TEXT,
    CHECK (requested_at IS NOT NULL OR issued_at IS NOT NULL),
    CHECK ((closed_as IS NULL) = (closed_at IS NULL)),
    CHECK (closed_at IS NULL OR issued_at IS NULL),
    CHECK (reversed_at IS NULL OR issued_at IS NOT NULL)
) STRICT;
CREATE INDEX IF NOT EXISTS patron_discharges_by_patron ON patron_discharges (patron_id);
CREATE UNIQUE INDEX IF NOT EXISTS patron_discharges_one_waiting
    ON patron_discharges (patron_id) WHERE issued_at IS NULL AND closed_at IS NULL;
