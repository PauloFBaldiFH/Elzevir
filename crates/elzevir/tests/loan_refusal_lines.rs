// SPDX-License-Identifier: GPL-3.0-or-later
//! Refused checkouts and renewals at the desk state the fact, the value, the rule that
//! decided and the next step, through the running server
//! (docs/specs/circulation/checkout.md, items 24 to 29; renewal.md, items 8 and 9; W1-14).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, NewInstance, NewItem, NewRecord,
    RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

fn start(data: &Path) -> (Server, SocketAddr) {
    let path = data.join("output.log");
    let output = std::fs::File::create(&path).unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_elzevir"))
            .args(["serve", "--data-dir"])
            .arg(data)
            .args(["--listen", "127.0.0.1:0"])
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let output = std::fs::read_to_string(&path).unwrap();
        if let Some(address) = output
            .lines()
            .find_map(|line| line.strip_prefix("elzevir: listening on http://"))
        {
            return (server, address.parse().unwrap());
        }
        assert!(server.0.try_wait().unwrap().is_none(), "{output}");
        assert!(Instant::now() < deadline, "{output}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len(),
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn value_after<'a>(page: &'a str, marker: &str) -> &'a str {
    page.split_once(marker)
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn session_cookie(response: &str, name: &str) -> String {
    let line = response
        .lines()
        .find(|line| {
            line.to_ascii_lowercase()
                .starts_with(&format!("set-cookie: {name}="))
        })
        .unwrap();
    line.split_once(": ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0
        .to_owned()
}

/// Signs in and returns the `Cookie:` header line of the session.
fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let cookie = session_cookie(&page, "elzevir_login_csrf");
    let headers =
        format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n");
    let signed = request(
        address,
        "POST",
        "/equipe/login",
        &headers,
        &format!(
            "login={login}&password=synthetic-password&csrf={}",
            value_after(&page, "name=\"csrf\" value=\"")
        ),
    );
    assert!(signed.starts_with("HTTP/1.0 303 "), "{signed}");
    format!("Cookie: {}\r\n", session_cookie(&signed, "elzevir_session"))
}

/// Two Items of "Dom Casmurro", `0001` and `0002`, at Central.
fn stock(store: &ElzevirStore) {
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        );
    }
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Dom Casmurro".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    for barcode in ["0001", "0002"] {
        submit(
            store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance,
                item: ItemData {
                    barcode: Some(barcode.to_owned()),
                    ..ItemData::new("B1", "P1")
                },
            }))),
        );
    }
}

/// A desk account and an administrator, the stock, a fictional patron of the category
/// "Estudante", and one loan at a time for that category at Central. Returns the patron.
fn library(data: &Path) -> i64 {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        ("cir", vec![Permission::Circulation]),
        (
            "adm",
            vec![Permission::Circulation, Permission::Administration],
        ),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface]
                    .into_iter()
                    .chain(permissions)
                    .collect(),
            }),
        );
    }
    stock(&store);
    let central = store.codes().unwrap().branches.first().unwrap().id;
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "W0001".to_owned(),
            surname: "Leitor".to_owned(),
            first_name: Some("Fictício".to_owned()),
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: central,
            category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("issuelength".to_owned(), Some("7".to_owned()))],
        })),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey {
                branch: Some(central),
                category: Some(category),
                policy: None,
            },
            values: vec![("maxissueqty".to_owned(), Some("1".to_owned()))],
        })),
    );
    store.shutdown().unwrap();
    patron.0
}

/// The desk of the patron's record for `account`: posts one operation and answers the page.
fn desk(address: SocketAddr, patron: i64, account: &str) -> impl Fn(&str, &str) -> String {
    let cookie = sign_in(address, account);
    let page = request(
        address,
        "GET",
        &format!("/equipe/leitores/{patron}"),
        &cookie,
        "",
    );
    assert!(page.starts_with("HTTP/1.0 200 "), "{page}");
    let token = value_after(&page, "name=\"csrf\" value=\"").to_owned();
    let desk = page
        .split_once("\" selected>")
        .unwrap()
        .0
        .rsplit_once("value=\"")
        .unwrap()
        .1
        .to_owned();
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    move |op, barcode| {
        request(
            address,
            "POST",
            &format!("/equipe/leitores/{patron}/circulacao"),
            &headers,
            &format!("csrf={token}&op={op}&barcode={barcode}&desk={desk}"),
        )
    }
}

#[test]
fn the_desk_refusal_names_the_value_the_rule_and_the_next_step() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    let (server, address) = start(data.path());
    let at_desk = desk(address, patron, "cir");

    let lent = at_desk("lend", "0001");
    assert!(lent.contains("Lent until"), "{lent}");
    // The second Item passes the category's limit: the line gives the count, the limit,
    // the rule by its scope's names, and a next step for an account that cannot change it.
    let over = at_desk("lend", "0002");
    assert!(
        over.contains(
            "The loan limit is reached: 1 of 1. Source: the circulation rule “Current \
             checkouts allowed”, 1, set for Central · Estudante · any. Next: confirm to lend \
             past the limit, or return a loan first. Only an account with the Administration \
             permission changes this rule."
        ),
        "{over}"
    );
    // No rule sets renewals, and the line says so.
    let renewed = at_desk("renew%3A0001", "");
    assert!(
        renewed.contains(
            "This loan was renewed 0 times; the rule allows 0. Source: no circulation rule \
             “Renewals allowed” covers this branch, patron category and policy, so the value \
             is 0. Next: return the item and lend it again, if no hold waits for it."
        ),
        "{renewed}"
    );

    // An administrator is told where the rule changes.
    let as_admin = desk(address, patron, "adm")("lend", "0002");
    assert!(
        as_admin.contains(
            "or return a loan first. The rule is changed under Administration › Circulation \
             rules."
        ),
        "{as_admin}"
    );
    drop(server);
}
