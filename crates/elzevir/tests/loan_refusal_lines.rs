// SPDX-License-Identifier: GPL-3.0-or-later
//! Refused checkouts and renewals at the desk state the fact, the value, the rule that
//! decided and the next step, through the running server
//! (docs/specs/circulation/checkout.md, items 24 to 29; renewal.md, items 8 and 9; W1-14).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod after_post;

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
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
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

/// Sends the request and reads the answer, going on to the page of an operation done.
fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let response = send(address, method, path, headers, body);
    if method != "POST" {
        return response;
    }
    after_post::shown(path, response, |page| {
        send(address, "GET", page, headers, "")
    })
}

/// Sends one request and reads its answer.
fn send(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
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

/// Five Items of "Dom Casmurro", `0001` to `0005`, at Central.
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
    for barcode in ["0001", "0002", "0003", "0004", "0005"] {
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
        ("cir", vec![Permission::OperateDesk]),
        (
            "adm",
            vec![
                Permission::OperateDesk,
                Permission::CirculationPolicy,
                Permission::ReceivePayments,
            ],
        ),
        (
            "exc",
            vec![
                Permission::OperateDesk,
                Permission::EditPatrons,
                Permission::DeskException,
            ],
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
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: central,
            category,
            enrolled: date(2026, 1, 31),
            // Never past, whatever the day the test runs on.
            expires: Some(date(2099, 12, 31)),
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

/// Lets the patron have several loans, past the one that [`library`] allows, which would need
/// a desk exception.
fn several_loans(data: &Path, patron: i64) {
    use elzevir_app::patrons::PatronDesk as _;
    use elzevir_domain::patron::PatronId;
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let fields = store.patron(PatronId(patron)).unwrap().unwrap().fields;
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey {
                branch: Some(fields.branch),
                category: Some(fields.category),
                policy: None,
            },
            values: vec![("maxissueqty".to_owned(), Some("9".to_owned()))],
        })),
    );
    store.shutdown().unwrap();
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
    // The record works at the session's active branch, which its forms carry.
    let desk = value_after(&page, "name=\"desk\" value=\"").to_owned();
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
             checkouts allowed”, 1, set for Central · Estudante · any. Next: return a loan \
             first, or ask someone with the Desk exceptions permission to open an exception. \
             Only an account with the Circulation policy permission changes this rule."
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
            "to open an exception. The rule is changed under Administration › Circulation \
             rules."
        ),
        "{as_admin}"
    );
    drop(server);
}

mod chosen_due_page;
mod closed_day_dues;
mod code_list;
mod desk_exception_page;
mod desk_search;
mod patron_cords;
mod renew_batch;
mod renewal_surfaces;

/// Opens the stopped library's store, sets `values` at the default scope and closes it.
fn set_rules(data: &Path, values: &[(&str, Option<&str>)]) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: values
                .iter()
                .map(|(name, value)| ((*name).to_owned(), value.map(str::to_owned)))
                .collect(),
        })),
    );
    store.shutdown().unwrap();
}

/// The result lines of a desk page, in order.
fn lines(page: &str) -> Vec<&str> {
    page.split("<p class=\"codes-alert")
        .skip(1)
        .filter_map(|piece| piece.split_once("\">"))
        .filter_map(|(_, rest)| rest.split("</p>").next())
        .collect()
}

/// The renewal desk at `/equipe/circulacao/renovacao` for `account`: posts one reading.
fn renewal_desk(address: SocketAddr, account: &str) -> impl Fn(&str) -> String {
    let cookie = sign_in(address, account);
    let page = request(address, "GET", "/equipe/circulacao/renovacao", &cookie, "");
    assert!(page.starts_with("HTTP/1.0 200 "), "{page}");
    let token = value_after(&page, "name=\"csrf\" value=\"").to_owned();
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    move |barcode| {
        request(
            address,
            "POST",
            "/equipe/circulacao/renovacao",
            &headers,
            &format!("csrf={token}&barcode={barcode}"),
        )
    }
}

/// Renewing by barcode at the renewal desk answers what the patron record answers for the
/// same loan, refusal by refusal, after one line that names the barcode
/// (docs/specs/circulation/renewal.md, items 10 to 13; W1-6).
#[test]
fn the_renewal_desk_refuses_with_the_records_lines() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    let (server, address) = start(data.path());
    assert!(desk(address, patron, "cir")("lend", "0001").contains("Lent until"));
    // Asks the record and then the desk, so the record's refusal comes first and writes
    // nothing either may see.
    let compare = |address: SocketAddr, account: &str| {
        let on_record = desk(address, patron, account)("renew%3A0001", "");
        let at_desk = renewal_desk(address, account)("0001");
        assert!(at_desk.starts_with("HTTP/1.0 422 "), "{at_desk}");
        let refused = lines(&at_desk);
        assert_eq!(refused.first(), Some(&"Not renewed: 0001."), "{at_desk}");
        assert_eq!(refused[1..], lines(&on_record)[..], "{on_record}");
        // The page names no patron (renewal.md, item 12).
        assert!(
            !at_desk.contains("Leitor") && !at_desk.contains("W0001"),
            "{at_desk}"
        );
        refused[1].to_owned()
    };
    // No rule sets renewals: too many, without a rule, for the desk and for an administrator.
    assert!(compare(address, "cir").starts_with("This loan was renewed 0 times"));
    assert!(compare(address, "adm").contains("Administration › Circulation rules"));
    drop(server);

    // Too soon: renewals open three days before the due date.
    set_rules(
        data.path(),
        &[
            ("renewalsallowed", Some("1")),
            ("renewalperiod", Some("7")),
            ("norenewalbefore", Some("3")),
        ],
    );
    let (server, address) = start(data.path());
    assert!(compare(address, "cir").starts_with("It is too soon to renew this loan"));
    drop(server);

    // Allowed once: the desk renews and says until when; the next reading is too many,
    // now with the rule that decided.
    set_rules(data.path(), &[("norenewalbefore", None)]);
    let (server, address) = start(data.path());
    let renew = renewal_desk(address, "cir");
    let renewed = renew("0001");
    assert!(renewed.starts_with("HTTP/1.0 200 "), "{renewed}");
    let done = lines(&renewed);
    assert_eq!(done.len(), 1, "{renewed}");
    assert!(done[0].starts_with("Renewed: 0001, until "), "{renewed}");
    // The field is empty and ready for the next reading (barcode-scan.md, item 13).
    assert!(
        renewed.contains(
            r#"name="barcode" maxlength="64" autocomplete="off" value="" autofocus data-scan"#
        ),
        "{renewed}"
    );
    // Read again at once, it repeats the reading and is no refusal (barcode-scan.md, item 30).
    let again = renew("0001");
    assert!(
        again.contains("0001 had already been renewed at "),
        "{again}"
    );
    drop(server);
    ten_minutes_later(data.path());
    let (server, address) = start(data.path());
    let renew = renewal_desk(address, "cir");
    assert!(
        compare(address, "cir").starts_with("This loan was renewed 1 times; the rule allows 1.")
    );

    // An Item that is not on loan, and a barcode no Item has, in one line each.
    let free = renew("0002");
    assert_eq!(lines(&free), ["0002 is not on loan."], "{free}");
    assert!(
        free.contains(r#"<a href="/equipe/circulacao/exemplar?codigo=0002">Look up the item</a>"#),
        "{free}"
    );
    let unknown = renew("9999");
    assert_eq!(lines(&unknown).len(), 2, "{unknown}");
    assert_eq!(lines(&unknown)[0], "Not renewed: 9999.", "{unknown}");
    drop(server);

    // The renewal records where it was made: the session's active branch, the only one
    // (renewal.md, item 15).
    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let desks: Vec<Option<i64>> = store
        .readers()
        .read(|connection| {
            let mut statement = connection.prepare(
                "SELECT json_extract(command, '$.Circulation.Renew.desk') FROM audit_log
                 WHERE kind = 'circ.renew' ORDER BY seq",
            )?;
            statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap();
    let central: i64 = store
        .readers()
        .read(|connection| {
            connection.query_row("SELECT min(id) FROM branches", [], |row| row.get(0))
        })
        .unwrap();
    store.shutdown().unwrap();
    assert_eq!(desks, [Some(central)]);
}

/// The renewals happened ten minutes ago, past the time in which a reading repeats them.
fn ten_minutes_later(data: &Path) {
    let then = jiff::Zoned::now()
        .checked_sub(jiff::SignedDuration::from_mins(10))
        .unwrap()
        .to_string();
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    for renewed in ["loans", "loan_renewals"] {
        let sql = format!("UPDATE {renewed} SET renewed_at = ?1 WHERE renewed_at IS NOT NULL");
        database.execute(&sql, [&then]).unwrap();
    }
}

/// Three other patrons hold "Dom Casmurro", and the library shortens the loan to 3 days
/// once more than 2 wait (docs/specs/circulation/high-holds.md, part c).
fn three_waiting(data: &Path) {
    set_rules(
        data,
        &[("reservesallowed", Some("5")), ("onshelfholds", Some("1"))],
    );
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let central = store.codes().unwrap().branches.first().unwrap().id;
    let category = elzevir_app::patrons::PatronDesk::categories(&store)
        .unwrap()
        .first()
        .unwrap()
        .id;
    for card in ["W0002", "W0003", "W0004"] {
        let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: card.to_owned(),
                surname: "Leitora".to_owned(),
                first_name: Some("Fictícia".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: central,
                category,
                enrolled: date(2026, 1, 31),
                // Never past, whatever the day the test runs on.
                expires: Some(date(2099, 12, 31)),
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        submit(
            &store,
            WriteCommand::Circulation(CirculationCommand::PlaceHold(
                elzevir_app::holds::HoldRequest {
                    exception: None,
                    patron,
                    barcode: "0001".to_owned(),
                    level: elzevir_app::holds::HoldLevel::Record,
                    pickup: central,
                    from: None,
                    until: None,
                    note: None,
                    at: "2026-11-20T10:00:00-03:00[America/Sao_Paulo]"
                        .parse()
                        .unwrap(),
                    send: None,
                    by_patron: false,
                },
            )),
        );
    }
    for (choice, value) in [
        (ChoiceKey::DecreaseLoanHighHolds, ChoiceValue::Boolean(true)),
        (
            ChoiceKey::DecreaseLoanHighHoldsValue,
            ChoiceValue::WholeNumber(2),
        ),
        (
            ChoiceKey::DecreaseLoanHighHoldsDuration,
            ChoiceValue::WholeNumber(3),
        ),
    ] {
        let row_version = store.circulation_row().unwrap().row_version;
        submit(
            &store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(choice),
                value,
                row_version,
                reason: None,
            }),
        );
    }
    store.shutdown().unwrap();
}

/// The desk asks before a shorter loan, saying why and where the choice is; the
/// confirmation lends for 3 days, or keeps the loan period when asked, and the result line
/// says which (high-holds.md, items 12 and 13).
#[test]
fn the_desk_confirms_a_shorter_loan_or_keeps_the_period() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    three_waiting(data.path());
    let (server, address) = start(data.path());
    let at_desk = desk(address, patron, "cir");

    let asked = at_desk("lend", "0001");
    assert!(
        asked.contains(
            "3 other patrons wait for this title: the loan is shortened to 3 days, until "
        ),
        "{asked}"
    );
    assert!(
        asked.contains("should a new loan of it be shorter?”")
            && !asked.contains("decreaseLoanHighHolds")
            && asked.contains("Next: confirm to lend for the shorter period, or tick “Keep the loan period” before confirming."),
        "{asked}"
    );
    assert!(asked.contains("name=\"keep_loan_period\""), "{asked}");
    let shortened = at_desk("confirm%3A0001", "");
    assert!(
        shortened.contains("Loan shortened to 3 days, until ")
            && shortened.contains("3 other patrons wait for this title."),
        "{shortened}"
    );

    // The category lends one at a time, so the second Item passes the limit too, through
    // an exception that keeps the loan period as well.
    let at_desk = desk(address, patron, "exc");
    let asked = at_desk("lend", "0002");
    assert!(asked.contains("name=\"keep_loan_period\""), "{asked}");
    assert!(asked.contains("value=\"except:0002\""), "{asked}");
    // The next reading is not written into the reason: the barcode field keeps the focus.
    assert!(
        asked.contains("autocomplete=\"off\" autofocus data-scan"),
        "{asked}"
    );
    assert!(!asked.contains("rows=\"2\" autofocus"), "{asked}");
    let kept = at_desk(
        "except%3A0002&keep_loan_period=1&exception_note=Reading+for+an+exam",
        "",
    );
    assert!(
        kept.contains(
            "Loan period kept, as asked: 3 other patrons wait for this title, which would \
             have been lent for 3 days."
        ),
        "{kept}"
    );
    assert!(kept.contains("Lent until"), "{kept}");
    drop(server);
}
