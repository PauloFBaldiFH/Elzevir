-- SPDX-License-Identifier: GPL-3.0-or-later
-- The state of the proof of the guarantors' switch (docs/specs/circulation/guarantors.md,
-- item 15), applied with `sudo mysql koha_library` to the disposable oracle only, after
-- `mysqldump koha_library > /tmp/bk.sql`, and undone by restoring that backup. The five
-- patrons are fictional, of category B, home MAIN. Category B may be a guarantee, with a
-- limit of 5.00 on the guarantees' debt and 8.00 on the family debt. The first guarantees
-- the second, who owes 6.00 and has a guarantor outside the library; the third guarantees
-- the fourth and the fifth, and owes 4.00 while the fourth owes 5.00.
UPDATE categories SET can_be_guarantee = 1, noissueschargeguarantees = 5,
  noissueschargeguarantorswithguarantees = 8 WHERE categorycode = 'B';
INSERT INTO systempreferences (variable, value) VALUES ('borrowerRelationship', 'father|mother')
  ON DUPLICATE KEY UPDATE value = VALUES(value);
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, dateenrolled, dateexpiry)
  VALUES ('FIA-1', 'Ficticio', 'Um', 'B', 'MAIN', CURDATE(), '2099-12-31');
SET @p1 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, dateenrolled, dateexpiry,
  contactname, contactfirstname, relationship, privacy_guarantor_checkouts)
  VALUES ('FIA-2', 'Ficticio', 'Dois', 'B', 'MAIN', CURDATE(), '2099-12-31', 'Externo', 'Fulano', 'father', 1);
SET @p2 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, dateenrolled, dateexpiry)
  VALUES ('FIA-3', 'Ficticio', 'Tres', 'B', 'MAIN', CURDATE(), '2099-12-31');
SET @p3 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, dateenrolled, dateexpiry,
  privacy_guarantor_fines)
  VALUES ('FIA-4', 'Ficticio', 'Quatro', 'B', 'MAIN', CURDATE(), '2099-12-31', 1);
SET @p4 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, dateenrolled, dateexpiry)
  VALUES ('FIA-5', 'Ficticio', 'Cinco', 'B', 'MAIN', CURDATE(), '2099-12-31');
SET @p5 = LAST_INSERT_ID();
INSERT INTO borrower_relationships (guarantor_id, guarantee_id, relationship)
  VALUES (@p1, @p2, 'mother'), (@p3, @p4, 'father'), (@p3, @p5, 'father');
INSERT INTO accountlines (borrowernumber, amount, amountoutstanding, debit_type_code, date, interface)
  VALUES (@p2, 6, 6, 'MANUAL', NOW(), 'intranet'), (@p3, 4, 4, 'MANUAL', NOW(), 'intranet'),
  (@p4, 5, 5, 'MANUAL', NOW(), 'intranet');
SELECT @p1 AS p1, @p2 AS p2, @p3 AS p3, @p4 AS p4, @p5 AS p5;
