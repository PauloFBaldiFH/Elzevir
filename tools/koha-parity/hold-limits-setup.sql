-- SPDX-License-Identifier: GPL-3.0-or-later
-- The state of the proof of transfer limits on holds (docs/specs/circulation/transfers.md,
-- section 4), applied with `sudo mysql koha_library` to the disposable oracle only, after
-- `mysqldump koha_library > /tmp/bk.sql`, and undone by restoring that backup. The second
-- branch and its patron are fictional. Items of type BK may not go from MAIN to the second
-- branch nor back; Item 9, at home in MAIN, stands at the second branch; and the fictional
-- patron, placed before the limits, holds the record of Item 10 to pick it up there.
INSERT INTO branches (branchcode, branchname, pickup_location) VALUES ('B2', 'Ficticia', 1);
INSERT INTO systempreferences (variable, value) VALUES ('UseBranchTransferLimits', '1'),
  ('BranchTransferLimitsType', 'itemtype') ON DUPLICATE KEY UPDATE value = VALUES(value);
INSERT INTO branch_transfer_limits (toBranch, fromBranch, itemtype)
  VALUES ('MAIN', 'B2', 'BK'), ('B2', 'MAIN', 'BK');
UPDATE items SET holdingbranch = 'B2' WHERE itemnumber = 9;
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, dateenrolled, dateexpiry)
  VALUES ('TRANSF-P2', 'Ficticio', 'Dois', 'B', 'MAIN', CURDATE(), '2099-12-31');
SET @p2 = LAST_INSERT_ID();
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority)
  SELECT @p2, CURDATE(), biblionumber, 'B2', 1 FROM items WHERE itemnumber = 10;
SELECT @p2;
