-- SPDX-License-Identifier: GPL-3.0-or-later
-- The card numbers a patron had before a replacement, so they are never given again and
-- the staff search finds whose card it was (docs/specs/circulation/patrons.md, item 30).
CREATE TABLE patron_former_cards (
    cardnumber  TEXT PRIMARY KEY,
    patron_id   INTEGER NOT NULL REFERENCES patrons (id),
    replaced_on TEXT NOT NULL
);
CREATE INDEX patron_former_cards_by_patron ON patron_former_cards (patron_id);
