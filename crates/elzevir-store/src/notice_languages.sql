-- The library's texts of the notices in other languages than its own, one per language
-- (docs/specs/circulation/notice-language.md, items 5 and 6; Koha: `letter.lang`). The kinds
-- are those of `notice_texts` and `notice_short_texts`, checked by the writer, so that a new
-- notice does not rebuild these tables.
CREATE TABLE IF NOT EXISTS notice_text_translations (
    kind TEXT NOT NULL CHECK (kind <> ''),
    language TEXT NOT NULL CHECK (language <> ''),
    subject TEXT NOT NULL CHECK (subject <> ''),
    body TEXT NOT NULL CHECK (body <> ''),
    PRIMARY KEY (kind, language)
) STRICT, WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS notice_short_text_translations (
    kind TEXT NOT NULL CHECK (kind <> ''),
    language TEXT NOT NULL CHECK (language <> ''),
    body TEXT NOT NULL CHECK (body <> ''),
    PRIMARY KEY (kind, language)
) STRICT, WITHOUT ROWID;
