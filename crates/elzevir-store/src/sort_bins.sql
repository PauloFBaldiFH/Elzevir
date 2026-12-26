-- The bins of a sorter: ordered rules, of a branch or of one terminal
-- (docs/specs/circulation/sip2.md, items 49 to 52). Each `*_is` says whether the Item has
-- what its column names (1) or another one (0). A number of a range is written as
-- `ClassNumber` writes it.
CREATE TABLE IF NOT EXISTS sip_sort_rules (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    row_version     INTEGER NOT NULL DEFAULT 1 CHECK (row_version >= 1),
    position        INTEGER NOT NULL,
    branch_id       INTEGER REFERENCES branches (id),
    terminal_id     INTEGER REFERENCES sip_terminals (id) ON DELETE CASCADE,
    bin             TEXT NOT NULL CHECK (length(bin) BETWEEN 1 AND 20),
    policy_is       INTEGER CHECK (policy_is IN (0, 1)),
    policy_id       INTEGER REFERENCES circulation_policies (id),
    collection_is   INTEGER CHECK (collection_is IN (0, 1)),
    collection_id   INTEGER REFERENCES collections (id),
    location_is     INTEGER CHECK (location_is IN (0, 1)),
    sublocation_id  INTEGER REFERENCES sublocations (id),
    home_is         INTEGER CHECK (home_is IN (0, 1)),
    home_branch     INTEGER REFERENCES branches (id),
    from_number     TEXT,
    from_included   INTEGER CHECK (from_included IN (0, 1)),
    to_number       TEXT,
    to_included     INTEGER CHECK (to_included IN (0, 1)),
    CHECK ((branch_id IS NULL) <> (terminal_id IS NULL)),
    CHECK ((policy_is IS NULL) = (policy_id IS NULL)),
    CHECK ((collection_is IS NULL) = (collection_id IS NULL)),
    CHECK ((location_is IS NULL) = (sublocation_id IS NULL)),
    CHECK ((home_is IS NULL) = (home_branch IS NULL)),
    CHECK ((from_number IS NULL) = (from_included IS NULL)),
    CHECK ((to_number IS NULL) = (to_included IS NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS sip_sort_rules_by_branch ON sip_sort_rules (branch_id, position);
CREATE INDEX IF NOT EXISTS sip_sort_rules_by_terminal ON sip_sort_rules (terminal_id, position);
CREATE INDEX IF NOT EXISTS sip_sort_rules_by_policy ON sip_sort_rules (policy_id);
CREATE INDEX IF NOT EXISTS sip_sort_rules_by_collection ON sip_sort_rules (collection_id);
CREATE INDEX IF NOT EXISTS sip_sort_rules_by_sublocation ON sip_sort_rules (sublocation_id);
CREATE INDEX IF NOT EXISTS sip_sort_rules_by_home ON sip_sort_rules (home_branch);
