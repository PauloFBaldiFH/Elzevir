-- SPDX-License-Identifier: GPL-3.0-or-later
-- 290: what reports ask of the desk and of the OPAC, as rows (docs/specs/operations/reports.md,
-- "Desk exceptions and OPAC sign-ins in a report").
--
-- Each desk exception that was used, beside the audit entry of its operation, which keeps it
-- whole (docs/specs/circulation/desk-exceptions.md, item 14). Without its note, which is what
-- the desk wrote about a person, and without the patron. `desk_exceptions::migrate` fills in
-- those from before.
CREATE TABLE IF NOT EXISTS desk_exceptions (
    id        INTEGER PRIMARY KEY,
    kind      INTEGER NOT NULL CHECK (kind IN (1, 3)),
    item_id   INTEGER NOT NULL,
    branch_id INTEGER NOT NULL REFERENCES branches (id),
    staff_id  INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    reason_id INTEGER REFERENCES desk_exception_reasons (id),
    opened_at TEXT NOT NULL,
    UNIQUE (kind, item_id, opened_at)
) STRICT;
CREATE INDEX IF NOT EXISTS desk_exceptions_by_day ON desk_exceptions (substr(opened_at, 1, 10));

-- How many times patrons signed in to the OPAC each day, by their home branch and category. It
-- never held who (docs/specs/circulation/lgpd.md, item 33b).
CREATE TABLE IF NOT EXISTS opac_sign_ins (
    id          INTEGER PRIMARY KEY,
    day         TEXT NOT NULL,
    branch_id   INTEGER REFERENCES branches (id) ON DELETE SET NULL,
    category_id INTEGER REFERENCES patron_categories (id) ON DELETE SET NULL,
    sign_ins    INTEGER NOT NULL CHECK (sign_ins > 0),
    UNIQUE (day, branch_id, category_id)
) STRICT;
