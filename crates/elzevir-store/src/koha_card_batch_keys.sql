-- SPDX-License-Identifier: GPL-3.0-or-later
-- 183: kind 24 of `koha_keys`: a card batch, by `creator_batches.batch_id`, so that
-- switching again finds the batches it brought (docs/specs/circulation/patron-cards.md,
-- item 47). Label batches keep kind 21: the two creators share Koha's numbers.
CREATE TABLE koha_keys_new (
    kind     INTEGER NOT NULL
        CHECK (kind IN (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
                        21, 22, 23, 24)),
    koha_key TEXT NOT NULL,
    local_id INTEGER NOT NULL,
    PRIMARY KEY (kind, koha_key)
) STRICT, WITHOUT ROWID;
INSERT INTO koha_keys_new (kind, koha_key, local_id) SELECT kind, koha_key, local_id FROM koha_keys;
DROP TABLE koha_keys;
ALTER TABLE koha_keys_new RENAME TO koha_keys;
