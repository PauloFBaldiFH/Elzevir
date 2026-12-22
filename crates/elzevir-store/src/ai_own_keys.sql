-- SPDX-License-Identifier: GPL-3.0-or-later
-- 251: the provider that each person uses with a key of their own
-- (docs/specs/interface/assistant.md, item 2.11). The key stays in a file of the server,
-- whose drawn name is here, so a restored database pairs nobody with another's key.
ALTER TABLE ai_center ADD COLUMN own_keys INTEGER NOT NULL DEFAULT 0 CHECK (own_keys IN (0, 1));
CREATE TABLE ai_own_keys (
    staff_id INTEGER PRIMARY KEY REFERENCES staff_accounts (id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision > 0),
    key_file TEXT NOT NULL UNIQUE,
    provider TEXT NOT NULL,
    protocol TEXT NOT NULL CHECK (protocol IN ('chat-completions', 'anthropic-messages')),
    endpoint TEXT NOT NULL,
    dialect  TEXT NOT NULL CHECK (dialect IN ('openai', 'compatible')),
    model    TEXT,
    proven   INTEGER CHECK (proven IN (0, 1)),
    CHECK (proven IS NULL OR model IS NOT NULL)
) STRICT;
