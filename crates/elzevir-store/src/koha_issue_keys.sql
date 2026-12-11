-- SPDX-License-Identifier: GPL-3.0-or-later
-- 164: kind 19 of `koha_keys`: a serial issue by `serial.serialid`, so that the switch
-- keeps Koha's number of each issue it brought at the edge
-- (docs/specs/serials/receiving.md, item 24).
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL
        CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
