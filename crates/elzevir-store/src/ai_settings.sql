-- SPDX-License-Identifier: GPL-3.0-or-later
-- 184: only a host profile fingerprint or off. Zero means no staff override yet.
CREATE TABLE IF NOT EXISTS capture_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision INTEGER NOT NULL CHECK (revision >= 0),
    profile TEXT CHECK (profile IS NULL OR
        (revision > 0 AND length(profile) = 64 AND profile NOT GLOB '*[^0-9a-f]*'))
) STRICT;
INSERT OR IGNORE INTO capture_settings VALUES (1, 0, NULL);
