-- What a person confirmed to be written at once from a staged set (ADR 0048), and how far
-- it went. `state` says how it stands: 'writing', 'asked' (the person stopped it), 'row' (a
-- row stopped it, in the columns that follow) or 'done'.
CREATE TABLE IF NOT EXISTS recipe_confirmations (
    id INTEGER PRIMARY KEY,
    staged TEXT NOT NULL,
    selection TEXT NOT NULL,
    -- The command line takes the number of a person without an account here.
    actor INTEGER NOT NULL,
    stamp TEXT NOT NULL,
    first INTEGER NOT NULL CHECK (first >= 0),
    committed INTEGER NOT NULL CHECK (committed >= first),
    total INTEGER NOT NULL CHECK (total >= committed),
    confirmed_at INTEGER NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('writing', 'asked', 'row', 'done')),
    stopped_row INTEGER,
    stopped_item_row INTEGER,
    stopped_why TEXT CHECK (stopped_why IN ('deleted', 'refused')),
    CHECK ((state = 'row') = (stopped_row IS NOT NULL AND stopped_why IS NOT NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS recipe_confirmations_by_set ON recipe_confirmations (staged, id);
-- The titles and copies that were not what the review said when their turn came.
CREATE TABLE IF NOT EXISTS recipe_confirmation_changes (
    confirmation INTEGER NOT NULL REFERENCES recipe_confirmations (id) ON DELETE CASCADE,
    row INTEGER NOT NULL,
    -- Zero for the title itself; rows are counted from the header, which is 1.
    item_row INTEGER NOT NULL,
    said TEXT NOT NULL,
    was TEXT NOT NULL,
    PRIMARY KEY (confirmation, row, item_row)
) STRICT, WITHOUT ROWID;
