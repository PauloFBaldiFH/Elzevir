-- SPDX-License-Identifier: GPL-3.0-or-later
-- The state of the staff permissions proof (docs/specs/operations/staff-profiles.md,
-- items 16 to 20), applied with `sudo mysql koha_library` to the disposable oracle only,
-- after `mysqldump koha_library > /tmp/bk.sql`, and undone by restoring that backup.
-- Seven fictional staff members at MAIN, each with another mix of module flags
-- (`borrowers.flags`) and sub-permissions (`user_permissions`).
SET @category = (SELECT categorycode FROM categories ORDER BY categorycode LIMIT 1);
INSERT INTO borrowers (cardnumber, surname, firstname, branchcode, categorycode, flags, userid)
VALUES
  -- superlibrarian
  ('ELZSTAFF1', 'Ficticia', 'Um', 'MAIN', @category, 1, 'elz.super'),
  -- catalogue, with circulation, holds and fines sub-permissions but not borrowers
  ('ELZSTAFF2', 'Ficticia', 'Dois', 'MAIN', @category, 4, 'elz.balcao'),
  -- catalogue, borrowers and updatecharges modules
  ('ELZSTAFF3', 'Ficticia', 'Tres', 'MAIN', @category, 4 | 16 | 1024, 'elz.caixa'),
  -- circulate and borrowers without catalogue
  ('ELZSTAFF4', 'Ficticia', 'Quatro', 'MAIN', @category, 2 | 16, 'elz.fora'),
  -- catalogue and permissions without staffaccess
  ('ELZSTAFF5', 'Ficticia', 'Cinco', 'MAIN', @category, 4 | 32, 'elz.perm'),
  -- catalogue, permissions and staffaccess
  ('ELZSTAFF6', 'Ficticia', 'Seis', 'MAIN', @category, 4 | 32 | 131072, 'elz.gestor'),
  -- catalogue, with cataloguing, circulation rules and report sub-permissions
  ('ELZSTAFF7', 'Ficticia', 'Sete', 'MAIN', @category, 4, 'elz.acervo');
INSERT INTO user_permissions (borrowernumber, module_bit, code)
SELECT b.borrowernumber, p.module_bit, p.code
FROM borrowers b JOIN permissions p
  ON (b.userid = 'elz.balcao' AND (p.module_bit, p.code) IN
        ((1, 'circulate_remaining_permissions'), (6, 'place_holds'), (10, 'remaining_permissions')))
  OR (b.userid = 'elz.acervo' AND (p.module_bit, p.code) IN
        ((9, 'edit_catalogue'), (3, 'manage_circ_rules'), (16, 'execute_reports')));
SELECT 0;
