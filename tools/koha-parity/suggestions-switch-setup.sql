-- SPDX-License-Identifier: GPL-3.0-or-later
-- Fictional branch, category, readers, staff member, record and reason values for the
-- switch proof of docs/specs/acquisitions/suggestions.md, items 29 and 30.
-- `suggestions_switch.pl` runs these lines on the oracle inside a transaction it undoes
-- at the end; the suggestions themselves are made by Koha's own code in the script.
-- Reader 990001 has an e-mail address, reader 990002 has none, and 990003 is a staff
-- member with a login who may use the staff interface (bit 2) and manage suggestions
-- (bit 12). Record 990001 is the one a suggestion was bought as.
INSERT INTO branches (branchcode, branchname) VALUES ('FIC', 'Biblioteca Fictícia');
INSERT INTO categories (categorycode, description, enrolmentperiod, category_type)
    VALUES ('FICAD', 'Leitor fictício', 12, 'A');
INSERT INTO borrowers (borrowernumber, cardnumber, surname, firstname, email, branchcode,
        categorycode, dateenrolled, dateexpiry, flags, userid) VALUES
    (990001, 'FIC0001', 'Moreira', 'Lia', 'lia@example.org', 'FIC', 'FICAD', '2026-01-10',
        '2030-01-10', NULL, NULL),
    (990002, 'FIC0002', 'Prado', 'Tomás', NULL, 'FIC', 'FICAD', '2026-01-10', '2030-01-10',
        NULL, NULL),
    (990003, 'FIC0003', 'Campos', 'Rui', 'rui@example.org', 'FIC', 'FICAD', '2026-01-10',
        '2030-01-10', 4100, 'compras.ficticia');
INSERT INTO biblio (biblionumber, frameworkcode, title, author, datecreated)
    VALUES (990001, '', 'Águas do planalto', 'Nunes, Beatriz', '2026-11-20');
INSERT INTO authorised_values (category, authorised_value, lib, lib_opac) VALUES
    ('OPAC_SUG', 'FICLAZER', 'Leitura de lazer fictícia', NULL),
    ('OPAC_SUG', 'FICESC', 'Trabalho escolar fictício', NULL),
    ('SUGGEST', 'FICVEND', 'Muito pedido (fictício)', NULL),
    ('SUGGEST', 'FICSEM', NULL, NULL);
