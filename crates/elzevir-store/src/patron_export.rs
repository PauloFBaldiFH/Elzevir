// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything kept about one patron, as one JSON document (docs/specs/circulation/lgpd.md,
//! items 8 to 11).

use elzevir_domain::patron::PatronId;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Map, Value, json};

/// The version of the document's shape; it changes when a key changes meaning.
const FORMAT: &str = "elzevir-patron-export/1";

/// The record itself: every column but the password hash and the bookkeeping ones, with the
/// names of the branch and the category.
const PATRON: &str = "SELECT p.*, b.name AS branch_name, c.name AS category_name
     FROM patrons p
     JOIN branches b ON b.id = p.branch_id
     JOIN patron_categories c ON c.id = p.category_id
     WHERE p.id = ?1 AND p.anonymized_at IS NULL";

/// Columns of the record that are not about the patron, or are a secret of theirs.
const LEFT_OUT: &[&str] = &["password_hash", "anonymized_at", "row_version"];

/// Each list of the document, with the query that fills it; `?1` is the patron. Items carry
/// their barcode and title, so the document reads without the catalog.
const LISTS: &[(&str, &str)] = &[
    (
        "loans",
        "SELECT t.*, i.barcode AS item_barcode, n.title AS title FROM loans t
         LEFT JOIN items i ON i.id = t.item_id LEFT JOIN instances n ON n.id = i.instance_id
         WHERE t.patron_id = ?1 ORDER BY t.id",
    ),
    // What the patron wrote about the loans they have (loan-notes.md, item 14).
    (
        "loan_notes",
        "SELECT o.loan_id, o.note, o.noted_at, o.seen, i.barcode AS item_barcode
         FROM loan_notes o JOIN loans l ON l.id = o.loan_id
         LEFT JOIN items i ON i.id = o.item_id
         WHERE l.patron_id = ?1 ORDER BY o.loan_id",
    ),
    (
        "returned_loans",
        // A deleted Item is read from `deleted_items` (item-batches.md, item 27).
        "SELECT t.*, coalesce(i.barcode, di.barcode) AS item_barcode,
                coalesce(n.title, di.title) AS title FROM returned_loans t
         LEFT JOIN items i ON i.id = t.item_id LEFT JOIN instances n ON n.id = i.instance_id
         LEFT JOIN deleted_items di ON di.id = t.item_id
         WHERE t.patron_id = ?1 ORDER BY t.id",
    ),
    (
        "last_borrower_of",
        "SELECT i.barcode AS item_barcode, n.title AS title, t.returned_at
         FROM item_last_borrowers t
         JOIN items i ON i.id = t.item_id JOIN instances n ON n.id = i.instance_id
         WHERE t.patron_id = ?1 ORDER BY t.id",
    ),
    (
        "holds",
        // With when the patron asked to cancel it (holds.md, item 41).
        "SELECT t.*, i.barcode AS item_barcode, n.title AS title,
                r.requested_at AS cancellation_requested_at FROM holds t
         LEFT JOIN items i ON i.id = t.item_id LEFT JOIN instances n ON n.id = t.instance_id
         LEFT JOIN hold_cancellation_requests r ON r.hold_id = t.id
         WHERE t.patron_id = ?1 ORDER BY t.id",
    ),
    (
        "ended_holds",
        // A deleted Instance or Item is read from where its deletion kept it
        // (item-batches.md, items 27 and 32).
        "SELECT t.*, coalesce(i.barcode, di.barcode) AS item_barcode,
                coalesce(n.title, dn.title) AS title FROM ended_holds t
         LEFT JOIN items i ON i.id = t.item_id LEFT JOIN instances n ON n.id = t.instance_id
         LEFT JOIN deleted_items di ON di.id = t.item_id
         LEFT JOIN deleted_instances dn ON dn.id = t.instance_id
         WHERE t.patron_id = ?1 ORDER BY t.id",
    ),
    (
        "bookings",
        "SELECT t.*, i.barcode AS item_barcode, n.title AS title FROM bookings t
         LEFT JOIN items i ON i.id = t.item_id LEFT JOIN instances n ON n.id = t.instance_id
         WHERE t.patron_id = ?1 ORDER BY t.id",
    ),
    (
        "ended_bookings",
        "SELECT t.*, coalesce(i.barcode, di.barcode) AS item_barcode,
                coalesce(n.title, dn.title) AS title FROM ended_bookings t
         LEFT JOIN items i ON i.id = t.item_id LEFT JOIN instances n ON n.id = t.instance_id
         LEFT JOIN deleted_items di ON di.id = t.item_id
         LEFT JOIN deleted_instances dn ON dn.id = t.instance_id
         WHERE t.patron_id = ?1 ORDER BY t.id",
    ),
    (
        "account_lines",
        "SELECT t.*, coalesce(i.barcode, gone.barcode) AS item_barcode FROM account_lines t
         LEFT JOIN items i ON i.id = t.item_id
         LEFT JOIN deleted_items gone ON gone.id = t.item_id
         WHERE t.patron_id = ?1 ORDER BY t.id",
    ),
    (
        "account_offsets",
        "SELECT o.* FROM account_offsets o
         WHERE o.credit_id IN (SELECT id FROM account_lines WHERE patron_id = ?1)
            OR o.debit_id IN (SELECT id FROM account_lines WHERE patron_id = ?1)
         ORDER BY o.id",
    ),
    // The values of the additional fields, by field name (patron-attributes.md, item 15).
    (
        "additional_fields",
        "SELECT f.name AS field, coalesce(o.label, v.text) AS value, f.purpose
         FROM patron_field_values v
         JOIN patron_fields f ON f.id = v.field_id
         LEFT JOIN patron_field_options o ON o.id = v.option_id
         WHERE v.patron_id = ?1 ORDER BY f.name COLLATE NAMES, v.id",
    ),
    // What the patron said they had already returned (return-claims.md, item 1).
    (
        "return_claims",
        "SELECT c.loan_id, i.barcode AS item_barcode, c.made_at, c.note, c.outcome, c.settled_at,
                c.found_at
         FROM return_claims c LEFT JOIN items i ON i.id = c.item_id
         WHERE c.patron_id = ?1 ORDER BY c.id",
    ),
    // What they did at a desk without the server, by the file it sent (offline.md, item 26).
    (
        "offline_lines",
        "SELECT l.made_at, l.act, l.barcode, l.amount, b.name AS branch_name, l.settled_at
         FROM offline_lines l LEFT JOIN branches b ON b.id = l.branch_id
         WHERE l.patron_id = ?1 ORDER BY l.id",
    ),
    // The statements that they owed nothing (discharge.md, item 26).
    (
        "discharges",
        "SELECT d.kind, d.requested_at, d.closed_as, d.closed_at, d.closed_reason, d.issued_at,
                b.name AS branch_name, d.code, d.reversed_at, d.reversal_reason
         FROM patron_discharges d LEFT JOIN branches b ON b.id = d.branch_id
         WHERE d.patron_id = ?1 ORDER BY d.id",
    ),
    // Books at home: what the library keeps of it, the visits, and whether they help
    // (home-delivery.md, item 15). Who helps in a visit is somebody else's data.
    (
        "home_delivery",
        "SELECT weekday, weeks, materials, subjects, authors, note, agreed_on, until
         FROM home_delivery_profiles WHERE patron_id = ?1",
    ),
    (
        "home_delivery_visits",
        "SELECT day, part FROM home_delivery_visits WHERE patron_id = ?1 ORDER BY day, id",
    ),
    (
        "home_delivery_helper",
        "SELECT h.chooses, h.delivers,
                (SELECT count(DISTINCT visit_id) FROM home_delivery_visit_helpers
                 WHERE patron_id = h.patron_id) AS visits
         FROM home_delivery_helpers h WHERE h.patron_id = ?1",
    ),
    (
        "restrictions",
        "SELECT * FROM patron_restrictions WHERE patron_id = ?1 ORDER BY id",
    ),
    (
        "notices",
        "SELECT * FROM notices WHERE patron_id = ?1 ORDER BY id",
    ),
    (
        "notice_items",
        "SELECT t.*, i.barcode AS item_barcode FROM notice_items t
         LEFT JOIN items i ON i.id = t.item_id
         WHERE t.notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)
         ORDER BY t.notice_id, t.item_id",
    ),
    // The reader's purchase suggestions, every field (suggestions.md, item 26).
    (
        "suggestions",
        "SELECT * FROM suggestions WHERE patron_id = ?1 ORDER BY id",
    ),
    // The books and copies asked for them in other libraries
    // (docs/specs/circulation/interlibrary-loan.md, item 28).
    (
        "interlibrary_requests",
        "SELECT r.id, r.kind, r.state, r.title, r.author, r.publisher, r.year, r.edition,
                r.number, r.container, r.volume, r.issue, r.pages, r.needed_by, r.note,
                r.patron_note, r.cancel_asked_on, r.reason, r.asked_on, r.finished_on, b.name AS branch, l.name AS partner,
                (SELECT group_concat(c.said_on || ': ' || c.text, char(10))
                 FROM interlibrary_comments c WHERE c.request_id = r.id) AS comments,
                r.terms_on, k.text AS terms, r.terms_answer,
                (SELECT sum(a.amount) FROM interlibrary_charges c
                 JOIN account_lines a ON a.id = c.line_id
                 WHERE c.request_id = r.id) AS charged
         FROM interlibrary_requests r JOIN branches b ON b.id = r.branch_id
         LEFT JOIN partner_libraries l ON l.id = r.partner_id
         LEFT JOIN interlibrary_terms k ON k.id = r.terms_id
         WHERE r.patron_id = ?1 AND r.shelf = 0 ORDER BY r.id",
    ),
    // The copies of articles of our own shelves (docs/specs/circulation/article-copies.md,
    // item 23).
    (
        "article_copies",
        "SELECT r.id, r.state, a.title AS record, r.title, r.author, r.volume, r.issue,
                r.year AS date, r.pages, a.chapters, a.contents_only, a.format, a.files, r.note,
                r.patron_note, r.reason, r.asked_on, r.finished_on, b.name AS branch,
                i.barcode,
                (SELECT group_concat(c.said_on || ': ' || c.text, char(10))
                 FROM interlibrary_comments c WHERE c.request_id = r.id) AS comments,
                (SELECT sum(l.amount) FROM interlibrary_charges c
                 JOIN account_lines l ON l.id = c.line_id
                 WHERE c.request_id = r.id) AS charged
         FROM interlibrary_requests r JOIN article_copies a ON a.request_id = r.id
         JOIN branches b ON b.id = r.branch_id LEFT JOIN items i ON i.id = a.item_id
         WHERE r.patron_id = ?1 ORDER BY r.id",
    ),
    // The mistakes they reported and signed (docs/specs/opac/record-reports.md, item 17).
    (
        "record_reports",
        "SELECT * FROM record_reports WHERE patron_id = ?1 ORDER BY id",
    ),
    // The problems in the pages they reported and signed (docs/specs/opac/page-problems.md).
    (
        "page_problems",
        "SELECT * FROM page_problems WHERE patron_id = ?1 ORDER BY id",
    ),
    // Whether the person is a donor of the library (docs/specs/acquisitions/gifts.md,
    // item 12).
    (
        "donor",
        "SELECT id, notes, created_on,
                (SELECT group_concat(received_on, ', ') FROM gift_entries
                 WHERE donor_id = donors.id) AS gifts_received_on
         FROM donors WHERE patron_id = ?1",
    ),
    // Messages about and to the patron, by the name of the branch
    // (docs/specs/circulation/patron-messages.md, item 7).
    (
        "messages",
        "SELECT m.audience, m.text, m.written_at, m.ended_at, m.read, b.name AS branch
         FROM patron_messages m LEFT JOIN branches b ON b.id = m.branch_id
         WHERE m.patron_id = ?1 ORDER BY m.id",
    ),
    // The batches that changed the patron (docs/specs/circulation/patron-batches.md, item 2).
    (
        "batches",
        "SELECT r.batch_id, b.change, b.started_at, r.before, r.after, r.state
         FROM patron_batch_rows r JOIN operation_batches b ON b.id = r.batch_id
         WHERE r.patron_id = ?1 ORDER BY r.batch_id",
    ),
    // The kept results of reports that show them, by report, day and fields (reports.md, "Kept
    // results").
    ("report_results", crate::reports::library::kept::EXPORTED),
    // What a decision notice says of the reader's purchase suggestion (suggestions.md,
    // item 24).
    (
        "notice_suggestions",
        "SELECT * FROM notice_suggestions
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)
         ORDER BY notice_id",
    ),
    // What an alert says of the new serial issue (docs/specs/serials/history-and-alerts.md,
    // item 27).
    (
        "notice_serial_issues",
        "SELECT * FROM notice_serial_issues
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)
         ORDER BY notice_id",
    ),
    // What the notice of a cancelled hold says while it waits to go (docs/specs/circulation/
    // holds.md, item 24).
    (
        "notice_cancelled_holds",
        "SELECT * FROM notice_cancelled_holds
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)
         ORDER BY notice_id",
    ),
    // What a receipt by e-mail says of the payment (account-messages.md, item 5).
    (
        "notice_payments",
        "SELECT * FROM notice_payments
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)
         ORDER BY notice_id",
    ),
    (
        "notice_payment_lines",
        "SELECT * FROM notice_payment_lines
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)
         ORDER BY notice_id, position",
    ),
    // What a message that a hold was placed says until it goes
    // (renewal-and-hold-placed-notices.md, item 6).
    (
        "notice_placed_holds",
        "SELECT * FROM notice_placed_holds
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)
         ORDER BY notice_id",
    ),
    (
        "notice_loan_notes",
        "SELECT * FROM notice_loan_notes
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)
         ORDER BY notice_id",
    ),
    (
        "notice_requests",
        "SELECT * FROM notice_requests
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)
         ORDER BY notice_id",
    ),
    (
        "notice_bookings",
        "SELECT * FROM notice_bookings
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)
         ORDER BY notice_id",
    ),
    (
        "notice_works",
        "SELECT * FROM notice_works
         WHERE notice_id IN (SELECT id FROM notices WHERE patron_id = ?1)
         ORDER BY notice_id",
    ),
    // The patron's Telegram chats (message-preferences.md, item 27).
    (
        "telegram_links",
        "SELECT * FROM telegram_links WHERE patron_id = ?1",
    ),
    // Who they are at the institution's sign-in (institutional-login.md, item 31).
    (
        "sign_in_links",
        "SELECT p.name AS provider, l.subject, l.linked_at
         FROM patron_sign_in_links l JOIN sign_in_providers p ON p.id = l.provider_id
         WHERE l.patron_id = ?1 ORDER BY p.name COLLATE NAMES, l.linked_at",
    ),
    // What other systems of the institution opened of them (staff-api.md, item 27).
    (
        "system_access",
        "SELECT c.at, a.login AS system, c.method, c.path
         FROM system_call_patrons p JOIN system_calls c ON c.id = p.call_id
         JOIN staff_accounts a ON a.id = c.staff_id
         WHERE p.patron_id = ?1 ORDER BY c.id",
    ),
    // What another system wrote about them in the last day, by its number.
    (
        "system_requests",
        "SELECT r.at, a.login AS system, r.made
         FROM system_requests r JOIN staff_accounts a ON a.id = r.staff_id
         WHERE r.patron_id = ?1 ORDER BY r.at",
    ),
    // The works they sent, with their files (academic-output.md, item 22).
    (
        "sent_works",
        "SELECT s.state, s.work, s.changed_at, s.sent_on, s.declaration, s.declared_at,
                (SELECT group_concat(f.name, '; ') FROM submission_files f
                 WHERE f.submission_id = s.id) AS files,
                (SELECT group_concat(d.verdict || ': ' || d.words, '; ')
                 FROM submission_decisions d WHERE d.submission_id = s.id) AS answers
         FROM submissions s WHERE s.patron_id = ?1 ORDER BY s.id",
    ),
    // The new-issue alert requests (docs/specs/serials/history-and-alerts.md, item 24).
    ("serial_alerts", crate::serial_alerts::EXPORTED),
    // The card batches that name them, by number, description and position
    // (docs/specs/circulation/patron-cards.md, item 33).
    ("card_batches", crate::card_batches::EXPORTED),
    // The routing lists that name them, by title, branch and position
    // (docs/specs/serials/routing-lists.md, item 19).
    ("routing_lists", crate::routing_list_privacy::EXPORTED),
    // The patron's own message preferences, without the category's defaults
    // (message-preferences.md; lgpd.md, item 9).
    (
        "message_preferences",
        "SELECT * FROM due_notice_preferences WHERE patron_id = ?1 ORDER BY kind",
    ),
    // Where an import plan brought the patron from, with the id they have there
    // (lgpd.md, item 9).
    (
        "origins",
        "SELECT * FROM patron_origins WHERE patron_id = ?1 ORDER BY origin, agency, external_id",
    ),
    // The numbers of replaced cards (patrons.md, item 30).
    (
        "former_cards",
        "SELECT cardnumber, replaced_on FROM patron_former_cards WHERE patron_id = ?1
         ORDER BY replaced_on, cardnumber",
    ),
    // A request to change their details that waits (patron-account.md, item 52).
    (
        "detail_request",
        "SELECT changes, asked_at FROM patron_detail_requests WHERE patron_id = ?1",
    ),
    // A request to erase their data, with the library's answer (patron-account.md, item 83).
    (
        "erasure_request",
        "SELECT asked_at, answered_at, answer, closed_at FROM patron_erasure_requests
         WHERE patron_id = ?1",
    ),
    // Their answer to the library's privacy policy (privacy-policy-consent.md, item 10).
    (
        "policy_consent",
        "SELECT accepted, answered_at, policy_url, closed_at FROM patron_policy_answers
         WHERE patron_id = ?1",
    ),
    // That they asked to keep their searches, and the searches (own-searches.md, item 15).
    (
        "kept_searches_since",
        "SELECT since FROM patron_search_keepers WHERE patron_id = ?1",
    ),
    (
        "kept_searches",
        "SELECT address, said, found, made_at FROM patron_searches WHERE keeper_id = ?1
         ORDER BY made_at DESC, address",
    ),
    // A pending link to choose a password, without the key's hash (patron-account.md,
    // item 34).
    (
        "password_recovery",
        "SELECT asked_at, valid_until FROM patron_password_recovery WHERE patron_id = ?1",
    ),
    // The patron's guarantors and guarantees, by card number (guarantors.md, item 7).
    (
        "guarantors",
        "SELECT p.cardnumber, g.name, g.relationship FROM patron_guarantors g
         LEFT JOIN patrons p ON p.id = g.guarantor_id
         WHERE g.guarantee_id = ?1 ORDER BY g.id",
    ),
    (
        "guarantees",
        "SELECT p.cardnumber, g.relationship FROM patron_guarantors g
         JOIN patrons p ON p.id = g.guarantee_id
         WHERE g.guarantor_id = ?1 ORDER BY g.id",
    ),
    // Item 10: when the record was opened, its CPF, contacts or reading history shown, or this copy taken, without who
    // did it (the staff member's login is theirs, not the patron's).
    (
        "record_access",
        "SELECT at, kind FROM audit_log
         WHERE kind IN ('patrons.view', 'patrons.consult', 'patrons.reveal_cpf',
                        'patrons.reveal_contacts', 'patrons.view_reading_history',
                        'patrons.export', 'patrons.reveal_sensitive')
           AND coalesce(json_extract(command, '$.Patrons.View'),
                        json_extract(command, '$.Patrons.Consult'),
                        json_extract(command, '$.Patrons.RevealCpf'),
                        json_extract(command, '$.Patrons.RevealContacts'),
                        json_extract(command, '$.Patrons.RevealSensitive.patron'),
                        json_extract(command, '$.Patrons.ViewReadingHistory'),
                        json_extract(command, '$.Patrons.Export')) = ?1
            OR (kind = 'patrons.view_listed'
                AND seq IN (SELECT audit_seq FROM audit_entities
                            WHERE entity_kind = 5 AND entity_id = ?1))
         ORDER BY seq",
    ),
];

/// Item 9: the document, or `None` when there is no such patron (or they were anonymized).
pub(crate) fn export(connection: &Connection, patron: PatronId) -> rusqlite::Result<Option<Value>> {
    let Some(mut record) = connection
        .query_row(PATRON, [patron.0], object)
        .optional()?
    else {
        return Ok(None);
    };
    let has_password = record
        .get("password_hash")
        .is_some_and(|hash| !hash.is_null());
    for key in LEFT_OUT {
        record.remove(*key);
    }
    record.insert("opac_password".to_owned(), Value::Bool(has_password));
    let mut document = Map::new();
    document.insert("format".to_owned(), json!(FORMAT));
    document.insert("patron".to_owned(), Value::Object(record));
    for (name, sql) in LISTS {
        let mut statement = connection.prepare_cached(sql)?;
        let rows = statement
            .query_map([patron.0], |row| object(row).map(Value::Object))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        document.insert((*name).to_owned(), Value::Array(rows));
    }
    // The patron's own lists and those shared with them (docs/specs/opac/lists.md, item 28).
    document.insert(
        "lists".to_owned(),
        crate::patron_list_privacy::export(connection, patron)?,
    );
    Ok(Some(Value::Object(document)))
}

/// A row as an object keyed by its column names, so a column added later comes along.
pub(crate) fn object(row: &rusqlite::Row<'_>) -> rusqlite::Result<Map<String, Value>> {
    let statement = row.as_ref();
    let mut object = Map::new();
    for index in 0..statement.column_count() {
        let value = match row.get_ref(index)? {
            ValueRef::Integer(number) => json!(number),
            ValueRef::Real(number) => json!(number),
            ValueRef::Text(text) => json!(String::from_utf8_lossy(text)),
            // No column about a patron holds bytes; one that did would not read as text.
            ValueRef::Null | ValueRef::Blob(_) => Value::Null,
        };
        object.insert(statement.column_name(index)?.to_owned(), value);
    }
    Ok(object)
}
