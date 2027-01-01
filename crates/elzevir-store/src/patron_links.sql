-- SPDX-License-Identifier: GPL-3.0-or-later
-- The institution's sign-in for the patrons (docs/specs/operations/institutional-login.md,
-- section 5): which providers are offered to them and what the first sign-in finds the record
-- by, and which person of a provider is which patron.
CREATE TABLE IF NOT EXISTS patron_sign_in_providers (
    provider_id  INTEGER PRIMARY KEY REFERENCES sign_in_providers (id) ON DELETE CASCADE,
    find_by      TEXT NOT NULL CHECK (find_by IN ('external_id', 'card_number', 'email')),
    -- The field of the provider with that number; the e-mail has one of the standard.
    field        TEXT,
    CHECK ((find_by = 'email') = (field IS NULL))
) STRICT;

CREATE TABLE IF NOT EXISTS patron_sign_in_links (
    provider_id  INTEGER NOT NULL REFERENCES sign_in_providers (id) ON DELETE CASCADE,
    -- The number of the person at the provider.
    subject      TEXT NOT NULL CHECK (length(subject) BETWEEN 1 AND 255),
    -- A patron has one person at each provider, and two after a merge of two records.
    patron_id    INTEGER NOT NULL REFERENCES patrons (id) ON DELETE CASCADE,
    linked_at    TEXT NOT NULL,
    PRIMARY KEY (provider_id, subject)
) STRICT, WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS patron_sign_in_links_by_patron ON patron_sign_in_links (patron_id);
