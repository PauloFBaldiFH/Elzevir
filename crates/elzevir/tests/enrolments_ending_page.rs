// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of the enrolments about to end through the running server: the counts that open
//! it, its orders and pages, who may open it, and the change of all of them
//! (docs/specs/circulation/expiry-notices.md, items 17 to 22).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan as _;
use jiff::civil::{Date, date};
use running_server::{between, header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const LIST: &str = "/equipe/leitores/vencimentos";

/// A day this many days from the server's today. The tests stay away from the edges of the
/// thirty days, which the store's tests cover with a fixed day.
fn in_days(days: i64) -> Date {
    jiff::Zoned::now().date() + days.days()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// `ana` works at the desk and edits patrons, `caio` only works at the desk. At the only
/// branch, 51 fictitious patrons whose enrolment ends in ten days, one in five and one far.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        (
            "ana",
            vec![Permission::OperateDesk, Permission::EditPatrons],
        ),
        ("caio", vec![Permission::OperateDesk]),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: permissions
                    .into_iter()
                    .chain([Permission::StaffInterface])
                    .collect(),
            }),
        );
    }
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Aluno".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let soon = (1..=51).map(|card| (card, format!("Aluno{card:02}"), in_days(10)));
    let others = [
        (52, "Zuleica".to_owned(), in_days(5)),
        (53, "Distante".to_owned(), in_days(400)),
    ];
    for (card, surname, expires) in soon.chain(others) {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                preferred_name: None,
                second_email: None,
                external_id: None,
                cardnumber: card.to_string(),
                surname,
                first_name: Some("Bia".to_owned()),
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch,
                category,
                enrolled: date(2026, 1, 20),
                expires: Some(expires),
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        );
    }
    store.shutdown().unwrap();
}

fn status(response: &str) -> u16 {
    between(response, "HTTP/1.0 ", ' ').parse().unwrap()
}

fn main_of(page: &str) -> &str {
    page.split_once("<main").unwrap().1
}

/// The counts open the list they counted, and the list leads to the change of all of them.
#[test]
fn the_count_opens_the_list_and_the_list_the_change() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    let (_server, address): (_, SocketAddr) = start(dir.path());
    let (cookies, csrf) = sign_in(address, "ana", PASSWORD);
    let get = |path: &str| request(address, "GET", path, &cookies, "");
    for page in ["/equipe", "/equipe/modulo/leitores"] {
        let page = get(page);
        assert!(
            page.contains(&format!("href=\"{LIST}\">52 enrolments about to end</a>")),
            "{page}"
        );
    }
    let list = get(LIST);
    assert_eq!(status(&list), 200, "{list}");
    let main = main_of(&list);
    assert!(main.contains("Patrons of Biblioteca Central "), "{main}");
    assert!(main.contains("Patrons 1 to 50 of 52."), "{main}");
    let first = main.split_once("<tbody>").unwrap().1;
    assert!(
        first.find("Zuleica").unwrap() < first.find("Aluno01").unwrap(),
        "the first to end comes first: {first}"
    );
    assert!(
        first.contains("<a href=\"/equipe/leitores/52\">"),
        "{first}"
    );
    assert!(!main.contains("Distante"), "{main}");

    let named = get(&format!("{LIST}?ordem=nome&pagina=2"));
    let named = main_of(&named);
    assert!(named.contains("Patrons 51 to 52 of 52."), "{named}");
    assert!(named.contains("Aluno51") && named.contains("Zuleica"));
    let past = get(&format!("{LIST}?pagina=9"));
    assert_eq!(status(&past), 303);
    assert_eq!(
        header(&past, "location"),
        Some(format!("{LIST}?ordem=dia&pagina=2").as_str())
    );

    // The change of many patrons opens with the filter, and changes nothing by itself.
    let change = between(main, "<a href=\"/equipe/leitores/lotes/novo", '"');
    let change = format!(
        "/equipe/leitores/lotes/novo{}",
        change.replace("&#38;", "&")
    );
    let form = get(&change);
    assert_eq!(status(&form), 200, "{form}");
    assert!(form.contains("name=\"way\" value=\"filter\" checked"));
    assert!(form.contains("<option value=\"1\" selected>Biblioteca Central"));
    assert!(!form.contains("name=\"seen\""), "no preview yet: {form}");
    let query = change.split_once('?').unwrap().1;
    let preview = request(
        address,
        "POST",
        "/equipe/leitores/lotes/novo",
        &format!("{cookies}{FORM}"),
        &format!("csrf={csrf}&{query}&what=expires&expires=2099-12-31"),
    );
    assert!(preview.contains("Change 52 patrons"), "{preview}");
}

/// Items 11, 17, 20 and 21: a desk that does not edit patrons has neither the list nor its
/// count, and a library that asked for no warning has an empty list that says so.
#[test]
fn the_list_is_of_who_renews_and_of_a_library_that_warns() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE circulation_settings SET notify_borrower_departure = 0",
            [],
        )
        .unwrap();
    let (_server, address) = start(dir.path());
    let (caio, _) = sign_in(address, "caio", PASSWORD);
    assert_eq!(status(&request(address, "GET", LIST, &caio, "")), 403);
    assert_eq!(status(&request(address, "GET", LIST, "", "")), 303);
    assert!(!request(address, "GET", "/equipe", &caio, "").contains(LIST));

    let (ana, _) = sign_in(address, "ana", PASSWORD);
    let get = |path: &str| request(address, "GET", path, &ana, "");
    let list = get(LIST);
    assert_eq!(status(&list), 200, "{list}");
    assert!(main_of(&list).contains("chose not to be told"), "{list}");
    assert!(!main_of(&list).contains("Aluno01"), "{list}");
    assert!(!get("/equipe").contains("about to end"));
}
