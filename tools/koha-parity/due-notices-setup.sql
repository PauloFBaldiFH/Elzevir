-- SPDX-License-Identifier: GPL-3.0-or-later
-- The state of the proof of the notices before and on the due date
-- (docs/specs/circulation/due-notices.md, item 18), applied with `sudo mysql koha_library`
-- to the disposable oracle only, after `mysqldump koha_library > /tmp/bk.sql`, and undone
-- by restoring that backup. The patrons and the second branch are fictional; the Items are
-- of the oracle's copy. The e-mail and SMS letters are reduced to their Items, which
-- `advance_notices.pl --itemscontent itemnumber` writes one per line, so that the recorder
-- reads numbers only (message-preferences.md, 8.2e).
INSERT INTO branches (branchcode, branchname) VALUES ('FIC2', 'Ficticia 2');
UPDATE branches SET branchemail = CONCAT(LOWER(branchcode), '@example.org'), branchreplyto = NULL;
UPDATE letter SET content = '<<items.content>>', is_html = 0
  WHERE code IN ('PREDUE', 'PREDUEDGST', 'DUE', 'DUEDGST') AND message_transport_type = 'email';
-- Koha queues an SMS only with a letter for it: each e-mail letter gets its SMS twin.
INSERT INTO letter (module, code, branchcode, name, is_html, title, content, message_transport_type, lang)
  SELECT module, code, branchcode, name, 0, title, '<<items.content>>', 'sms', lang FROM letter
  WHERE code IN ('PREDUE', 'PREDUEDGST', 'DUE', 'DUEDGST') AND message_transport_type = 'email'
  ON DUPLICATE KEY UPDATE content = '<<items.content>>', is_html = 0;
-- Eight fictional patrons of category B: home MAIN, the third at FIC2, the fifth without
-- e-mail; the fourth, seventh and eighth with a mobile number, the eighth without e-mail.
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry) VALUES
  ('DUE-1', 'Ficticio', 'Um', 'B', 'MAIN', 'um@example.org', CURDATE(), '2099-12-31');
SET @p1 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry) VALUES
  ('DUE-2', 'Ficticio', 'Dois', 'B', 'MAIN', 'dois@example.org', CURDATE(), '2099-12-31');
SET @p2 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry) VALUES
  ('DUE-3', 'Ficticio', 'Tres', 'B', 'FIC2', 'tres@example.org', CURDATE(), '2099-12-31');
SET @p3 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry) VALUES
  ('DUE-4', 'Ficticio', 'Quatro', 'B', 'MAIN', 'quatro@example.org', CURDATE(), '2099-12-31');
UPDATE borrowers SET smsalertnumber = '(44) 99876-0004' WHERE borrowernumber = LAST_INSERT_ID();
SET @p4 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry) VALUES
  ('DUE-5', 'Ficticio', 'Cinco', 'B', 'MAIN', NULL, CURDATE(), '2099-12-31');
SET @p5 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, dateenrolled, dateexpiry) VALUES
  ('DUE-6', 'Ficticio', 'Seis', 'B', 'MAIN', 'seis@example.org', CURDATE(), '2099-12-31');
SET @p6 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, smsalertnumber, dateenrolled, dateexpiry) VALUES
  ('DUE-7', 'Ficticio', 'Sete', 'B', 'MAIN', 'sete@example.org', '+55 44 99876-0007', CURDATE(), '2099-12-31');
SET @p7 = LAST_INSERT_ID();
INSERT INTO borrowers (cardnumber, surname, firstname, categorycode, branchcode, email, smsalertnumber, dateenrolled, dateexpiry) VALUES
  ('DUE-8', 'Ficticio', 'Oito', 'B', 'FIC2', NULL, '44998760008', CURDATE(), '2099-12-31');
SET @p8 = LAST_INSERT_ID();
-- Preferences: message 2 is Advance_Notice, 1 is Item_Due.
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, days_in_advance, wants_digest) VALUES
  (@p1, 2, 3, 0);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, days_in_advance, wants_digest) VALUES
  (@p2, 2, 2, 1);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, days_in_advance, wants_digest) VALUES
  (@p2, 1, NULL, 1);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, days_in_advance, wants_digest) VALUES
  (@p3, 1, NULL, 0);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, days_in_advance, wants_digest) VALUES
  (@p4, 2, 5, 0);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'sms');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, days_in_advance, wants_digest) VALUES
  (@p5, 2, 1, 0);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, days_in_advance, wants_digest) VALUES
  (@p6, 2, 3, 1);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email');
-- The seventh: both notices by e-mail and SMS; the eighth: the due notice by SMS in a digest.
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, days_in_advance, wants_digest) VALUES
  (@p7, 2, 2, 0);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email'), (LAST_INSERT_ID(), 'sms');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, days_in_advance, wants_digest) VALUES
  (@p7, 1, NULL, 0);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'email'), (LAST_INSERT_ID(), 'sms');
INSERT INTO borrower_message_preferences (borrowernumber, message_attribute_id, days_in_advance, wants_digest) VALUES
  (@p8, 1, NULL, 1);
INSERT INTO borrower_message_transport_preferences VALUES (LAST_INSERT_ID(), 'sms');
-- Loans: patron, Item, days until due, branch of the loan.
INSERT INTO issues (borrowernumber, itemnumber, date_due, branchcode, issuedate) VALUES
  (@p1, 1, CONCAT(DATE_ADD(CURDATE(), INTERVAL 3 DAY), ' 23:59:00'), 'MAIN', NOW()),
  (@p1, 4, CONCAT(DATE_ADD(CURDATE(), INTERVAL 3 DAY), ' 23:59:00'), 'FIC2', NOW()),
  (@p1, 5, CONCAT(DATE_ADD(CURDATE(), INTERVAL 4 DAY), ' 23:59:00'), 'MAIN', NOW()),
  (@p2, 6, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'MAIN', NOW()),
  (@p2, 7, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'FIC2', NOW()),
  (@p2, 8, CONCAT(CURDATE(), ' 23:59:00'), 'MAIN', NOW()),
  (@p2, 9, CONCAT(CURDATE(), ' 23:59:00'), 'FIC2', NOW()),
  (@p3, 10, CONCAT(CURDATE(), ' 23:59:00'), 'MAIN', NOW()),
  (@p3, 11, CONCAT(DATE_SUB(CURDATE(), INTERVAL 1 DAY), ' 23:59:00'), 'MAIN', NOW()),
  (@p4, 12, CONCAT(DATE_ADD(CURDATE(), INTERVAL 5 DAY), ' 23:59:00'), 'MAIN', NOW()),
  (@p5, 13, CONCAT(DATE_ADD(CURDATE(), INTERVAL 1 DAY), ' 23:59:00'), 'MAIN', NOW()),
  (@p6, 14, CONCAT(DATE_ADD(CURDATE(), INTERVAL 3 DAY), ' 23:59:00'), 'FIC2', NOW()),
  (@p7, 15, CONCAT(DATE_ADD(CURDATE(), INTERVAL 2 DAY), ' 23:59:00'), 'MAIN', NOW()),
  (@p7, 16, CONCAT(CURDATE(), ' 23:59:00'), 'MAIN', NOW()),
  (@p8, 17, CONCAT(CURDATE(), ' 23:59:00'), 'FIC2', NOW()),
  (@p8, 18, CONCAT(CURDATE(), ' 23:59:00'), 'MAIN', NOW());
UPDATE items i JOIN issues s ON s.itemnumber = i.itemnumber SET i.onloan = DATE(s.date_due)
  WHERE s.borrowernumber IN (@p1, @p2, @p3, @p4, @p5, @p6, @p7, @p8);
DELETE FROM message_queue WHERE letter_code IN ('PREDUE', 'PREDUEDGST', 'DUE', 'DUEDGST');
SELECT CURDATE() AS today, @p1 AS p1, @p8 AS p8;
