-- SPDX-License-Identifier: GPL-3.0-or-later
-- Fictional currencies recorded from the Koha oracle for docs/specs/acquisitions/budgets.md,
-- item 7, with tools/koha-parity/currencies_switch.pl: Koha's own code
-- (`Koha::Acquisition::Currency->store`) stored them one by one, the comments below say
-- which currency was active after each store, and the rows are what the switch reads.
-- The one fictional patron is there because a dump without patrons is refused.
-- Recorded on the oracle (Koha 26.05.05) on 2026-12-07, inside a transaction that was
-- rolled back afterward.
-- stored: REAL; active: REAL
-- stored: USD; active: REAL
-- stored: EURO; active: REAL
-- stored: PESO; active: REAL
-- stored: DOLAR; active: REAL
-- stored: LIBRA; active: REAL
-- stored: JPY; active: REAL
-- stored: FRANCO; active: FRANCO
-- stored: REAL; active: REAL
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `borrowers` VALUES (1,'Ficticia');
CREATE TABLE `currency` (
  `currency` varchar(10) NOT NULL DEFAULT '',
  `symbol` varchar(5) DEFAULT NULL,
  `isocode` varchar(5) DEFAULT NULL,
  `timestamp` timestamp NOT NULL DEFAULT current_timestamp() ON UPDATE current_timestamp(),
  `rate` float(15,5) DEFAULT NULL,
  `active` tinyint(1) DEFAULT NULL,
  `archived` tinyint(1) DEFAULT 0,
  `p_sep_by_space` tinyint(1) DEFAULT 0,
  `p_cs_precedes` tinyint(1) DEFAULT 1,
  PRIMARY KEY (`currency`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
INSERT INTO `currency` VALUES ('DOLAR','U$','USD','2026-12-07 08:38:28',5.5,NULL,0,0,1),('EURO','€','EUR','2026-12-07 08:38:28',6.12,NULL,0,1,0),('FRANCO','CHF','CHF','2026-12-07 08:38:28',1,0,0,1,1),('JPY',NULL,NULL,'2026-12-07 08:38:28',0.03621,NULL,0,0,1),('LIBRA','£','GBP','2026-12-07 08:38:28',NULL,NULL,0,0,1),('PESO','$',NULL,'2026-12-07 08:38:28',0.0058,NULL,1,0,1),('REAL','R$',NULL,'2026-12-07 08:38:28',1,1,0,1,1),('USD','US$','USD','2026-12-07 08:38:28',5.4321,NULL,0,1,1);
