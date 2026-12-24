-- SPDX-License-Identifier: GPL-3.0-or-later
-- 328: the servers records are copied from that may be on the library's own network
-- (docs/specs/catalog/copy-cataloging.md, item 22). A server without a row here is asked
-- only at public addresses.
CREATE TABLE IF NOT EXISTS source_server_own_network (
    server_id INTEGER PRIMARY KEY REFERENCES source_servers (id) ON DELETE CASCADE
) STRICT;
