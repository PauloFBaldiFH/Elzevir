-- SPDX-License-Identifier: GPL-3.0-or-later
-- The institution's sign-in: the registered providers
-- (docs/specs/operations/institutional-login.md, section 1). A number is never given again
-- once a provider is removed (`AUTOINCREMENT`): it is in the address registered there, and
-- the links of people to one provider must never be of another.
CREATE TABLE IF NOT EXISTS sign_in_providers (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    row_version  INTEGER NOT NULL DEFAULT 1 CHECK (row_version >= 1),
    name         TEXT NOT NULL COLLATE NOCASE UNIQUE CHECK (length(name) BETWEEN 1 AND 60),
    issuer       TEXT NOT NULL CHECK (issuer LIKE 'https://%'),
    client_id    TEXT NOT NULL CHECK (length(client_id) BETWEEN 1 AND 500),
    -- The domains of the institution, separated by spaces.
    domains      TEXT NOT NULL,
    own_network  INTEGER NOT NULL CHECK (own_network IN (0, 1)),
    -- The name of the private file with the client secret, which is never in the database.
    secret_file  TEXT,
    -- When a test of what is written here passed.
    tested_at    TEXT,
    UNIQUE (issuer, client_id)
) STRICT;
