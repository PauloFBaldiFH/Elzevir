-- SPDX-License-Identifier: GPL-3.0-or-later
-- Until when a deposit does not reach the public, and its licence
-- (docs/specs/repository/academic-output.md, sections 2 and 3). `repository::add_columns` adds
-- the licence.
CREATE TABLE IF NOT EXISTS repo_embargoes (
    deposit_id   BLOB PRIMARY KEY REFERENCES repo_deposits (id) ON DELETE CASCADE,
    last_day     TEXT NOT NULL
        CHECK (last_day GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    reason       TEXT NOT NULL CHECK (reason IN ('patent', 'publisher', 'author', 'other')),
    words        TEXT CHECK (length(words) BETWEEN 1 AND 200),
    shows_record INTEGER NOT NULL CHECK (shows_record IN (0, 1)),
    -- Whether somebody had hidden the record by hand, which it goes back to.
    was_hidden   INTEGER NOT NULL CHECK (was_hidden IN (0, 1)),
    CHECK (reason <> 'other' OR words IS NOT NULL)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS repo_embargoes_by_day ON repo_embargoes (last_day);

-- Whoever saves the record, the public does not see it before the day (item 2). What was
-- asked for is what it goes back to.
CREATE TRIGGER IF NOT EXISTS repo_embargo_stays_hidden
AFTER UPDATE OF opac_hidden ON instances WHEN NEW.opac_hidden = 0
    AND EXISTS (SELECT 1 FROM repo_embargoes e JOIN repo_deposits d ON d.id = e.deposit_id
                WHERE d.instance_id = NEW.id AND e.shows_record = 0) BEGIN
    UPDATE instances SET opac_hidden = 1 WHERE id = NEW.id;
    UPDATE repo_embargoes SET was_hidden = 0
        WHERE deposit_id IN (SELECT id FROM repo_deposits WHERE instance_id = NEW.id);
END;
-- The embargo goes with the deposit to the record it is joined to (item 9).
CREATE TRIGGER IF NOT EXISTS repo_embargo_goes_along
AFTER UPDATE OF instance_id ON repo_deposits WHEN NEW.instance_id <> OLD.instance_id
    AND EXISTS (SELECT 1 FROM repo_embargoes
                WHERE deposit_id = NEW.id AND shows_record = 0) BEGIN
    UPDATE instances SET opac_hidden = (SELECT was_hidden FROM repo_embargoes
                                        WHERE deposit_id = NEW.id)
        WHERE id = OLD.instance_id;
    UPDATE repo_embargoes
        SET was_hidden = (SELECT opac_hidden FROM instances WHERE id = NEW.instance_id)
        WHERE deposit_id = NEW.id;
    UPDATE instances SET opac_hidden = 1, row_version = row_version + 1
        WHERE id = NEW.instance_id;
END;
CREATE TRIGGER IF NOT EXISTS repo_embargo_not_published BEFORE UPDATE OF state ON repo_deposits
WHEN NEW.state = 'published' AND EXISTS (SELECT 1 FROM repo_embargoes WHERE deposit_id = NEW.id)
BEGIN SELECT RAISE(ABORT, 'embargoed'); END;
