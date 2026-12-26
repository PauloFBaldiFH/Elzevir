-- The exceptions of the circulation choices, each for a branch or for a patron category
-- (policy-choices.md, item 109). `value` is what the choice's column in
-- `circulation_settings` would hold, and `row_version` the version of that row that saved it.
CREATE TABLE IF NOT EXISTS circulation_exceptions (
    id          INTEGER PRIMARY KEY,
    choice      TEXT NOT NULL,
    branch_id   INTEGER REFERENCES branches (id),
    category_id INTEGER REFERENCES patron_categories (id),
    value       ANY NOT NULL,
    row_version INTEGER NOT NULL,
    CHECK ((branch_id IS NULL) <> (category_id IS NULL))
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS circulation_exceptions_level ON circulation_exceptions
    (choice, coalesce(branch_id, 0), coalesce(category_id, 0));
