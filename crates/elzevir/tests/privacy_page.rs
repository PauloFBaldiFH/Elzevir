// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's Privacy page and the download of their own data, through the running server
//! (docs/specs/opac/patron-account.md, items 64 to 70), and the request to erase them, up to
//! the staff's answer (items 78 to 83).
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
const ERASE: &str = "/conta/privacidade/apagar";
const WITHDRAW: &str = "/conta/privacidade/apagar/desistir";
const REQUESTS: &str = "/equipe/leitores/alteracoes";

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
    for (login, permission) in [
        ("cadastro", Permission::EditPatrons),
        ("encarregada", Permission::AnonymizePatrons),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }),
        );
    }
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
    assert!(unset.contains("until you ask to forget them"), "{unset}");
    assert!(unset.contains("until the library anonymizes it"), "{unset}");
    let set = sentences(
        "[privacy]\nreading_history_days = 730\nanonymize_expired_days = 1095\n\
         [suggestions]\nkeep_days = 90\n",
    );
    assert!(set.contains("for 730 days"), "{set}");
    assert!(set.contains("anonymized 1095 days after"), "{set}");
    assert_ne!(unset, set);
}

/// guarantors.md, item 26: said while the library sends the notices to guarantors, to a patron
/// whose guarantor is a patron too.
#[test]
fn the_page_says_that_the_guarantor_gets_the_notices() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path(), "");
    let sql = |text: &str| {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .execute_batch(text)
            .unwrap();
    };
    let said = || {
        let (_server, address) = start(data.path());
        let session = sign_in(address).unwrap();
        let page = request(address, "GET", PAGE, &session, "");
        assert_eq!(status(&page), 200, "{page}");
        page.contains("Whoever answers for you in the library gets the notices")
    };
    sql("UPDATE circulation_settings SET copy_to_guarantors = 1");
    sql(&format!(
        "INSERT INTO patron_guarantors (guarantee_id, name, relationship)
         VALUES ({}, 'Rosa', 'mother')",
        ana.0
    ));
    assert!(!said(), "nobody outside the library gets a notice");
    sql(&format!(
        "INSERT INTO patrons (cardnumber, surname, branch_id, category_id, enrolled, expires)
         SELECT 'mother', 'Silva', branch_id, category_id, enrolled, expires
           FROM patrons WHERE id = {0};
         INSERT INTO patron_guarantors (guarantee_id, guarantor_id, relationship)
         SELECT {0}, id, 'mother' FROM patrons WHERE cardnumber = 'mother'",
        ana.0
    ));
    assert!(said());
    sql("UPDATE circulation_settings SET copy_to_guarantors = 0");
    assert!(!said());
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

/// The "Erase my data" part of the page.
fn erase_part(address: SocketAddr, session: &str) -> String {
    let page = request(address, "GET", PAGE, session, "");
    assert_eq!(status(&page), 200, "{page}");
    part(&page, "id=\"privacy-erase-title\"", "</section>").to_owned()
}

/// Sends a form of the page with the session's own token.
fn send(address: SocketAddr, session: &str, path: &str, fields: &str) -> String {
    let page = request(address, "GET", PAGE, session, "");
    request(
        address,
        "POST",
        path,
        &format!("{session}{FORM}"),
        &format!("csrf={}{fields}", csrf(&page)),
    )
}

/// Ana asks for her data to be erased.
fn ask_erasure(address: SocketAddr, session: &str) {
    let asked = send(
        address,
        session,
        ERASE,
        &format!("&senha={PASSWORD}&confirmo=1"),
    );
    assert_eq!(status(&asked), 303, "{asked}");
    assert_eq!(
        header(&asked, "location"),
        Some("/conta/privacidade?pedido=enviado#privacy-erase-title")
    );
}

#[test]
fn asking_to_erase_needs_the_password_and_the_box_and_can_be_taken_back() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    let (_server, address) = start(data.path());
    let session = sign_in(address).unwrap();
    let own = erase_part(address, &session);
    assert!(own.contains("Ask to erase my data"), "{own}");
    assert!(!own.contains("The request waits"), "{own}");

    let wrong = send(address, &session, ERASE, "&senha=errada-123&confirmo=1");
    assert_eq!(status(&wrong), 422, "{wrong}");
    assert!(wrong.contains("The password is not right."), "{wrong}");
    let unticked = send(address, &session, ERASE, &format!("&senha={PASSWORD}"));
    assert_eq!(status(&unticked), 422, "{unticked}");
    assert!(unticked.contains("Tick the box"), "{unticked}");
    let forged = request(
        address,
        "POST",
        ERASE,
        &format!("{session}{FORM}"),
        &format!("csrf=forged&senha={PASSWORD}&confirmo=1"),
    );
    assert_eq!(status(&forged), 403, "{forged}");
    assert!(!erase_part(address, &session).contains("The request waits"));

    ask_erasure(address, &session);
    let own = erase_part(address, &session);
    assert!(own.contains("The request waits for the library"), "{own}");
    assert!(own.contains("Withdraw the request"), "{own}");
    assert!(
        !own.contains("name=\"senha\""),
        "one request at a time: {own}"
    );

    let taken = send(address, &session, WITHDRAW, "");
    assert_eq!(
        header(&taken, "location"),
        Some("/conta/privacidade?pedido=retirado#privacy-erase-title"),
        "{taken}"
    );
    assert!(erase_part(address, &session).contains("Ask to erase my data"));
    let again = send(address, &session, WITHDRAW, "");
    assert_eq!(status(&again), 422, "{again}");
}

/// docs/specs/opac/privacy-policy-consent.md, item 17: the page says what happens after the
/// days, before and while the request waits.
#[test]
fn a_library_that_closes_accounts_says_until_when_the_request_can_be_withdrawn() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE circulation_settings SET unsubscribe_reflection_days = 3",
            [],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let session = sign_in(address).unwrap();
    let before = "If you ask and do not withdraw the request within 3 days, the library closes \
                  your account";
    let until = "You can withdraw the request until ";
    let own = erase_part(address, &session);
    assert!(own.contains(before) && !own.contains(until), "{own}");
    ask_erasure(address, &session);
    let own = erase_part(address, &session);
    assert!(own.contains(until) && !own.contains(before), "{own}");
}

#[test]
fn wrong_passwords_lock_the_request_to_erase() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    let (_server, address) = start(data.path());
    let session = sign_in(address).unwrap();
    for _ in 0..5 {
        let wrong = send(address, &session, ERASE, "&senha=errada-123&confirmo=1");
        assert_eq!(status(&wrong), 422);
    }
    let locked = send(
        address,
        &session,
        ERASE,
        &format!("&senha={PASSWORD}&confirmo=1"),
    );
    assert_eq!(status(&locked), 429, "{locked}");
}

#[test]
fn the_staff_decline_with_a_reason_or_anonymize_at_the_patrons_request() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path(), "");
    let (_server, address) = start(data.path());
    let session = sign_in(address).unwrap();
    ask_erasure(address, &session);

    let (staff, token) = running_server::sign_in(address, STAFF, "synthetic-password");
    let get = |path: &str| request(address, "GET", path, &staff, "");
    let answer = |fields: &str| {
        request(
            address,
            "POST",
            &format!("/equipe/leitores/{}/apagamento", patron.0),
            &format!("{staff}{FORM}"),
            &format!("csrf={token}{fields}"),
        )
    };
    let patrons = get("/equipe/leitores");
    assert!(
        patrons.contains("One patron asked to have their data erased."),
        "{patrons}"
    );
    let hub = get("/equipe/modulo/leitores");
    assert!(hub.contains("1 request to erase data</a>"), "{hub}");
    let list = get(REQUESTS);
    assert!(list.contains("Requests to erase data"), "{list}");
    assert!(list.contains("Ana Silva"), "{list}");
    assert!(
        list.contains("No patron asked to change their details."),
        "{list}"
    );

    let without = answer("&acao=recusar&resposta=+");
    assert_eq!(status(&without), 422, "{without}");
    assert!(
        without.contains("Write why the request is declined"),
        "{without}"
    );
    let declined = answer("&acao=recusar&resposta=Falta+devolver+um+livro.");
    assert_eq!(status(&declined), 303, "{declined}");
    assert!(get(REQUESTS).contains("No patron asked to have their data erased."));
    let own = erase_part(address, &session);
    assert!(own.contains("the library declined your request"), "{own}");
    assert!(own.contains("Falta devolver um livro."), "{own}");

    // Asked again, and carried out only with the box ticked.
    ask_erasure(address, &session);
    let unticked = answer("&acao=anonimizar");
    assert_eq!(status(&unticked), 422, "{unticked}");
    assert!(unticked.contains("Tick the box to confirm."), "{unticked}");
    let done = answer("&acao=anonimizar&confirm=1");
    assert_eq!(
        header(&done, "location"),
        Some("/equipe/leitores/alteracoes?feito=anonimizado"),
        "{done}"
    );
    assert!(sign_in(address).is_none(), "the account no longer opens");
    let page = request(address, "GET", PAGE, &session, "");
    assert!(!page.contains("Silva"), "{page}");
    assert_ne!(status(&page), 200, "{page}");
}

/// Each kind of request is for who may answer it (item 51).
#[test]
fn only_who_may_anonymize_sees_and_answers_a_request_to_erase() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path(), "");
    let (_server, address) = start(data.path());
    ask_erasure(address, &sign_in(address).unwrap());
    let answer = format!("/equipe/leitores/{}/apagamento", patron.0);
    let decline = |staff: &str, token: &str| {
        request(
            address,
            "POST",
            &answer,
            &format!("{staff}{FORM}"),
            &format!("csrf={token}&acao=recusar&resposta=Motivo"),
        )
    };

    let (staff, token) = running_server::sign_in(address, "cadastro", "synthetic-password");
    let list = request(address, "GET", REQUESTS, &staff, "");
    assert_eq!(status(&list), 200, "{list}");
    assert!(!list.contains("Ana Silva"), "{list}");
    let hub = request(address, "GET", "/equipe/modulo/leitores", &staff, "");
    assert!(!hub.contains("request to erase data"), "{hub}");
    assert_eq!(status(&decline(&staff, &token)), 403);

    let (staff, token) = running_server::sign_in(address, "encarregada", "synthetic-password");
    let list = request(address, "GET", REQUESTS, &staff, "");
    assert!(list.contains("Ana Silva"), "{list}");
    let hub = request(address, "GET", "/equipe/modulo/leitores", &staff, "");
    assert!(hub.contains("1 request to erase data"), "{hub}");
    assert_eq!(status(&decline(&staff, &token)), 303);
}

#[test]
fn correcting_goes_to_the_details_form_or_to_the_desk() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "");
    let part_of = |config: &str| {
        std::fs::write(data.path().join("elzevir.toml"), config).unwrap();
        let (_server, address) = start(data.path());
        let session = sign_in(address).unwrap();
        let page = request(address, "GET", PAGE, &session, "");
        part(&page, "id=\"privacy-correct-title\"", "</section>").to_owned()
    };
    assert!(part_of("").contains("href=\"/conta/dados\""));
    let desk = part_of("[opac]\npatron_details = false\n");
    assert!(desk.contains("correct it at the desk"), "{desk}");
    assert!(!desk.contains("/conta/dados"), "{desk}");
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
