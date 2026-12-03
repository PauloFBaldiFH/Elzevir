-- SPDX-License-Identifier: GPL-3.0-or-later
-- The state of the proof of the automatic renewals
-- (docs/specs/circulation/automatic-renewal.md, item 21), applied with
-- `sudo mysql koha_library` to the disposable oracle only, after
-- `mysqldump koha_library > /tmp/bk.sql`, and undone by restoring that backup. The patrons
-- are fictional; the Items are of the oracle's copy. The e-mail letters are reduced to their
-- Items, one `itemnumber` per line, so that the recorder reads numbers only.
UPDATE branches SET branchemail = CONCAT(LOWER(branchcode), '@example.org'), branchreplyto = NULL;
UPDATE letter SET content = '[% checkout.itemnumber %]', is_html = 0
  WHERE code = 'AUTO_RENEWALS' AND message_transport_type = 'email';
UPDATE letter SET content = '[% FOREACH checkout IN checkouts %][% NEXT IF (checkout.auto_renew_error == ''auto_too_soon'') %][% checkout.itemnumber %]
[% END %]', is_html = 0
  WHERE code = 'AUTO_RENEWALS_DGST' AND message_transport_type = 'email';
-- The rules: automatic renewal from 3 days before the due date; category COM may not renew
-- automatically 10 days after the checkout.
UPDATE circulation_rules SET rule_value = '1'
  WHERE rule_name = 'auto_renew' AND branchcode = 'MAIN' AND categorycode IS NULL AND itemtype IS NULL;
UPDATE circulation_rules SET rule_value = '3'
  WHERE rule_name = 'noautorenewalbefore' AND branchcode = 'MAIN' AND categorycode IS NULL AND itemtype IS NULL;
INSERT INTO circulation_rules (branchcode, categorycode, itemtype, rule_name, rule_value)
  VALUES ('MAIN', 'COM', NULL, 'no_auto_renewal_after', '10');
-- Seven fictional patrons: the fourth only places holds; the fifth is of category COM; the
-- sixth turned automatic renewal off; the seventh wants the notice by SMS only.
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry) VALUES
  ('AR-1', 'Ficticio', 'Um', 'B', 'MAIN', 'um@example.org', CURDATE(), '2099-12-31');
SET @p1 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry) VALUES
  ('AR-2', 'Ficticio', 'Dois', 'B', 'MAIN', 'dois@example.org', CURDATE(), '2099-12-31');
SET @p2 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry) VALUES
  ('AR-3', 'Ficticio', 'Tres', 'B', 'MAIN', 'tres@example.org', CURDATE(), '2099-12-31');
SET @p3 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry) VALUES
  ('AR-4', 'Ficticio', 'Quatro', 'B', 'MAIN', 'quatro@example.org', CURDATE(), '2099-12-31');
SET @p4 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry) VALUES
  ('AR-5', 'Ficticio', 'Cinco', 'COM', 'MAIN', 'cinco@example.org', CURDATE(), '2099-12-31');
SET @p5 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry, autorenew_checkouts) VALUES
  ('AR-6', 'Ficticio', 'Seis', 'B', 'MAIN', 'seis@example.org', CURDATE(), '2099-12-31', 0);
SET @p6 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, smsalertnumber, dateenrolled, dateexpiry) VALUES
  ('AR-7', 'Ficticio', 'Sete', 'B', 'MAIN', 'sete@example.org', '0000000000', CURDATE(), '2099-12-31');
SET @p7 = LAST_INSERT_ID();
-- Preferences of the message 9, Auto_Renewals: the second patron wants the digest.
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, wants_digest) VALUES (@p1, 9, 0);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, wants_digest) VALUES (@p2, 9, 1);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, wants_digest) VALUES (@p3, 9, 0);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, wants_digest) VALUES (@p5, 9, 0);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, wants_digest) VALUES (@p6, 9, 0);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, wants_digest) VALUES (@p7, 9, 0);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'sms');
-- Loans marked for automatic renewal: patron, Item, due date, renewals, stored result, and
-- when lent.
INSERT INTO issues (borrowernumber, itemnumber, date_due, branchcode, issuedate, renewals_count, auto_renew, auto_renew_error) VALUES
  -- Renewed; too soon; renewed for the last time; held again for the same hold.
  (@p1, 1, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'MAIN', DATE_SUB(NOW(), INTERVAL 12 DAY), 0, 1, NULL),
  (@p1, 4, CONCAT(DATE_ADD(CURDATE(), INTERVAL 10 DAY), ' 23:59:00'), 'MAIN', DATE_SUB(NOW(), INTERVAL 4 DAY), 0, 1, NULL),
  (@p1, 5, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'MAIN', DATE_SUB(NOW(), INTERVAL 12 DAY), 4, 1, NULL),
  (@p1, 6, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'MAIN', DATE_SUB(NOW(), INTERVAL 12 DAY), 0, 1, 'on_reserve'),
  -- The digest: renewed; too soon; held.
  (@p2, 7, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'MAIN', DATE_SUB(NOW(), INTERVAL 12 DAY), 0, 1, NULL),
  (@p2, 8, CONCAT(DATE_ADD(CURDATE(), INTERVAL 10 DAY), ' 23:59:00'), 'MAIN', DATE_SUB(NOW(), INTERVAL 4 DAY), 0, 1, NULL),
  (@p2, 9, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'MAIN', DATE_SUB(NOW(), INTERVAL 12 DAY), 0, 1, NULL),
  -- Owes too much; too late; automatic renewal off; by SMS only.
  (@p3, 10, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'MAIN', DATE_SUB(NOW(), INTERVAL 12 DAY), 0, 1, NULL),
  (@p5, 11, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'MAIN', DATE_SUB(NOW(), INTERVAL 15 DAY), 0, 1, NULL),
  (@p6, 12, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'MAIN', DATE_SUB(NOW(), INTERVAL 12 DAY), 0, 1, NULL),
  (@p7, 13, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'MAIN', DATE_SUB(NOW(), INTERVAL 12 DAY), 0, 1, NULL);
UPDATE items i JOIN issues s ON s.itemnumber = i.itemnumber SET i.onloan = DATE(s.date_due)
  WHERE s.borrowernumber IN (@p1, @p2, @p3, @p5, @p6, @p7);
-- Holds of the fourth patron for two of the Items lent.
INSERT INTO reserves (borrowernumber, reservedate, biblionumber, branchcode, priority, itemnumber, item_level_hold)
  SELECT @p4, CURDATE(), biblionumber, 'MAIN', 1, itemnumber, 1 FROM items WHERE itemnumber IN (6, 9);
-- The third patron owes 150.
INSERT INTO accountlines (borrowernumber, amount, amountoutstanding, debit_type_code, date, interface)
  VALUES (@p3, 150, 150, 'MANUAL', NOW(), 'intranet');
DELETE FROM message_queue WHERE letter_code IN ('AUTO_RENEWALS', 'AUTO_RENEWALS_DGST');
SELECT NOW() AS now, @p1 AS p1, @p7 AS p7;
