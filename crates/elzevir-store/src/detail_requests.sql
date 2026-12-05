-- SPDX-License-Identifier: GPL-3.0-or-later
-- A patron's request to change their own details from the OPAC, one per patron, until the
-- staff approve or deny it (docs/specs/opac/patron-account.md, items 49 to 51): the fields
-- changed as JSON, an emptied one as null.
CREATE TABLE patron_detail_requests (
    patron_id INTEGER PRIMARY KEY REFERENCES patrons (id),
    changes   TEXT NOT NULL,
    asked_at  INTEGER NOT NULL
) STRICT;
