-- SPDX-License-Identifier: GPL-3.0-or-later
-- 237: the messages about and to a patron (docs/specs/circulation/patron-messages.md;
-- Koha: `messages`). Moments are seconds. `author_name` holds the name of a Koha author who
-- has no staff account here. A message ends once: read by the patron, or by the staff.
CREATE TABLE IF NOT EXISTS patron_messages (
    id          INTEGER PRIMARY KEY,
    patron_id   INTEGER NOT NULL REFERENCES patrons (id),
    audience    TEXT NOT NULL CHECK (audience IN ('desk', 'patron')),
    text        TEXT NOT NULL CHECK (length(text) BETWEEN 1 AND 65535),
    branch_id   INTEGER REFERENCES branches (id) ON DELETE SET NULL,
    author_id   INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    author_name TEXT,
    written_at  INTEGER NOT NULL,
    ended_at    INTEGER,
    ended_by    INTEGER REFERENCES staff_accounts (id) ON DELETE SET NULL,
    read        INTEGER NOT NULL DEFAULT 0 CHECK (read IN (0, 1)),
    CHECK (read = 0 OR (audience = 'patron' AND ended_at IS NOT NULL AND ended_by IS NULL)),
    CHECK (ended_by IS NULL OR ended_at IS NOT NULL)
) STRICT;
CREATE INDEX IF NOT EXISTS patron_messages_open ON patron_messages (patron_id, written_at)
    WHERE ended_at IS NULL;
CREATE INDEX IF NOT EXISTS patron_messages_ended ON patron_messages (patron_id, ended_at)
    WHERE ended_at IS NOT NULL;
