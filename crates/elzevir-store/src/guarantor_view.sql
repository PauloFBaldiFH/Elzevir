-- What a guarantee lets their guarantors see on the OPAC
-- (docs/specs/circulation/guarantors.md, item 13). No CHECK, so that older fixtures can
-- drop them; the writer stores 0 or 1.
ALTER TABLE patrons ADD COLUMN guarantor_sees_checkouts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE patrons ADD COLUMN guarantor_sees_fines INTEGER NOT NULL DEFAULT 0;
