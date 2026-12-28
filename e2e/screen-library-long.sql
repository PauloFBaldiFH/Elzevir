-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the long library of `screen-conformance.mjs` has besides `screen-library.sql`: one row of
-- each list that is empty there. The script then copies the rows of every table, so that each
-- list is longer than a page and question 5 can be measured. Every person here is invented.

-- Circulation.
INSERT INTO holds (id, patron_id, instance_id, item_id, pickup_id, priority, placed_on, created_at, found, waiting_since, expires_on)
  VALUES (900, 4, 125, 125, 1, 0, '2026-12-01', '2026-12-01T10:00:00-03:00[America/Sao_Paulo]', 'W', date('now', '-1 days'), date('now', '+6 days'));
INSERT INTO holds (id, patron_id, instance_id, pickup_id, priority, placed_on, created_at)
  SELECT 1000 + id, 5, id, 1, 1, date('now'), '2026-12-01T10:00:00-03:00[America/Sao_Paulo]' FROM instances WHERE id BETWEEN 121 AND 124;
INSERT INTO items_not_found (item_id, noted_at) SELECT id, '2026-12-20T10:00:00-03:00[America/Sao_Paulo]' FROM items WHERE id > 70 LIMIT 50;
INSERT INTO loan_notes (loan_id, item_id, branch_id, note, noted_at) VALUES (2, 2, 1, 'Fictional note', 1766000000);
INSERT INTO notices (id, patron_id, kind, branch_id, transport, to_address, status, day, created_at)
  VALUES (1, 1, 'CHECKOUT', 1, 'email', 'fictional@example.org', 'failed', date('now'), '2026-12-20T10:00:00-03:00[America/Sao_Paulo]'),
    (2, 1, 'CHECKOUT', 1, 'print', NULL, 'pending', date('now'), '2026-12-20T10:00:00-03:00[America/Sao_Paulo]');
INSERT INTO cash_sessions (id, register_id, state, float, expected, opened_at, closed_at)
  VALUES (2, 1, 'closed', 5000, 5000, '2026-12-19T08:00:00-03:00[America/Sao_Paulo]', '2026-12-19T18:00:00-03:00[America/Sao_Paulo]');
INSERT INTO hold_cancellation_reasons (id, name) VALUES (1, 'Fictional reason');
INSERT INTO payment_methods (id, name) VALUES (1, 'Fictional method');
INSERT INTO restriction_types (id, name) VALUES (1, 'Fictional restriction');
INSERT INTO desk_exception_reasons (id, name) VALUES (1, 'Fictional reason');
INSERT INTO branch_groups (id, name) VALUES (1, 'Fictional group');
WITH RECURSIVE count (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM count WHERE i < 60)
  INSERT INTO item_status_names (kind, number, label) SELECT 'lost', i, 'Fictional state ' || i FROM count;

-- Patrons.
INSERT INTO patron_detail_requests (patron_id, changes, asked_at) VALUES (1, '{}', 1766000000);
INSERT INTO patron_discharges (id, patron_id, kind, requested_at) VALUES (1, 1, 'on_date', '2026-12-20T10:00:00-03:00[America/Sao_Paulo]');
INSERT INTO patron_fields (id, name, kind, repeatable, is_unique, required, opac_shown, searchable) VALUES (1, 'Fictional field', 1, 0, 0, 0, 0, 0);

-- Acquisitions.
INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active');
INSERT INTO currencies SELECT value, '¤', 1, 0, 200000, 'offered' FROM json_each('["AED", "ARS", "AUD", "BGN", "BHD", "BOB", "CAD", "CHF", "CLP", "CNY", "COP", "CRC", "CUP", "CZK", "DKK", "DOP", "EGP", "EUR", "GBP", "GTQ", "HKD", "HNL", "HUF", "IDR", "ILS", "INR", "ISK", "JPY", "KES", "KRW", "KWD", "MAD", "MXN", "MYR", "MZN", "NIO", "NOK", "NZD", "PAB", "PEN", "PHP", "PLN", "PYG", "QAR", "RON", "RUB", "SAR", "SEK", "SGD", "THB", "TRY", "TWD", "UAH", "USD", "UYU", "VND", "ZAR"]');
INSERT INTO order_cancel_reasons (id, name) VALUES (1, 'Fictional reason');
INSERT INTO adjustment_reasons (id, name, name_key) VALUES (1, 'Fictional reason', 'fictional reason');
INSERT INTO suggestion_reasons (id, list, name) VALUES (1, 'reader', 'Fictional reason'), (2, 'staff', 'Fictional reason');

-- Catalog and authorities.
INSERT INTO instances_to_catalog (instance_id, origin, since) SELECT id, iif(id % 2, 'order', 'desk'), '2026-12-20' FROM instances;
INSERT INTO change_templates (id, name, change, saved_at) VALUES (1, 'Fictional template', '{"shown_to_public":true}', 1766000000);
INSERT INTO agents (id, kind, heading) SELECT 5000 + i, 1, 'Unused, Fictional ' || i
  FROM (WITH RECURSIVE count (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM count WHERE i < 60) SELECT i FROM count);

-- Serials.
UPDATE subscriptions SET start_date = date('now', '-200 days'), length_unit = 'months', length = 6, end_date = date('now', '-5 days') WHERE id > 1;
INSERT INTO serial_issues (id, subscription_id, status, planned, published, value_x, value_y, value_z)
  SELECT 1000 + id, id, 'late', date('now', '-40 days'), date('now', '-40 days'), 1, 0, 0 FROM subscriptions WHERE id > 1;

-- Reports.
INSERT INTO report_groups (id, name) VALUES (1, 'Fictional group');
INSERT INTO report_keys (id, staff_id, name, key_hash, made_on, until) VALUES (1, 1, 'Fictional key', printf('%064d', 1), '2026-12-20', '2099-12-31');
INSERT INTO report_results (id, report_id, revision, ran_on, ran_at, ran_by, lines, personal, anyone, content)
  VALUES (900, 1, 1, '2026-12-20', '2026-12-20T10:00:00-03:00[America/Sao_Paulo]', 1, 1, 'none', 1, '{}');
INSERT INTO report_deliveries (id, result_id, staff_id, state, since) VALUES (1, 900, 1, 'failed', '2026-12-20T10:00:00-03:00[America/Sao_Paulo]');

-- What grows with something that is one already.
INSERT INTO holds (id, patron_id, instance_id, pickup_id, priority, placed_on, created_at)
  SELECT 1200 + id, id, 1, 1, id, '2026-12-02', '2026-12-02T10:00:00-03:00[America/Sao_Paulo]' FROM patrons WHERE id > 60;
INSERT INTO gift_titles (entry_id, title, copies) SELECT id, 'Fictional gift ' || id, 1 FROM gift_entries;
UPDATE order_lines SET fund_id = 1 + id % 60;
UPDATE funds SET allocated = 100;
INSERT INTO course_offerings (id, course_id, first_day, last_day, term)
  SELECT 1000 + id, 1, '2026-08-01', '2099-12-20', 'Term ' || id FROM courses;
INSERT INTO task_runs (task, day, started_at, ended_at, outcome) SELECT task, day, started_at, ended_at, outcome FROM task_runs, courses
  WHERE task_runs.outcome = 'done';
INSERT INTO report_branch_grants (staff_id, branch_id) SELECT staff_accounts.id, branches.id FROM staff_accounts, branches;
INSERT INTO interlibrary_batches (name, branch_id) SELECT 'Fictional batch ' || id, 1 FROM courses;
INSERT INTO patron_payment_methods (name) SELECT 'Fictional method ' || id FROM courses;
INSERT INTO spine_labels (item_id, on_book, state, batch_id, since) SELECT id, '800', 0, 904, 1766000000 FROM items WHERE id <= 60;
UPDATE patrons SET date_of_birth = '1980-01-01';
UPDATE patron_categories SET age_to = 5;
INSERT INTO agents (kind, heading) SELECT kind, upper(heading) || '.' FROM agents WHERE heading LIKE 'Unused%';
INSERT INTO report_definitions (id, owner, revision, name) SELECT 1000 + id, 1, 1, 'Report ' || id FROM courses;
INSERT INTO report_definitions (id, owner, revision, name) SELECT 2000 + id, NULL, 1, 'Report ' || id FROM courses;
INSERT INTO report_revisions (report_id, revision, mode, body, saved_by)
  SELECT report_definitions.id, 1, mode, body, 1 FROM report_definitions, report_revisions WHERE report_definitions.id > 1000 AND report_id = 1;
INSERT INTO report_revisions (report_id, revision, mode, body, saved_by)
  SELECT 1, id + 1, mode, body, 1 FROM courses, report_revisions WHERE report_id = 1 AND revision = 1;
