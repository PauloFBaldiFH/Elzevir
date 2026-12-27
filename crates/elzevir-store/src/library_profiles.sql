-- SPDX-License-Identifier: GPL-3.0-or-later
-- The profiles of a kind of library that this one applied, in order
-- (docs/specs/operations/library-profiles.md, items 15 to 18). `changes` keeps each answer
-- with what was saved before and after, as JSON, so that the last application can be undone.
-- `origin` is 1 for the profile the installation applied. Who did it is in the audit log.
CREATE TABLE IF NOT EXISTS library_profile_applications (
    id         INTEGER PRIMARY KEY,
    profile    TEXT NOT NULL CHECK (length(profile) <= 40),
    origin     INTEGER NOT NULL CHECK (origin IN (0, 1)),
    applied_at TEXT NOT NULL,
    changes    TEXT NOT NULL CHECK (json_valid(changes)),
    undone_at  TEXT
) STRICT;
