-- SPDX-License-Identifier: GPL-3.0-or-later
-- 269: what each patron answered to the library's privacy policy, the last answer only, with
-- the address of the policy then; Koha did not keep the address, so an answer brought from it
-- has none (docs/specs/opac/privacy-policy-consent.md, item 10). `closed_at` is when the
-- account was closed for a refusal (item 15).
CREATE TABLE IF NOT EXISTS patron_policy_answers (
    patron_id   INTEGER PRIMARY KEY REFERENCES patrons (id),
    accepted    INTEGER NOT NULL CHECK (accepted IN (0, 1)),
    answered_at INTEGER NOT NULL,
    policy_url  TEXT CHECK (policy_url <> ''),
    closed_at   INTEGER
) STRICT;
