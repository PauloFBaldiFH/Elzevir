-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the import does not write, so that every column of the full record has something.
-- Fictional data only; `{name}` is a number the test puts in.
INSERT INTO hubs (id, title, nonsort, sort_key, title_key)
    VALUES ({hub}, 'O hub inteiro', 2, 'hub inteiro', 'o hub inteiro');
INSERT OR IGNORE INTO ontology_names (name) VALUES ('Print'), ('Electronic');
DELETE FROM entity_classes WHERE subject_kind = 3 AND subject_id = {instance};
INSERT INTO entity_classes (subject_kind, subject_id, position, class)
    SELECT 3, {instance}, name = 'Print', id FROM ontology_names
    WHERE name IN ('Print', 'Electronic');
UPDATE works SET hub_id = {hub}, summary = 'Um resumo.', audience = 'Adultos'
    WHERE id = {work};
INSERT INTO work_relations (work_id, position, kind, related_work_id)
    VALUES ({work}, 0, 1, {other_work}), ({work}, 1, 2, {other_work});
UPDATE instances SET edition = '2. ed.', place = 'Cidade Fictícia', publisher = 'Editora Fictícia',
                     date = '2026', extent = '120 p.', series = 'Série fictícia ; 3',
                     opac_hidden = 1
    WHERE id = {instance};

INSERT INTO instance_notes (instance_id, position, kind, text)
    SELECT {instance}, max(position) + 1, 1, 'Só para a equipe' FROM instance_notes
    WHERE instance_id = {instance};
INSERT OR REPLACE INTO note_visibility (instance_id, position, public)
    SELECT instance_id, position, position = 0 FROM instance_notes
    WHERE instance_id = {instance};

INSERT INTO instance_contributions (instance_id, position, agent_id, role, role_term)
    SELECT {instance}, at.value, (SELECT min(agent_id) FROM contributions WHERE work_id = {work}),
           (SELECT min(role) FROM contributions WHERE work_id = {work}) + at.value, 'ilustrador'
    FROM json_each('[0, 1]') AS at;
INSERT INTO instance_contribution_identifiers (instance_id, contribution, position, kind, value)
    SELECT {instance}, 1, at.value, 1, 'http://example.org/ficticio/' || at.value
    FROM json_each('[0, 1]') AS at;

INSERT INTO instance_places (instance_id, position, subject_id)
    SELECT {instance}, at.value, (SELECT min(subject_id) + at.value FROM work_subjects
                                  WHERE work_id = {work})
    FROM json_each('[0, 1]') AS at;
INSERT INTO instance_place_identifiers (instance_id, place, position, kind, value)
    SELECT {instance}, 1, at.value, 1, 'http://example.org/lugar/' || at.value
    FROM json_each('[0, 1]') AS at;

INSERT OR IGNORE INTO instance_origins (instance_id, origin)
    VALUES ({instance}, 'biblioteca-ficticia');
INSERT INTO import_identities (origin, entity, system, external_id, instance_id)
    VALUES ('biblioteca-ficticia', 'instance', 'koha.biblionumber', '41', {instance});
INSERT INTO import_activities (id, batch, selection, kind, origin, member_sha256, recipe_sha256,
                               engine, staff_id, started_at, ended_at)
    VALUES (900, 'lote-1', 'tudo', 'catalog', 'biblioteca-ficticia', printf('%064d', 1),
            printf('%064d', 2), '{"name":"ficticio"}', {staff}, '2026-12-01T10:00:00Z',
            '2026-12-01T10:05:00Z');
INSERT INTO import_source_rows (origin, system, external_id, instance_id, activity_id,
                                row_sha256, preserved)
    VALUES ('biblioteca-ficticia', 'planilha', 'linha-7', {instance}, 900,
            printf('%064d', 3), '["célula"]');
INSERT OR REPLACE INTO original_records (instance_id, original, declared, decoded, family, origin,
                                         serialization)
    VALUES ({instance}, x'00FF10', 'marc8', 'utf8', 'marc21', 'biblioteca-ficticia', 'iso2709');

INSERT INTO covers (instance_id, position, source, open_library_number, archive_identifier,
                    media_type, image, image_width, image_height, thumbnail, thumbnail_width,
                    thumbnail_height, added_by, added_at, sketch)
    VALUES ({instance}, 1, 'local', NULL, NULL, 'image/png', x'0102', 300, 400, x'0304', 100, 140,
            {staff}, 1700000001, replace(hex(zeroblob(81)), '0', 'a')),
           ({instance}, 2, 'open_library', 91, NULL, 'image/jpeg', x'0506', 301, 401, x'0708', 101,
            141, NULL, 1700000002, NULL),
           ({instance}, 3, 'internet_archive', NULL, 'livro-ficticio', 'image/jpeg', x'090A', 302,
            402, x'0B0C', 102, 142, NULL, 1700000003, NULL);
INSERT INTO cover_links (instance_id, source, address, found_at, sketch)
    VALUES ({instance}, 'google', 'https://books.google.com/books/content?id=ficticio',
            1700000004, replace(hex(zeroblob(81)), '0', 'b'));
INSERT INTO cover_lookups (instance_id, isbn, looked_at, blocked)
    VALUES ({instance}, '9786500000009', 1700000005, 1);
INSERT INTO cover_searches (instance_id, fingerprint, searched_at, blocked)
    VALUES ({instance}, printf('%064d', 4), 1700000006, 1);

INSERT INTO saved_lists (id, name) VALUES (1, 'Conferir'), (2, 'Revisar');
INSERT INTO saved_list_families (list_id, head, added)
    VALUES (1, 'h{hub}', 3), (2, 'w{work}', 5), (1, 'w{work}', 6);
INSERT INTO record_lists (id, name, sort, created_at, changed_at)
    VALUES (1, 'Lista da biblioteca', 'title', 1, 1);
INSERT INTO record_list_entries (list_id, instance_id, added_at) VALUES (1, {instance}, 1700000007);
INSERT INTO suggestions (id, title, instance_id, status, suggested_on)
    VALUES (5, 'Registro sugerido', {instance}, 'available', '2026-11-02');

INSERT INTO sublocations (id, branch_id, name)
    SELECT 3, home_branch, 'Estante fictícia' FROM items WHERE id = {item};
INSERT INTO sublocations (id, branch_id, name)
    SELECT 5, home_branch, 'Lugar próprio fictício' FROM items WHERE id = {item};
INSERT INTO collections (id, branch_id, name)
    SELECT 4, home_branch, 'Coleção fictícia' FROM items WHERE id = {item};
UPDATE items SET inventory_number = 'T-77', call_number = '869.3 F443r', copy_number = '2',
                 not_for_loan = 1, damaged = 1, lost = 1, withdrawn = 1, restricted = 1,
                 price_cents = 4990, replacement_price_cents = 5990, acquired_on = '2026-05-02',
                 came_from = 'Livraria Fictícia', replacement_price_on = '2026-05-04',
                 last_seen = '2026-06-03', lost_on = '2026-07-04', damaged_on = '2026-07-05',
                 withdrawn_on = '2026-07-06', sublocation_id = 3, collection_id = 4
    WHERE id = {item};
INSERT INTO items_in_passing (item_id, at_sublocation, own_sublocation) VALUES ({item}, 3, 5);
INSERT OR REPLACE INTO item_issues (item_id, enumeration, chronology, statement)
    VALUES ({item}, 'v. 1', 'jan. 2026', 'v. 1 (jan. 2026)');
INSERT INTO item_origins (origin, system, external_id, item_id)
    VALUES ('biblioteca-ficticia', 'koha.itemnumber', '411', {item});
INSERT INTO item_temporary_places (id, item_id, sublocation_id, reason, first_day, last_day,
                                   put_back_on)
    VALUES (8, {item}, 5, 'Mostra fictícia', '2026-08-01', '2026-08-31', '2026-09-01');
INSERT INTO courses (id, name) VALUES (1, 'Disciplina fictícia');
INSERT INTO course_offerings (id, course_id, first_day, last_day)
    VALUES (1, 1, '2026-03-01', '2026-07-12');
INSERT INTO course_item_rules (item_id, offering_id, policy_id, sublocation_id, collection_id,
                               put_back_on)
    SELECT id, 1, policy_id, 5, 4, '2026-07-13' FROM items WHERE id = {item};
INSERT INTO course_entries (id, offering_id, complementary, position, instance_id, work_id, title,
                            had_record, staff_note, public_note)
    VALUES (1, 1, 0, 1, {instance}, NULL, 'O registro inteiro', 1, 'Pedir mais um', 'Capítulo 2'),
           (2, 1, 1, 1, NULL, {work}, 'A obra inteira', 1, '', '');
INSERT INTO label_batches (id, description, created_at, changed_at)
    VALUES (6, 'Etiquetas', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
INSERT INTO label_batch_entries (batch_id, position, item_id) VALUES (6, 1, {plain}), (6, 2, {item});

-- The Items came from an issue of the neighbour's subscription and from an order cancelled
-- since: an order or a subscription of the record itself would keep it.
INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id, value_x, value_y,
                           value_z, inner_x, inner_y, inner_z, first_issue, start_date)
    SELECT 1, {other}, home_branch, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15'
    FROM items WHERE id = {item};
INSERT INTO serial_issues (id, subscription_id, status, planned, published, value_x, value_y,
                           value_z, number)
    VALUES (8, 1, 'arrived', '2026-01-15', '2026-01-15', 1, 0, 0, 'n. 1');
INSERT INTO serial_items (item_id, issue_id) VALUES ({item}, 8);
INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Livraria Fictícia', 1, '');
INSERT INTO budgets (id, description, first_day, last_day, active, locked)
    VALUES (1, 'Livros 2026', '2026-01-01', '2026-12-31', 1, 0);
INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
    VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone');
INSERT INTO baskets (id, vendor_id, name, created_on) VALUES (1, 1, 'Cesta', '2026-01-05');
INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, rate, list_includes_tax,
    list_price, discount, tax_rate, retail, replacement, estimated, unit, retail_tax_included,
    retail_tax_excluded, estimated_tax_included, estimated_tax_excluded, unit_tax_included,
    unit_tax_excluded, tax_value, status, created_on)
    VALUES (9, 1, {instance}, 1, 2, 100000, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            'cancelled', '2026-01-05');
INSERT INTO order_line_items (item_id, line_id) VALUES ({item}, 9), ({plain}, 9);

-- A rule that neither record has: none continues another Work.
INSERT INTO quality_rules (id, entity, property) VALUES (1, 2, 'continues');
INSERT INTO quality_misses (instance_id, rule_id) VALUES ({instance}, 1), ({other}, 1);

INSERT INTO gift_entries (id, kind, branch_id, received_on, note)
    SELECT 12, 'gift', home_branch, '2026-02-03', 'Caixa da feira' FROM items WHERE id = {item};
INSERT INTO gift_titles (id, entry_id, title, author, isbn, year, copies, decision, decided_on,
                         instance_id)
    VALUES (13, 12, 'Registro doado', 'Autora Fictícia', '9788500000001', '2020', 1, 'accepted',
            '2026-02-04', {instance});
INSERT INTO online_packages (id, name, content, choice, note, in_use)
    VALUES (14, 'Pacote fictício', 'journals', 'whole', '', 1);
INSERT INTO online_titles (id, package_id, key, place, folded, print_number, online_number,
                           listed, tie, instance_id)
    VALUES (15, 14, 't:registro', 0, 'registro', '', '', '{}', 'chosen', {instance});
INSERT INTO item_sources (item_id, source, title_id)
    VALUES ({item}, 'gift', 13), ({plain}, 'purchase', NULL);
