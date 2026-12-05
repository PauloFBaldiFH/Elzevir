-- SPDX-License-Identifier: GPL-3.0-or-later
-- A patron's link to choose a new password (docs/specs/opac/patron-account.md, items 28
-- to 34): one per patron, kept only as the SHA-256 of its key, with the request and the
-- end of the link in Unix seconds.
CREATE TABLE patron_password_recovery (
    patron_id   INTEGER PRIMARY KEY REFERENCES patrons (id),
    key_hash    TEXT NOT NULL UNIQUE,
    asked_at    INTEGER NOT NULL,
    valid_until INTEGER NOT NULL
);
