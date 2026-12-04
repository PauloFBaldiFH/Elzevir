-- SPDX-License-Identifier: GPL-3.0-or-later
-- The state of the proof of returns at another branch (docs/specs/circulation/transfers.md,
-- section 4), applied with `sudo mysql koha_library` to the disposable oracle only, after
-- `mysqldump koha_library > /tmp/bk.sql`, and undone by restoring that backup. The second
-- branch and its patron are fictional; the patron belongs to MAIN, where the rules allow
-- holds, and holds the record of Item 10 to pick it up at the second branch.
INSERT INTO branches (branchcode, branchname, pickup_location) VALUES ('B2', 'Ficticia', 1);
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, dateenrolled, dateexpiry)
  VALUES ('TRANSF-P2', 'Ficticio', 'Dois', 'B', 'MAIN', CURDATE(), '2099-12-31');
SET @p2 = LAST_INSERT_ID();
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority)
  SELECT @p2, CURDATE(), biblionumber, 'B2', 1 FROM items WHERE itemnumber = 10;
SELECT @p2;
