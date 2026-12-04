-- SPDX-License-Identifier: GPL-3.0-or-later
-- The state of the proof of open transfers from Koha (docs/specs/circulation/transfers.md,
-- section 4), applied with `sudo mysql koha_library` to the disposable oracle only, after
-- `mysqldump koha_library > /tmp/bk.sql`, and undone by restoring that backup. The second
-- branch is fictional. Item 8 travels to it by hand; Item 9 stands there and travels home,
-- with an older open transfer behind; Item 10 was asked for but never sent; and Item 7's
-- transfer arrived.
INSERT INTO branches (branchcode, branchname, pickup_location) VALUES ('B2', 'Ficticia', 1);
UPDATE items SET holdingbranch = 'B2' WHERE itemnumber = 9;
INSERT INTO branchtransfers (itemnumber, daterequested, datesent, frombranch, tobranch, datearrived, reason) VALUES
  (8, NOW() - INTERVAL 1 DAY, NOW() - INTERVAL 1 DAY, 'MAIN', 'B2', NULL, 'Manual'),
  (9, NOW() - INTERVAL 3 DAY, NOW() - INTERVAL 3 DAY, 'B2', 'MAIN', NULL, 'Manual'),
  (9, NOW() - INTERVAL 2 DAY, NOW() - INTERVAL 2 DAY, 'B2', 'MAIN', NULL, 'ReturnToHome'),
  (10, NOW() - INTERVAL 1 DAY, NULL, 'MAIN', 'B2', NULL, 'StockrotationAdvance'),
  (7, NOW() - INTERVAL 4 DAY, NOW() - INTERVAL 4 DAY, 'MAIN', 'B2', NOW() - INTERVAL 3 DAY, 'Manual');
SELECT 0;
