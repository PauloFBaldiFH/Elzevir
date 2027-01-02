// SPDX-License-Identifier: GPL-3.0-or-later
//! The requests between libraries, the asking of each partner, and the partners as rows of a
//! report (docs/specs/operations/reports.md, "Requests between libraries in a report"), run as
//! the Studio runs them. Every library, patron and book is fictional.

use elzevir_app::reports::compiler::{CompileError, Given};
use elzevir_app::reports::model::EntityId;
use elzevir_app::reports::ready::Ready;
use elzevir_app::reports::run::RunError;
use elzevir_domain::interlibrary::{Direction, RequestKind, RequestState};
use jiff::civil::date;
use serde_json::{Value, json};

use super::loan_tests::{BOTH, CATALOGER, Desk, WEST, desk, rows};

/// The desk of the tests of loans. Request 1 was refused by one partner and supplied by
/// another, 2 is a copy that was delivered, 3 is a book of ours at a partner, and 4 is of the
/// branch nobody is granted.
fn library() -> Desk {
    let desk = desk();
    desk.db
        .execute_batch(
            "INSERT INTO staff_permissions (staff_id, permission) VALUES
                (7, 'interlibrary_view'), (7, 'see_patrons'), (8, 'interlibrary_requests');
             INSERT INTO partner_libraries (id, name, code, contact, lends_books, sends_copies,
                                            loan_days, in_use) VALUES
                (1, 'Far Library', 'FAR', 'A Fictional Person', 1, 0, 30, 1),
                (2, 'Near Library', '', '', 1, 1, NULL, 0);
             INSERT INTO interlibrary_batches (id, name, branch_id) VALUES (1, 'The sea', 1);
             INSERT INTO interlibrary_requests (id, direction, kind, state, patron_id, partner_id,
                    branch_id, title, author, searched, asked_on, finished_on, cost, batch_id,
                    label) VALUES
                (1, 'ours', 'loan', 'received', 1, 1, 1, 'Reefs', 'Someone', 'reefs',
                 '2024-03-01', NULL, 1000, 1, 'At the binder'),
                (2, 'ours', 'copy', 'delivered', NULL, 2, 1, 'Foam', '', 'foam', '2024-03-10',
                 '2024-03-11', 250, NULL, ''),
                (3, 'theirs', 'loan', 'at_partner', NULL, 1, 2, 'Tides', '', 'tides',
                 '2024-03-04', NULL, NULL, NULL, ''),
                (4, 'ours', 'loan', 'refused', 1, NULL, 3, 'Dunes', '', 'dunes', '2024-03-05',
                 '2024-03-06', NULL, NULL, '');
             INSERT INTO interlibrary_asks (request_id, position, partner_id, asked_on,
                                            answered_on, accepted, reason, mailed_to) VALUES
                (1, 1, 2, '2024-03-01', '2024-03-02', 0, 'On loan', ''),
                (1, 2, 1, '2024-03-02', '2024-03-05', 1, '', 'far@example.org'),
                (2, 1, 2, '2024-03-10', NULL, NULL, '', '');
             INSERT INTO interlibrary_arrivals (request_id, barcode, received_on, wanted_back)
                VALUES (1, 'ILL-1', '2024-03-08', '2024-03-30');
             INSERT INTO interlibrary_sendings (request_id, item_id, barcode, sent_at, due) VALUES
                (3, 4, 'A4', '2024-03-05T23:30:00-05:00[America/New_York]',
                 '2024-03-20T23:59:00-04:00[America/New_York]');",
        )
        .unwrap();
    desk
}

/// The cells of a report, `-` for one with no value.
fn ready(desk: &Desk, report: &str) -> Vec<String> {
    let definition = Ready::by_name(report).unwrap().definition;
    let month = [date(2024, 3, 1), date(2024, 3, 31)].map(|day| vec![Given::Day(day)]);
    let page = desk.answered(BOTH, definition, &month).unwrap();
    (page.lines.iter())
        .map(|line| {
            let cells = line.iter().map(|cell| {
                cell.as_ref()
                    .map_or_else(|| "-".to_owned(), ToString::to_string)
            });
            cells.collect::<Vec<_>>().join(" | ")
        })
        .collect()
}

#[test]
fn a_request_says_when_it_was_supplied_and_how_long_that_took() {
    let desk = library();
    let columns = [
        "id",
        "partner.name",
        "batch",
        "status_name",
        "supplied",
        "supplied_on",
        "supply_days",
        "wanted_back_on",
        "finished",
        "ask_count",
        "patron.card_number",
        "item.barcode",
    ];
    assert_eq!(
        desk.lines(BOTH, &rows("interlibrary_request", &columns, Value::Null)),
        [
            "1 Far Library The sea At the binder 1 2024-03-08 7 2024-03-30 0 2 P1 -",
            "2 Near Library - - 1 2024-03-11 1 - 1 1 - -",
            // The clock of the library says the day the book left.
            "3 Far Library - - 1 2024-03-05 1 2024-03-20 0 0 - A4",
        ]
    );
    // A branch reads its own alone, and the Item knows the partners it went to.
    let west = desk.lines(
        WEST,
        &rows(
            "interlibrary_request",
            &["title", "branch.name"],
            Value::Null,
        ),
    );
    assert_eq!(west, ["Tides West"]);
    let sent = json!({"some": {"of": "partner_requests"}});
    assert_eq!(desk.lines(BOTH, &rows("item", &["barcode"], sent)), ["A4"]);
}

/// The numbers of the report are those of the domain, whatever is stored.
#[test]
fn every_state_is_the_one_of_the_domain() {
    let desk = library();
    let body = rows(
        "interlibrary_request",
        &["direction", "kind", "state"],
        json!({"where": {"field": "id", "is": {"equal": {"number": 2}}}}),
    );
    // A copy from our own shelves is a row of another entity, `article_copy`.
    for direction in [Direction::Ours, Direction::Theirs] {
        for kind in RequestKind::ALL {
            for state in RequestState::ALL {
                desk.db
                    .execute(
                        "UPDATE interlibrary_requests SET direction = ?1, kind = ?2, state = ?3
                         WHERE id = 2",
                        [direction.as_str(), kind.as_str(), state.as_str()],
                    )
                    .unwrap();
                let read = [direction.code(), kind.code(), state.code()].map(|n| n.to_string());
                assert_eq!(desk.lines(BOTH, &body), [read.join(" ")]);
            }
        }
    }
}

#[test]
fn a_partner_is_known_by_what_it_answered() {
    let desk = library();
    let columns = [
        "request.title",
        "partner.name",
        "answered",
        "answer_days",
        "accepted",
        "reason",
        "by_mail",
    ];
    assert_eq!(
        desk.lines(BOTH, &rows("interlibrary_ask", &columns, Value::Null)),
        [
            "Reefs Near Library 1 1 0 On loan 0",
            "Reefs Far Library 1 3 1 - 1",
            "Foam Near Library 0 - - - 0",
        ]
    );
    let columns = ["name", "code", "loan_days", "in_use", "ask_count"];
    let partners = rows("partner_library", &columns, Value::Null);
    assert_eq!(
        desk.lines(BOTH, &partners),
        ["Far Library FAR 30 1 1", "Near Library - - 0 2"]
    );
    // How much a partner is asked is a fact of the partner, whatever the branch that asked it.
    // Each asking is of its branch.
    assert_eq!(desk.lines(WEST, &partners), desk.lines(BOTH, &partners));
    let asks = rows("interlibrary_ask", &["reason"], Value::Null);
    assert!(desk.lines(WEST, &asks).is_empty());
}

#[test]
fn the_ready_reports_count_a_period() {
    let desk = library();
    assert_eq!(
        ready(&desk, "interlibrary-requests"),
        [
            "1 | 1 | 1 | Reefs | Far Library | East | 5 | 2024-03-01 | 2024-03-08 | -",
            "3 | 2 | 1 | Tides | Far Library | West | 7 | 2024-03-04 | 2024-03-05 | -",
            "2 | 1 | 2 | Foam | Near Library | East | 9 | 2024-03-10 | 2024-03-11 | 2024-03-11",
        ]
    );
    assert_eq!(
        ready(&desk, "interlibrary-totals"),
        [
            "1 | 1 | 5 | 1 | 7 | 1000",
            "1 | 2 | 9 | 1 | 1 | 250",
            "2 | 1 | 7 | 1 | 1 | -",
        ]
    );
    assert_eq!(
        ready(&desk, "interlibrary-partners"),
        [
            "Far Library | 1 | 1 | 3",
            "Near Library | - | 1 | -",
            "Near Library | 0 | 1 | 1",
        ]
    );
}

/// Whoever has no permission of the requests reads none of them, and the note and whom to talk
/// to at a partner are in no report.
#[test]
fn who_opens_the_requests_reads_them_and_nobody_else() {
    let desk = library();
    for entity in [
        EntityId::InterlibraryRequest,
        EntityId::InterlibraryAsk,
        EntityId::PartnerLibrary,
    ] {
        let declared = entity.entity();
        let field = declared.fields.last().unwrap().name;
        let body = rows(declared.name, &[field], Value::Null);
        let refused = desk.answered(CATALOGER, &body.to_string(), &[]);
        assert!(
            matches!(
                &refused,
                Err(RunError::Refused(CompileError::Closed { .. }))
            ),
            "{refused:?}"
        );
        for hidden in [
            "note",
            "patron_note",
            "contact",
            "email",
            "phone",
            "address",
        ] {
            assert!(declared.field(hidden).is_none(), "{hidden}");
        }
    }
    // The patron is a person: West may handle requests, and does not see patrons.
    let body = rows("interlibrary_request", &["patron.name"], Value::Null);
    assert!(desk.answered(WEST, &body.to_string(), &[]).is_err());
}
