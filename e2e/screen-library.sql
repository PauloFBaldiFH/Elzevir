-- SPDX-License-Identifier: GPL-3.0-or-later
-- The fictional library that `screen-conformance.mjs` walks: at least one of everything a
-- staff screen shows, always with the number 1, so that a screen's address is its route with
-- 1 in place of the parameter. Lists that may grow have more rows than a page, to show
-- whether the screen tells the total. What depends on today counts from today, so that the walk
-- answers the same on any day. Every person here is invented.

CREATE TEMP TABLE n (i INTEGER PRIMARY KEY);
WITH RECURSIVE count (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM count WHERE i < 130) INSERT INTO n SELECT i FROM count;

INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'South');
INSERT INTO sublocations (id, branch_id, name) VALUES (1, 1, 'Stacks');
INSERT INTO circulation_policies (id, name) VALUES (1, 'Books');
INSERT INTO circulation_rules (kind, value) VALUES ('issuelength', '14'), ('lengthunit', 'days'), ('maxissueqty', '50'),
  ('renewalsallowed', '1'), ('renewalperiod', '7'), ('onshelfholds', '1'), ('reservesallowed', '50');
INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Reader of the library', 12);
INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
  SELECT i, printf('9003%02d', i), 'Fictional ' || i, 'Ana', 1, 1, '2020-01-31', '2099-12-31' FROM n;
UPDATE patrons SET email = 'fictional@example.org' WHERE id = 1;
UPDATE patrons SET expires = date('now', '+10 days') WHERE id > 60;

INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id, call_number)
  SELECT id, id, printf('%06d', id), 1, 1, 1, '869.3 F' || id FROM instances;
INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site, auto_renew)
  SELECT i, i, 1, 1, '2026-11-01T10:00:00-03:00[America/Sao_Paulo]', '2026-11-15T23:59:00-03:00[America/Sao_Paulo]', 0, 0
  FROM n WHERE i <= 60;
INSERT INTO holds (id, patron_id, instance_id, pickup_id, priority, placed_on, created_at)
  SELECT i, 2, 60 + i, 1, 1, '2026-12-01', '2026-12-01T10:00:00-03:00[America/Sao_Paulo]' FROM n WHERE i <= 60;
INSERT INTO holds (id, patron_id, instance_id, pickup_id, priority, placed_on, created_at)
  VALUES (61, 3, 1, 1, 1, '2026-12-01', '2026-12-01T10:00:00-03:00[America/Sao_Paulo]');
INSERT INTO account_lines (id, patron_id, debit_type, status, amount, outstanding, created_at, updated_at)
  SELECT i, 1, 'OVERDUE', 'RETURNED', 600, 600, '2026-11-01T10:00:00-03:00[America/Sao_Paulo]',
    '2026-11-01T10:00:00-03:00[America/Sao_Paulo]' FROM n WHERE i <= 60;
-- One charge paid already, which may be given back.
UPDATE account_lines SET outstanding = 0 WHERE id = 60;
INSERT INTO account_lines (id, patron_id, credit_type, amount, outstanding, created_at, updated_at)
  VALUES (61, 1, 'PAYMENT', -600, 0, '2026-11-02T10:00:00-03:00[America/Sao_Paulo]', '2026-11-02T10:00:00-03:00[America/Sao_Paulo]');
INSERT INTO account_offsets (credit_id, debit_id, kind, amount, created_at)
  VALUES (61, 60, 'APPLY', -600, '2026-11-02T10:00:00-03:00[America/Sao_Paulo]');
INSERT INTO return_claims (id, patron_id, loan_id, item_id, made_at, note, charged)
  VALUES (1, 1, 1, 1, '2026-12-01T10:00:00-03:00[America/Sao_Paulo]', 'Says it was returned', 0);
INSERT INTO shipments (id, from_branch, to_branch, sent_at) VALUES (1, 1, 2, '2026-12-20T10:00:00-03:00[America/Sao_Paulo]');
INSERT INTO transfers (id, item_id, from_branch, to_branch, reason, sent_at)
  VALUES (1, 130, 1, 2, 'manual', '2026-12-20T10:00:00-03:00[America/Sao_Paulo]');
INSERT INTO shipment_items (shipment_id, item_id, transfer_id) VALUES (1, 130, 1);

-- Circulation modules: cash, courses, interlibrary loan, offline desks.
INSERT INTO cash_registers (id, branch_id, name, is_default) VALUES (1, 1, 'Front desk', 1);
INSERT INTO cash_sessions (id, register_id, float, opened_by, opened_at)
  VALUES (1, 1, 5000, 1, '2026-12-20T08:00:00-03:00[America/Sao_Paulo]');
INSERT INTO cash_sessions (id, register_id, state, float, opened_by, opened_at, expected, closed_by, closed_at)
  VALUES (900, 1, 'closed', 5000, 1, '2026-12-19T08:00:00-03:00[America/Sao_Paulo]', 5000, 1, '2026-12-19T18:00:00-03:00[America/Sao_Paulo]');
-- An article, and a sale of it to nobody.
INSERT INTO sale_articles (id, name, price) VALUES (1, 'Fictional bag', 1250);
INSERT INTO sales (id, branch_id, sold_at) VALUES (1, 1, '2026-12-20T10:00:00-03:00[America/Sao_Paulo]');
INSERT INTO account_lines (id, sale_id, debit_type, credit_type, amount, outstanding, branch_id, created_at, updated_at)
  VALUES (900, 1, 'SALE', NULL, 1250, 0, 1, '2026-12-20T10:00:00-03:00[America/Sao_Paulo]', '2026-12-20T10:00:00-03:00[America/Sao_Paulo]'),
         (901, 1, NULL, 'PURCHASE', -1250, 0, 1, '2026-12-20T10:00:00-03:00[America/Sao_Paulo]', '2026-12-20T10:00:00-03:00[America/Sao_Paulo]');
INSERT INTO sale_lines (line_id, article_id, name, quantity, unit) VALUES (900, 1, 'Fictional bag', 1, 1250);
-- A rotation between the two branches, with an Item that is due to leave.
INSERT INTO rotations (id, name, starts_again, changes_home, is_on) VALUES (1, 'Fictional rotation', 1, 0, 1);
INSERT INTO rotation_stages (id, rotation_id, position, branch_id, days) VALUES (1, 1, 1, 1, 10), (2, 1, 2, 2, 20);
INSERT INTO rotation_items (item_id, stage_id, since) VALUES (129, 1, '2026-11-01');
INSERT INTO courses (id, department, number, name) SELECT i, 'Letters', 'L' || i, 'Fictional course ' || i FROM n WHERE i <= 60;
INSERT INTO course_offerings (id, course_id, first_day, last_day, term) SELECT i, i, '2026-08-01', '2099-12-20', 'Second term' FROM n WHERE i <= 60;
INSERT INTO course_entries (id, offering_id, position, instance_id, title, had_record) VALUES (1, 1, 1, 1, 'Fictional reading', 1);
INSERT INTO partner_libraries (id, name, email, lends_books, sends_copies)
  SELECT i, 'Partner library ' || i, 'partner@example.org', 1, 1 FROM n WHERE i <= 60;
INSERT INTO partner_systems (partner_id, address, our_list, our_symbol, their_list, their_symbol, account, code_file)
  VALUES (1, 'https://ill.example.org/iso18626', 'ISIL', 'XX-REQ', 'ISIL', 'XX-SUP', 'fictional', 'none');
INSERT INTO interlibrary_requests (id, direction, kind, state, patron_id, partner_id, branch_id, title, searched, asked_on)
  SELECT i, 'ours', 'loan', 'approved', 1, 1, 1, 'Fictional work ' || i, 'fictional work ' || i, '2026-12-10' FROM n WHERE i <= 60;
-- Copies of articles asked of the shelves of the library.
INSERT INTO circulation_rules (kind, value) VALUES ('article_requests', 'yes');
INSERT INTO interlibrary_requests (id, direction, kind, state, patron_id, branch_id, title, container, searched, asked_on, shelf)
  SELECT 100 + i, 'ours', 'copy', 'asked', 1, 1, 'Fictional article ' || i, 'Fictional journal', 'fictional article ' || i || ' fictional journal', '2026-12-10', 1 FROM n WHERE i <= 60;
INSERT INTO article_copies (request_id, instance_id, title, format) SELECT 100 + i, 1, 'Fictional journal', 'paper' FROM n WHERE i <= 60;
-- Books taken to patrons at home, and who takes them.
INSERT INTO home_delivery_profiles (patron_id, weekday, weeks, materials, subjects, authors, note, agreed_on, until)
  SELECT i, 5, 2, 'Large print', 'Fictional gardens', '', 'Fictional gate', date('now'), date('now', '+300 days') FROM n WHERE i <= 60;
INSERT INTO home_delivery_helpers (patron_id, chooses, delivers) SELECT i, 1, 1 FROM n WHERE i BETWEEN 61 AND 120;
INSERT INTO home_delivery_visits (id, patron_id, day, part) SELECT i, i, date('now', '+2 days'), 'morning' FROM n WHERE i <= 60;
INSERT INTO home_delivery_visit_helpers (visit_id, task, patron_id) VALUES (1, 'choose', 61), (1, 'deliver', 62);
INSERT INTO online_agreements (id, name, description, state, closed_because, intent, is_perpetual, note)
  SELECT i, 'Fictional agreement ' || i, '', 'active', '', 'review', 0, '' FROM n WHERE i <= 60;
INSERT INTO online_agreement_periods (agreement_id, position, start_day, end_day, notice_day, note)
  SELECT i, 1, '2020-01-01', '2020-12-31', '2020-10-01', '' FROM n WHERE i <= 60;
INSERT INTO online_platforms (id, name, public_name, address, needs_proxy, note, in_use)
  SELECT i, 'Fictional platform ' || i, '', 'https://platform.example.org', 0, '', 1 FROM n WHERE i <= 60;
INSERT INTO online_packages (id, name, platform_id, content, choice, note, in_use)
  SELECT i, 'Fictional package ' || i, i, 'journals', 'whole', '', 1 FROM n WHERE i <= 60;
INSERT INTO online_titles (id, package_id, key, place, folded, print_number, online_number, listed)
  SELECT i, 1, 't:' || i, 0, 'fictional title ' || i, '', '', '{"title":"Fictional title ' || i || '","print_number":"","online_number":"","first":{"day":{"Year":1998},"volume":"","number":""},"last":{"day":null,"volume":"","number":""},"address":"https://platform.example.org","author":"","vendor_id":"","embargo":[],"depth":"FullText","notes":"","publisher":"","is_book":false,"edition":"","is_free":false}' FROM n WHERE i <= 60;
INSERT INTO online_title_lists (id, package_id, file, state, total, new, changed, same, gone, problems, problem_count, sent_on)
  VALUES (1, 1, 'fictional.txt', 'waiting', 60, 0, 0, 0, 60, '[]', 0, '2026-12-10');
INSERT INTO online_usage_loads (id, platform_id, file, report, release, institution, months, state, titles, problems, problem_count, sent_on)
  VALUES (1, 1, 'january.csv', 'TR_J1', '5.1', 'Fictional library', '["2025-01"]', 'used', 60, '[]', 0, '2026-12-10'),
         (2, 1, 'february.csv', 'TR_J1', '5.1', 'Fictional library', '["2025-02"]', 'waiting', 60, '[]', 0, '2026-12-11');
INSERT INTO online_usage_months (platform_id, report, month, load_id) VALUES (1, 'TR_J1', '2025-01', 1);
INSERT INTO online_usage_titles (id, platform_id, key, folded, title, print_issn, online_issn, isbn, vendor_id)
  SELECT i, 1, 't:' || i, 'fictional title ' || i, 'Fictional title ' || i, '', '', '', '' FROM n WHERE i <= 60;
INSERT INTO online_usage (load_id, month, metric, title_id, uses)
  SELECT 1, '2025-01', 'unique_item_requests', i, i FROM n WHERE i <= 60;
INSERT INTO online_usage (load_id, month, metric, title_id, uses)
  SELECT 2, '2025-02', 'unique_item_requests', i, i FROM n WHERE i <= 60;
INSERT INTO interlibrary_batches (id, name, branch_id) VALUES (1, 'Fictional batch of requests', 1);
UPDATE interlibrary_requests SET batch_id = 1 WHERE id BETWEEN 10 AND 12;
INSERT INTO interlibrary_asks (request_id, position, partner_id, asked_on, answered_on, accepted, reason, system_number)
  VALUES (1, 1, 1, '2026-12-11', '2026-12-12', 0, 'Fictional reason', '1-fictional');
INSERT INTO interlibrary_messages (request_id, position, partner_id, arrived_on, sent, news, why, note, label)
  VALUES (1, 1, 1, '2026-12-12', '2026-12-12 10:00:00', 'cannot', 'on_loan', 'Fictional note', '');
INSERT INTO offline_files (id, branch_id, sent_by, sent_at, digest, lines_read, lines_new, unread)
  VALUES (1, 1, 1, '2026-12-20T10:00:00-03:00[America/Sao_Paulo]', 'fictional', 1, 1, 0);
INSERT INTO offline_lines (id, file_id, identity, branch_id, made_at, act, card, barcode, is_repeat, state, waits)
  VALUES (1, 1, 'fictional', 1, '2026-12-20T09:00:00-03:00[America/Sao_Paulo]', 'checkout', '900399', '000140', 0, 'waiting', '');

-- Acquisitions.
INSERT INTO vendors (id, name, active, notes) SELECT i, 'Fictional Books ' || i, 1, '' FROM n WHERE i <= 60;
-- A connection with a vendor by EDIFACT, with messages that wait, and one with none yet.
INSERT INTO edi_connections (id, description, vendor_id, code, given_by, quotes, responses, invoices, is_on)
  VALUES (1, 'Fictional connection', 1, 'LIV', '91', 0, 1, 0, 1), (2, 'Fictional connection with no message', 2, 'LIV2', '91', 1, 1, 1, 1);
INSERT INTO edi_files (id, name, bytes, received_at) VALUES (1, 'response.edi', CAST('UNB+UNOC:3+LIV:91+BIB:92+270105:1849+R1''UNH+M1+ORDRSP:D:96A:UN:EAN005''BGM+231+DOC1+4''LIN+1+5''IMD+L+050+:::A fictional title''QTY+21:1''UNS+S''CNT+2:1''UNT+8+M1''UNZ+1+R1''' AS BLOB), '2026-12-20T10:00:00-03:00[America/Sao_Paulo]');
INSERT INTO edi_messages (id, connection_id, file_id, interchange_at, message_at, sender, interchange, reference, kind, number, lines, warnings, is_test)
  SELECT i, 1, 1, 0, 0, 'LIV', 'R' || i, 'M1', 'response', 'DOC' || i, 1, 0, 0 FROM n WHERE i <= 60;
INSERT INTO vendor_contracts (id, vendor_id, name, start_day, end_day) VALUES (1, 1, 'Yearly', date('now', '-100 days'), date('now', '+200 days'));
INSERT INTO budgets (id, description, first_day, last_day, active, locked) VALUES
  (1, 'Fictional budget', date('now', '-100 days'), date('now', '+200 days'), 1, 0),
  (2, 'Next budget', date('now', '+201 days'), date('now', '+500 days'), 1, 0);
INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
  SELECT i, 1, 'F' || i, 'f' || i, 'Fictional fund ' || i, 100000, 'anyone' FROM n WHERE i <= 60;
INSERT INTO baskets (id, vendor_id, name, creator_id, created_on, closed_on, items_made)
  SELECT i, 1, 'Fictional basket ' || i, 1, '2026-01-05', CASE WHEN i = 2 THEN '2026-01-06' END, 'receiving' FROM n WHERE i <= 60;
INSERT INTO basket_groups (id, vendor_id, name) VALUES (1, 1, 'Fictional group');
INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, rate, list_includes_tax, list_price, discount, tax_rate,
    retail, replacement, estimated, unit, retail_tax_included, retail_tax_excluded, estimated_tax_included,
    estimated_tax_excluded, unit_tax_included, unit_tax_excluded, tax_value, status, creator_id, created_on)
  SELECT i, CASE WHEN i % 2 THEN 1 ELSE 2 END, i, 1, 1, 100000000, 1, 1000, 0, 0, 1000, 1000, 1000, 0, 1000, 1000, 1000, 1000, 0, 0, 0,
    CASE WHEN i % 2 THEN 'new' ELSE 'ordered' END, 1, '2026-01-05' FROM n WHERE i <= 120;
INSERT INTO invoices (id, vendor_id, number, number_key) SELECT i, 1, 'INV ' || i, 'inv ' || i FROM n WHERE i <= 60;
INSERT INTO order_sheet_models (id, name, format, columns) VALUES (1, 'Fictional sheet', 'xlsx', '[]');
INSERT INTO purchase_fields (id, place, name, kind, repeatable, searchable) VALUES
  (1, 'basket', 'Process number', 'text', 0, 1), (2, 'invoice', 'Commitment', 'text', 0, 1);
INSERT INTO donors (id, kind, name, created_on) SELECT i, 'person', 'Fictional donor ' || i, '2026-01-05' FROM n WHERE i <= 60;
INSERT INTO gift_entries (id, kind, donor_id, branch_id, received_on) SELECT i, 'gift', 1, 1, '2026-01-05' FROM n WHERE i <= 60;
INSERT INTO gift_titles (id, entry_id, title, copies) VALUES (1, 1, 'Fictional gift', 1);
INSERT INTO suggestions (id, patron_id, title, branch_id, suggested_on) SELECT i, 1, 'Fictional suggestion ' || i, 1, '2026-12-01' FROM n WHERE i <= 60;

-- Serials.
INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id, value_x, value_y, value_z, inner_x, inner_y,
    inner_z, first_issue, start_date, length_unit, length)
  SELECT i, i, 1, 7, 1, 11, 0, 0, 0, 0, 0, date('now', '-100 days'), date('now', '-100 days'), 'issues', 480 FROM n WHERE i <= 60;
INSERT INTO subscription_vendors (subscription_id, vendor_id) SELECT id, 1 FROM subscriptions;
INSERT INTO serial_issues (id, subscription_id, status, planned, published, value_x, value_y, value_z)
  SELECT i, 1, CASE WHEN i = 60 THEN 'expected' ELSE 'arrived' END, date('now', '-20 days'), date('now', '-20 days'), i, 0, 0 FROM n WHERE i <= 60;
INSERT INTO routing_lists (subscription_id, note) VALUES (1, 'Fictional list');

-- Batches: 1 is the import of the records; one of each other kind.
INSERT INTO operation_batches (id, domain, change, author_id, started_at, finished_at, asked, changed) VALUES
  (901, 'records', '{"shown_to_public":true}', 1, 1766000000, 1766000001, 1, 1),
  (902, 'patrons', '{"expires":"2099-12-31"}', 1, 1766000000, 1766000001, 1, 1),
  (903, 'subscriptions', '"renew"', 1, 1766000000, 1766000001, 1, 1),
  (904, 'items', '{}', 1, 1766000000, 1766000001, 1, 1);
-- The batches the walk makes are far from the copies of these in the long library.
UPDATE sqlite_sequence SET seq = 5000 WHERE name = 'operation_batches';
INSERT INTO record_batches (batch_id, entity_kind) VALUES (901, 3);
INSERT INTO record_batch_rows (batch_id, entity_id, state) VALUES (901, 1, 1);
INSERT INTO patron_batch_rows (batch_id, patron_id, before, after, state) VALUES (902, 1, '"2099-01-31"', '"2099-12-31"', 1);
INSERT INTO call_batches (batch_id, rules) VALUES (904, '{}');
INSERT INTO call_batch_rows (batch_id, item_id, state, after) VALUES (904, 1, 1, '869.3 F1');
INSERT INTO printer_adjustments (id, name, unit, offset_across, offset_down, creep_across, creep_down)
  VALUES (1, 'Fictional printer', 'mm', 0, 0, 0, 0);
INSERT INTO print_images (id, name, media_type, bytes, sha256, width, height)
  VALUES (1, 'Fictional image', 'image/png', x'89504E47', printf('%064d', 1), 1, 1);
INSERT INTO label_batches (id, description, created_at, changed_at)
  SELECT i, 'Fictional labels ' || i, '2026-12-20T10:00:00-03:00[America/Sao_Paulo]', '2026-12-20T10:00:00-03:00[America/Sao_Paulo]' FROM n WHERE i <= 60;
INSERT INTO label_batch_entries (batch_id, position, item_id) SELECT 1, i, i FROM n WHERE i <= 60;
INSERT INTO card_batches (id, description, created_at, changed_at)
  SELECT i, 'Fictional cards ' || i, '2026-12-20T10:00:00-03:00[America/Sao_Paulo]', '2026-12-20T10:00:00-03:00[America/Sao_Paulo]' FROM n WHERE i <= 60;
INSERT INTO card_batch_entries (batch_id, position, patron_id) SELECT 1, i, i FROM n WHERE i <= 60;

-- Portal and lists.
INSERT INTO contents (id, kind, title, body, audience, published_on, author_id, updated_at)
  SELECT i, 'news', 'Fictional news ' || i, 'Fictional text.', 'both', '2026-12-01', 1, 1766000000 FROM n WHERE i <= 60;
INSERT INTO contents (id, kind, title, body, audience, author_id, updated_at, slug, state, on_home, in_footer)
  VALUES (61, 'page', 'Fictional page', 'Fictional text.', 'staff', 1, 1766000000, 'fictional-page', 'published', 1, 0);
INSERT INTO content_translations (content_id, language, title, format, body, author_id, updated_at)
  VALUES (1, 'pt-BR', 'Fictional news in another language', 'markdown', 'Fictional text.', 1, 1766000000);
-- The staff see the reading history of who keeps one.
INSERT OR IGNORE INTO staff_settings (id) VALUES (1);
UPDATE staff_settings SET staff_see_history = 1;
UPDATE patrons SET reading_history = 1 WHERE id = 1;
-- With no letter in its title no cover can be looked for, so the page that would look opens.
UPDATE instances SET title = '?!' WHERE id = 148;
-- Deleted before the bin kept everything: only what the record was as MARCXML.
INSERT INTO deleted_instances (id, work_id, title, marcxml, deleted_at)
  VALUES (9001, 9001, 'Fictional record deleted long ago', '<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nam a2200000 a 4500</leader><controlfield tag="001">9001</controlfield><datafield tag="245" ind1="0" ind2="0"><subfield code="a">Fictional record deleted long ago</subfield></datafield></record>', '2026-11-01 10:00:00');
-- Two headings of one person, for one to be merged into the other.
INSERT INTO agents (id, kind, heading) SELECT 9000 + i, kind, 'Merged, Fictional ' || i FROM n, agents WHERE i <= 2 AND agents.id = 1;
INSERT INTO record_lists (id, name, sort, published, created_at, changed_at)
  SELECT i, 'Fictional list ' || i, 'title', 1, 1766000000, 1766000000 FROM n WHERE i <= 60;
INSERT INTO record_reports (id, instance_id, note, patron_id, reported_at) SELECT i, i, 'Fictional report', 1, 1766000000 FROM n WHERE i <= 60;
INSERT INTO page_problems (id, page, note, reported_at) SELECT i, '/', 'Fictional problem', 1766000000 FROM n WHERE i <= 60;
INSERT INTO missed_searches (day, term, searches) SELECT date('now', '-2 days'), 'fictional term ' || i, 3 FROM n;

INSERT INTO board_notes (id, kind, audience, text, author_id, day) VALUES (1, 'staff', 'staff', 'Fictional note', 1, '2026-12-20');

-- Reports.
INSERT INTO report_definitions (id, owner, revision, name) VALUES (1, 1, 1, 'Fictional report'), (3, 4, 1, 'Fictional report of another account'),
  (4, 1, 1, 'Fictional report in SQL');
INSERT INTO report_definitions (id, owner, revision, name) VALUES (2, NULL, 1, 'Report of the institution');
INSERT INTO report_revisions (report_id, revision, mode, body, saved_by) VALUES
  (1, 1, 'blocks', '{"version":2,"entity":"instance","show":{"rows":{"columns":[{"field":"title"}]}}}', 1),
  (2, 1, 'blocks', '{"version":2,"entity":"instance","show":{"rows":{"columns":[{"field":"title"}]}}}', 1),
  (3, 1, 'blocks', '{"version":2,"entity":"instance","show":{"rows":{"columns":[{"field":"title"}]}}}', 4);
INSERT INTO report_revisions (report_id, revision, mode, body, saved_by) VALUES (4, 1, 'sql', 'SELECT title FROM instances', 1);
INSERT INTO report_shares (report_id, revision, recipient) VALUES (3, 1, 1);
-- Reports of the desk read the branches given to the account.
INSERT INTO report_branch_grants (staff_id, branch_id) SELECT id, 1 FROM staff_accounts WHERE login NOT IN ('terminal', 'newcomer');
INSERT INTO report_destinations (id, name, email) VALUES (1, 'Fictional office', 'office@example.org');

-- Administration.
INSERT INTO staff_profiles (id, name) VALUES (1, 'Fictional profile');
INSERT INTO sip_terminals (id, name, staff_id, branch_id, terminator, encoding, keeps_excess, active)
  VALUES (1, 'Fictional terminal', 2, 1, 'cr', 'utf-8', 0, 1);
INSERT INTO sip_sort_rules (id, position, branch_id, bin) VALUES (1, 1, 1, 'A');
INSERT INTO self_service_stations (id, name, branch_id, lends, takes_back, card_alone, shows_loans, shows_holds, renews_owing, idle_seconds, active)
  VALUES (1, 'Fictional station', 1, 1, 0, 0, 0, 0, 1, 60, 1);
-- The login of a fictional institution, not tested yet.
INSERT INTO sign_in_providers (id, name, issuer, client_id, domains, own_network) VALUES (1, 'Fictional university', 'https://login.example.edu', 'library', '', 0);
UPDATE sign_in_providers SET secret_file = 'fictional', tested_at = '2026-01-02T12:00:00Z' WHERE id = 1;
INSERT INTO staff_sign_in_providers (provider_id) VALUES (1);
INSERT INTO source_servers (id, position, name, records, state, timeout_seconds, kind, url, version, record_schema)
  VALUES (1, 1, 'Fictional server', 'bibliographic', 'in_use', 10, 'sru', 'https://example.org/sru', '1.2', 'marcxml');
INSERT INTO oai_sets (id, spec, name, search) VALUES (1, 'fictional', 'Fictional set', 'fictional');
INSERT INTO form_templates (id, position, name) VALUES (1, 1, 'Fictional template');
INSERT INTO form_template_uses (template_id, kind, code) VALUES (1, 2, 'txt');
INSERT INTO form_template_sections (template_id, position, name) VALUES (1, 1, 'Fictional section');
INSERT INTO form_template_fields (template_id, section, position, entity, property, demand)
  VALUES (1, 1, 1, 2, 'title', 'required'), (1, 1, 2, 3, 'title', 'required'), (1, 1, 3, 2, 'subject', 'optional');
INSERT INTO value_lists (id, name) VALUES (1, 'Fictional publishers');
INSERT INTO value_list_values (list_id, position, value) VALUES (1, 1, 'Fictional publisher');
INSERT INTO harvest_sources (id, name, address, format, own_network, paused) VALUES (1, 'Fictional repository', 'https://repository.invalid/oai', 'marcxml', 0, 0);
INSERT INTO harvest_runs (source_id, operator, asked_at, again, state, ended_at, counts, refused)
  VALUES (1, 1, '2030-01-02T10:00:00Z', 0, 'done', '2030-01-02T10:01:00Z', '{"pages":1,"brought":2,"unchanged":0,"deleted":0,"refused":1,"repeated":0}', '[["oai:fictional:3","no_title"]]');
DROP TABLE n;

-- The first patron keeps the list of what was read.
UPDATE patrons SET reading_history = 1 WHERE id = 1;

-- What the forms of the desk ask for: an Item set aside for its hold, a loan of a patron who
-- owes nothing, two holds in one queue, an Item a course that ended left out of its place,
-- two taken elsewhere, a cover to read, a category with guarantors, and the discharge turned on.
INSERT INTO holds (id, patron_id, instance_id, item_id, pickup_id, priority, placed_on, created_at, found, waiting_since)
  VALUES (301, 7, 141, 141, 1, 0, '2026-12-01', '2026-12-01T10:00:00-03:00[America/Sao_Paulo]', 'W', '2026-12-20');
INSERT INTO holds (id, patron_id, instance_id, pickup_id, priority, placed_on, created_at)
  VALUES (302, 8, 1, 1, 2, '2026-12-02', '2026-12-02T10:00:00-03:00[America/Sao_Paulo]');
INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site, auto_renew)
  VALUES (301, 142, 9, 1, '2026-12-20T10:00:00-03:00[America/Sao_Paulo]', '2099-01-15T23:59:00-03:00[America/Sao_Paulo]', 0, 0);
INSERT INTO course_offerings (id, course_id, first_day, last_day, term) VALUES (301, 2, '2026-01-01', '2026-06-30', 'Ended term');
INSERT INTO course_item_rules (item_id, offering_id, sublocation_id) VALUES (131, 301, 1);
INSERT INTO item_temporary_places (item_id, sublocation_id, reason, first_day, last_day)
  VALUES (134, 1, 'Fictional exhibition', '2026-10-01', '2026-10-31'), (135, 1, 'Fictional repair', '2026-10-01', NULL);
INSERT INTO instance_identifiers (instance_id, position, kind, value) VALUES (1, 50, 2, '2049-3630');
-- Of its own scope, so the page of the rules sent empty leaves it.
INSERT INTO circulation_rules (branch_id, category_id, policy_id, kind, value) VALUES (1, 1, 1, 'renewalsallowed', '9');
UPDATE patron_categories SET guarantee = 1 WHERE id = 1;
UPDATE circulation_settings SET use_discharge = 1;

-- AI with every function tried, by a provider whose address `screen-conformance.mjs` gives.
INSERT INTO ai_center (id, enabled, provider, protocol, endpoint, conversation_model, conversation_proven, conversation_on,
    photos_model, photos_proven, photos_on, suggestions_model, suggestions_on, own_keys)
  VALUES (1, 1, 'Fictional provider', 'chat-completions', 'https://provider.invalid', 'fictional-writer', 1, 1, 'fictional-reader', 1, 1, 'fictional-writer', 1, 1)
  ON CONFLICT (id) DO UPDATE SET enabled = 1, provider = excluded.provider, protocol = excluded.protocol, endpoint = excluded.endpoint,
    conversation_model = excluded.conversation_model, conversation_proven = 1, conversation_on = 1, photos_model = excluded.photos_model,
    photos_proven = 1, photos_on = 1, suggestions_model = excluded.suggestions_model, suggestions_on = 1, own_keys = 1;

-- A work an author sent, which waits for what the library decides.
INSERT INTO submissions (id, patron_id, state, work, changed_at, sent_on, declaration, declared_at)
  VALUES (1, 2, 'waiting', '{"kind":"Thesis","title":"Fictional thesis of the coast","authors":["Fictional, Ana"],"advisors":[],"summary":"A fictional summary.","keywords":["coast"],"language":"por","year":2026,"licence":"CC BY 4.0","embargo":null}',
    1796000000, '2026-12-01', 'I am the author of this fictional work.', 1796000000);
