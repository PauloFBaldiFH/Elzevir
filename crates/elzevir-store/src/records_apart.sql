-- SPDX-License-Identifier: GPL-3.0-or-later
-- Pairs of Instances with a number in common that a cataloger said are not one, so the list
-- of possible duplicates leaves them apart (docs/specs/catalog/record-merge.md, items 46 to
-- 48). Once each, the lower number first. It names records by number and refers to none: what
-- was said waits for one that is in the bin, and holds for the one it was merged into. It can
-- run again.
CREATE TABLE IF NOT EXISTS records_apart (
    low_instance_id  INTEGER NOT NULL,
    high_instance_id INTEGER NOT NULL,
    -- The entry of the log that said it.
    audit_seq        INTEGER NOT NULL,
    PRIMARY KEY (low_instance_id, high_instance_id),
    CHECK (low_instance_id < high_instance_id)
) STRICT, WITHOUT ROWID;
