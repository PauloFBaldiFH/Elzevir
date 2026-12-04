-- Guarantors (docs/specs/circulation/guarantors.md, items 1 to 3). A category's rule is
-- 0 never, 1 allowed, 2 required; its patrons may be guarantors unless `may_guarantee` is 0.
-- No CHECK on the new columns, so that older fixtures can drop them; the writer checks.
ALTER TABLE patron_categories ADD COLUMN guarantee INTEGER NOT NULL DEFAULT 0;
ALTER TABLE patron_categories ADD COLUMN may_guarantee INTEGER NOT NULL DEFAULT 1;
CREATE TABLE patron_relationships (
    position INTEGER PRIMARY KEY,
    name     TEXT NOT NULL UNIQUE
);
-- A guarantor is a patron, or one person outside the library by name.
CREATE TABLE patron_guarantors (
    id           INTEGER PRIMARY KEY,
    guarantee_id INTEGER NOT NULL REFERENCES patrons (id),
    guarantor_id INTEGER REFERENCES patrons (id),
    name         TEXT,
    relationship TEXT NOT NULL,
    CHECK ((guarantor_id IS NULL) <> (name IS NULL)),
    UNIQUE (guarantee_id, guarantor_id)
);
CREATE UNIQUE INDEX patron_guarantors_outside ON patron_guarantors (guarantee_id)
    WHERE guarantor_id IS NULL;
CREATE INDEX patron_guarantors_by_guarantor ON patron_guarantors (guarantor_id);
