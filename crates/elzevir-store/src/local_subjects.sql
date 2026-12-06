-- SPDX-License-Identifier: GPL-3.0-or-later
-- 126: a subject may be an uncontrolled index term (MARC21 `653`, `bflc:Uncontrolled`),
-- which names no list, so it has no thesaurus; it is part of the subject's identity, so an
-- uncontrolled term and a heading of the same words with no source stay two subjects
-- (docs/specs/catalog/local-subjects.md, item 3). The Works whose source records have
-- `653` or `690` get those subjects after this step (item 14).
ALTER TABLE subjects ADD COLUMN uncontrolled INTEGER NOT NULL DEFAULT 0
    CHECK (uncontrolled IN (0, 1) AND (uncontrolled = 0 OR thesaurus IS NULL));
DROP INDEX subjects_identity;
CREATE UNIQUE INDEX subjects_identity
    ON subjects(kind, heading, coalesce(thesaurus, 0), subdivisions, identity, uncontrolled);
