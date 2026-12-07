-- SPDX-License-Identifier: GPL-3.0-or-later
-- Fictional records and a fictional branch for the subscription switch proof of
-- docs/specs/serials/subscriptions.md, item 28. `serials_subscriptions_switch.pl` runs
-- these lines on the oracle inside a transaction it undoes at the end, after the
-- frequencies and patterns of `serials-switch-setup.sql`. The records are already marked
-- serial, so `NewSubscription` leaves their MARC alone and nothing is sent to the index.
INSERT INTO branches (branchcode, branchname) VALUES ('FIC', 'Biblioteca Ficticia');
INSERT INTO biblio (biblionumber, frameworkcode, title, serial, datecreated) VALUES
    (990101, '', 'Revista ficticia mensal', 1, CURDATE()),
    (990102, '', 'Boletim ficticio semanal', 1, CURDATE()),
    (990103, '', 'Folha ficticia quinzenal', 1, CURDATE()),
    (990104, '', 'Anuario ficticio das estacoes', 1, CURDATE()),
    (990105, '', 'Gazeta ficticia', 1, CURDATE());
