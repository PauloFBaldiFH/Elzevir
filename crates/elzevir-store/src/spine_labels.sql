-- SPDX-License-Identifier: GPL-3.0-or-later
-- The spine labels that no longer say the number of their Item (CN-18;
-- docs/specs/catalog/call-number.md, section 46). Every step can run again.
CREATE TABLE IF NOT EXISTS spine_labels (
    item_id  INTEGER PRIMARY KEY,
    -- The number on the label the book has, null when it has none.
    on_book  TEXT,
    -- 0 waits, 1 left for later, 2 a person said that the new label is on the book.
    state    INTEGER NOT NULL CHECK (state BETWEEN 0 AND 2),
    -- The last batch that changed the number, and when.
    batch_id INTEGER NOT NULL,
    since    INTEGER NOT NULL,
    told_by  INTEGER,
    told_at  INTEGER
) STRICT;
-- The batches already applied left labels to replace too: each Item with the number of a batch,
-- from the first number a batch took from it.
INSERT OR IGNORE INTO spine_labels (item_id, on_book, state, batch_id, since)
    SELECT r.item_id, r.before, 0, l.batch_id, b.started_at
    FROM call_batch_rows r
    JOIN (SELECT item_id, min(batch_id) AS first, max(batch_id) AS batch_id
          FROM call_batch_rows WHERE state = 0 GROUP BY item_id) l
        ON l.item_id = r.item_id AND l.first = r.batch_id
    JOIN operation_batches b ON b.id = l.batch_id
    JOIN items i ON i.id = r.item_id
    WHERE i.call_number IS NOT r.before;
