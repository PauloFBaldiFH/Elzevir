-- The second factor of the staff accounts (docs/specs/operations/second-factor.md, items 6,
-- 7 and 19).
CREATE TABLE IF NOT EXISTS staff_second_factors (
    staff_id    INTEGER PRIMARY KEY REFERENCES staff_accounts (id) ON DELETE CASCADE,
    -- Closed with a key that is not in this database.
    sealed_key  TEXT NOT NULL CHECK (length(sealed_key) BETWEEN 1 AND 200),
    since       TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS staff_recovery_codes (
    staff_id  INTEGER NOT NULL REFERENCES staff_second_factors (staff_id) ON DELETE CASCADE,
    -- SHA-256 of the code, which only the person has. Gone when it is used.
    digest    TEXT NOT NULL CHECK (length(digest) = 64),
    PRIMARY KEY (staff_id, digest)
) STRICT, WITHOUT ROWID;

-- The profiles whose accounts enter only with one, while the library uses it (item 2).
CREATE TABLE IF NOT EXISTS profiles_with_second_factor (
    profile_id  INTEGER PRIMARY KEY REFERENCES staff_profiles (id) ON DELETE CASCADE
) STRICT;
