-- SPDX-License-Identifier: GPL-3.0-or-later
-- 504: how much the titles of each platform were used, by month, from the vendors' reports
-- (docs/specs/acquisitions/electronic-resources.md, section 9; Koha: `erm_usage_titles`,
-- `erm_usage_mus`, `erm_counter_files`). No patron is in any of it. Created only if missing,
-- so the step can run again.
CREATE TABLE IF NOT EXISTS online_usage_titles (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    platform_id INTEGER NOT NULL REFERENCES online_platforms (id) ON DELETE CASCADE,
    -- What finds it in another report.
    key         TEXT NOT NULL,
    -- The name without case and accents, for the search.
    folded      TEXT NOT NULL,
    title       TEXT NOT NULL,
    print_issn  TEXT NOT NULL,
    online_issn TEXT NOT NULL,
    isbn        TEXT NOT NULL,
    vendor_id   TEXT NOT NULL,
    UNIQUE (platform_id, key)
) STRICT;

CREATE TABLE IF NOT EXISTS online_usage_loads (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    platform_id   INTEGER NOT NULL REFERENCES online_platforms (id) ON DELETE CASCADE,
    file          TEXT NOT NULL,
    report        TEXT NOT NULL,
    release       TEXT NOT NULL CHECK (release IN ('5', '5.1')),
    institution   TEXT NOT NULL,
    -- The months it covers, as `["2025-01"]`.
    months        TEXT NOT NULL CHECK (json_valid(months)),
    state         TEXT NOT NULL
                  CHECK (state IN ('reading', 'waiting', 'used', 'discarded')),
    titles        INTEGER NOT NULL DEFAULT 0,
    problems      TEXT NOT NULL CHECK (json_valid(problems)),
    problem_count INTEGER NOT NULL,
    sent_on       TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS online_usage_loads_by_platform
    ON online_usage_loads (platform_id, id);

-- Which file each month of each report comes from: a month belongs to one file, so that
-- nothing is counted twice, and changing hands is one row.
CREATE TABLE IF NOT EXISTS online_usage_months (
    platform_id INTEGER NOT NULL REFERENCES online_platforms (id) ON DELETE CASCADE,
    report      TEXT NOT NULL,
    month       TEXT NOT NULL CHECK (month GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]'),
    load_id     INTEGER NOT NULL REFERENCES online_usage_loads (id) ON DELETE CASCADE,
    PRIMARY KEY (platform_id, report, month)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS online_usage_months_by_load ON online_usage_months (load_id, month);

CREATE TABLE IF NOT EXISTS online_usage (
    load_id  INTEGER NOT NULL REFERENCES online_usage_loads (id) ON DELETE CASCADE,
    month    TEXT NOT NULL,
    metric   TEXT NOT NULL,
    title_id INTEGER NOT NULL REFERENCES online_usage_titles (id) ON DELETE CASCADE,
    uses     INTEGER NOT NULL CHECK (uses > 0),
    PRIMARY KEY (load_id, month, metric, title_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS online_usage_by_title ON online_usage (title_id);
