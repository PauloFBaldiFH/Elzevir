-- SPDX-License-Identifier: GPL-3.0-or-later
-- 491: what the library subscribes to and does not keep: the agreements with their
-- periods, terms, people, and relations; the platforms; and the packages
-- (docs/specs/acquisitions/electronic-resources.md, sections 3 to 5; Koha: `erm_agreements`,
-- `erm_agreement_periods`, `erm_licenses`, `erm_user_roles`, `erm_agreement_relationships`,
-- `erm_eholdings_packages`). A number is never given again, so an old address never opens
-- another. Created only if missing, so the step can run again.
CREATE TABLE IF NOT EXISTS online_agreements (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    name           TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 255),
    vendor_id      INTEGER REFERENCES vendors (id) ON DELETE SET NULL,
    description    TEXT NOT NULL,
    state          TEXT NOT NULL CHECK (state IN ('negotiating', 'active', 'closed')),
    closed_because TEXT NOT NULL CHECK (closed_because = '' OR state = 'closed'),
    intent         TEXT NOT NULL CHECK (intent IN ('unsaid', 'review', 'renew', 'cancel')),
    is_perpetual   INTEGER NOT NULL CHECK (is_perpetual IN (0, 1)),
    note           TEXT NOT NULL,
    row_version    INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX IF NOT EXISTS online_agreements_by_vendor ON online_agreements (vendor_id)
    WHERE vendor_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS online_agreement_periods (
    agreement_id INTEGER NOT NULL REFERENCES online_agreements (id) ON DELETE CASCADE,
    position     INTEGER NOT NULL,
    start_day    TEXT NOT NULL,
    end_day      TEXT,
    notice_day   TEXT,
    contract_id  INTEGER REFERENCES vendor_contracts (id) ON DELETE RESTRICT,
    note         TEXT NOT NULL,
    PRIMARY KEY (agreement_id, position),
    CHECK (end_day IS NULL OR end_day >= start_day)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS online_periods_by_contract ON online_agreement_periods (contract_id)
    WHERE contract_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS online_agreement_terms (
    agreement_id INTEGER NOT NULL REFERENCES online_agreements (id) ON DELETE CASCADE,
    position     INTEGER NOT NULL,
    name         TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 255),
    kind         TEXT NOT NULL CHECK (kind IN ('local', 'consortium', 'national', 'alliance')),
    role         TEXT NOT NULL CHECK (role IN ('controlling', 'future', 'past')),
    start_day    TEXT,
    end_day      TEXT,
    interlibrary_loan TEXT NOT NULL CHECK (interlibrary_loan IN ('unsaid', 'yes', 'no')),
    remote_access     TEXT NOT NULL CHECK (remote_access IN ('unsaid', 'yes', 'no')),
    printing          TEXT NOT NULL CHECK (printing IN ('unsaid', 'yes', 'no')),
    visitors          TEXT NOT NULL CHECK (visitors IN ('unsaid', 'yes', 'no')),
    at_once      INTEGER CHECK (at_once > 0),
    address      TEXT NOT NULL,
    paper_at     TEXT NOT NULL,
    note         TEXT NOT NULL,
    PRIMARY KEY (agreement_id, position)
) STRICT, WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS online_agreement_people (
    agreement_id INTEGER NOT NULL REFERENCES online_agreements (id) ON DELETE CASCADE,
    staff_id     INTEGER NOT NULL REFERENCES staff_accounts (id) ON DELETE CASCADE,
    role         TEXT NOT NULL CHECK (role IN ('responsible', 'takes_part')),
    PRIMARY KEY (agreement_id, staff_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS online_people_by_staff ON online_agreement_people (staff_id);

CREATE TABLE IF NOT EXISTS online_agreement_relations (
    agreement_id INTEGER NOT NULL REFERENCES online_agreements (id) ON DELETE CASCADE,
    related_id   INTEGER NOT NULL REFERENCES online_agreements (id) ON DELETE CASCADE,
    kind         TEXT NOT NULL CHECK (kind IN
                     ('related', 'replaces', 'access_after', 'on_demand_of', 'backfiles_of')),
    PRIMARY KEY (agreement_id, related_id),
    CHECK (agreement_id <> related_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS online_relations_by_related
    ON online_agreement_relations (related_id);

CREATE TABLE IF NOT EXISTS online_platforms (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    public_name TEXT NOT NULL,
    address     TEXT NOT NULL CHECK (address <> ''),
    vendor_id   INTEGER REFERENCES vendors (id) ON DELETE SET NULL,
    needs_proxy INTEGER NOT NULL CHECK (needs_proxy IN (0, 1)),
    note        TEXT NOT NULL,
    in_use      INTEGER NOT NULL CHECK (in_use IN (0, 1)),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX IF NOT EXISTS online_platforms_by_vendor ON online_platforms (vendor_id)
    WHERE vendor_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS online_packages (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 255),
    platform_id INTEGER REFERENCES online_platforms (id) ON DELETE RESTRICT,
    vendor_id   INTEGER REFERENCES vendors (id) ON DELETE SET NULL,
    content     TEXT NOT NULL CHECK (content IN
                    ('journals', 'books', 'both', 'database', 'other')),
    choice      TEXT NOT NULL CHECK (choice IN ('whole', 'title_by_title')),
    note        TEXT NOT NULL,
    in_use      INTEGER NOT NULL CHECK (in_use IN (0, 1)),
    row_version INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX IF NOT EXISTS online_packages_by_platform ON online_packages (platform_id)
    WHERE platform_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS online_packages_by_vendor ON online_packages (vendor_id)
    WHERE vendor_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS online_package_agreements (
    package_id   INTEGER NOT NULL REFERENCES online_packages (id) ON DELETE CASCADE,
    agreement_id INTEGER NOT NULL REFERENCES online_agreements (id) ON DELETE RESTRICT,
    PRIMARY KEY (package_id, agreement_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS online_packages_by_agreement
    ON online_package_agreements (agreement_id);

-- Who keeps the vendors, or the whole system, may keep these (item 3). Running it again
-- gives nothing twice.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, new.permission FROM staff_permissions,
        (SELECT 'online_collection_view' AS permission UNION SELECT 'online_agreements'
         UNION SELECT 'online_packages') AS new
    WHERE staff_permissions.permission IN ('vendors', 'system');
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, new.permission FROM staff_profile_permissions,
        (SELECT 'online_collection_view' AS permission UNION SELECT 'online_agreements'
         UNION SELECT 'online_packages') AS new
    WHERE staff_profile_permissions.permission IN ('vendors', 'system');
