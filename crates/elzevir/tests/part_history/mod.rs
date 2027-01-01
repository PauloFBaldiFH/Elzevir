// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of a patron's placed hold and of a line of their account
//! (docs/specs/catalog/history.md, section 7; evolution roadmap item W1-15): read as an
//! opening of the patron's record, and only under the patron whose they are.

use std::path::Path;

use elzevir_app::accounts::{AccountLineId, PaymentRequest};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::holds::{HoldLevel, HoldRequest};
use elzevir_app::patrons::{PatronCommand, PatronOutput};
use elzevir_domain::account::PaymentKind;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::PatronId;

use super::{assert_status, library, open, request, sign_in, start, stock, submit};

fn at(time: &str) -> jiff::Zoned {
    format!("{time}[America/Sao_Paulo]").parse().unwrap()
}

/// Ana holds Item 0001 and pays half of a 3.00 fine; Bia is another patron. Returns the
/// hold, the line and Bia.
fn held_and_paid(data: &Path, ana: i64) -> (i64, i64, i64) {
    let line: i64 = {
        let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
        db.execute(
            "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding,
                 created_at, updated_at)
             VALUES (?1, 'OVERDUE', 'RETURNED', 300, 300,
                 '2026-11-01T10:00:00-03:00[America/Sao_Paulo]',
                 '2026-11-01T10:00:00-03:00[America/Sao_Paulo]')",
            [ana],
        )
        .unwrap();
        db.last_insert_rowid()
    };
    let store = open(data);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("5".to_owned()))],
        })),
    );
    let WriteOutput::Circulation(elzevir_app::circulation_rules::CirculationOutput::HoldPlaced(
        placed,
    )) = submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron: PatronId(ana),
            barcode: "0001".to_owned(),
            level: HoldLevel::Record,
            pickup: BranchId(1),
            from: None,
            until: None,
            note: None,
            at: at("2026-11-20T10:00:00"),
            send: None,
            by_patron: false,
        })),
    )
    else {
        panic!("no hold");
    };
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Pay(PaymentRequest {
            patron: PatronId(ana),
            kind: PaymentKind::Payment,
            amount: Money(150),
            lines: vec![AccountLineId(line)],
            desk: BranchId(1),
            at: at("2026-11-21T10:00:00"),
            method: None,
            send: None,
            register: None,
            terminal: None,
        })),
    );
    let patron = elzevir_app::patrons::PatronDesk::patron(&store, PatronId(ana))
        .unwrap()
        .unwrap();
    let mut fields = patron.fields;
    "000456".clone_into(&mut fields.cardnumber);
    fields.first_name = Some("Bia".to_owned());
    fields.cpf = None;
    let WriteOutput::Patrons(PatronOutput::Added(bia)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(fields))),
    ) else {
        panic!("no patron");
    };
    store.shutdown().unwrap();
    (placed.hold.0, line, bia.0)
}

fn openings(data: &Path) -> i64 {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.query_row(
        "SELECT count(*) FROM audit_log WHERE kind = 'patrons.view'",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn a_hold_and_an_account_line_have_a_history_read_as_an_opening() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let (hold, line, bia) = held_and_paid(data.path(), ana);
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let card = request(address, "GET", &record, &cir, "");
    let hold_history = format!("{record}/reservas/{hold}/historico");
    let line_history = format!("{record}/conta/{line}/historico");
    assert!(card.contains(&hold_history), "{card}");
    assert!(card.contains(&line_history), "{card}");
    let before = {
        drop(server);
        openings(data.path())
    };
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let hold_page = request(address, "GET", &hold_history, &cir, "");
    let line_page = request(address, "GET", &line_history, &cir, "");
    // Bia's address with Ana's hold: not hers to read.
    let foreign = request(
        address,
        "GET",
        &format!("/equipe/leitores/{bia}/reservas/{hold}/historico"),
        &cir,
        "",
    );
    let cat = sign_in(address, "cat");
    let refused = request(address, "GET", &hold_history, &cat, "");
    drop(server);
    assert_status(&hold_page, 200);
    assert!(
        hold_page.contains(&format!("Hold number {hold} of Silva, Ana")),
        "{hold_page}"
    );
    assert!(hold_page.contains("Hold placed on 0001"), "{hold_page}");
    assert_status(&line_page, 200);
    assert!(line_page.contains("Paid 1.50"), "{line_page}");
    assert!(line_page.contains("1 entry, page 1 of 1"), "{line_page}");
    assert_status(&foreign, 404);
    assert_status(&refused, 403);
    assert_eq!(
        openings(data.path()),
        before + 2,
        "each reading is an opening"
    );
}
