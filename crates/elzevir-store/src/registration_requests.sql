-- SPDX-License-Identifier: GPL-3.0-or-later
-- A self-registration that waits for its e-mail to be verified
-- (docs/specs/opac/patron-account.md, items 41 to 44): what the person typed, as JSON with
-- the password's hash, under the SHA-256 of the key, with the request and its end in Unix
-- seconds.
CREATE TABLE patron_registration_requests (
    key_hash     TEXT PRIMARY KEY,
    registration TEXT NOT NULL,
    asked_at     INTEGER NOT NULL,
    valid_until  INTEGER NOT NULL
);
