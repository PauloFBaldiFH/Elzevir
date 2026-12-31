-- SPDX-License-Identifier: GPL-3.0-or-later
-- The message to whoever has a book that was asked back (docs/specs/circulation/recall.md,
-- items 28 to 30). Everyone starts with it by e-mail, so that whoever has the book is told
-- when a library turns the module of the recalls on. While it is off nothing is asked back.
INSERT INTO due_notice_preferences (category_id, kind, digest)
    SELECT id, 'RECALL', 0 FROM patron_categories
     WHERE id NOT IN (SELECT category_id FROM due_notice_preferences
                       WHERE kind = 'RECALL' AND category_id IS NOT NULL);
INSERT INTO due_notice_preferences (patron_id, kind, digest)
    SELECT id, 'RECALL', 0 FROM patrons
     WHERE anonymized_at IS NULL
       AND id NOT IN (SELECT patron_id FROM due_notice_preferences
                       WHERE kind = 'RECALL' AND patron_id IS NOT NULL);
