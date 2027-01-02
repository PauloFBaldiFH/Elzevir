-- SPDX-License-Identifier: GPL-3.0-or-later
-- EDIFACT with vendors: the server where the files of a connection come and go
-- (docs/specs/acquisitions/edifact.md, items 91 to 98).
CREATE TABLE IF NOT EXISTS edi_servers (
    connection_id INTEGER PRIMARY KEY REFERENCES edi_connections (id) ON DELETE CASCADE,
    kind          TEXT NOT NULL CHECK (kind IN ('sftp', 'ftp-passive', 'ftp-active')),
    host          TEXT NOT NULL CHECK (length(host) BETWEEN 1 AND 253),
    port          INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    user_name     TEXT NOT NULL CHECK (length(user_name) BETWEEN 1 AND 100),
    secret_kind   TEXT NOT NULL CHECK (secret_kind IN ('password', 'key')),
    takes_from    TEXT NOT NULL CHECK (length(takes_from) <= 300),
    puts_in       TEXT NOT NULL CHECK (length(puts_in) <= 300),
    -- The name of a private file, and never the secret itself.
    secret_file   TEXT,
    -- The fingerprint that a person confirmed.
    host_key      TEXT,
    CHECK (secret_kind = 'password' OR kind = 'sftp')
) STRICT;
