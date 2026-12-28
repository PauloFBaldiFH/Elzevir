-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the record of an authority says of a person or an organization
-- (docs/specs/catalog/authorities.md, items 85 to 89).
CREATE TABLE IF NOT EXISTS authority_facts (
    node_id INTEGER NOT NULL REFERENCES authority_nodes(id), position INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('activity', 'occupation', 'associated_group',
        'place_of_birth', 'place_of_death', 'address', 'email_address', 'uri')),
    text TEXT NOT NULL CHECK (length(text) BETWEEN 1 AND 6000),
    since TEXT, until TEXT, address TEXT,
    PRIMARY KEY (node_id, position)
) STRICT;
