-- SPDX-License-Identifier: GPL-3.0-or-later
-- 158: kinds 16 and 17 of `koha_keys`: a sheet by `creator_templates.template_id` and an
-- adjustment by `printers_profile.profile_id`, so that switching again finds the rows it
-- brought (docs/specs/catalog/labels.md, item 30).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL
        CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
