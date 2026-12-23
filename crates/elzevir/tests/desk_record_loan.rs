// SPDX-License-Identifier: GPL-3.0-or-later
//! A book nobody cataloged is registered and lent from the patron's record, through the
//! running server (docs/specs/circulation/desk-record.md, section 5; evolution roadmap item
//! W3-18).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan;
use jiff::civil::date;
use running_server::{request, sign_in, start};

const PASSWORD: &str = "synthetic-password";

/// A library with one branch, one policy and no book, that lends one book at a time, and
/// a fictional patron, whose number it answers.
fn library(data: &Path) -> i64 {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let submit = |command| store.submit(command).unwrap().wait().unwrap();
    for (login, permissions) in [
        (
            "balcao",
            vec![Permission::OperateDesk, Permission::FastCataloging],
        ),
        ("caixa", vec![Permission::OperateDesk]),
        (
            "prazo",
            vec![
                Permission::OperateDesk,
                Permission::FastCataloging,
                Permission::ChooseDueDate,
            ],
        ),
    ] {
        submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [Permission::StaffInterface]
                .into_iter()
                .chain(permissions)
                .collect(),
        }));
    }
    for (table, name) in [
        (CodeTable::Branch, "Central"),
        (CodeTable::ItemType, "Livros"),
    ] {
        submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table,
                code: name.to_owned(),
                name: name.to_owned(),
            },
        ])));
    }
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(WriteCommand::Patrons(
        PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "W0001".to_owned(),
            surname: "Leitor".to_owned(),
            first_name: Some("Fictício".to_owned()),
            preferred_name: None,
            cpf: None,
            external_id: None,
            date_of_birth: None,
            email: None,
            second_email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: store.codes().unwrap().branches.first().unwrap().id,
            category,
            enrolled: date(2026, 1, 31),
            // Never past, whatever the day the test runs on.
            expires: Some(date(2099, 12, 31)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        })),
    )) else {
        panic!("no patron");
    };
    submit(WriteCommand::Circulation(CirculationCommand::SetRules(
        RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("issuelength".to_owned(), Some("7".to_owned())),
                ("maxissueqty".to_owned(), Some("1".to_owned())),
            ],
        },
    )));
    store.shutdown().unwrap();
    patron.0
}

/// The record of the patron, open at the desk.
struct Desk {
    address: SocketAddr,
    session: String,
    fields: String,
    record: String,
}

impl Desk {
    fn new(address: SocketAddr, login: &str, patron: i64) -> Self {
        let (session, csrf) = sign_in(address, login, PASSWORD);
        let record = format!("/equipe/leitores/{patron}");
        let page = request(address, "GET", &record, &session, "");
        let (_, rest) = page.split_once("name=\"desk\" value=\"").unwrap();
        let desk = rest.split_once('"').unwrap().0;
        Self {
            address,
            session,
            fields: format!("csrf={csrf}&desk={desk}"),
            record,
        }
    }

    /// Sends a form of the record and answers its page, following the redirection of an
    /// operation that was done.
    fn post(&self, action: &str, body: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.session
        );
        let path = format!("{}/{action}", self.record);
        let body = format!("{}&{body}", self.fields);
        let answer = request(self.address, "POST", &path, &headers, &body);
        let page = answer
            .lines()
            .take_while(|line| !line.is_empty())
            .find_map(|line| line.strip_prefix("location: "));
        match page {
            Some(page) => request(self.address, "GET", page, &self.session, ""),
            None => answer,
        }
    }

    fn read(&self, code: &str) -> String {
        self.post("circulacao", &format!("op=lend&barcode={code}"))
    }
}

fn has_status(response: &str, status: u16) -> bool {
    response.starts_with(&format!("HTTP/1.0 {status} "))
}

/// The input called `name` that the form of the minimal record sends.
fn field<'a>(page: &'a str, name: &str) -> &'a str {
    let (_, rest) = page
        .split_once("class=\"codes-alert desk-record-offer\"")
        .unwrap_or_else(|| panic!("no offer: {page}"));
    let (_, rest) = rest.split_once(&format!("name=\"{name}\"")).unwrap();
    rest.split_once('>').unwrap().0
}

#[test]
fn a_book_nobody_cataloged_is_registered_and_lent() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, "balcao", patron);

    // The offer is closed, with the code in it, and the focus stays in the barcode box.
    let refused = desk.read("0042");
    assert!(has_status(&refused, 422), "{refused}");
    assert!(field(&refused, "codigo").contains("value=\"0042\""));
    assert!(!field(&refused, "titulo").contains("autofocus"));
    assert!(refused.contains("desk-record-offer\">"), "it starts closed");
    let isbn = desk.read("9788535902778");
    assert!(field(&isbn, "isbn").contains("value=\"9788535902778\""));
    assert!(field(&isbn, "codigo").contains("value=\"\""));

    // A mistake creates and lends nothing, and comes back open.
    let wrong = desk.post("registro-minimo", "codigo=0042&titulo=&politica=1");
    assert!(has_status(&wrong, 422), "{wrong}");
    assert!(wrong.contains("desk-record-offer\" open>"));
    assert!(field(&wrong, "titulo").contains("autofocus"));

    let body = "codigo=0042&titulo=Mareluz&politica=1&codes=0099";
    let lent = desk.post("registro-minimo", body);
    assert!(has_status(&lent, 200), "{lent}");
    assert!(lent.contains("Lent until"), "{lent}");
    assert!(lent.contains("“Mareluz” has a minimal record now"));
    assert!(lent.contains("0099"), "the list of codes stays");
    // It is a loan of this service like any other, which can be undone there.
    assert!(lent.contains("value=\"ask:0042\""), "{lent}");
    // Sent twice, nothing is created or lent again.
    let again = desk.post("registro-minimo", body);
    assert!(has_status(&again, 200), "{again}");
    assert!(again.contains("had already been lent"), "{again}");
}

#[test]
fn the_record_stays_when_its_loan_is_refused() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, "balcao", patron);
    let first = desk.post("registro-minimo", "codigo=1&titulo=Mareluz&politica=1");
    assert!(first.contains("Lent until"), "{first}");

    let findings = desk.post("registro-minimo", "codigo=001&titulo=Outro&politica=1");
    assert!(has_status(&findings, 422), "{findings}");
    assert!(findings.contains("name=\"confirmado\" value=\"alike_barcode\""));
    let over = desk.post(
        "registro-minimo",
        "codigo=001&titulo=Outro&politica=1&confirmado=alike_barcode",
    );
    assert!(has_status(&over, 422), "{over}");
    assert!(over.contains("“Outro” has a minimal record now"), "{over}");
    assert!(!over.contains("Lent until"));
    assert!(!over.contains("desk-record-offer"), "it exists now");
    // The barcode is known from now on: reading it is an ordinary loan.
    let read = desk.read("001");
    assert!(!read.contains("desk-record-offer"), "{read}");
}

#[test]
fn whoever_may_not_create_reads_whom_to_ask() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, "caixa", patron);
    let refused = desk.read("0042");
    assert!(refused.contains("someone with the permission"), "{refused}");
    assert!(!refused.contains("desk-record-offer"));
    let body = "codigo=0042&titulo=Mareluz&politica=1";
    assert!(has_status(&desk.post("registro-minimo", body), 403));
    // A patron's own card is no book.
    assert!(!desk.read("W0001").contains("someone with the permission"));
}

/// Makes the library look in the catalog for a text no Item has (desk-search.md, item 1).
fn search_the_catalog(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let command = WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
        choice: Choice(ChoiceKey::ItemBarcodeFallbackSearch),
        value: ChoiceValue::Boolean(true),
        row_version: 1,
        reason: None,
    });
    store.submit(command).unwrap().wait().unwrap();
    store.shutdown().unwrap();
}

#[test]
fn what_the_catalog_has_comes_before_the_minimal_record() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    search_the_catalog(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, "balcao", patron);

    let words = desk.read("Mareluz+do+norte");
    let found = words.find("desk-found-title").unwrap();
    let offered = words.find("desk-record-offer").unwrap();
    assert!(found < offered, "{words}");
    // Words are no label: they start the title.
    assert!(field(&words, "titulo").contains("value=\"Mareluz do norte\""));
    assert!(field(&words, "codigo").contains("value=\"\""));
    let code = desk.read("0042");
    assert!(field(&code, "codigo").contains("value=\"0042\""));
}

#[test]
fn the_loan_of_a_new_record_follows_the_date_chosen() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, "prazo", patron);
    let day = jiff::Zoned::now()
        .checked_add(3.days())
        .unwrap()
        .date()
        .to_string();

    // The form carries the date of the reading that found nothing.
    let refused = desk.post("circulacao", &format!("op=lend&barcode=0042&due={day}"));
    let (_, form) = refused
        .split_once("<form id=\"patron-desk-record-form\"")
        .unwrap();
    let form = form.split_once("</form>").unwrap().0;
    assert!(
        form.contains(&format!("name=\"due\" value=\"{day}\"")),
        "{form}"
    );

    let fields = "codigo=0042&politica=1";
    let garbled = desk.post(
        "registro-minimo",
        &format!("{fields}&titulo=Mareluz&due=tomorrow"),
    );
    assert!(has_status(&garbled, 400), "{garbled}");
    // A correction keeps it, and the loan is until it.
    let wrong = desk.post("registro-minimo", &format!("{fields}&titulo=&due={day}"));
    assert!(wrong.contains(&format!("name=\"due\" value=\"{day}\"")));
    let lent = desk.post(
        "registro-minimo",
        &format!("{fields}&titulo=Mareluz&due={day}"),
    );
    assert!(lent.contains(&format!("Lent until {day}")), "{lent}");
}

#[test]
fn the_loan_of_a_new_record_follows_the_automatic_renewal_box() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, "balcao", patron);

    // The form carries the box of the reading that found nothing.
    let refused = desk.post("circulacao", "op=lend&barcode=0042&automatic_renewal=1");
    let (_, form) = refused
        .split_once("<form id=\"patron-desk-record-form\"")
        .unwrap();
    let form = form.split_once("</form>").unwrap().0;
    assert!(
        form.contains("name=\"automatic_renewal\" value=\"1\""),
        "{form}"
    );
    let lent = desk.post(
        "registro-minimo",
        "codigo=0042&politica=1&titulo=Mareluz&automatic_renewal=1",
    );
    assert!(lent.contains("Lent until"), "{lent}");
    let marked: i64 = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT auto_renew FROM loans", [], |row| row.get(0))
        .unwrap();
    assert_eq!(marked, 1);
}
