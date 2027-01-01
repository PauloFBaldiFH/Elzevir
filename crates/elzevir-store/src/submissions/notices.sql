-- SPDX-License-Identifier: GPL-3.0-or-later
-- What a message to who sent a work says of it, until it goes
-- (docs/specs/repository/academic-output.md, item 21).
CREATE TABLE IF NOT EXISTS notice_works (
    notice_id INTEGER PRIMARY KEY REFERENCES notices (id) ON DELETE CASCADE,
    title     TEXT NOT NULL,
    said      TEXT NOT NULL,
    opens     TEXT
) STRICT;
