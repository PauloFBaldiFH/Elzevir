-- SPDX-License-Identifier: GPL-3.0-or-later
-- 114: kind 8 of `koha_keys`: a cover, by `cover_images.imagenumber`, so that switching
-- again replaces the covers that came from Koha and keeps the library's own
-- (docs/specs/catalog/covers.md, item 16).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
