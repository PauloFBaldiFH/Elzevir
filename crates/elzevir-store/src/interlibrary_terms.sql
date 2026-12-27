-- SPDX-License-Identifier: GPL-3.0-or-later
-- What whoever asks another library accepts, and what a request costs
-- (docs/specs/circulation/interlibrary-loan.md, section 9). The columns of the requests and
-- of the choices are added by `circulation_columns::add_terms_columns`.

-- Each text somebody accepted, once for all the requests that accepted the same.
CREATE TABLE IF NOT EXISTS interlibrary_terms (
    id   INTEGER PRIMARY KEY,
    text TEXT NOT NULL UNIQUE CHECK (length(text) BETWEEN 1 AND 2000)
) STRICT;

-- The manual charges of a patron that are about a request of theirs.
CREATE TABLE IF NOT EXISTS interlibrary_charges (
    line_id    INTEGER PRIMARY KEY REFERENCES account_lines(id) ON DELETE CASCADE,
    request_id INTEGER NOT NULL REFERENCES interlibrary_requests(id)
) STRICT;
CREATE INDEX IF NOT EXISTS interlibrary_charges_by_request
    ON interlibrary_charges(request_id);
