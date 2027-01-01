// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's History (docs/specs/catalog/history.md, section 5; evolution roadmap item
//! W1-15): every recorded command that touched the patron, read as an opening of the
//! record, a page at a time, and never for an anonymized patron.

use std::path::Path;

use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::loans::CheckoutRequest;
use elzevir_app::patrons::{PatronCommand, PatronOutput, PatronUpdate, ReadingHistory};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;

use super::{assert_status, library, open, request, sign_in, start, stock, submit};

/// Who returned an Item last and the last active day (evolution roadmap item W4-18).
mod kept_of_use;
/// The day's loan counts of a patron (evolution roadmap item W2-26).
mod loan_counts;
/// The patron's own reading history on the OPAC (evolution roadmap item W1-13).
mod reading_history;
/// What of a patron the library lets the staff see (evolution roadmap item W4-18).
mod staff_sight;

/// The trail rows of the patron, and the openings of their record, as the database
/// keeps them.
fn counted(data: &Path, patron: i64) -> (i64, i64) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let rows = db
        .query_row(
            "SELECT count(*) FROM audit_entities WHERE entity_kind = 5 AND entity_id = ?1",
            [patron],
            |row| row.get(0),
        )
        .unwrap();
    let openings = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.view'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    (rows, openings)
}

/// Ana's e-mail changes and automatic renewal is turned on, before the server starts.
fn changed(data: &Path, ana: i64) {
    let store = open(data);
    let patron = elzevir_app::patrons::PatronDesk::patron(&store, PatronId(ana))
        .unwrap()
        .unwrap();
    let mut fields = patron.fields;
    fields.email = Some("ana.silva@example.org".to_owned());
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
            patron: PatronId(ana),
            row_version: patron.row_version,
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            fields,
        }))),
    );
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetAutoRenew {
            patron: PatronId(ana),
            on: true,
        }),
    );
    store.shutdown().unwrap();
}

#[test]
fn the_history_says_every_command_and_reading_it_is_an_opening() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    changed(data.path(), ana);
    let (rows, openings) = counted(data.path(), ana);
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let page = request(
        address,
        "GET",
        &format!("/equipe/leitores/{ana}/historico"),
        &cir,
        "",
    );
    assert_status(&page, 200);
    drop(server);
    // The reading is recorded before the page is read, so the page shows it too.
    let (rows_after, openings_after) = counted(data.path(), ana);
    assert_eq!((rows_after, openings_after), (rows + 1, openings + 1));
    assert!(
        page.contains("4 entries, page 1 of 1, newest first."),
        "{page}"
    );
    assert_eq!(page.matches("<span class=\"history-what\">").count(), 4);
    for said in [
        "Enrolled",
        "Record changed:",
        "E-mail: ana@example.org → ana.silva@example.org",
        "Automatic renewal turned on",
        "Record opened",
    ] {
        assert!(page.contains(said), "{said}: {page}");
    }
    assert!(!page.contains("Other change"), "{page}");
    assert!(!page.contains("529.982.247-25"), "{page}");
}

/// Whoever had an Item that was lent to someone else reads its return, and not to whom
/// (docs/specs/circulation/desk-exceptions.md, item 31).
#[test]
fn an_item_lent_to_someone_else_is_a_return_in_the_history_of_who_had_it() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    let mut fields = elzevir_app::patrons::PatronDesk::patron(&store, PatronId(ana))
        .unwrap()
        .unwrap()
        .fields;
    fields.cardnumber = "000124".to_owned();
    fields.surname = "Souza".to_owned();
    fields.first_name = Some("Bruno".to_owned());
    fields.cpf = None;
    fields.email = None;
    let WriteOutput::Patrons(PatronOutput::Added(bruno)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(fields))),
    ) else {
        panic!("no patron");
    };
    // Who does not keep a reading history has no loans in the History once they end.
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetReadingHistory {
            patron: bruno,
            reading_history: ReadingHistory::Kept,
        }),
    );
    for patron in [bruno, PatronId(ana)] {
        submit(
            &store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: "0001".to_owned(),
                desk: BranchId(1),
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: "2026-11-19T10:00:00-03:00[America/Sao_Paulo]"
                    .parse()
                    .unwrap(),
            })),
        );
    }
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let history = |patron: i64| {
        let address_of = format!("/equipe/leitores/{patron}/historico");
        request(address, "GET", &address_of, &cir, "")
    };
    let returned = "Returned 0001, when it was lent to someone else";
    let page = history(bruno.0);
    assert!(page.contains(returned), "{page}");
    assert!(!page.contains("Silva, Ana"), "{page}");
    let page = history(ana);
    assert!(!page.contains(returned), "{page}");
}

#[test]
fn a_long_history_is_paged_and_an_unknown_kind_is_another_change() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    {
        let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        for n in 0..60 {
            let kind = if n == 0 {
                "patrons.from_a_later_version"
            } else {
                "patrons.view"
            };
            db.execute(
                "INSERT INTO audit_log (kind, command, actor, at)
                 VALUES (?1, ?2, NULL, '2026-02-01T10:00:00Z')",
                rusqlite::params![kind, format!("{{\"Patrons\":{{\"View\":{ana}}}}}")],
            )
            .unwrap();
            db.execute(
                "INSERT INTO audit_entities (entity_kind, entity_id, audit_seq)
                 VALUES (5, ?1, last_insert_rowid())",
                [ana],
            )
            .unwrap();
        }
    }
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let history = format!("/equipe/leitores/{ana}/historico");
    let first = request(address, "GET", &history, &cir, "");
    // Enrolment, 60 rows and this reading.
    assert!(
        first.contains("62 entries, page 1 of 2, newest first."),
        "{first}"
    );
    assert_eq!(first.matches("<span class=\"history-what\">").count(), 50);
    assert!(first.contains(&format!("{history}?pagina=2")), "{first}");
    let second = request(address, "GET", &format!("{history}?pagina=2"), &cir, "");
    assert!(
        second.contains("63 entries, page 2 of 2, newest first."),
        "{second}"
    );
    assert_eq!(second.matches("<span class=\"history-what\">").count(), 13);
    assert!(second.contains("Other change"), "{second}");
    assert!(second.contains("Enrolled"), "{second}");
    drop(server);
}

#[test]
fn without_the_permission_or_for_an_anonymized_patron_the_history_is_refused() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    {
        let store = open(data.path());
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Anonymize(PatronId(ana))),
        );
        store.shutdown().unwrap();
    }
    let (server, address) = start(data.path());
    let history = format!("/equipe/leitores/{ana}/historico");
    let cat = sign_in(address, "cat");
    assert_status(&request(address, "GET", &history, &cat, ""), 403);
    let cir = sign_in(address, "cir");
    let gone = request(address, "GET", &history, &cir, "");
    let unknown = request(
        address,
        "GET",
        "/equipe/leitores/999999/historico",
        &cir,
        "",
    );
    drop(server);
    for page in [&gone, &unknown] {
        assert_status(page, 404);
        assert!(
            page.contains("This patron&#39;s History is not shown."),
            "{page}"
        );
        assert!(
            page.contains("Search for the patron again under Patrons."),
            "{page}"
        );
    }
    // The search hint of the bar names "Silva" as an author; the patron is "Silva, Ana".
    assert!(
        !gone.contains("Silva, Ana") && !gone.contains("000123"),
        "{gone}"
    );
    assert_eq!(counted(data.path(), ana).1, 0, "nothing was opened");
}
