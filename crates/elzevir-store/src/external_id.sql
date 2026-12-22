-- SPDX-License-Identifier: GPL-3.0-or-later
-- 240: the patron's external identifier (docs/specs/circulation/patrons.md, items 47 to 51).
-- Its column and its unique index are added by `patrons::add_external_id` when missing. This
-- table keeps, at the edge, which Koha attribute type it came from (patron-attributes.md,
-- item 17a).
CREATE TABLE IF NOT EXISTS koha_external_id_type (
    id   INTEGER PRIMARY KEY CHECK (id = 1),
    code TEXT NOT NULL
) STRICT;
-- The values patrons hold in additional fields left the audit log's copy of the migration,
-- which anonymizing a patron never reached (lgpd.md, item 5): only how many stays.
UPDATE audit_log
SET command = json_object('rows', json_array_length(command, '$.Patrons.MigrateKohaAttributes.values'))
WHERE kind = 'patrons.migrate_koha_attributes'
  AND json_type(command, '$.Patrons.MigrateKohaAttributes.values') = 'array';
