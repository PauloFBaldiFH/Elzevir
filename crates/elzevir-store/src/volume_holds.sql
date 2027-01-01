-- SPDX-License-Identifier: GPL-3.0-or-later
-- The volume of each Item that says one (docs/specs/circulation/volume-holds.md, item 1): its
-- enumeration, or else its designation as written. Two Items are of the same volume when the
-- keys are the same, whatever the capitals and the spaces.
CREATE VIEW IF NOT EXISTS item_volumes (item_id, instance_id, volume, key) AS
    SELECT item_id, instance_id, volume, lower(replace(volume, ' ', ''))
    FROM (SELECT i.id AS item_id, i.instance_id,
                 trim(coalesce(nullif(trim(u.enumeration), ''), u.statement)) AS volume
          FROM items i JOIN item_issues u ON u.item_id = i.id)
    WHERE volume <> '';
