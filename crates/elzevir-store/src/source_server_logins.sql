-- SPDX-License-Identifier: GPL-3.0-or-later
-- 299: how a server records are copied from knows who asks
-- (docs/specs/catalog/copy-cataloging.md, items 10 to 11c). The password is in a private
-- file, which `file` names; it is never here.
CREATE TABLE IF NOT EXISTS source_server_logins (
    server_id  INTEGER PRIMARY KEY REFERENCES source_servers (id) ON DELETE CASCADE,
    group_name TEXT NOT NULL DEFAULT '',
    login      TEXT NOT NULL DEFAULT '',
    password   TEXT NOT NULL CHECK (password IN ('none', 'needed', 'kept')),
    file       TEXT,
    CHECK ((password = 'kept') = (file IS NOT NULL))
) STRICT;
