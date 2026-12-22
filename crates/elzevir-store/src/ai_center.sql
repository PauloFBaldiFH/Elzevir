-- SPDX-License-Identifier: GPL-3.0-or-later
-- 250: the AI Center (docs/specs/interface/assistant.md, item 2.10), one row for the
-- institution and one column per value. The access key is never here: it stays in a file
-- of the server.
CREATE TABLE IF NOT EXISTS ai_center (
    id                  INTEGER PRIMARY KEY CHECK (id = 1),
    revision            INTEGER NOT NULL DEFAULT 0 CHECK (revision >= 0),
    enabled             INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    provider            TEXT,
    protocol            TEXT CHECK (protocol IN ('chat-completions', 'anthropic-messages')),
    endpoint            TEXT,
    dialect             TEXT NOT NULL DEFAULT 'openai' CHECK (dialect IN ('openai', 'compatible')),
    conversation_model  TEXT,
    conversation_proven INTEGER CHECK (conversation_proven IN (0, 1)),
    conversation_on     INTEGER NOT NULL DEFAULT 0 CHECK (conversation_on IN (0, 1)),
    photos_model        TEXT,
    photos_proven       INTEGER CHECK (photos_proven IN (0, 1)),
    photos_on           INTEGER NOT NULL DEFAULT 0 CHECK (photos_on IN (0, 1)),
    suggestions_model   TEXT,
    suggestions_on      INTEGER NOT NULL DEFAULT 0 CHECK (suggestions_on IN (0, 1)),
    institution_limit   INTEGER CHECK (institution_limit BETWEEN 0 AND 4294967295),
    operator_limit      INTEGER CHECK (operator_limit BETWEEN 0 AND 4294967295),
    CHECK ((provider IS NULL) = (protocol IS NULL) AND (provider IS NULL) = (endpoint IS NULL))
) STRICT;
INSERT OR IGNORE INTO ai_center (id) VALUES (1);
