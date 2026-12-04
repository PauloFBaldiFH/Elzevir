-- SPDX-License-Identifier: GPL-3.0-or-later
-- The state of the transfer limits proof (docs/specs/circulation/transfers.md, section 4),
-- applied with `sudo mysql koha_library` to the disposable oracle only, after
-- `mysqldump koha_library > /tmp/bk.sql`, and undone by restoring that backup. The second
-- branch is fictional. Items of type BK may not go from it to MAIN, and Item 9, at home
-- in MAIN, stands at the second branch.
INSERT INTO branches (branchcode, branchname, pickup_location) VALUES ('B2', 'Ficticia', 1);
INSERT INTO systempreferences (variable, value) VALUES ('UseBranchTransferLimits', '1'),
  ('BranchTransferLimitsType', 'itemtype') ON DUPLICATE KEY UPDATE value = VALUES(value);
INSERT INTO branch_transfer_limits (toBranch, fromBranch, itemtype) VALUES ('MAIN', 'B2', 'BK');
UPDATE items SET holdingbranch = 'B2' WHERE itemnumber = 9;
SELECT 0;
