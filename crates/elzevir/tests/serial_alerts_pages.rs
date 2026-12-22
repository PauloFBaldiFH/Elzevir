// SPDX-License-Identifier: GPL-3.0-or-later
//! New-issue alerts on the OPAC through the running server: the buttons of the record and
//! issues pages, the confirmation page and the account page
//! (docs/specs/serials/history-and-alerts.md, items 20 and 21).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::num::NonZeroU16;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, WorkChange};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_app::subscriptions::{
    HistorySettings, SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput,
    Subscriptions,
};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::patron::Enrolment;
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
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

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

fn csrf(page: &str) -> &str {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap_or_else(|| panic!("no form token: {page}"))
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn cookie(response: &str, name: &str) -> String {
    let line = response
        .lines()
        .find(|line| {
            line.to_ascii_lowercase()
                .starts_with(&format!("set-cookie: {name}="))
        })
        .unwrap();
    let pair = line.split_once(": ").unwrap().1.split_once(';').unwrap().0;
    format!("Cookie: {pair}\r\n")
}

fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            name.eq_ignore_ascii_case("location").then_some(value)
        })
        .unwrap()
}

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

fn post(address: SocketAddr, path: &str, cookie: &str, body: &str) -> String {
    request(address, "POST", path, &format!("{cookie}{FORM}"), body)
}

fn get(address: SocketAddr, path: &str, cookie: &str) -> String {
    request(address, "GET", path, cookie, "")
}

/// Signs a reader in on the OPAC; the `Cookie:` line of the session.
fn reader(address: SocketAddr, card: &str) -> String {
    let page = get(address, "/conta/entrar", "");
    let signed = post(
        address,
        "/conta/entrar",
        &cookie(&page, "elzevir_patron_csrf"),
        &format!("csrf={}&card={card}&password=leitura-segura", csrf(&page)),
    );
    assert_status(&signed, 303);
    cookie(&signed, "elzevir_patron")
}

fn reader_back(address: SocketAddr, card: &str, back: &str) -> (String, String) {
    let page = get(address, back, "");
    let form = csrf(&page).to_owned();
    let voltar = page
        .split_once("name=\"voltar\" value=\"")
        .map_or("", |(_, rest)| rest.split_once('"').unwrap().0)
        .replace("&#38;", "%26")
        .replace('?', "%3F");
    let signed = post(
        address,
        "/conta/entrar",
        &cookie(&page, "elzevir_patron_csrf"),
        &format!("csrf={form}&card={card}&password=leitura-segura&voltar={voltar}"),
    );
    assert_status(&signed, 303);
    (
        cookie(&signed, "elzevir_patron"),
        location(&signed).to_owned(),
    )
}

/// A monthly subscription of a new fictional record titled `title`; `offers` turns its
/// alert box on.
fn subscribe(
    store: &ElzevirStore,
    actor: elzevir_app::staff::StaffId,
    title: &str,
    offers: bool,
) -> (SubscriptionId, InstanceId) {
    let record = new_record(vec![WorkChange::Title(title.to_owned())], Vec::new()).unwrap();
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
    ) else {
        panic!("no record");
    };
    let first = date(2026, 1, 15);
    let draft = SubscriptionDraft {
        instance,
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency: FrequencyId(7),
        pattern: PatternId(1),
        language: None,
        terms: Terms {
            first_issue: first,
            start: first,
            length: Some(Length::Issues(NonZeroU16::new(12).unwrap())),
            typed_end: None,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history: HistorySettings {
            offers_alerts: offers,
            ..HistorySettings::default()
        },
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    let SubscriptionOutput::Saved { id, .. } =
        Subscriptions::change(store, actor, command).unwrap()
    else {
        panic!("no subscription");
    };
    (id, instance)
}

/// A staff account `login` with the staff interface and `permissions`.
fn staff(
    store: &ElzevirStore,
    login: &str,
    permissions: &[Permission],
) -> elzevir_app::staff::StaffId {
    let mut granted = vec![Permission::StaffInterface];
    granted.extend_from_slice(permissions);
    let WriteOutput::StaffCreated(id) = submit(
        store,
        WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: granted.into_iter().collect(),
        }),
    ) else {
        panic!("no staff");
    };
    id
}

/// Signs a staff member in; the `Cookie:` line of the session.
fn staff_session(address: SocketAddr, login: &str) -> String {
    let page = get(address, "/equipe/login", "");
    let signed = post(
        address,
        "/equipe/login",
        &cookie(&page, "elzevir_login_csrf"),
        &format!(
            "login={login}&password=synthetic-password&csrf={}",
            csrf(&page)
        ),
    );
    assert_status(&signed, 303);
    cookie(&signed, "elzevir_session")
}

/// The branch Central, a reader Ana Souza (card 000123) with an OPAC password, and two
/// subscriptions: "Revista Fictícia de Letras", which offers alerts, and "Boletim
/// Inventado", which does not; staff "editor" (creates subscriptions only) and "equipe"
/// (patrons, circulation and editing subscriptions).
fn library(data: &Path) -> [(SubscriptionId, InstanceId); 2] {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    assert_eq!(branch, BranchId(1));
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Leitores".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000123".to_owned(),
            surname: "Souza".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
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
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron,
            password_hash: Some(hash_password("leitura-segura").unwrap()),
        }),
    );
    let editor = staff(&store, "editor", &[Permission::CreateSubscriptions]);
    staff(
        &store,
        "equipe",
        &[
            Permission::EditPatrons,
            Permission::OperateDesk,
            Permission::EditSubscriptions,
        ],
    );
    let offered = subscribe(&store, editor, "Revista Fictícia de Letras", true);
    let plain = subscribe(&store, editor, "Boletim Inventado", false);
    store.shutdown().unwrap();
    [offered, plain]
}

/// How many alert requests the database keeps.
fn requests(data: &Path) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT COUNT(*) FROM serial_alerts", [], |row| row.get(0))
        .unwrap()
}

/// The `href` of the alert link of a page.
fn alert_link(page: &str) -> String {
    let section = page.split_once("class=\"subscription-alert\"").unwrap().1;
    section
        .split_once("href=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .replace("&#38;", "&")
}

fn no_store(response: &str) -> bool {
    response
        .lines()
        .any(|line| line.eq_ignore_ascii_case("cache-control: no-store"))
}

#[test]
fn a_visitor_signs_in_asks_for_alerts_and_stops_them() {
    let data = tempfile::tempdir().unwrap();
    let [(offered, record), _] = library(data.path());
    let (_server, address) = start(data.path());
    let record_url = format!("/record/{}", record.0);
    // A visitor is asked to sign in first (item 20).
    let page = get(address, &record_url, "");
    assert_status(&page, 200);
    assert!(page.contains("Sign in to be told of new issues"), "{page}");
    let link = alert_link(&page);
    assert_eq!(
        link,
        format!(
            "/conta/avisos-de-fasciculos/pedir?assinatura={}&voltar=%2Frecord%2F{}",
            offered.0, record.0
        )
    );
    let asked = get(address, &link, "");
    assert_status(&asked, 303);
    let (ana, back) = reader_back(address, "000123", location(&asked));
    // The sign-in leads back to the confirmation page, with the way back to the record.
    assert_eq!(back, link.replace("%2F", "/"));
    // The confirmation page names the title and its branch.
    let confirm = get(address, &back, &ana);
    assert_status(&confirm, 200);
    assert!(no_store(&confirm), "{confirm}");
    for shown in ["Revista Fictícia de Letras", "Central", "Yes, tell me"] {
        assert!(confirm.contains(shown), "{shown}: {confirm}");
    }
    let token = csrf(&confirm).to_owned();
    // A form without the patron's token writes nothing.
    let forged = post(
        address,
        "/conta/avisos-de-fasciculos/pedir",
        &ana,
        &format!("csrf=wrong&assinatura={}", offered.0),
    );
    assert_status(&forged, 403);
    assert_eq!(requests(data.path()), 0);
    let made = post(
        address,
        "/conta/avisos-de-fasciculos/pedir",
        &ana,
        &format!(
            "csrf={token}&assinatura={}&voltar=%2Frecord%2F{}",
            offered.0, record.0
        ),
    );
    assert_status(&made, 303);
    assert_eq!(location(&made), record_url);
    assert_eq!(requests(data.path()), 1);
    // Back on the record, the patron sees their request and is never cached.
    let page = get(address, &record_url, &ana);
    assert!(page.contains("You will be told of new issues."), "{page}");
    assert!(page.contains("Stop telling me"), "{page}");
    assert!(no_store(&page), "{page}");
    // Asking again changes nothing.
    let again = post(
        address,
        "/conta/avisos-de-fasciculos/pedir",
        &ana,
        &format!("csrf={token}&assinatura={}", offered.0),
    );
    assert_status(&again, 303);
    assert_eq!(location(&again), "/conta/avisos-de-fasciculos");
    assert_eq!(requests(data.path()), 1);
    // The account links to the list, which has the request (item 21).
    let account = get(address, "/conta", &ana);
    assert!(
        account.contains("href=\"/conta/avisos-de-fasciculos\""),
        "{account}"
    );
    let list = get(address, "/conta/avisos-de-fasciculos", &ana);
    assert_status(&list, 200);
    assert!(no_store(&list), "{list}");
    assert!(
        list.contains(&format!(
            "<a href=\"{record_url}\">Revista Fictícia de Letras</a>"
        )),
        "{list}"
    );
    // "Stop telling me" goes back to the list, which is then empty.
    let stopped = post(
        address,
        "/conta/avisos-de-fasciculos/parar",
        &ana,
        &format!(
            "csrf={token}&assinatura={}&voltar=%2Fconta%2Favisos-de-fasciculos",
            offered.0
        ),
    );
    assert_status(&stopped, 303);
    assert_eq!(location(&stopped), "/conta/avisos-de-fasciculos");
    assert_eq!(requests(data.path()), 0);
    let list = get(address, "/conta/avisos-de-fasciculos", &ana);
    assert!(
        list.contains("You have not asked to be told of new issues."),
        "{list}"
    );
}

#[test]
fn the_issues_page_offers_the_button_and_leads_back_to_itself() {
    let data = tempfile::tempdir().unwrap();
    let [(offered, record), _] = library(data.path());
    let (_server, address) = start(data.path());
    let issues = format!("/record/{}/issues", record.0);
    let ana = reader(address, "000123");
    let page = get(address, &issues, &ana);
    assert_status(&page, 200);
    assert!(page.contains("Tell me of new issues"), "{page}");
    let link = alert_link(&page);
    assert!(
        link.ends_with(&format!("&voltar=%2Frecord%2F{}%2Fissues", record.0)),
        "{link}"
    );
    let confirm = get(address, &link, &ana);
    let token = csrf(&confirm).to_owned();
    let made = post(
        address,
        "/conta/avisos-de-fasciculos/pedir",
        &ana,
        &format!(
            "csrf={token}&assinatura={}&voltar=%2Frecord%2F{}%2Fissues",
            offered.0, record.0
        ),
    );
    assert_eq!(location(&made), issues);
    let page = get(address, &issues, &ana);
    assert!(page.contains("You will be told of new issues."), "{page}");
    // Stopping from the issues page goes back to it; a way back elsewhere is refused.
    let stopped = post(
        address,
        "/conta/avisos-de-fasciculos/parar",
        &ana,
        &format!(
            "csrf={token}&assinatura={}&voltar=https%3A%2F%2Fexample.org%2F",
            offered.0
        ),
    );
    assert_eq!(location(&stopped), "/conta/avisos-de-fasciculos");
    assert_eq!(requests(data.path()), 0);
}

#[test]
fn a_subscription_without_alerts_shows_no_button_and_refuses_requests() {
    let data = tempfile::tempdir().unwrap();
    let [_, (plain, record)] = library(data.path());
    let (_server, address) = start(data.path());
    let ana = reader(address, "000123");
    let page = get(address, &format!("/record/{}", record.0), &ana);
    assert_status(&page, 200);
    assert!(page.contains("record-subscriptions"), "{page}");
    assert!(!page.contains("subscription-alert"), "{page}");
    // Typed by hand, the confirmation page says why and offers no button (item 18).
    let confirm = get(
        address,
        &format!("/conta/avisos-de-fasciculos/pedir?assinatura={}", plain.0),
        &ana,
    );
    assert_status(&confirm, 422);
    assert!(
        confirm.contains("This subscription does not offer alerts of new issues."),
        "{confirm}"
    );
    assert!(!confirm.contains("Yes, tell me"), "{confirm}");
    let account = get(address, "/conta", &ana);
    let token = csrf(&account).to_owned();
    let refused = post(
        address,
        "/conta/avisos-de-fasciculos/pedir",
        &ana,
        &format!("csrf={token}&assinatura={}", plain.0),
    );
    assert_status(&refused, 422);
    assert_eq!(requests(data.path()), 0);
    // A subscription that does not exist is not found.
    let unknown = get(
        address,
        "/conta/avisos-de-fasciculos/pedir?assinatura=999",
        &ana,
    );
    assert_status(&unknown, 404);
}

#[test]
fn staff_see_who_asked_and_remove_a_request_from_the_patron_page() {
    let data = tempfile::tempdir().unwrap();
    let [(offered, _), (plain, _)] = library(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO serial_alerts (patron_id, subscription_id, asked_at)
             VALUES (1, ?1, 1796000000)",
            [offered.0],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let page_of = |id: SubscriptionId| format!("/equipe/periodicos/assinaturas/{}", id.0);
    // With the patrons permission: the count and who asked, linking to the patron (item 22).
    let equipe = staff_session(address, "equipe");
    let page = get(address, &page_of(offered), &equipe);
    assert_status(&page, 200);
    let block = page.split_once("id=\"avisos\"").unwrap().1;
    assert!(
        block.contains("1 patron asked to be told of new issues."),
        "{block}"
    );
    assert!(
        block.contains("<a href=\"/equipe/leitores/1\">Souza, Ana</a>"),
        "{block}"
    );
    assert!(block.contains("000123"), "{block}");
    // Without it: the count only.
    let editor = staff_session(address, "editor");
    let page = get(address, &page_of(offered), &editor);
    let block = page.split_once("id=\"avisos\"").unwrap().1;
    assert!(
        block.contains("1 patron asked to be told of new issues."),
        "{block}"
    );
    assert!(
        !block.contains("Souza") && !block.contains("000123"),
        "{block}"
    );
    // A subscription with no box and no request has no block.
    let page = get(address, &page_of(plain), &equipe);
    assert_status(&page, 200);
    assert!(!page.contains("subscription-alerts"), "{page}");
    // The patron page lists the request, linking to the subscription.
    let patron = get(address, "/equipe/leitores/1", &equipe);
    assert_status(&patron, 200);
    let list = patron.split_once("id=\"avisos-de-fasciculos\"").unwrap().1;
    assert!(list.contains("1 alert of new issues"), "{list}");
    assert!(
        list.contains(&format!(
            "<a href=\"{}#avisos\">Revista Fictícia de Letras</a>",
            page_of(offered)
        )),
        "{list}"
    );
    let token = csrf(&patron).to_owned();
    let body = format!("csrf={token}&assinatura={}", offered.0);
    // Only staff with the patrons permission remove, and only with their token.
    // The permission is checked before the form token, so any token answers the same.
    let refused = post(
        address,
        "/equipe/leitores/1/avisos-de-fasciculos",
        &editor,
        &format!("csrf={token}&assinatura={}", offered.0),
    );
    assert_status(&refused, 403);
    let forged = post(
        address,
        "/equipe/leitores/1/avisos-de-fasciculos",
        &equipe,
        &format!("csrf=wrong&assinatura={}", offered.0),
    );
    assert_status(&forged, 403);
    assert_eq!(requests(data.path()), 1);
    let removed = post(
        address,
        "/equipe/leitores/1/avisos-de-fasciculos",
        &equipe,
        &body,
    );
    assert_status(&removed, 303);
    assert_eq!(
        location(&removed),
        "/equipe/leitores/1?secao=avisos#avisos-de-fasciculos"
    );
    assert_eq!(requests(data.path()), 0);
    let patron = get(address, "/equipe/leitores/1", &equipe);
    assert!(!patron.contains("id=\"avisos-de-fasciculos\""), "{patron}");
    // The audit entry names the staff member, not the patron's name.
    let (command, actor): (String, Option<i64>) =
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .query_row(
                "SELECT command, actor FROM audit_log WHERE kind = 'serial_alerts.change'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
    assert!(actor.is_some(), "{command}");
    assert!(
        !command.contains("Souza") && !command.contains("000123"),
        "{command}"
    );
}

/// Item 28: every reader starts with the new serial issue message by e-mail and may turn
/// it off on the account page, keeping the requests.
#[test]
fn the_reader_turns_the_serial_message_off() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let ana = reader(address, "000123");
    let account = get(address, "/conta", &ana);
    assert!(
        account.contains("name=\"fasciculo\" value=\"1\" checked"),
        "{account}"
    );
    let token = csrf(&account).to_owned();
    let saved = post(address, "/conta/avisos", &ana, &format!("csrf={token}"));
    assert_status(&saved, 303);
    let account = get(address, "/conta", &ana);
    assert!(
        account.contains("name=\"fasciculo\" value=\"1\">"),
        "{account}"
    );
    let again = post(
        address,
        "/conta/avisos",
        &ana,
        &format!("csrf={token}&fasciculo=1"),
    );
    assert_status(&again, 303);
    assert!(get(address, "/conta", &ana).contains("name=\"fasciculo\" value=\"1\" checked"));
}
