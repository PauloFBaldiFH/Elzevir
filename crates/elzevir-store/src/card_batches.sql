-- SPDX-License-Identifier: GPL-3.0-or-later
-- 180: card batches and the card printing defaults (docs/specs/circulation/patron-cards.md,
-- items 32, 33 and 45). A batch's number is never given again once deleted
-- (`AUTOINCREMENT`), and card batches are numbered apart from label batches; the switch may
-- give a lower free number (item 47). An entry goes with its patron, as Koha's `ON DELETE
-- CASCADE` does; anonymizing and merging are the store's (item 33). The steps can run
-- again, for fixtures that rebuild an older schema.
CREATE TABLE IF NOT EXISTS card_batches (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    description TEXT CHECK (description IS NULL OR length(description) BETWEEN 1 AND 500),
    created_at  TEXT NOT NULL,
    -- No reference: the staff account may go, the batch stays.
    created_by  INTEGER,
    changed_at  TEXT NOT NULL,
    changed_by  INTEGER
) STRICT;
CREATE TABLE IF NOT EXISTS card_batch_entries (
    id        INTEGER PRIMARY KEY,
    batch_id  INTEGER NOT NULL REFERENCES card_batches (id) ON DELETE CASCADE,
    position  INTEGER NOT NULL,
    patron_id INTEGER NOT NULL REFERENCES patrons (id) ON DELETE CASCADE
) STRICT;
CREATE INDEX IF NOT EXISTS card_batch_entries_by_batch ON card_batch_entries (batch_id, position);
CREATE INDEX IF NOT EXISTS card_batch_entries_by_patron ON card_batch_entries (patron_id);
-- The card design and cards sheet the quick prints use (item 45): one row, set to the
-- factory ones.
CREATE TABLE IF NOT EXISTS card_print_defaults (
    id        INTEGER PRIMARY KEY CHECK (id = 1),
    design_id INTEGER REFERENCES card_designs (id),
    sheet_id  INTEGER REFERENCES print_sheets (id)
) STRICT;
INSERT OR IGNORE INTO card_print_defaults (id, design_id, sheet_id)
VALUES (1, (SELECT id FROM card_designs WHERE factory = 'patron_card'),
        (SELECT id FROM print_sheets WHERE factory = 'a4_cards_10'));
