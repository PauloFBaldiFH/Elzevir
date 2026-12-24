-- SPDX-License-Identifier: GPL-3.0-or-later
-- 315: how the servers records are copied from have been answering
-- (docs/specs/catalog/copy-cataloging.md, items 17 to 21). Never what was searched or who
-- searched. A server that is asked and well has no line in the first table.
CREATE TABLE IF NOT EXISTS source_server_health (
    server_id    INTEGER PRIMARY KEY REFERENCES source_servers (id) ON DELETE CASCADE,
    standing     TEXT NOT NULL CHECK (standing IN ('asked', 'failures', 'blocked',
        'asked_for_less', 'no_address', 'not_listening', 'insecure')),
    -- When a paused server is asked again.
    until        TEXT,
    failures     INTEGER NOT NULL CHECK (failures >= 0),
    pauses       INTEGER NOT NULL CHECK (pauses >= 0),
    slower_until TEXT,
    CHECK ((standing IN ('failures', 'blocked', 'asked_for_less')) = (until IS NOT NULL))
) STRICT;
-- The sums of each day, for 90 days.
CREATE TABLE IF NOT EXISTS source_server_days (
    server_id      INTEGER NOT NULL REFERENCES source_servers (id) ON DELETE CASCADE,
    day            TEXT NOT NULL,
    answered       INTEGER NOT NULL,
    no_name        INTEGER NOT NULL,
    no_connection  INTEGER NOT NULL,
    no_answer      INTEGER NOT NULL,
    blocked        INTEGER NOT NULL,
    asked_for_less INTEGER NOT NULL,
    answered_in    INTEGER NOT NULL,
    PRIMARY KEY (server_id, day)
) STRICT, WITHOUT ROWID;
