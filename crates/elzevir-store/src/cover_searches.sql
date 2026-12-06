-- SPDX-License-Identifier: GPL-3.0-or-later
-- 122: the last search of each Instance's cover by title, main contributor, publisher and
-- year, for Instances without an ISBN: the fingerprint of the four values, so the
-- Instance is searched again after 30 days or at once when one of them changes, and never
-- again for the same values once the library removed the cover found
-- (docs/specs/catalog/covers.md, item 30).
CREATE TABLE cover_searches (
    instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
    fingerprint TEXT NOT NULL CHECK (length(fingerprint) = 64),
    searched_at INTEGER NOT NULL,
    blocked     INTEGER NOT NULL DEFAULT 0 CHECK (blocked IN (0, 1))
) STRICT;
