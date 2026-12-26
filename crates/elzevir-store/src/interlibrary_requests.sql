-- SPDX-License-Identifier: GPL-3.0-or-later
-- The requests between libraries (docs/specs/circulation/interlibrary-loan.md, section 3).
-- The states are those of `elzevir_domain::interlibrary`, which the code reads back; they are
-- not listed here, because the parts of the card that follow add some.
CREATE TABLE IF NOT EXISTS interlibrary_requests (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    direction   TEXT NOT NULL CHECK (direction IN ('ours', 'theirs')),
    kind        TEXT NOT NULL CHECK (kind IN ('loan', 'copy')),
    state       TEXT NOT NULL,
    -- Who asks when it is ours; absent once they were forgotten.
    patron_id   INTEGER REFERENCES patrons(id) ON DELETE SET NULL,
    -- The one that asks, or the last one that was asked.
    partner_id  INTEGER REFERENCES partner_libraries(id),
    branch_id   INTEGER NOT NULL REFERENCES branches(id),
    title       TEXT NOT NULL CHECK (trim(title) <> ''),
    author      TEXT NOT NULL DEFAULT '',
    publisher   TEXT NOT NULL DEFAULT '',
    year        TEXT NOT NULL DEFAULT '',
    edition     TEXT NOT NULL DEFAULT '',
    number      TEXT NOT NULL DEFAULT '',
    container   TEXT NOT NULL DEFAULT '',
    volume      TEXT NOT NULL DEFAULT '',
    issue       TEXT NOT NULL DEFAULT '',
    pages       TEXT NOT NULL DEFAULT '',
    -- The words the queue finds it by, without case and accents.
    searched    TEXT NOT NULL,
    needed_by   TEXT,
    note        TEXT NOT NULL DEFAULT '',
    reference   TEXT NOT NULL DEFAULT '',
    reason      TEXT NOT NULL DEFAULT '',
    asked_on    TEXT NOT NULL,
    finished_on TEXT,
    row_version INTEGER NOT NULL DEFAULT 1,
    CHECK (direction = 'ours' OR (patron_id IS NULL AND partner_id IS NOT NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS interlibrary_requests_by_state
    ON interlibrary_requests(state, direction);
CREATE INDEX IF NOT EXISTS interlibrary_requests_by_patron
    ON interlibrary_requests(patron_id) WHERE patron_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS interlibrary_requests_by_partner
    ON interlibrary_requests(partner_id) WHERE partner_id IS NOT NULL;

-- Each time a partner was asked for one.
CREATE TABLE IF NOT EXISTS interlibrary_asks (
    request_id  INTEGER NOT NULL REFERENCES interlibrary_requests(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    partner_id  INTEGER NOT NULL REFERENCES partner_libraries(id),
    asked_on    TEXT NOT NULL,
    answered_on TEXT,
    accepted    INTEGER CHECK (accepted IN (0, 1)),
    reason      TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (request_id, position),
    CHECK ((answered_on IS NULL) = (accepted IS NULL))
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS interlibrary_asks_by_partner ON interlibrary_asks(partner_id);

CREATE TABLE IF NOT EXISTS interlibrary_comments (
    id         INTEGER PRIMARY KEY,
    request_id INTEGER NOT NULL REFERENCES interlibrary_requests(id) ON DELETE CASCADE,
    said_on    TEXT NOT NULL,
    said_by    INTEGER REFERENCES staff_accounts(id) ON DELETE SET NULL,
    text       TEXT NOT NULL CHECK (trim(text) <> '')
) STRICT;
CREATE INDEX IF NOT EXISTS interlibrary_comments_by_request
    ON interlibrary_comments(request_id);

-- Who has the back office of circulation sees and handles them. Running it again gives
-- nothing twice.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT s.staff_id, p.value FROM staff_permissions s,
        json_each('["interlibrary_view","interlibrary_requests"]') p
    WHERE s.permission = 'circulation_back_office';
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT s.profile_id, p.value FROM staff_profile_permissions s,
        json_each('["interlibrary_view","interlibrary_requests"]') p
    WHERE s.permission = 'circulation_back_office';
