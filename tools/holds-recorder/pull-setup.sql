-- SPDX-License-Identifier: GPL-3.0-or-later
-- The state of the holds-to-pull proof (docs/specs/circulation/holds-to-pull.md, section 4),
-- applied with `sudo mysql koha_library` to the disposable oracle only, after
-- `mysqldump koha_library > /tmp/bk.sql`, and undone by restoring that backup. The numbers
-- are records and Items of the oracle's copy; the two patrons are fictional and 5034 is
-- the sample patron.
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, dateenrolled, dateexpiry)
  VALUES ('PULL-P2', 'Ficticio', 'Dois', 'B', 'MAIN', CURDATE(), '2099-12-31');
SET @p2 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, dateenrolled, dateexpiry)
  VALUES ('PULL-P3', 'Ficticio', 'Tres', 'B', 'MAIN', CURDATE(), '2099-12-31');
SET @p3 = LAST_INSERT_ID();
SET @p1 = 5034;
-- 1. One record hold today.
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority) VALUES (@p1, CURDATE(), 16, 'MAIN', 1);
-- 2. Three patrons, two Items.
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority) VALUES
  (@p1, CURDATE(), 22, 'MAIN', 1), (@p2, CURDATE(), 22, 'MAIN', 2), (@p3, CURDATE(), 22, 'MAIN', 3);
-- 3. A hold for the Item on loan, and a record hold placed 5 days ago.
INSERT INTO issues (borrowernumber, itemnumber, date_due, branchcode, issuedate) VALUES (@p2, 30, DATE_ADD(NOW(), INTERVAL 14 DAY), 'MAIN', NOW());
UPDATE items SET onloan = DATE_ADD(CURDATE(), INTERVAL 14 DAY) WHERE itemnumber = 30;
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority, itemnumber, item_level_hold) VALUES (@p1, CURDATE(), 24, 'MAIN', 1, 30, 1);
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority) VALUES (@p3, DATE_SUB(CURDATE(), INTERVAL 5 DAY), 24, 'MAIN', 2);
-- 4. Suspended only.
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority, suspend) VALUES (@p1, CURDATE(), 27, 'MAIN', 1, 1);
-- 5. Withdrawn and ordered Items only.
UPDATE items SET withdrawn = 1 WHERE itemnumber = 43;
UPDATE items SET notforloan = -1 WHERE itemnumber = 44;
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority) VALUES (@p2, CURDATE(), 32, 'MAIN', 1);
-- 6. A hold waiting with one Item, another in the queue.
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority, found, itemnumber, waitingdate) VALUES (@p2, CURDATE(), 34, 'MAIN', 0, 'W', 46, CURDATE());
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority) VALUES (@p1, CURDATE(), 34, 'MAIN', 1);
-- 7. A hold for one Item on the shelf.
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority, itemnumber, item_level_hold) VALUES (@p3, CURDATE(), 44, 'MAIN', 1, 58, 1);
-- 8. A DVD, whose item type refuses holds for every branch and category.
INSERT INTO circulation_rules (branchcode, categorycode, itemtype, rule_name, rule_value) VALUES (NULL, NULL, 'DV', 'holdallowed', 'not_allowed');
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority) VALUES (@p1, CURDATE(), 19528, 'MAIN', 1);
-- 9. A damaged Item still fills.
UPDATE items SET damaged = 1 WHERE itemnumber = 65;
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority) VALUES (@p1, CURDATE(), 50, 'MAIN', 1);
-- 10. A hold placed for tomorrow.
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority) VALUES (@p2, DATE_ADD(CURDATE(), INTERVAL 1 DAY), 40, 'MAIN', 1);
SELECT CURDATE() AS today, @p2 AS p2, @p3 AS p3;
