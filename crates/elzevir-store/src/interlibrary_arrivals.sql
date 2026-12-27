-- SPDX-License-Identifier: GPL-3.0-or-later
-- The book of a partner library that arrived for a request
-- (docs/specs/circulation/interlibrary-loan.md, section 4). The Item and its record are
-- ordinary ones, and this row says that they are not ours. They go when the book is sent
-- back, and the row stays with the days.
CREATE TABLE IF NOT EXISTS interlibrary_arrivals (
    request_id  INTEGER PRIMARY KEY REFERENCES interlibrary_requests(id) ON DELETE CASCADE,
    item_id     INTEGER REFERENCES items(id) ON DELETE SET NULL,
    instance_id INTEGER REFERENCES instances(id) ON DELETE SET NULL,
    barcode     TEXT NOT NULL,
    received_on TEXT NOT NULL,
    wanted_back TEXT
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS interlibrary_arrivals_by_item
    ON interlibrary_arrivals(item_id) WHERE item_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS interlibrary_arrivals_by_instance
    ON interlibrary_arrivals(instance_id) WHERE instance_id IS NOT NULL;

-- Not ours, so nothing that comes into the catalog is taken for it: no import, order or
-- copied record finds it by its numbers or its title (item 33).
CREATE TRIGGER IF NOT EXISTS interlibrary_arrival_matches_nothing
AFTER INSERT ON interlibrary_arrivals WHEN NEW.instance_id IS NOT NULL BEGIN
    DELETE FROM match_keys WHERE instance_id = NEW.instance_id;
END;
CREATE TRIGGER IF NOT EXISTS interlibrary_arrival_takes_no_key AFTER INSERT ON match_keys
WHEN EXISTS (SELECT 1 FROM interlibrary_arrivals WHERE instance_id = NEW.instance_id) BEGIN
    DELETE FROM match_keys
    WHERE rule = NEW.rule AND key = NEW.key AND instance_id = NEW.instance_id;
END;
-- Whoever saves the record, the public does not see it (item 32).
CREATE TRIGGER IF NOT EXISTS interlibrary_arrival_stays_hidden
AFTER UPDATE OF opac_hidden ON instances WHEN NEW.opac_hidden = 0
    AND EXISTS (SELECT 1 FROM interlibrary_arrivals WHERE instance_id = NEW.id) BEGIN
    UPDATE instances SET opac_hidden = 1 WHERE id = NEW.id;
END;
