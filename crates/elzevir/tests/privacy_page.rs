// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's Privacy page and the download of their own data, through the running server
//! (docs/specs/opac/patron-account.md, items 64 to 70).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::own_data::SECTIONS;
use elzevir_app::patron_account::PatronAccounts;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::{Cpf, Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{header, request, start};

const PASSWORD: &str = "leitura-antiga";
const STAFF: &str = "bibliotecaria-noturna";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const PAGE: &str = "/conta/privacidade";
const DOWNLOAD: &str = "/conta/privacidade/exportar";

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

/// A branch, a category, a staff account with every permission, and Ana, a fictitious
/// patron with card 00012345, an OPAC password and a reading history; Ana's id.
fn library(data: &Path, config: &str) -> PatronId {
    std::fs::write(data.join("elzevir.toml"), config).unwrap();
    let store = open(data);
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
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "00012345".to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: Some(Cpf::parse("529.982.247-25").unwrap()),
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
            reading_history: ReadingHistory::Kept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron,
            password_hash: Some(hash_password(PASSWORD).unwrap()),
        }),
    );
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: STAFF.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: Permission::ALL.into_iter().collect(),
        }),
    );
    store.shutdown().unwrap();
    patron
}

fn status(response: &str) -> u16 {
    response
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap()
}

fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").unwrap().1
}

/// The text of `page` between `start` and the next `end`.
fn part<'a>(page: &'a str, start: &str, end: &str) -> &'a str {
    page.split_once(start).unwrap().1.split_once(end).unwrap().0
}

fn csrf(page: &str) -> String {
    running_server::between(page, "name=\"csrf\" value=\"", '"').to_owned()
}

/// The `Cookie:` line that sends back the cookie `name` the response set.
fn cookie(response: &str, name: &str) -> Option<String> {
    let line = response.lines().find(|line| {
        line.to_ascii_lowercase()
            .starts_with(&format!("set-cookie: {name}="))
    })?;
    let value = line.split_once(": ")?.1.split_once(';')?.0;
    Some(format!("Cookie: {value}\r\n"))
}

/// Signs Ana in; the session's `Cookie:` line, or `None` when refused.
fn sign_in(address: SocketAddr) -> Option<String> {
    let page = request(address, "GET", "/conta/entrar", "", "");
    let form_cookie = cookie(&page, "elzevir_patron_csrf").unwrap();
    let answer = request(
        address,
        "POST",
        "/conta/entrar",
        &format!("{form_cookie}{FORM}"),
        &format!("csrf={}&card=00012345&password={PASSWORD}", csrf(&page)),
    );
    (status(&answer) == 303).then(|| cookie(&answer, "elzevir_patron").unwrap())
}

/// Asks for the download with `password` and the session's own token.
fn download(address: SocketAddr, session: &str, password: &str) -> String {
    let page = request(address, "GET", PAGE, session, "");
    assert_eq!(status(&page), 200, "{page}");
    request(
        address,
        "POST",
        DOWNLOAD,
        &format!("{session}{FORM}"),
        &format!("csrf={}&senha={password}", csrf(&page)),
    )
}

fn logged_exports(data: &Path) -> i64 {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.query_row(
        "SELECT count(*) FROM audit_log WHERE kind = 'patrons.export'",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn the_page_says_what_is_kept_and_who_opened_the_record_without_names() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path(), "");
    let (_server, address) = start(data.path());
    let session = sign_in(address).unwrap();

    // Linked from the account, never stored (item 64).
    let account = request(address, "GET", "/conta", &session, "");
    assert!(account.contains(&format!("href=\"{PAGE}\"")), "{account}");
    let page = request(address, "GET", PAGE, &session, "");
    assert_eq!(status(&page), 200, "{page}");
    assert_eq!(header(&page, "cache-control"), Some("no-store"), "{page}");
    assert!(page.contains("Your record: name, card number"), "{page}");
    assert!(!page.contains("Loans now open"), "an empty section: {page}");
    assert!(
        page.contains("Library staff have not opened your record."),
        "{page}"
    );

    // Staff open the record and show the ID number: counted per month, unnamed (item 67).
    let (staff, staff_csrf) = running_server::sign_in(address, STAFF, "synthetic-password");
    let record = format!("/equipe/leitores/{}", patron.0);
    assert_eq!(status(&request(address, "GET", &record, &staff, "")), 200);
    let shown = request(
        address,
        "POST",
        &format!("{record}/cpf"),
        &format!("{staff}{FORM}"),
        &format!("csrf={staff_csrf}"),
    );
    assert_eq!(status(&shown), 200, "{shown}");
    let page = request(address, "GET", PAGE, &session, "");
    let table = part(&page, "<tbody>", "</tbody>");
    // Showing the ID number draws the record again, which is a second opening.
    assert!(table.contains("<td>2</td><td>1</td><td>0</td>"), "{page}");
    assert!(
        page.contains("Times library staff opened your record"),
        "{page}"
    );
    assert!(!page.contains(STAFF), "a staff login on the page: {page}");
}

#[test]
fn the_download_is_the_staff_export_after_the_password() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path(), "");
    let (_server, address) = start(data.path());
    let session = sign_in(address).unwrap();

    // A wrong password is refused and counted (item 68).
    let refused = download(address, &session, "errada-123");
    assert_eq!(status(&refused), 422, "{refused}");
    assert!(refused.contains("The password is not right."), "{refused}");
    assert_eq!(header(&refused, "cache-control"), Some("no-store"));

    // The staff copy first: its log entry is written before it reads (item 69).
    let (staff, staff_csrf) = running_server::sign_in(address, STAFF, "synthetic-password");
    let staff_copy = request(
        address,
        "POST",
        &format!("/equipe/leitores/{}/exportar", patron.0),
        &format!("{staff}{FORM}"),
        &format!("csrf={staff_csrf}"),
    );
    assert_eq!(status(&staff_copy), 200, "{staff_copy}");
    let own = download(address, &session, PASSWORD);
    assert_eq!(status(&own), 200, "{own}");
    assert_eq!(
        header(&own, "content-disposition"),
        Some("attachment; filename=\"meus-dados.json\"")
    );
    assert_eq!(header(&own, "cache-control"), Some("no-store"));
    let own: serde_json::Value = serde_json::from_str(body(&own)).unwrap();
    let staff_copy: serde_json::Value = serde_json::from_str(body(&staff_copy)).unwrap();
    assert_eq!(own, staff_copy);
    assert_eq!(own["patron"]["surname"], "Silva");

    // The patron's copy is not logged; only the staff's is (item 68).
    assert_eq!(logged_exports(data.path()), 1);
}

#[test]
fn wrong_passwords_lock_the_download_like_the_sign_in() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    let (_server, address) = start(data.path());
    let session = sign_in(address).unwrap();
    for _ in 0..5 {
        assert_eq!(status(&download(address, &session, "errada-123")), 422);
    }
    let locked = download(address, &session, PASSWORD);
    assert_eq!(status(&locked), 429, "{locked}");
    assert!(locked.contains("Too many attempts"), "{locked}");
}

#[test]
fn without_a_session_or_its_token_nothing_leaves() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    let (_server, address) = start(data.path());
    let page = request(address, "GET", PAGE, "", "");
    assert_eq!(header(&page, "location"), Some("/conta/entrar"), "{page}");
    let session = sign_in(address).unwrap();
    let forged = request(
        address,
        "POST",
        DOWNLOAD,
        &format!("{session}{FORM}"),
        &format!("csrf=forged&senha={PASSWORD}"),
    );
    assert_eq!(status(&forged), 403, "{forged}");
    assert!(!forged.contains("\"surname\""), "{forged}");
}

#[test]
fn the_periods_change_when_the_policy_changes() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    let sentences = |config: &str| {
        std::fs::write(data.path().join("elzevir.toml"), config).unwrap();
        let (_server, address) = start(data.path());
        let session = sign_in(address).unwrap();
        let page = request(address, "GET", PAGE, &session, "");
        part(&page, "<ul class=\"privacy-periods\">", "</ul>").to_owned()
    };
    let unset = sentences("");
    assert!(unset.contains("until you stop keeping it"), "{unset}");
    assert!(unset.contains("until the library anonymizes it"), "{unset}");
    let set = sentences(
        "[privacy]\nreading_history_days = 730\nanonymize_expired_days = 1095\n\
         [suggestions]\nkeep_days = 90\n",
    );
    assert!(set.contains("for 730 days"), "{set}");
    assert!(set.contains("anonymized 1095 days after"), "{set}");
    assert_ne!(unset, set);
}

#[test]
fn every_section_of_the_export_has_its_line() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path(), "");
    let store = open(data.path());
    let document = store.own_data(patron).unwrap().unwrap();
    let keys: BTreeSet<&str> = document
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .filter(|key| *key != "format")
        .collect();
    let named: BTreeSet<&str> = SECTIONS.iter().copied().collect();
    // A key the export gains fails here until the page names it in both languages.
    assert_eq!(keys, named);
    store.shutdown().unwrap();
}

/// Elzevir's own policy is one click away for the patron and for the staff, in a new tab
/// (docs/specs/operations/privacy-policy.md, items 3 and 4).
#[test]
fn the_programs_policy_is_linked_for_patrons_and_staff() {
    const LINK: &str = "href=\"https://github.com/PauloFBaldiFH/Elzevir/blob/main/PRIVACY.md\" \
        target=\"_blank\" rel=\"noopener noreferrer\"";
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    let (_server, address) = start(data.path());
    let session = sign_in(address).unwrap();
    let page = request(address, "GET", PAGE, &session, "");
    assert!(page.contains(LINK), "{page}");
    let (staff, _) = running_server::sign_in(address, STAFF, "synthetic-password");
    let home = request(address, "GET", "/equipe", &staff, "");
    assert!(home.contains(LINK), "{home}");
}
