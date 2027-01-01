-- SPDX-License-Identifier: GPL-3.0-or-later
-- 509: the packages whose titles without a record show in the public search
-- (docs/specs/acquisitions/electronic-resources.md, item 71). Created only if missing, so
-- the step can run again.
CREATE TABLE IF NOT EXISTS online_shown_packages (
    package_id INTEGER PRIMARY KEY REFERENCES online_packages (id) ON DELETE CASCADE
) STRICT;
