-- SPDX-License-Identifier: GPL-3.0-or-later
-- 170: the home carousel the library sets on the appearance page
-- (docs/specs/opac/cover-carousel.md, items 14 to 16): its model, its source (a library
-- list, or the new titles when empty), how many titles and whether it turns by itself.
-- Deleting the list empties the source, so the carousel goes back to the new titles; a
-- trigger does it rather than a foreign key, so the columns can be dropped again.
ALTER TABLE appearance ADD COLUMN carousel_model TEXT NOT NULL DEFAULT 'strip'
    CHECK (carousel_model IN ('strip', 'coverflow', 'spotlight'));
ALTER TABLE appearance ADD COLUMN carousel_list_id INTEGER;
ALTER TABLE appearance ADD COLUMN carousel_count INTEGER NOT NULL DEFAULT 12
    CHECK (carousel_count BETWEEN 4 AND 24);
ALTER TABLE appearance ADD COLUMN carousel_moves INTEGER NOT NULL DEFAULT 0
    CHECK (carousel_moves IN (0, 1));
CREATE TRIGGER appearance_carousel_list_deleted AFTER DELETE ON record_lists BEGIN
    UPDATE appearance SET carousel_list_id = NULL WHERE carousel_list_id = OLD.id;
END;
