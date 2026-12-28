-- SPDX-License-Identifier: GPL-3.0-or-later
-- Migration 485: what a partner library says by its system of what it was asked for
-- (docs/specs/circulation/interlibrary-loan.md, section 16), in the words of the library:
-- none of the codes of the standard is here. `position` is which of the times a partner was
-- asked the message is about, for one that cannot may be asked again. `sent` is the moment
-- the partner wrote, which tells a message sent again.
CREATE TABLE IF NOT EXISTS interlibrary_messages (
    id         INTEGER PRIMARY KEY,
    request_id INTEGER NOT NULL REFERENCES interlibrary_requests(id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    partner_id INTEGER NOT NULL REFERENCES partner_libraries(id),
    arrived_on TEXT NOT NULL,
    sent       TEXT NOT NULL CHECK (length(sent) <= 100),
    news       TEXT NOT NULL,
    why        TEXT,
    note       TEXT NOT NULL CHECK (length(note) <= 1000),
    due_on     TEXT,
    expected_on TEXT,
    label      TEXT NOT NULL CHECK (length(label) <= 100),
    seen       INTEGER NOT NULL DEFAULT 0 CHECK (seen IN (0, 1)),
    FOREIGN KEY (request_id, position)
        REFERENCES interlibrary_asks(request_id, position) ON DELETE CASCADE
) STRICT;

CREATE INDEX IF NOT EXISTS interlibrary_messages_by_request
    ON interlibrary_messages(request_id, position);
CREATE INDEX IF NOT EXISTS interlibrary_messages_unseen
    ON interlibrary_messages(request_id) WHERE seen = 0;
CREATE INDEX IF NOT EXISTS interlibrary_messages_by_partner
    ON interlibrary_messages(partner_id);
