-- SPDX-License-Identifier: GPL-3.0-or-later
-- 111: the library's name, logo and accent (docs/specs/interface/appearance.md, items 1
-- to 7), one row for the institution. The logo is an image kept with those of news and
-- pages, so the backup carries it.
CREATE TABLE appearance (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    name        TEXT CHECK (name IS NULL OR length(name) BETWEEN 1 AND 80),
    logo_id     INTEGER REFERENCES content_images (id),
    accent      TEXT NOT NULL DEFAULT 'teal' CHECK (accent IN ('teal', 'blue', 'indigo',
                    'violet', 'rose', 'orange', 'amber', 'green', 'graphite')),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
INSERT INTO appearance (id) VALUES (1);
