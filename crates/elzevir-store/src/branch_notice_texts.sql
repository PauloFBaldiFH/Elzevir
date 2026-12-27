-- The texts of notices a branch has of its own (docs/specs/circulation/notices.md, item 56;
-- Koha: `letter.branchcode`). `language` is empty for the library's own language. The kinds
-- are those of `notice_texts` and `notice_short_texts`, checked by the writer.
CREATE TABLE IF NOT EXISTS branch_notice_texts (
    branch_id INTEGER NOT NULL REFERENCES branches (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind <> ''),
    language TEXT NOT NULL DEFAULT '',
    subject TEXT NOT NULL CHECK (subject <> ''),
    body TEXT NOT NULL CHECK (body <> ''),
    PRIMARY KEY (branch_id, kind, language)
) STRICT, WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS branch_notice_short_texts (
    branch_id INTEGER NOT NULL REFERENCES branches (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind <> ''),
    language TEXT NOT NULL DEFAULT '',
    body TEXT NOT NULL CHECK (body <> ''),
    PRIMARY KEY (branch_id, kind, language)
) STRICT, WITHOUT ROWID;
