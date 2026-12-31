-- SPDX-License-Identifier: GPL-3.0-or-later
-- 498: whom a package of electronic resources is for, and the Instances with a title that
-- somebody can read today (docs/specs/acquisitions/electronic-resources.md, section 8).
-- Created only if missing, so the step can run again.

-- A package without a line here is for everybody. The line stays when a category or a branch
-- it names is deleted, so a package never opens to everybody by itself.
CREATE TABLE IF NOT EXISTS online_package_audiences (
    package_id INTEGER PRIMARY KEY REFERENCES online_packages (id) ON DELETE CASCADE,
    in_library INTEGER NOT NULL CHECK (in_library IN (0, 1))
) STRICT;
CREATE TABLE IF NOT EXISTS online_package_categories (
    package_id  INTEGER NOT NULL
                REFERENCES online_package_audiences (package_id) ON DELETE CASCADE,
    category_id INTEGER NOT NULL REFERENCES patron_categories (id) ON DELETE CASCADE,
    PRIMARY KEY (package_id, category_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS online_packages_by_category
    ON online_package_categories (category_id);
CREATE TABLE IF NOT EXISTS online_package_branches (
    package_id INTEGER NOT NULL
               REFERENCES online_package_audiences (package_id) ON DELETE CASCADE,
    branch_id  INTEGER NOT NULL REFERENCES branches (id) ON DELETE CASCADE,
    PRIMARY KEY (package_id, branch_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS online_packages_by_branch ON online_package_branches (branch_id);

-- What the search was told, so that it hears again only of what turned.
CREATE TABLE IF NOT EXISTS online_open_instances (
    instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE
) STRICT;
