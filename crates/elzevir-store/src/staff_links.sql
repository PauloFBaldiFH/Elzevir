-- SPDX-License-Identifier: GPL-3.0-or-later
-- The institution's sign-in for the staff (docs/specs/operations/institutional-login.md,
-- section 4): which providers are offered to them, which person of a provider is which
-- account, and the invitations to link one.
CREATE TABLE IF NOT EXISTS staff_sign_in_providers (
    provider_id  INTEGER PRIMARY KEY REFERENCES sign_in_providers (id) ON DELETE CASCADE
) STRICT;

CREATE TABLE IF NOT EXISTS staff_sign_in_links (
    provider_id  INTEGER NOT NULL REFERENCES sign_in_providers (id) ON DELETE CASCADE,
    -- The number of the person at the provider. The address it is of is the provider's,
    -- which does not change while somebody is linked.
    subject      TEXT NOT NULL CHECK (length(subject) BETWEEN 1 AND 255),
    staff_id     INTEGER NOT NULL REFERENCES staff_accounts (id) ON DELETE CASCADE,
    linked_at    TEXT NOT NULL,
    PRIMARY KEY (provider_id, subject),
    UNIQUE (staff_id, provider_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS staff_link_invitations (
    staff_id  INTEGER PRIMARY KEY REFERENCES staff_accounts (id) ON DELETE CASCADE,
    -- SHA-256 of the secret, which only the address given to the person has.
    digest    TEXT NOT NULL UNIQUE CHECK (length(digest) = 64),
    until     TEXT NOT NULL
) STRICT;
