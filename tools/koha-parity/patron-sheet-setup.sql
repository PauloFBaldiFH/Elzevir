-- SPDX-License-Identifier: GPL-3.0-or-later
-- The state of the proof of the patron sheet (docs/specs/circulation/patron-sheet.md,
-- item 16), applied with `sudo mysql koha_library` to the disposable oracle only, after
-- `mysqldump koha_library > /tmp/bk.sql`, and undone by restoring that backup. Category
-- PSG is a copy of COM that may be a guarantee; the two patrons are fictional: a
-- guarantor and a patron the sheets find already there.
CREATE TEMPORARY TABLE sheet_category AS SELECT * FROM categories WHERE categorycode = 'COM';
UPDATE sheet_category SET categorycode = 'PSG', description = 'Sheet guarantee', can_be_guarantee = 1;
INSERT INTO categories SELECT * FROM sheet_category;
INSERT INTO systempreferences (variable, value) VALUES ('borrowerRelationship', 'father|mother')
  ON DUPLICATE KEY UPDATE value = VALUES(value);
INSERT INTO borrowers (borrowernumber, cardnumber, surname, firstname, categorycode, branchcode,
  dateenrolled, dateexpiry)
  VALUES (900001, 'PS-GUAR-1', 'Ficticio', 'Fiador', 'COM', 'MAIN', '2026-01-02', '2099-12-31');
INSERT INTO borrowers (borrowernumber, cardnumber, surname, firstname, categorycode, branchcode,
  dateenrolled, dateexpiry, email)
  VALUES (900002, 'PS-EXIST-1', 'Ficticio', 'Antigo', 'COM', 'MAIN', '2026-01-02', '2027-01-02',
  'antigo@example.org');
