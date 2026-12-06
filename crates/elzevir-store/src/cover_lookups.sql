-- SPDX-License-Identifier: GPL-3.0-or-later
-- 115: the last lookup of each Instance's cover in the outside sources, so an Instance is
-- asked again only after 30 days or when its first ISBN changes, and never again for the
-- ISBN whose cover the library removed (docs/specs/catalog/covers.md, item 20).
CREATE TABLE cover_lookups (
    instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
    isbn        TEXT NOT NULL CHECK (length(isbn) IN (10, 13)),
    looked_at   INTEGER NOT NULL,
    blocked     INTEGER NOT NULL DEFAULT 0 CHECK (blocked IN (0, 1))
) STRICT;
