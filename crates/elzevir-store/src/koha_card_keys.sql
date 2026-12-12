-- SPDX-License-Identifier: GPL-3.0-or-later
-- 179: kinds 22 and 23 of `koha_keys`: a library image, by `creator_images.image_id`, and a
-- card design, by `creator_layouts.layout_id`, so that switching again finds the rows it
-- brought (docs/specs/circulation/patron-cards.md, item 28).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL
        CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
                        21, 22, 23)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
