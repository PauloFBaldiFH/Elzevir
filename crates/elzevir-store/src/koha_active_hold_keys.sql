-- SPDX-License-Identifier: GPL-3.0-or-later
-- 486: active holds by reserves.reserve_id. Keep every earlier kind, including ended holds (6).
DROP TRIGGER IF EXISTS koha_active_hold_ended;
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL
        CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
                        21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
CREATE INDEX koha_keys_by_local_id ON koha_keys (kind, local_id);

-- A later hold can reuse the local row number. Keep the imported number for reruns alone.
CREATE TRIGGER koha_active_hold_ended AFTER DELETE ON holds BEGIN
    UPDATE koha_keys SET local_id = 0 WHERE kind = 31 AND local_id = OLD.id;
END;
