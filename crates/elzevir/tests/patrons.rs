// SPDX-License-Identifier: GPL-3.0-or-later
//! Patrons behind the wall, through the running server (docs/specs/circulation/patrons.md,
//! items 10 to 14).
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
    CatalogCommand, CatalogOutput, ItemData, NewInstance, NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, OverdueNoticeRule, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::notice::{NoticeLevel, OverdueLevel, Transports};
use elzevir_domain::patron::{Cpf, Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

mod circulation_reports;
#[path = "../../elzevir-web/tests/contract/mod.rs"]
mod contract;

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

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// Three accounts (circulation, patrons, cataloguing only), a branch, a category and Ana.
/// Returns Ana's id.
fn library(data: &Path) -> i64 {
    let store = open(data);
    for (login, permission) in [
        ("cir", Permission::Circulation),
        ("lei", Permission::Patrons),
        ("cat", Permission::Cataloguing),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: with_split_out([Permission::StaffInterface, permission].into()),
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
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(ana)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000123".to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some("Ana".to_owned()),
            cpf: Some(Cpf::parse("529.982.247-25").unwrap()),
            date_of_birth: None,
            email: Some("ana@example.org".to_owned()),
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
    store.shutdown().unwrap();
    ana.0
}

fn csrf(page: &str) -> &str {
    page.split_once("name=\"csrf\" value=\"")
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
            csrf(&page)
        ),
    );
    assert_status(&signed, 303);
    format!("Cookie: {}\r\n", session_cookie(&signed, "elzevir_session"))
}

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

#[test]
fn the_record_is_behind_the_wall_and_every_opening_is_logged() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let cat = sign_in(address, "cat");
    let lei = sign_in(address, "lei");
    assert_status(&request(address, "GET", "/equipe/leitores", &cat, ""), 403);
    // Only the circulation permission opens the record.
    let record = format!("/equipe/leitores/{ana}");
    assert_status(&request(address, "GET", &record, &lei, ""), 403);

    let found = request(address, "GET", "/equipe/leitores?q=silva", &cir, "");
    assert_status(&found, 200);
    assert!(found.contains(&format!("href=\"/equipe/leitores/{ana}\">Silva, Ana")));
    // The list opens compact; the full view adds counts, never contact or CPF (§24.6).
    assert!(found.contains(r#"data-zoom="compact" data-zoom-screen="patrons""#));
    assert!(found.contains("No loans") && found.contains("No holds"));
    assert!(found.contains("In good standing"));
    for personal in ["ana@example.org", "982.247", "52998224725"] {
        assert!(!found.contains(personal), "{personal}");
    }
    let full = format!("{}; elzevir_zoom_patrons=full\r\n", cir.trim_end());
    let zoomed = request(address, "GET", "/equipe/leitores?q=silva", &full, "");
    assert!(zoomed.contains(r#"data-zoom="full" data-zoom-screen="patrons""#));
    // A card number found alone goes straight to the record.
    let scanned = request(address, "GET", "/equipe/leitores?q=000123", &cir, "");
    assert_status(&scanned, 303);
    assert!(
        scanned.contains(&format!("location: {record}")),
        "{scanned}"
    );
    let nothing = request(address, "GET", "/equipe/leitores?q=zz", &cir, "");
    assert!(nothing.contains("No patron found."));

    let page = request(address, "GET", &record, &cir, "");
    assert_status(&page, 200);
    assert!(page.contains("***.982.247-**"));
    assert!(!page.contains("52998224725") && !page.contains("529.982.247-25"));
    assert!(page.contains("ana@example.org"));
    // The whole CPF only by the explicit button, logged (interface §18.4).
    let show = format!("formaction=\"/equipe/leitores/{ana}/cpf\" formnovalidate>Show ID number<");
    assert!(page.contains(&show), "{page}");
    let reveal = format!("/equipe/leitores/{ana}/cpf");
    let form = "Content-Type: application/x-www-form-urlencoded\r\n";
    let post_reveal =
        |who: &str, body: &str| request(address, "POST", &reveal, &format!("{who}{form}"), body);
    assert_status(&post_reveal(&cir, "csrf=forged"), 403);
    assert_status(&post_reveal(&lei, "csrf=forged"), 403);
    let shown = post_reveal(&cir, &format!("csrf={}&barcode=&desk=1", csrf(&page)));
    assert_status(&shown, 200);
    assert!(shown.contains("529.982.247-25"), "{shown}");
    assert!(!shown.contains("Show ID number"));
    assert!(
        shown
            .to_ascii_lowercase()
            .contains("cache-control: no-store")
    );
    // The home page links to patrons only for who may see them.
    assert!(request(address, "GET", "/equipe", &cir, "").contains("href=\"/equipe/leitores\""));
    assert!(!request(address, "GET", "/equipe", &cat, "").contains("href=\"/equipe/leitores\""));
    drop(server);

    let store = open(data.path());
    let viewed: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM audit_log a JOIN staff_accounts s ON s.id = a.actor
                 WHERE a.kind = 'patrons.view' AND s.login = 'cir'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    // The first opening and the one that showed the CPF.
    assert_eq!(viewed, 2);
    let revealed: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM audit_log a JOIN staff_accounts s ON s.id = a.actor
                 WHERE a.kind = 'patrons.reveal_cpf' AND s.login = 'cir'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(revealed, 1);
}

#[test]
fn categories_are_created_with_months_or_a_date_by_who_manages_patrons() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let lei = sign_in(address, "lei");
    assert_status(
        &request(address, "GET", "/equipe/leitores/categorias", &cir, ""),
        403,
    );
    let page = request(address, "GET", "/equipe/leitores/categorias", &lei, "");
    assert_status(&page, 200);
    assert!(page.contains("1 patron"));
    let token = csrf(&page).to_owned();
    let form = format!("{lei}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |body: String| {
        request(
            address,
            "POST",
            "/equipe/leitores/categorias",
            &form,
            &format!("csrf={token}&{body}"),
        )
    };
    let created = post("action=create&name=Projeto&months=&until=2026-12-31".to_owned());
    assert_status(&created, 303);
    let both = post("action=create&name=Outra&months=6&until=2026-12-31".to_owned());
    assert_status(&both, 422);
    assert!(both.contains("either 1 to 999 months or a fixed date"));
    let same_name = post("action=create&name=Estudante&months=6&until=".to_owned());
    assert_status(&same_name, 409);
    let page = request(address, "GET", "/equipe/leitores/categorias", &lei, "");
    assert!(page.contains("value=\"Projeto\""));
    assert!(page.contains("value=\"2026-12-31\""));
}

#[test]
fn additional_fields_are_defined_by_who_manages_patrons() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let lei = sign_in(address, "lei");
    assert_status(
        &request(address, "GET", "/equipe/leitores/campos", &cir, ""),
        403,
    );
    let page = request(address, "GET", "/equipe/leitores/campos", &lei, "");
    assert_status(&page, 200);
    let token = csrf(&page).to_owned();
    let form = format!("{lei}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |body: &str| {
        request(
            address,
            "POST",
            "/equipe/leitores/campos",
            &form,
            &format!("csrf={token}&{body}"),
        )
    };
    let created = post(
        "action=create&name=Shift&kind=list&category=1&unique=1&printed_on_cards=1&new_options=Morning%0D%0AEvening",
    );
    assert_status(&created, 303);
    let page = request(address, "GET", "/equipe/leitores/campos", &lei, "");
    assert!(page.contains("value=\"Shift\"") && page.contains("value=\"Evening\""));
    assert!(page.contains("name=\"unique\" value=\"1\" checked"));
    assert!(page.contains("name=\"printed_on_cards\" value=\"1\" checked"));
    let empty = post("action=create&name=Grade&kind=list&category=0");
    assert_status(&empty, 422);
    assert!(empty.contains("1 to 200 options"));
    let same_name = post("action=create&name=Shift&kind=text&category=0");
    assert_status(&same_name, 409);
    let forged = request(
        address,
        "POST",
        "/equipe/leitores/campos",
        &form,
        "csrf=wrong&action=create&name=Other&kind=text&category=0",
    );
    assert_status(&forged, 403);
}

#[test]
fn additional_values_are_typed_on_the_form_shown_on_the_record_and_searched() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let lei = sign_in(address, "lei");
    let page = request(address, "GET", "/equipe/leitores/campos", &lei, "");
    let token = csrf(&page).to_owned();
    let form = format!("{lei}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |path: &str, body: &str| {
        request(
            address,
            "POST",
            path,
            &form,
            &format!("csrf={token}&{body}"),
        )
    };
    let fields = "/equipe/leitores/campos";
    assert_status(
        &post(
            fields,
            "action=create&name=Shift&kind=list&category=0&searchable=1&new_options=Morning%0D%0AEvening",
        ),
        303,
    );
    assert_status(
        &post(
            fields,
            "action=create&name=School&kind=text&category=0&required=1",
        ),
        303,
    );
    // Field 1 is Shift, with options 1 and 2; field 2 is School.
    let patron = "cardnumber=000300&surname=Souza&branch=1&category=1&expires=";
    let missing = post("/equipe/leitores/novo", &format!("{patron}&extra.1.0=2"));
    assert_status(&missing, 422);
    assert!(missing.contains("A required field (marked below) has no value."));
    assert!(missing.contains("aria-invalid=\"true\""));
    // What was chosen comes back chosen.
    assert!(missing.contains("<option value=\"2\" selected>Evening</option>"));
    let added = post(
        "/equipe/leitores/novo",
        &format!("{patron}&extra.1.0=2&extra.2.0=Escola+Fict%C3%ADcia"),
    );
    assert_status(&added, 303);
    let found = request(address, "GET", "/equipe/leitores?q=evening", &lei, "");
    assert!(found.contains("Souza"));
    let cir = sign_in(address, "cir");
    let id = added
        .lines()
        .find_map(|line| line.strip_prefix("location: /equipe/leitores/"))
        .and_then(|rest| rest.split('/').next())
        .unwrap()
        .to_owned();
    let record = request(address, "GET", &format!("/equipe/leitores/{id}"), &cir, "");
    assert!(record.contains("<dt>Shift</dt><dd>Evening</dd>"));
    assert!(record.contains("<dt>School</dt><dd>Escola Fictícia</dd>"));
}

#[test]
fn a_patron_is_enrolled_and_edited_on_the_form() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (server, address) = start(data.path());
    let lei = sign_in(address, "lei");
    let cir = sign_in(address, "cir");
    assert_status(
        &request(address, "GET", "/equipe/leitores/novo", &cir, ""),
        403,
    );
    let page = request(address, "GET", "/equipe/leitores/novo", &lei, "");
    assert_status(&page, 200);
    assert!(page.contains("Biblioteca Central") && page.contains("Estudante"));
    let token = csrf(&page).to_owned();
    let form = format!("{lei}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |path: &str, body: &str| {
        request(
            address,
            "POST",
            path,
            &form,
            &format!("csrf={token}&{body}"),
        )
    };
    let fields = "surname=Souza&first_name=Bruno&branch=1&category=1&expires=&history_kept=1";
    let bad_cpf = post(
        "/equipe/leitores/novo",
        &format!("cardnumber=000200&cpf=111.111.111-11&{fields}"),
    );
    assert_status(&bad_cpf, 422);
    assert!(bad_cpf.contains("This is not a valid ID number"));
    // What was typed comes back in the form.
    assert!(bad_cpf.contains("value=\"Souza\""));
    let same_card = post(
        "/equipe/leitores/novo",
        &format!("cardnumber=000123&{fields}"),
    );
    assert_status(&same_card, 409);
    let added = post(
        "/equipe/leitores/novo",
        &format!("cardnumber=000200&cpf=000.000.006-04&{fields}"),
    );
    assert_status(&added, 303);
    let location = added
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap()
        .to_owned();
    let edit = location.trim_end_matches("?saved=1").to_owned();
    assert_ne!(edit, format!("/equipe/leitores/{ana}/editar"));
    let page = request(address, "GET", &location, &lei, "");
    assert_status(&page, 200);
    // Only the edit form shows the whole CPF.
    assert!(page.contains("value=\"00000000604\""));
    assert!(page.contains("name=\"history_kept\" value=\"1\" checked"));
    let row_version = "row_version=1";
    let changed = post(
        &edit,
        &format!(
            "{row_version}&cardnumber=000200&cpf=&surname=Souza&first_name=Bruno&branch=1&category=1&expires=2030-01-31&phone=4499"
        ),
    );
    assert_status(&changed, 303);
    let stale = post(
        &edit,
        &format!(
            "{row_version}&cardnumber=000200&surname=Souza&branch=1&category=1&expires=2030-01-31"
        ),
    );
    assert_status(&stale, 409);
    assert!(stale.contains("Someone changed this patron"));
    drop(server);

    let store = open(data.path());
    let (phone, expires, cpf): (String, String, Option<String>) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT phone, expires, cpf FROM patrons WHERE cardnumber = '000200'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .unwrap();
    assert_eq!(
        (phone.as_str(), expires.as_str(), cpf),
        ("4499", "2030-01-31", None)
    );
    let views: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM audit_log WHERE kind = 'patrons.view'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(views, 1);
}

#[test]
fn a_patron_is_exported_then_anonymized_from_the_edit_form() {
    // docs/specs/circulation/lgpd.md, items 6 and 11.
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (server, address) = start(data.path());
    let lei = sign_in(address, "lei");
    let cir = sign_in(address, "cir");
    let edit = format!("/equipe/leitores/{ana}/editar");
    let action = format!("/equipe/leitores/{ana}/anonimizar");
    let page = request(address, "GET", &edit, &lei, "");
    assert!(page.contains(&format!("action=\"{action}\"")));
    let token = csrf(&page).to_owned();
    let post = |who: &str, body: &str| {
        request(
            address,
            "POST",
            &action,
            &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}{body}"),
        )
    };
    assert_status(&post(&cir, "&confirm=1"), 403);
    // Item 11: the copy of the data comes first, as a download.
    let export = format!("/equipe/leitores/{ana}/exportar");
    assert!(page.contains(&format!("action=\"{export}\"")));
    let download = |who: &str| {
        request(
            address,
            "POST",
            &export,
            &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}"),
        )
    };
    assert_status(&download(&cir), 403);
    let copy = download(&lei);
    assert_status(&copy, 200);
    assert!(copy.contains(&format!(
        "content-disposition: attachment; filename=\"leitor-{ana}.json\""
    )));
    assert!(copy.contains("\"cardnumber\": \"000123\"") && copy.contains("\"patrons.export\""));
    let unconfirmed = post(&lei, "");
    assert_status(&unconfirmed, 422);
    assert!(unconfirmed.contains("Tick the box to confirm."));
    let done = post(&lei, "&confirm=1");
    assert_status(&done, 303);
    assert!(done.contains("location: /equipe/leitores?anonimizado=1"));
    assert!(
        request(address, "GET", "/equipe/leitores?anonimizado=1", &lei, "")
            .contains("The patron was anonymized.")
    );
    assert_status(
        &request(address, "GET", &format!("/equipe/leitores/{ana}"), &cir, ""),
        404,
    );
    assert!(!request(address, "GET", "/equipe/leitores?q=silva", &cir, "").contains("Silva, Ana"));
    assert_status(&post(&lei, "&confirm=1"), 404);
    assert_status(&download(&lei), 404);
    drop(server);
}

/// An Item "0001" of "Dom Casmurro" at the Anexo branch, and rules that lend for a week.
fn stock(data: &Path) {
    let store = open(data);
    for (table, code, name) in [
        (CodeTable::Branch, "B2", "Anexo"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        );
    }
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        &store,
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
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: ItemData {
                barcode: Some("0001".to_owned()),
                ..ItemData::new("B2", "P1")
            },
        }))),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("maxissueqty".to_owned(), Some("5".to_owned())),
                ("issuelength".to_owned(), Some("7".to_owned())),
            ],
        })),
    );
    store.shutdown().unwrap();
}

/// The branch the desk select starts at.
fn selected_desk(page: &str) -> &str {
    page.split_once("\" selected>")
        .unwrap()
        .0
        .rsplit_once("value=\"")
        .unwrap()
        .1
}

#[test]
fn an_item_is_lent_renewed_and_returned_from_the_patrons_side_of_the_wall() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let lei = sign_in(address, "lei");
    let record = format!("/equipe/leitores/{ana}");
    let action = format!("{record}/circulacao");
    let page = request(address, "GET", &record, &cir, "");
    assert_status(&page, 200);
    assert!(page.contains("No loans."));
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |op: &str, barcode: &str| {
        request(
            address,
            "POST",
            &action,
            &form,
            &format!("csrf={token}&op={op}&barcode={barcode}&desk={desk}"),
        )
    };

    let lent = post("lend", "0001");
    assert_status(&lent, 200);
    assert!(lent.contains("Lent until"), "{lent}");
    assert!(lent.contains("loan-new") && lent.contains("Dom Casmurro"));
    // The loan card crosses to the catalogue with the barcode alone (interface §24.4).
    assert!(
        lent.contains(r#"class="loan-title" href="/equipe/acervo?q=0001" data-cross="#),
        "{lent}"
    );
    assert!(lent.contains("urgency-ok") && lent.contains("In good standing"));
    // The record opens full; the zoom this browser chose last wins.
    assert!(lent.contains(r#"data-zoom="full""#));
    let compact = format!("{}; elzevir_zoom_patron=compact\r\n", cir.trim_end());
    let zoomed = request(address, "GET", &record, &compact, "");
    assert!(zoomed.contains(r#"data-zoom="compact""#), "{zoomed}");
    let odd = format!("{}; elzevir_zoom_patron=huge\r\n", cir.trim_end());
    assert!(request(address, "GET", &record, &odd, "").contains(r#"data-zoom="full""#));
    // No rule gives renewals.
    let renewed = post("renew%3A0001", "");
    assert_status(&renewed, 422);
    assert!(renewed.contains("This loan has no renewals left."));
    let again = post("lend", "0001");
    assert_status(&again, 422);
    // The Item belongs at the annex, so the desk sends it there.
    let back = post("return%3A0001", "");
    assert_status(&back, 200);
    assert!(back.contains("Returned: 0001.") && back.contains("Send it to Anexo."));
    assert!(back.contains("No loans."));
    // The circulation permission and the session's token are both needed.
    let forged = request(
        address,
        "POST",
        &action,
        &form,
        &format!("csrf=forged&op=lend&barcode=0001&desk={desk}"),
    );
    assert_status(&forged, 403);
    assert_status(
        &request(
            address,
            "POST",
            &action,
            &format!("{lei}Content-Type: application/x-www-form-urlencoded\r\n"),
            "csrf=x&op=lend&desk=1",
        ),
        403,
    );

    // The checkin desk shows what happened, and nothing about the patron.
    let desk_page = request(address, "GET", "/equipe/circulacao/devolucao", &cir, "");
    assert_status(&desk_page, 200);
    post("lend", "0001");
    let scanned = request(
        address,
        "POST",
        "/equipe/circulacao/devolucao",
        &form,
        &format!("csrf={token}&barcode=0001&desk={desk}"),
    );
    assert_status(&scanned, 200);
    assert!(scanned.contains("Returned: 0001."));
    assert!(!below_header(&scanned).contains("Silva") && !scanned.contains("000123"));
    let unknown = request(
        address,
        "POST",
        "/equipe/circulacao/devolucao",
        &form,
        &format!("csrf={token}&barcode=9999&desk={desk}"),
    );
    assert_status(&unknown, 422);
    drop(server);
}

/// The value of the first hidden field `name` in a page.
/// The page after the staff header, whose guided search names a "Silva" in its example
/// (interface §22 item 15); the header itself holds nothing of a patron.
fn below_header(page: &str) -> &str {
    page.split_once("</header>").map_or(page, |(_, rest)| rest)
}

fn hidden<'a>(page: &'a str, name: &str) -> &'a str {
    page.split_once(&format!("name=\"{name}\" value=\""))
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

#[test]
fn an_item_is_lent_from_its_pill_and_the_arrow_crosses_the_wall() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let cat = sign_in(address, "cat");
    let catalog = request(address, "GET", "/equipe/acervo", &cir, "");
    assert_status(&catalog, 200);
    assert!(catalog.contains("class=\"lend-box\""), "{catalog}");
    // Without the circulation permission there is nothing to lend.
    let browsing = request(address, "GET", "/equipe/acervo", &cat, "");
    assert!(!browsing.contains("lend-box"));
    let (token, instance, item) = (
        csrf(&catalog).to_owned(),
        hidden(&catalog, "instance").to_owned(),
        hidden(&catalog, "item").to_owned(),
    );
    let form =
        format!("{cir}Content-Type: application/x-www-form-urlencoded\r\nHX-Request: true\r\n");
    let check_out = |cardnumber: &str| {
        request(
            address,
            "POST",
            "/equipe/acervo/emprestar",
            &form,
            &format!("csrf={token}&instance={instance}&item={item}&cardnumber={cardnumber}"),
        )
    };
    let unknown = check_out("999999");
    assert_status(&unknown, 200);
    assert!(unknown.contains("No patron has this card number.") && unknown.contains(" open>"));

    let lent = check_out("000123");
    assert_status(&lent, 200);
    assert!(lent.contains("class=\"pill-due\""), "{lent}");
    let arrow = format!("/equipe/circulacao/exemplar/{item}");
    assert!(lent.contains(&format!("href=\"{arrow}\"")));
    // The catalog shows the loan and its due date, and nothing of the patron.
    let browsing = request(address, "GET", "/equipe/acervo", &cat, "");
    assert!(browsing.contains("On loan") && browsing.contains("pill-due"));
    assert!(
        !browsing.contains(&arrow)
            && !below_header(&browsing).contains("Silva")
            && !browsing.contains("000123")
    );
    assert!(!below_header(&request(address, "GET", "/equipe/acervo", &cir, "")).contains("Silva"));
    // The arrow asks the server who has the Item, with the circulation permission only.
    let crossed = request(address, "GET", &arrow, &cir, "");
    assert_status(&crossed, 303);
    assert!(
        crossed.contains(&format!("location: /equipe/leitores/{ana}")),
        "{crossed}"
    );
    assert_status(&request(address, "GET", &arrow, &cat, ""), 403);
    // Lent already: the pill stays yellow and offers no box.
    let again = check_out("000123");
    assert!(!again.contains("lend-box"));
    drop(server);
}

/// Lends "0001" to Ana on 2 November and takes it back on 19 November, ten days late at
/// 0.50 a day: a fine of 5.00.
fn late_return(data: &Path, ana: i64) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("fine".to_owned(), Some("0.50".to_owned())),
                ("chargeperiod".to_owned(), Some("1".to_owned())),
            ],
        })),
    );
    let at = |day: &str| -> jiff::Zoned { format!("{day}[America/Sao_Paulo]").parse().unwrap() };
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(ana),
            barcode: "0001".to_owned(),
            desk: BranchId(1),
            on_site: false,
            confirmed: true,
            at: at("2026-11-02T10:00:00-03:00"),
        })),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "0001".to_owned(),
            desk: BranchId(1),
            at: at("2026-11-19T10:00:00-03:00"),
            record_local_use: false,
        })),
    );
    store.shutdown().unwrap();
}

#[test]
fn the_account_shows_the_fine_and_takes_payments_write_offs_and_settlements() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    late_return(data.path(), ana);
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert_status(&page, 200);
    assert!(
        page.contains("Owes 5.00.") && page.contains("Overdue fine · 0001"),
        "{page}"
    );
    let line = value_of(&page, "line");
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let action = format!("{record}/conta");
    let post = |body: &str| {
        request(
            address,
            "POST",
            &action,
            &form,
            &format!("csrf={token}&desk={desk}&{body}"),
        )
    };
    assert_status(&post("op=pay&amount=abc"), 422);
    let over = post(&format!("op=pay&amount=6&line={line}"));
    assert_status(&over, 422);
    assert!(over.contains("more than what is owed"));
    let paid = post("op=pay&amount=2%2C50");
    assert_status(&paid, 200);
    assert!(paid.contains("Paid 2.50. The patron owes 2.50."), "{paid}");
    let written = post(&format!("op=writeoff&amount=2.50&line={line}"));
    assert_status(&written, 200);
    assert!(written.contains("Wrote off 2.50. The patron owes 0.00."));
    assert!(!written.contains("Owes ") && !written.contains("name=\"amount\""));
    // The newest credit, the write-off, is voided once with a note (account.md, items 28 to 32).
    let credit = value_of(&written, "void");
    let voided = post(&format!("void={credit}&note=Engano"));
    assert_status(&voided, 200);
    assert!(
        voided.contains("Voided 2.50. The patron owes 2.50.") && voided.contains("(void)"),
        "{voided}"
    );
    assert!(!voided.contains(&format!("name=\"void\" value=\"{credit}\"")));
    let twice = post(&format!("void={credit}"));
    assert_status(&twice, 422);
    assert!(twice.contains("void already"), "{twice}");
    // The fine owes again; it is settled by replacement, then compensation (item 34).
    let replaced = post("op=replacement&amount=2");
    assert!(replaced.contains("Settled 2.00 by replacement. The patron owes 0.50."));
    assert!(
        replaced.contains("<td>Settled by replacement</td>"),
        "{replaced}"
    );
    let compensated = post("op=compensation&amount=0.50");
    assert!(compensated.contains("Settled 0.50 by compensation. The patron owes 0.00."));
    // Each credit has a receipt (receipts.md, items 1 and 6); a debit has none.
    let receipt = format!("{record}/conta/{credit}/recibo");
    assert!(compensated.contains(&format!("href=\"{receipt}\" target=\"_blank\"")));
    let pdf = request_bytes(address, &receipt, &cir);
    assert!(String::from_utf8_lossy(&pdf).starts_with("HTTP/1.0 200"));
    assert!(pdf.windows(5).any(|w| w == b"%PDF-"));
    let debit = request_bytes(address, &format!("{record}/conta/{line}/recibo"), &cir);
    assert!(String::from_utf8_lossy(&debit).starts_with("HTTP/1.0 404"));
    // The token and the circulation permission are needed.
    assert_status(
        &request(
            address,
            "POST",
            &action,
            &form,
            &format!("csrf=forged&desk={desk}&op=pay&amount=1"),
        ),
        403,
    );
    drop(server);
}

/// The value of the first `name` button or box on the page.
fn value_of(page: &str, name: &str) -> String {
    let after = page
        .split_once(&format!("name=\"{name}\" value=\""))
        .unwrap()
        .1;
    after.split_once('"').unwrap().0.to_owned()
}

/// Lends 0001 to Ana and runs the overdue notices with a level that restricts her and
/// prints a notice.
fn restricted_for_overdues(data: &Path, ana: i64) {
    let store = open(data);
    let at = |day: &str| -> jiff::Zoned { format!("{day}[America/Sao_Paulo]").parse().unwrap() };
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(ana),
            barcode: "0001".to_owned(),
            desk: BranchId(1),
            on_site: false,
            confirmed: true,
            at: at("2026-11-02T10:00:00-03:00"),
        })),
    );
    let category: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT category_id FROM patrons WHERE id = ?1",
                [ana],
                |row| row.get(0),
            )
        })
        .unwrap();
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetOverdueNoticeRule(
            OverdueNoticeRule {
                branch: None,
                category: PatronCategoryId(category),
                levels: vec![OverdueLevel {
                    level: NoticeLevel::First,
                    delay: 1,
                    transports: Transports {
                        email: false,
                        print: true,
                    },
                    restrict: true,
                }],
            },
        )),
    );
    let due: String = store
        .readers()
        .read(|c| c.query_row("SELECT due FROM loans", [], |row| row.get(0)))
        .unwrap();
    let due: jiff::Zoned = due.parse().unwrap();
    let next_day = due.date().tomorrow().unwrap();
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::QueueOverdueNotices {
            at: at(&format!("{next_day}T10:00:00-03:00")),
        }),
    );
    store.shutdown().unwrap();
}

#[test]
fn a_restriction_for_overdues_is_shown_and_lifted_on_the_record() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    restricted_for_overdues(data.path(), ana);
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert_status(&page, 200);
    assert!(
        page.contains("Restricted for overdue items until the staff lift it.")
            && page.contains("name=\"lift\" value=\"OVERDUES\""),
        "{page}"
    );
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let action = format!("{record}/restricoes");
    // The whole record's form comes along with the button.
    let body = |lift: &str| format!("csrf={token}&desk={desk}&barcode=&lift={lift}");
    assert_status(
        &request(address, "POST", &action, &form, &body("NONE")),
        400,
    );
    let lifted = request(address, "POST", &action, &form, &body("OVERDUES"));
    assert_status(&lifted, 200);
    assert!(lifted.contains("Restriction lifted.") && !lifted.contains("name=\"lift\""));
    let again = request(address, "POST", &action, &form, &body("OVERDUES"));
    assert_status(&again, 422);
    assert!(again.contains("The patron has no such restriction."));
    drop(server);
}

#[test]
fn printed_notices_are_listed_and_marked_as_sent() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    restricted_for_overdues(data.path(), ana);
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    assert!(
        request(address, "GET", "/equipe/barra", &cir, "").contains("/equipe/circulacao/avisos")
    );
    let page = request(address, "GET", "/equipe/circulacao/avisos", &cir, "");
    assert_status(&page, 200);
    assert!(
        page.contains("<h2>Overdue items at ") && page.contains("(0001), due "),
        "{page}"
    );
    let id = page
        .split_once("name=\"n\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned();
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let action = "/equipe/circulacao/avisos";
    let token = csrf(&page).to_owned();
    assert_status(
        &request(address, "POST", action, &form, &format!("csrf={token}&n=x")),
        400,
    );
    let marked = request(
        address,
        "POST",
        action,
        &form,
        &format!("csrf={token}&n={id}"),
    );
    assert_status(&marked, 303);
    let page = request(
        address,
        "GET",
        "/equipe/circulacao/avisos?marked=1",
        &cir,
        "",
    );
    assert!(
        page.contains("1 notice marked as sent.") && page.contains("No printed notice is waiting."),
        "{page}"
    );
    drop(server);
}

#[test]
fn the_checkout_slip_lists_loans_out_and_overdue_and_the_quick_slip_todays() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    restricted_for_overdues(data.path(), ana);
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert!(
        page.contains(&format!("href=\"{record}/recibo?rapido=1\"")),
        "{page}"
    );
    let lei = sign_in(address, "lei");
    assert_status(
        &request(address, "GET", &format!("{record}/recibo"), &lei, ""),
        403,
    );
    let slip = request(address, "GET", &format!("{record}/recibo"), &cir, "");
    assert_status(&slip, 200);
    let overdue = slip.split_once("<h2>Overdue</h2>").unwrap().1;
    assert!(overdue.contains("<code>0001</code>"), "{slip}");
    assert!(
        slip.contains("<h2>Checked out</h2>\n<p>None.</p>"),
        "{slip}"
    );
    // Lent weeks ago: nothing on the quick slip.
    let quick = request(
        address,
        "GET",
        &format!("{record}/recibo?rapido=1"),
        &cir,
        "",
    );
    assert!(
        quick.contains("<h1>Quick slip</h1>") && !quick.contains("<code>0001</code>"),
        "{quick}"
    );
    drop(server);
}

#[test]
fn holds_are_placed_listed_and_cancelled_on_the_record() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("3".to_owned()))],
        })),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert_status(&page, 200);
    assert!(
        page.contains("Place a hold") && page.contains(">Holds<"),
        "{page}"
    );
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let action = format!("{record}/reservas");
    let post = |body: &str| {
        request(
            address,
            "POST",
            &action,
            &form,
            &format!("csrf={token}&desk={desk}&{body}"),
        )
    };
    let placed = post(&format!("barcode=0001&level=record&pickup={desk}&op=place"));
    assert_status(&placed, 200);
    assert!(
        placed.contains("Hold placed, place 1 in the queue.")
            && placed.contains("1 hold")
            && placed.contains("Dom Casmurro"),
        "{placed}"
    );
    let again = post(&format!("barcode=0001&level=item&pickup={desk}&op=place"));
    assert_status(&again, 422);
    assert!(
        again.contains("as many holds on this record as allowed"),
        "{again}"
    );
    let hold = placed
        .split_once("value=\"cancel:")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned();
    // Suspended until a day, it keeps its place; resumed, it shows its place again.
    assert!(
        placed.contains(&format!("value=\"suspend:{hold}\"")),
        "{placed}"
    );
    let suspended = post(&format!("until-{hold}=2026-12-20&op=suspend:{hold}"));
    assert_status(&suspended, 200);
    assert!(
        suspended.contains("Hold updated.")
            && suspended.contains("Suspended until")
            && suspended.contains("place 1 in the queue")
            && suspended.contains(&format!("value=\"resume:{hold}\"")),
        "{suspended}"
    );
    assert_status(
        &post(&format!("until-{hold}=20/12/2026&op=suspend:{hold}")),
        400,
    );
    let resumed = post(&format!("until-{hold}=&op=resume:{hold}"));
    assert_status(&resumed, 200);
    assert!(
        resumed.contains("Place 1 in the queue") && !resumed.contains("Suspended"),
        "{resumed}"
    );
    let cancelled = post(&format!("op=cancel:{hold}"));
    assert_status(&cancelled, 200);
    assert!(cancelled.contains("Hold cancelled.") && !cancelled.contains("cancel:"));
    assert_status(
        &request(
            address,
            "POST",
            &action,
            &form,
            &format!("csrf=forged&desk={desk}&op=cancel:{hold}"),
        ),
        403,
    );
    drop(server);
}

#[test]
fn a_returned_item_is_set_aside_for_its_hold_at_the_checkin_desk() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("reservesallowed".to_owned(), Some("3".to_owned())),
                ("maxissueqty".to_owned(), Some("5".to_owned())),
                ("issuelength".to_owned(), Some("7".to_owned())),
            ],
        })),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let placed = request(
        address,
        "POST",
        &format!("{record}/reservas"),
        &form,
        &format!("csrf={token}&desk={desk}&barcode=0001&level=record&pickup={desk}&op=place"),
    );
    assert_status(&placed, 200);
    let scanned = request(
        address,
        "POST",
        "/equipe/circulacao/devolucao",
        &form,
        &format!("csrf={token}&barcode=0001&desk={desk}"),
    );
    assert_status(&scanned, 200);
    assert!(
        scanned.contains("It fills a hold to pick up at")
            && scanned.contains("Set aside for the hold"),
        "{scanned}"
    );
    // The checkin desk still shows nothing about the patron.
    assert!(!below_header(&scanned).contains("Silva") && !scanned.contains("000123"));
    let hold = hidden(&scanned, "hold").to_owned();
    let aside = request(
        address,
        "POST",
        "/equipe/circulacao/devolucao/reserva",
        &form,
        &format!("csrf={token}&hold={hold}&barcode=0001&desk={desk}"),
    );
    assert_status(&aside, 200);
    assert!(
        aside.contains("Put it on the hold shelf; it waits until"),
        "{aside}"
    );
    let shown = request(address, "GET", &record, &cir, "");
    assert!(shown.contains("Waiting until"), "{shown}");
    // The patron borrows it: the hold is filled and leaves the record.
    let lent = request(
        address,
        "POST",
        &format!("{record}/circulacao"),
        &form,
        &format!("csrf={token}&op=lend&barcode=0001&desk={desk}"),
    );
    assert_status(&lent, 200);
    assert!(
        lent.contains("Lent until") && !lent.contains("Waiting until"),
        "{lent}"
    );
    assert_status(
        &request(
            address,
            "POST",
            "/equipe/circulacao/devolucao/reserva",
            &form,
            &format!("csrf=forged&hold={hold}&barcode=0001&desk={desk}"),
        ),
        403,
    );
    drop(server);
}

/// docs/specs/catalog/inventory.md, items 10 to 13: the shelf is read on the inventory
/// screen, by who catalogues, and the report comes on the page or as CSV.
#[test]
fn the_shelf_is_read_on_the_inventory_screen() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let cir = sign_in(address, "cir");
    let path = "/equipe/acervo/inventario";
    assert_status(&request(address, "GET", path, &cir, ""), 403);
    let page = request(address, "GET", path, &cat, "");
    assert_status(&page, 200);
    assert!(page.contains("action=\"/equipe/acervo/inventario\"") && page.contains("Anexo"));
    assert!(
        request(address, "GET", "/equipe/barra", &cat, "").contains(&format!("href=\"{path}\""))
    );
    let token = csrf(&page).to_owned();
    let form = format!("{cat}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |body: &str| {
        request(
            address,
            "POST",
            path,
            &form,
            &format!("csrf={token}&{body}"),
        )
    };
    let nothing = post("seen_on=2026-11-26&barcodes=");
    assert_status(&nothing, 422);
    assert!(nothing.contains("Read at least one barcode"));
    let read = post("seen_on=2026-11-26&compare=1&barcodes=0001%0AZZZ%0A0001");
    assert_status(&read, 200);
    assert!(read.contains("2 read, 1 marked as seen, 1 expected on the shelf."));
    assert!(
        read.contains("Left out: 1 repeated, 0 too long, 0 with characters that do not print.")
    );
    assert!(read.contains("<td>ZZZ</td><td></td><td></td><td>no Item has this barcode</td>"));
    let csv = post("seen_on=2026-11-26&barcodes=ZZZ&as=csv");
    assert_status(&csv, 200);
    assert!(csv.contains("content-type: text/csv; charset=utf-8"));
    assert!(
        csv.contains("Barcode,Title,Call number,Problems\r\nZZZ,,,no Item has this barcode\r\n")
    );
    drop(server);
    let store = open(data.path());
    let seen: String = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT last_seen FROM items WHERE barcode = '0001'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(seen, "2026-11-26");
}

#[test]
fn the_staff_header_offers_only_permitted_scopes_and_dispatches_the_search() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let bar = request(address, "GET", "/equipe/barra?escopo=devolucao", &cir, "");
    assert_status(&bar, 200);
    assert!(
        bar.contains(r#"value="leitores""#)
            && bar.contains(r#"value="acervo""#)
            && checked(&bar, "devolucao")
            && bar.contains(r#"placeholder="Scan or type the item barcode…""#)
            && !bar.contains("/equipe/acervo/nova"),
        "{bar}"
    );
    let found = request(
        address,
        "GET",
        "/equipe/busca?escopo=leitores&q=Ana%20Silva",
        &cir,
        "",
    );
    assert_status(&found, 303);
    assert!(
        found.contains("location: /equipe/leitores?q=Ana%20Silva"),
        "{found}"
    );
    let scanned = request(
        address,
        "GET",
        "/equipe/busca?escopo=devolucao&q=0001",
        &cir,
        "",
    );
    assert!(
        scanned.contains("location: /equipe/circulacao/devolucao?codigo=0001"),
        "{scanned}"
    );
    let desk = request(
        address,
        "GET",
        "/equipe/circulacao/devolucao?codigo=0001",
        &cir,
        "",
    );
    assert!(desk.contains(r#"value="0001">"#), "{desk}");
    // Cataloguers see the catalog and "New record", never the patron side of the wall.
    let cat = sign_in(address, "cat");
    let bar = request(address, "GET", "/equipe/barra?escopo=leitores", &cat, "");
    assert!(
        bar.contains("/equipe/acervo/nova")
            && !bar.contains(r#"value="leitores""#)
            && !bar.contains("/equipe/leitores/novo")
            && checked(&bar, "acervo"),
        "{bar}"
    );
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/busca?escopo=leitores&q=Ana",
            &cat,
            "",
        ),
        403,
    );
    assert_status(
        &request(address, "GET", "/equipe/busca?escopo=nada&q=x", &cat, ""),
        400,
    );
    // Scopes still to come show as placeholders and lead nowhere yet.
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/busca?escopo=autoridades&q=x",
            &cat,
            "",
        ),
        404,
    );
    let lei = sign_in(address, "lei");
    let bar = request(address, "GET", "/equipe/barra", &lei, "");
    assert!(
        bar.contains("/equipe/leitores/novo") && !bar.contains(r#"value="devolucao""#),
        "{bar}"
    );
    drop(server);
}

/// Whether the header's scope radio `key` is the one checked.
fn checked(bar: &str, key: &str) -> bool {
    bar.split_once(&format!(r#"value="{key}""#))
        .and_then(|(_, rest)| rest.split_once('>'))
        .is_some_and(|(attributes, _)| attributes.ends_with(" checked"))
}

#[test]
fn the_patron_sees_their_loans_restriction_and_fines_on_the_opac() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    late_return(data.path(), ana);
    restricted_for_overdues(data.path(), ana);
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let page = request(address, "GET", "/conta", &patron, "");
    assert_status(&page, 200);
    for shown in [
        "One loan",
        "Dom Casmurro",
        "<code>0001</code>",
        "overdue",
        "blocked because of overdue items",
        // The open loan keeps accruing on the real clock, so only the returned one is exact.
        "You owe ",
        "Overdue fine · 0001</td><td class=\"account-money\">5.00</td>",
        "Fines are paid at the library desk.",
    ] {
        assert!(page.contains(shown), "{shown}: {page}");
    }
    // The patron reads; paying and lifting stay at the desk.
    for absent in [
        "name=\"line\"",
        "name=\"amount\"",
        "/equipe/leitores",
        "restricoes",
    ] {
        assert!(!page.contains(absent), "{absent}");
    }
}

/// Gives Ana an OPAC password and starts the server.
fn start_with_password(data: &Path, ana: i64) -> (Server, SocketAddr) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron: PatronId(ana),
            password_hash: Some(hash_password("leitura-segura").unwrap()),
        }),
    );
    store.shutdown().unwrap();
    start(data)
}

/// Signs Ana in on the OPAC and returns the `Cookie:` header line of her session.
fn patron_sign_in(address: SocketAddr) -> String {
    let form = request(address, "GET", "/conta/entrar", "", "");
    let cookie = session_cookie(&form, "elzevir_patron_csrf");
    let signed = request(
        address,
        "POST",
        "/conta/entrar",
        &format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={}&card=000123&password=leitura-segura", csrf(&form)),
    );
    assert_status(&signed, 303);
    format!("Cookie: {}\r\n", session_cookie(&signed, "elzevir_patron"))
}

#[test]
fn the_patron_renews_a_loan_on_the_opac_while_renewals_are_left() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("renewalsallowed".to_owned(), Some("1".to_owned())),
                ("renewalperiod".to_owned(), Some("7".to_owned())),
            ],
        })),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(ana),
            barcode: "0001".to_owned(),
            desk: BranchId(1),
            on_site: false,
            confirmed: true,
            at: "2026-11-19T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        })),
    );
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let page = request(address, "GET", "/conta", &patron, "");
    assert!(page.contains("One renewal left"), "{page}");
    assert!(page.contains("action=\"/conta/renovar\""));
    let token = csrf(&page).to_owned();
    let renew = |token: &str, barcode: &str| {
        request(
            address,
            "POST",
            "/conta/renovar",
            &format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&barcode={barcode}"),
        )
    };
    assert_status(&renew("forged", "0001"), 403);
    let renewed = renew(&token, "0001");
    assert_status(&renewed, 303);
    assert!(
        renewed.contains("location: /conta?renovado=0001#loans-title"),
        "{renewed}"
    );
    let page = request(address, "GET", "/conta?renovado=0001", &patron, "");
    assert!(
        page.contains("Renewed “Dom Casmurro”; it is now due 2026-12-03."),
        "{page}"
    );
    assert!(page.contains("No renewals left"));
    assert!(!page.contains("action=\"/conta/renovar\""));

    let again = renew(&token, "0001");
    assert!(
        again.contains("location: /conta?recusa=too_many"),
        "{again}"
    );
    let page = request(address, "GET", "/conta?recusa=too_many", &patron, "");
    assert!(page.contains("This loan has no renewals left."));
    let unknown = renew(&token, "9999");
    assert!(unknown.contains("recusa=no_loan"), "{unknown}");
    // Without a patron session the renewal leads to the sign-in form.
    let visitor = request(
        address,
        "POST",
        "/conta/renovar",
        "Content-Type: application/x-www-form-urlencoded\r\n",
        &format!("csrf={token}&barcode=0001"),
    );
    assert_status(&visitor, 303);
    assert!(visitor.contains("location: /conta/entrar"));
}

/// The value of the first `selected` option of the page.
fn selected_option(page: &str) -> &str {
    page.split_once("\" selected>")
        .unwrap()
        .0
        .rsplit_once("value=\"")
        .unwrap()
        .1
}

#[test]
fn the_patron_places_and_cancels_a_hold_from_the_opac_record() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("3".to_owned()))],
        })),
    );
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    // The cached record page offers the same link to everyone and nothing of the patron.
    let record = request(address, "GET", "/record/1", "", "");
    assert_status(&record, 200);
    assert!(
        record.contains("href=\"/conta/reservar/1\"") && record.contains("Dom Casmurro"),
        "{record}"
    );
    let visitor = request(address, "GET", "/conta/reservar/1", "", "");
    assert_status(&visitor, 303);
    assert!(visitor.contains("location: /conta/entrar"));

    let patron = patron_sign_in(address);
    let signed_record = request(address, "GET", "/record/1", &patron, "");
    assert!(!signed_record.contains("Ana") && !signed_record.contains("000123"));
    let form = request(address, "GET", "/conta/reservar/1", &patron, "");
    assert_status(&form, 200);
    assert!(
        form.contains("no-store") && form.contains("Confirm hold"),
        "{form}"
    );
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |path: &str, body: &str| request(address, "POST", path, &headers, body);
    assert_status(
        &post("/conta/reservar/1", &format!("csrf=forged&pickup={pickup}")),
        403,
    );
    let placed = post(
        "/conta/reservar/1",
        &format!("csrf={token}&pickup={pickup}"),
    );
    assert_status(&placed, 303);
    assert!(
        placed.contains("location: /conta?aviso=reserva#holds-title"),
        "{placed}"
    );
    let again = post(
        "/conta/reservar/1",
        &format!("csrf={token}&pickup={pickup}"),
    );
    assert_status(&again, 422);
    assert!(
        again.contains("You already have a hold on this record."),
        "{again}"
    );
    let page = request(address, "GET", "/conta?aviso=reserva", &patron, "");
    assert!(
        page.contains("Hold placed.") && page.contains("1 hold") && page.contains("Place 1"),
        "{page}"
    );
    let cancel = page
        .split_once("action=\"/conta/reservas/")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned();
    suspend_and_resume_on_the_opac(
        &post,
        &|path| request(address, "GET", path, &patron, ""),
        &page,
        &cancel,
        &token,
    );
    // Another patron's hold, or one that does not exist, changes nothing.
    let unknown = post("/conta/reservas/9999/suspender", &format!("csrf={token}"));
    assert!(unknown.contains("location: /conta\r\n"), "{unknown}");
    let cancelled = post(
        &format!("/conta/reservas/{cancel}"),
        &format!("csrf={token}"),
    );
    assert_status(&cancelled, 303);
    let page = request(
        address,
        "GET",
        "/conta?aviso=reserva_cancelada",
        &patron,
        "",
    );
    assert!(
        page.contains("Hold cancelled.") && page.contains("You have no holds."),
        "{page}"
    );
}

/// Suspends the hold of `cancel` (its cancel path) until a day, then resumes it, on the
/// OPAC (item 25a).
fn suspend_and_resume_on_the_opac(
    post: &dyn Fn(&str, &str) -> String,
    get: &dyn Fn(&str) -> String,
    page: &str,
    cancel: &str,
    token: &str,
) {
    let id = cancel.split_once('/').unwrap().0;
    let suspend = format!("/conta/reservas/{id}/suspender");
    assert!(page.contains(&suspend), "{page}");
    assert_status(&post(&suspend, "csrf=forged&until="), 403);
    assert_status(
        &post(&suspend, &format!("csrf={token}&until=20/12/2026")),
        400,
    );
    let suspended = post(&suspend, &format!("csrf={token}&until=2026-12-20"));
    assert!(
        suspended.contains("location: /conta?aviso=reserva_suspensa#holds-title"),
        "{suspended}"
    );
    let page = get("/conta?aviso=reserva_suspensa");
    let resume = format!("/conta/reservas/{id}/retomar");
    assert!(
        page.contains("Hold suspended.")
            && page.contains("Suspended until")
            && page.contains(&resume)
            && !page.contains(&suspend),
        "{page}"
    );
    let resumed = post(&resume, &format!("csrf={token}"));
    assert!(resumed.contains("aviso=reserva_retomada"), "{resumed}");
    let page = get("/conta?aviso=reserva_retomada");
    assert!(
        page.contains("Hold resumed.") && page.contains("Place 1") && page.contains(&suspend),
        "{page}"
    );
}

#[test]
fn the_patron_chooses_whether_returns_are_kept_in_their_history() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let page = request(address, "GET", "/conta", &patron, "");
    assert!(
        page.contains("does not keep a record") && page.contains("Keep my reading history"),
        "{page}"
    );
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let choose = |body: String| request(address, "POST", "/conta/historico", &headers, &body);
    assert_status(&choose("csrf=forged&keep=1".to_owned()), 403);
    let kept = choose(format!("csrf={}&keep=1", csrf(&page)));
    assert_status(&kept, 303);
    assert!(kept.contains("aviso=historico_sim"), "{kept}");
    let page = request(address, "GET", "/conta?aviso=historico_sim", &patron, "");
    assert!(
        page.contains("From now on, the items you return are kept")
            && page.contains("Stop keeping my reading history"),
        "{page}"
    );
    let stopped = choose(format!("csrf={}", csrf(&page)));
    assert!(stopped.contains("aviso=historico_nao"), "{stopped}");
}

// The patron's account through the REST API (docs/specs/opac/api.md, items 8 to 17).

/// Calls the API with an optional bearer token and JSON body; returns the status, the
/// head and the JSON body (`null` when empty). `operation` is the documented path the
/// answer is checked against.
fn api(
    address: SocketAddr,
    method: &str,
    uri: &str,
    operation: &str,
    token: Option<&str>,
    body: &str,
) -> (u16, String, serde_json::Value) {
    let bearer = token.map_or_else(String::new, |token| {
        format!("Authorization: Bearer {token}\r\n")
    });
    let headers = format!("Content-Type: application/json\r\n{bearer}");
    let response = request(address, method, uri, &headers, body);
    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    let status: u16 = head.split(' ').nth(1).unwrap().parse().unwrap();
    let body = if body.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(body).unwrap()
    };
    if status != 204 {
        contract::check(operation, &method.to_ascii_lowercase(), status, &body);
    }
    (status, head.to_ascii_lowercase(), body)
}

const TOKENS: &str = "/api/v1/patron/tokens";

fn api_token(address: SocketAddr) -> String {
    let (status, head, body) = api(
        address,
        "POST",
        TOKENS,
        TOKENS,
        None,
        r#"{"card": " 000123 ", "password": "leitura-segura"}"#,
    );
    assert_eq!(status, 201, "{body}");
    assert!(head.contains("cache-control: no-store"), "{head}");
    assert_eq!(body.get("expires_in"), Some(&1800.into()));
    body.get("token").unwrap().as_str().unwrap().to_owned()
}

#[test]
fn the_patron_reads_the_account_and_renews_a_loan_through_the_api() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    late_return(data.path(), ana);
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("renewalsallowed".to_owned(), Some("1".to_owned())),
                ("renewalperiod".to_owned(), Some("7".to_owned())),
            ],
        })),
    );
    // Lent now, as the server reads the real clock: the loan is not overdue.
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(ana),
            barcode: "0001".to_owned(),
            desk: BranchId(1),
            on_site: false,
            confirmed: true,
            at: jiff::Zoned::now()
                .with_time_zone(jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap()),
        })),
    );
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let account = "/api/v1/patron/account";
    let (status, head, _) = api(address, "GET", account, account, None, "");
    assert_eq!(status, 401);
    assert!(head.contains("www-authenticate: bearer"), "{head}");
    let (status, _, _) = api(address, "GET", account, account, Some("forged"), "");
    assert_eq!(status, 401);
    let (status, _, _) = api(address, "POST", TOKENS, TOKENS, None, "{not json");
    assert_eq!(status, 400);

    let token = api_token(address);
    let me = Some(token.as_str());
    let (status, head, body) = api(address, "GET", account, account, me, "");
    assert_eq!(status, 200);
    assert!(head.contains("cache-control: no-store"));
    assert_eq!(
        (&body["name"], &body["card"], &body["expires"]),
        (&"Ana Silva".into(), &"000123".into(), &"2027-01-31".into())
    );
    assert!(!body.to_string().contains("529"), "no CPF: {body}");
    let debts = "/api/v1/patron/debts";
    let (_, _, lines) = api(address, "GET", debts, debts, me, "");
    assert!(
        lines
            .as_array()
            .unwrap()
            .iter()
            .any(|line| line["kind"] == "overdue" && line["amount"] == 500),
        "{lines}"
    );

    let loans = "/api/v1/patron/loans";
    let (_, _, list) = api(address, "GET", loans, loans, me, "");
    let loan = list
        .as_array()
        .unwrap()
        .iter()
        .find(|loan| loan["renewals_left"] == 1);
    let item = loan.unwrap()["item"].as_i64().unwrap();
    let renewal = "/api/v1/patron/loans/{item}/renewal";
    let renew = |item: i64| {
        api(
            address,
            "POST",
            &format!("/api/v1/patron/loans/{item}/renewal"),
            renewal,
            me,
            "",
        )
    };
    let (status, _, renewed) = renew(item);
    assert_eq!(status, 200, "{renewed}");
    assert_eq!(renewed["renewals"], 1);
    let (status, _, refused) = renew(item);
    assert_eq!(status, 409);
    assert_eq!(
        refused,
        serde_json::json!({"error": "refused", "reason": "too_many"})
    );
    assert_eq!(renew(9999).0, 404);

    // The OPAC session and the token are apart.
    let opac = request(
        address,
        "GET",
        "/conta",
        &format!("Cookie: elzevir_patron={token}\r\n"),
        "",
    );
    assert!(opac.contains("location: /conta/entrar"), "{opac}");
    let current = "/api/v1/patron/tokens/current";
    assert_eq!(api(address, "DELETE", current, current, me, "").0, 204);
    assert_eq!(api(address, "GET", account, account, me, "").0, 401);
}

#[test]
fn the_patron_holds_and_cancels_through_the_api_and_refusals_lock_the_card() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("3".to_owned()))],
        })),
    );
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let token = api_token(address);
    let me = Some(token.as_str());
    let holds = "/api/v1/patron/holds";
    let place = |body: &str| api(address, "POST", holds, holds, me, body);
    assert_eq!(place(r#"{"instance": 99, "pickup": 1}"#).0, 404);
    let (status, _, placed) = place(r#"{"instance": 1, "pickup": 1}"#);
    assert_eq!(status, 201, "{placed}");
    let (status, _, again) = place(r#"{"instance": 1, "pickup": 1}"#);
    assert_eq!((status, &again["reason"]), (409, &"already_held".into()));
    let (_, _, list) = api(address, "GET", holds, holds, me, "");
    assert_eq!(list[0]["status"], "pending");
    assert_eq!(list[0]["title"], "Dom Casmurro");
    suspend_and_resume_through_the_api(address, me, &placed["hold"].to_string());
    let hold = "/api/v1/patron/holds/{id}";
    let cancel = |id: &str| {
        api(
            address,
            "DELETE",
            &format!("/api/v1/patron/holds/{id}"),
            hold,
            me,
            "",
        )
    };
    assert_eq!(cancel(&placed["hold"].to_string()).0, 204);
    assert_eq!(cancel(&placed["hold"].to_string()).0, 404);
    let (_, _, list) = api(address, "GET", holds, holds, me, "");
    assert_eq!(list, serde_json::json!([]));

    // Refusals through the API and the OPAC count together (item 13).
    let wrong = r#"{"card": "000123", "password": "errada-123"}"#;
    for _ in 0..5 {
        assert_eq!(api(address, "POST", TOKENS, TOKENS, None, wrong).0, 401);
    }
    let right = r#"{"card": "000123", "password": "leitura-segura"}"#;
    assert_eq!(api(address, "POST", TOKENS, TOKENS, None, right).0, 429);
    let form = request(address, "GET", "/conta/entrar", "", "");
    let cookie = session_cookie(&form, "elzevir_patron_csrf");
    let locked = request(
        address,
        "POST",
        "/conta/entrar",
        &format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={}&card=000123&password=leitura-segura", csrf(&form)),
    );
    assert_status(&locked, 429);
}

/// Suspends the hold `id` until a day, then without one, then resumes it (item 16a).
fn suspend_and_resume_through_the_api(address: SocketAddr, me: Option<&str>, id: &str) {
    let holds = "/api/v1/patron/holds";
    let suspension = "/api/v1/patron/holds/{id}/suspension";
    let suspend = |id: &str, method: &str, body: &str| {
        api(
            address,
            method,
            &format!("/api/v1/patron/holds/{id}/suspension"),
            suspension,
            me,
            body,
        )
    };
    assert_eq!(suspend(id, "PUT", r#"{"until": "20/12/2026"}"#).0, 400);
    assert_eq!(suspend("9999", "PUT", "{}").0, 404);
    assert_eq!(suspend(id, "PUT", r#"{"until": "2026-12-20"}"#).0, 204);
    let (_, _, list) = api(address, "GET", holds, holds, me, "");
    assert_eq!(list.pointer("/0/suspended"), Some(&true.into()));
    assert_eq!(
        list.pointer("/0/suspended_until"),
        Some(&"2026-12-20".into())
    );
    assert_eq!(suspend(id, "PUT", "{}").0, 204);
    let (_, _, list) = api(address, "GET", holds, holds, me, "");
    assert_eq!(
        list.pointer("/0/suspended_until"),
        Some(&serde_json::Value::Null)
    );
    assert_eq!(suspend(id, "DELETE", "").0, 204);
    let (_, _, list) = api(address, "GET", holds, holds, me, "");
    assert_eq!(list.pointer("/0/suspended"), Some(&false.into()));
}

#[test]
fn patrons_do_not_suspend_holds_when_the_library_turns_it_off() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("3".to_owned()))],
        })),
    );
    store.shutdown().unwrap();
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[circulation.holds]\npatrons_suspend = false\n",
    )
    .unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let token = api_token(address);
    let me = Some(token.as_str());
    let holds = "/api/v1/patron/holds";
    let (status, _, placed) = api(
        address,
        "POST",
        holds,
        holds,
        me,
        r#"{"instance": 1, "pickup": 1}"#,
    );
    assert_eq!(status, 201, "{placed}");
    let id = placed["hold"].to_string();
    let (status, _, refused) = api(
        address,
        "PUT",
        &format!("/api/v1/patron/holds/{id}/suspension"),
        "/api/v1/patron/holds/{id}/suspension",
        me,
        "{}",
    );
    assert_eq!(status, 404, "{refused}");
    let patron = patron_sign_in(address);
    let page = request(address, "GET", "/conta", &patron, "");
    assert!(
        page.contains("Place 1") && !page.contains("/suspender"),
        "{page}"
    );
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = request(
        address,
        "POST",
        &format!("/conta/reservas/{id}/suspender"),
        &headers,
        &format!("csrf={}", csrf(&page)),
    );
    assert_status(&post, 404);
}

/// The response as bytes, for a PDF.
fn request_bytes(address: SocketAddr, path: &str, headers: &str) -> Vec<u8> {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.0\r\nHost: localhost\r\n{headers}Content-Length: 0\r\n\r\n"
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    response
}

#[test]
fn patron_cards_are_printed_from_the_search_and_the_record() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let cat = sign_in(address, "cat");
    let path = format!("/equipe/leitores/carteirinhas?leitor={ana}");
    let found = request(address, "GET", "/equipe/leitores?q=Silva", &cir, "");
    assert!(found.contains(&format!(
        "<a class=\"patron-cards\" href=\"{path}\" download>"
    )));
    let record = request(address, "GET", &format!("/equipe/leitores/{ana}"), &cir, "");
    assert!(record.contains(&format!(
        "href=\"{path}\" download title=\"Print card (PDF)\""
    )));
    assert_status(&request(address, "GET", &path, &cat, ""), 403);
    let pdf = request_bytes(address, &format!("{path}&leitor={ana}"), &cir);
    let split = pdf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let (head, body) = pdf.split_at(split + 4);
    let head = String::from_utf8_lossy(head);
    assert!(head.starts_with("HTTP/1.0 200"), "{head}");
    assert!(head.contains("content-type: application/pdf"));
    assert!(head.contains("filename=\"carteirinhas.pdf\""));
    assert!(body.starts_with(b"%PDF-"));
    // Through the default card design and sheet, audited (patron-cards.md, items 44, 46).
    assert!(head.contains("x-elzevir-card-warnings: 0"), "{head}");
    let audited: i64 = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'cards.print'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(audited, 1);
    for (query, status) in [("leitor=x", 400), ("", 400), ("leitor=999999", 404)] {
        let path = format!("/equipe/leitores/carteirinhas?{query}");
        assert_status(&request(address, "GET", &path, &cir, ""), status);
    }
    drop(server);
}

#[test]
fn individual_loan_reports_use_the_assigned_lending_branches_on_every_page() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    stock(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "WITH RECURSIVE seq(n) AS (VALUES(2) UNION ALL SELECT n+1 FROM seq WHERE n<52)
        INSERT INTO items(id,instance_id,home_branch,holding_branch,policy_id)
        SELECT n,instance_id,home_branch,holding_branch,policy_id FROM seq,items WHERE id=1",
    )
    .unwrap();
    db.execute(
        "INSERT INTO loans(id,item_id,patron_id,branch_id,issued_at,due,on_site)
        SELECT id,id,?1,CASE WHEN id=1 THEN 2 ELSE 1 END,'2026-03-02','2026-03-09',0 FROM items",
        [patron],
    )
    .unwrap();

    let assign = |login: &str, branch: &str, revoke: bool| {
        let mut cli = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        cli.args(["staff", "report-branch", "--data-dir"])
            .arg(data.path())
            .args(["--login", login, "--branch", branch]);
        if revoke {
            cli.arg("--revoke");
        }
        cli.output().unwrap().status.success()
    };
    assert!(!assign("missing", "1", false));
    assert!(!assign("cir", "99", false));
    assert!(assign("cir", "1", false));
    assert!(assign("cir", "1", false));
    assert!(assign("cir", "2", false));
    assert!(assign("cir", "2", true));
    assert!(assign("cat", "2", false));
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let path = "/equipe/relatorios/emprestimos";
    let page =
        |cookie: &str, query: &str| request(address, "GET", &format!("{path}{query}"), cookie, "");
    assert_status(&page("", ""), 303);
    assert_status(&page(&sign_in(address, "cat"), ""), 403);
    let first = page(&cir, "?branch=2");
    assert_status(&first, 200);
    assert!(first.contains("cache-control: no-store"));
    assert_eq!(first.matches("<td>Biblioteca Central</td>").count(), 50);
    assert!(!first.contains("<td>Anexo</td>"));
    assert!(first.contains("href=\"?after=51\""));
    let last = page(&cir, "?after=51");
    assert!(last.contains("<td>Biblioteca Central</td><td>52</td>"));
    assert_eq!(last.matches("<td>Biblioteca Central</td>").count(), 1);
    let overdue = page(&cir, "?due_before=2026-03-10");
    assert_status(&overdue, 200);
    assert!(overdue.contains("href=\"?after=51&amp;due_before=2026-03-10\""));
    assert!(!overdue.contains("<td>Anexo</td>"));
    let last_overdue = page(&cir, "?after=51&due_before=2026-03-10");
    assert!(last_overdue.contains("<td>52</td><td>2026-03-09</td><td>1</td>"));
    db.execute(
        "UPDATE loans SET due='2026-03-08T23:59:00-03:00[America/Sao_Paulo]' WHERE id=52",
        [],
    )
    .unwrap();
    let boundary = page(&cir, "?due_before=2026-03-09");
    assert_eq!(boundary.matches("<td>Biblioteca Central</td>").count(), 1);
    assert!(boundary.contains("<td>52</td>") && boundary.contains("<td>1</td>"));
    assert_status(&page(&cir, "?due_before=invalid"), 400);
    circulation_reports::check_daily_returns(&db, address, &cir);
    db.execute("DELETE FROM report_branch_grants WHERE branch_id=1", [])
        .unwrap();
    let revoked = page(&cir, "?after=51");
    assert_status(&revoked, 200);
    assert!(revoked.contains("No open loans on this page"));
    assert!(!revoked.contains("<td>"));
    let revoked_returns = request(
        address,
        "GET",
        "/equipe/relatorios/devolucoes?day=2026-03-09&after=51",
        &cir,
        "",
    );
    assert_status(&revoked_returns, 200);
    assert!(!revoked_returns.contains("<td>"));
}

#[test]
fn the_reports_are_shown_and_downloaded_as_csv() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let page = request(address, "GET", "/equipe/relatorios", &cat, "");
    assert_status(&page, 200);
    assert!(page.contains("name=\"relatorio\" value=\"circulacao\""));
    assert!(
        request(address, "GET", "/equipe/barra", &cat, "").contains("href=\"/equipe/relatorios\"")
    );
    let patrons = request(
        address,
        "GET",
        "/equipe/relatorios?relatorio=leitores&desde=2026-01-01",
        &cat,
        "",
    );
    assert_status(&patrons, 200);
    assert!(patrons.contains("<td>Biblioteca Central</td><td>Estudante</td><td>1</td><td>0</td>"));
    let csv = request(
        address,
        "GET",
        "/equipe/relatorios?relatorio=acervo&formato=csv",
        &cat,
        "",
    );
    assert_status(&csv, 200);
    assert!(csv.contains("filename=\"relatorio-acervo.csv\""));
    assert!(csv.ends_with("Class,Content,Items\r\nNo class,Not described,1\r\nTotal,,1\r\n"));
    let circulation = request(
        address,
        "GET",
        "/equipe/relatorios?relatorio=circulacao&de=2026-03-01&ate=2026-03-31",
        &cat,
        "",
    );
    assert!(circulation.contains("<td>Total</td><td></td><td>0</td><td>0</td>"));
    let backwards = "/equipe/relatorios?relatorio=circulacao&de=2026-03-31&ate=2026-03-01";
    let refused = request(address, "GET", backwards, &cat, "");
    assert_status(&refused, 422);
    assert!(refused.contains("The period ends before it starts."));
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute("DELETE FROM staff_permissions WHERE permission='staff_interface' AND staff_id=(SELECT id FROM staff_accounts WHERE login='cat')", []).unwrap();
    for format in ["html", "csv"] {
        let url = format!(
            "/equipe/relatorios?relatorio=circulacao&de=2026-03-01&ate=2026-03-31&formato={format}"
        );
        assert_status(&request(address, "GET", &url, &cat, ""), 403);
        assert_status(&request(address, "GET", &url, "", ""), 303);
    }
    drop(server);
}

#[test]
fn the_desk_marks_an_item_lost_and_names_the_statuses() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let lei = sign_in(address, "lei");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    request(
        address,
        "POST",
        &format!("{record}/circulacao"),
        &form,
        &format!("csrf={token}&op=lend&barcode=0001&desk={desk}"),
    );
    // The Item, its loan and its statuses, and nothing about the patron.
    let item = request(
        address,
        "GET",
        "/equipe/circulacao/exemplar?codigo=0001",
        &cir,
        "",
    );
    assert_status(&item, 200);
    assert!(
        item.contains("Dom Casmurro") && item.contains("On loan, due"),
        "{item}"
    );
    assert!(!below_header(&item).contains("Silva") && !item.contains("000123"));
    assert!(
        item.contains(r#"<option value="1">Lost (1)</option>"#),
        "{item}"
    );
    let lost = request(
        address,
        "POST",
        "/equipe/circulacao/exemplar",
        &form,
        &format!("csrf={token}&codigo=0001&kind=lost&from=0&to=1"),
    );
    assert_status(&lost, 200);
    assert!(
        lost.contains("Saved.") && lost.contains("The loan ended."),
        "{lost}"
    );
    assert!(!lost.contains("On loan, due"));
    // The same change again is stale.
    let stale = request(
        address,
        "POST",
        "/equipe/circulacao/exemplar",
        &form,
        &format!("csrf={token}&codigo=0001&kind=lost&from=0&to=1"),
    );
    assert_status(&stale, 422);
    assert!(stale.contains("Someone changed this status meanwhile"));
    // A name for the number shows on the Item.
    let named = request(
        address,
        "POST",
        "/equipe/circulacao/situacoes",
        &form,
        &format!("csrf={token}&kind=lost&number=1&label=Extraviado"),
    );
    assert_status(&named, 200);
    assert!(named.contains("<td>Extraviado</td>"), "{named}");
    let item = request(
        address,
        "GET",
        "/equipe/circulacao/exemplar?codigo=0001",
        &cir,
        "",
    );
    assert!(
        item.contains(r#"<option value="1" selected>Extraviado</option>"#),
        "{item}"
    );
    let unknown = request(
        address,
        "GET",
        "/equipe/circulacao/exemplar?codigo=9999",
        &cir,
        "",
    );
    assert_status(&unknown, 404);
    // The circulation permission and the session's token are both needed.
    assert_status(
        &request(address, "GET", "/equipe/circulacao/exemplar", &lei, ""),
        403,
    );
    let forged = request(
        address,
        "POST",
        "/equipe/circulacao/situacoes",
        &form,
        "csrf=forged&kind=lost&number=2&label=X",
    );
    assert_status(&forged, 403);
    drop(server);
}

#[test]
fn inventory_studio_checks_each_route_and_reopens_private_revisions() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let store = open(data.path());
    for (login, extra) in [
        ("designer", vec![]),
        (
            "analyst",
            vec![Permission::ReportSql, Permission::ReportExport],
        ),
    ] {
        let permissions = [Permission::StaffInterface, Permission::ReportStudio]
            .into_iter()
            .chain(extra)
            .collect();
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions,
            }),
        );
    }
    store.shutdown().unwrap();
    let (_server, addr) = start(data.path());
    let path = "/equipe/relatorios/estudio";
    let cat = sign_in(addr, "cat");
    assert_status(&request(addr, "GET", path, &cat, ""), 403);
    let design = sign_in(addr, "designer");
    let page = request(addr, "GET", path, &design, "");
    let token = csrf(&page);
    let form = format!("{design}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |body: &str| request(addr, "POST", path, &form, &format!("csrf={token}&{body}"));
    assert_status(&post("mode=sql"), 403);
    assert_status(&post("mode=blocks&format=json"), 403);
    assert_status(&post("mode=blocks&format=full_csv"), 403);
    let count = post("mode=blocks&format=count");
    assert_status(&count, 200);
    assert!(count.contains("Matching items: <strong>1</strong>"));
    assert_status(&post("format=count&definition=%7B%7D"), 422);
    let full = post("mode=blocks&format=browse");
    assert_status(&full, 200);
    assert!(full.contains("End of inventory.") && full.contains("<td>1</td>"));
    assert_status(&post("mode=sql&format=browse"), 403);
    assert_status(&post("format=browse&definition=%7B%7D"), 422);
    assert_status(&post("mode=blocks&definition=%7B%7D"), 422);
    assert_status(&request(addr, "POST", path, &form, "csrf=x"), 403);
    let saved = post("format=save&name=Current");
    assert_status(&saved, 303);
    let opened = request(addr, "GET", &format!("{path}?id=1"), &design, "");
    assert_status(&opened, 200);
    assert!(opened.contains("name=\"revision\" value=\"1\""));
    assert_status(&post("format=save&name=Updated&id=1&revision=1"), 303);
    assert_status(&post("format=save&name=Stale&id=1&revision=1"), 409);
    let other = sign_in(addr, "analyst");
    assert_status(
        &request(addr, "GET", &format!("{path}?id=1"), &other, ""),
        404,
    );
    let page = request(addr, "GET", path, &other, "");
    let form = format!("{other}Content-Type: application/x-www-form-urlencoded\r\n");
    let export = request(
        addr,
        "POST",
        path,
        &form,
        &format!("csrf={}&mode=sql&format=json", csrf(&page)),
    );
    assert_status(&export, 200);
    assert!(export.contains("\"rows\":[[2,1]]"), "{export}");
    check_preview_csv_options(addr, path, &form, csrf(&page));
    check_report_history(addr, path, &form, csrf(&page), &design, &cat);
    let library =
        |query: &str, cookie: &str| request(addr, "GET", &format!("{path}?{query}"), cookie, "");
    let sql_only = library("method=sql", &other);
    assert_status(&sql_only, 200);
    assert!(sql_only.contains(">SQL-head</a>") && !sql_only.contains(">Renamed</a>"));
    let blocks = library("method=blocks&q=renamed", &other);
    assert!(blocks.contains(">Renamed</a>") && !blocks.contains(">SQL-head</a>"));
    let empty = library("method=sql&q=renamed", &other);
    assert!(empty.contains("No saved report matches this search."));
    assert_status(&library("method=sql", &design), 403);
    assert_status(&library("method=unknown", &other), 400);
    check_portable_reports(addr, path, &other, csrf(&page), &design, token);
    check_inventory_templates(addr, path, &design, &other, &cat);
    check_library_pagination(post, |query| library(query, &design), data.path());
    check_full_inventory_exports(addr, path, &form, csrf(&page), data.path());
    check_revoked_report_grants(addr, path, &other, &form, csrf(&page), data.path());
}

fn check_inventory_templates(
    addr: SocketAddr,
    path: &str,
    designer: &str,
    analyst: &str,
    cataloguer: &str,
) {
    let get = |query: &str, cookie: &str| {
        request(addr, "GET", &format!("{path}/modelo?{query}"), cookie, "")
    };
    let chooser = |cookie| request(addr, "GET", &format!("{path}/modelos"), cookie, "");
    let choices = chooser(designer);
    assert_status(&choices, 200);
    assert!(choices.contains(r#"<option value="2">Anexo</option>"#));
    assert!(!choices.contains("template=withdrawn"));
    assert!(chooser(analyst).contains("template=withdrawn"));
    assert_status(&chooser(cataloguer), 403);
    assert_status(&get("template=subjects", cataloguer), 403);
    assert_status(&get("template=work_languages", cataloguer), 403);
    assert_status(&get("template=work_relations", cataloguer), 403);
    let relations = get("template=work_relations", designer);
    assert_status(&relations, 200);
    assert!(
        relations.contains("Relationships between Works")
            && relations.contains("relation_property")
    );
    let subjects = get("template=subjects", designer);
    assert_status(&subjects, 200);
    assert!(subjects.contains("Catalog subjects") && subjects.contains("has_assignments"));
    let holding = get("template=holding_branch&branch=2", designer);
    assert_status(&holding, 200);
    assert!(holding.contains("Items by holding branch"));
    assert_status(&get("template=holding_branch&branch=9999", designer), 404);
    let branch = get("template=owning_branch&branch=2", designer);
    assert_status(&branch, 200);
    assert!(branch.contains("Items by owning branch"));
    assert!(branch.contains(r#"name="value" value="2""#));
    assert!(branch.contains(r#"name="revision" value="0""#));
    assert_status(&get("template=owning_branch&branch=0", designer), 400);
    assert_status(&get("template=owning_branch", designer), 400);
    assert_status(&get("template=unknown", designer), 400);
    assert_status(&get("template=withdrawn", cataloguer), 403);
    assert_status(&get("template=withdrawn", designer), 403);
    let withdrawn = get("template=withdrawn", analyst);
    assert_status(&withdrawn, 200);
    assert!(withdrawn.contains("WHERE withdrawn = 1 ORDER BY item_id"));
    assert!(withdrawn.contains(r#"<option value="sql" selected>"#));
}

fn check_library_pagination(
    post: impl Fn(&str) -> String,
    library: impl Fn(&str) -> String,
    data: &Path,
) {
    for i in 0..11 {
        assert_status(&post(&format!("format=save&name=Shelf-{i:02}")), 303);
    }
    let second = library("q=Shelf-&page_size=10&page=2");
    assert_status(&second, 200);
    assert!(second.contains(">Shelf-10</a>") && !second.contains(">Shelf-09</a>"));
    assert!(second.contains(r#"<option value="10" selected>"#));
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute(
        "UPDATE report_revisions SET saved_at='2026-01-01 12:00:00'
                WHERE report_id IN (SELECT id FROM report_definitions WHERE name LIKE 'Shelf-%')",
        [],
    )
    .unwrap();
    db.execute(
        "UPDATE report_revisions SET saved_at='2026-01-02 12:00:00'
                WHERE report_id=(SELECT id FROM report_definitions WHERE name='Shelf-10')",
        [],
    )
    .unwrap();
    let recent = library("q=Shelf-&method=blocks&order=recent&page_size=10");
    assert_status(&recent, 200);
    assert!(recent.contains(r#"<option value="recent" selected>"#));
    assert!(recent.contains("<td>2026-01-02 12:00:00</td>"));
    assert!(recent.find(">Shelf-10</a>").unwrap() < recent.find(">Shelf-00</a>").unwrap());
    assert!(!recent.contains(">Shelf-09</a>"));
    let next = library("q=Shelf-&method=blocks&order=recent&page_size=10&page=2");
    assert!(next.contains(">Shelf-09</a>") && !next.contains(">Shelf-10</a>"));
    assert_status(&library("page_size=0"), 400);
}

fn check_revoked_report_grants(
    addr: SocketAddr,
    path: &str,
    cookie: &str,
    form: &str,
    token: &str,
    data: &Path,
) {
    // Revoke the synthetic operator's SQL grant while the original session is active.
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute("DELETE FROM staff_permissions WHERE permission='report_sql' AND staff_id=(SELECT id FROM staff_accounts WHERE login='analyst')",[]).unwrap();
    let history = |suffix: &str| request(addr, "GET", &format!("{path}/{suffix}"), cookie, "");
    let blocks = history("2/historico");
    assert_status(&blocks, 200);
    assert!(!blocks.contains("href=\"?revision=2\""));
    assert_status(&history("2/historico?revision=1"), 200);
    assert_status(&history("2/definicao?revision=1"), 403);
    assert_status(&history("2/historico?revision=2"), 404);
    assert_status(&history("3/historico?revision=1"), 404);
    assert_status(&history("2/historico?revision=1&edit=true"), 200);
    assert_status(&history("2/historico?revision=2&edit=true"), 404);
    assert_status(&history("3/historico?revision=1&edit=true"), 404);
    let copy = |id, rev| {
        request(
            addr,
            "GET",
            &format!("{path}?id={id}&copy_revision={rev}"),
            cookie,
            "",
        )
    };
    assert_status(&copy(2, 1), 200);
    assert_status(&copy(2, 2), 404);
    assert_status(&copy(3, 1), 404);
    assert_status(
        &request(
            addr,
            "POST",
            path,
            form,
            &format!("csrf={token}&mode=sql&format=json"),
        ),
        403,
    );
}

fn check_report_history(
    addr: SocketAddr,
    path: &str,
    form: &str,
    token: &str,
    other: &str,
    staff: &str,
) {
    let save = |params: &str| {
        request(
            addr,
            "POST",
            path,
            form,
            &format!("format=save&csrf={token}&{params}"),
        )
    };
    let query = "SELECT+item_id+FROM+inventory_v1+ORDER+BY+item_id";
    assert_status(&save("name=History"), 303);
    assert_status(
        &save(&format!(
            "name=History&id=2&revision=1&mode=sql&sql={query}"
        )),
        303,
    );
    assert_status(&save("name=Renamed&id=2&revision=2&mode=blocks"), 303);
    assert_status(&save("name=SQL-head"), 303);
    assert_status(
        &save(&format!(
            "name=SQL-head&id=3&revision=1&mode=sql&sql={query}"
        )),
        303,
    );

    let url = format!("{path}/2/historico");
    let get =
        |suffix: &str, cookie: &str| request(addr, "GET", &format!("{url}{suffix}"), cookie, "");
    let current = get("", form);
    assert_status(&current, 200);
    assert!(
        current.contains("Revision history · Renamed") && current.contains("<h2>Revision 3</h2>")
    );
    assert!(
        current
            .to_ascii_lowercase()
            .contains("cache-control: no-store")
    );
    assert!(current.find("?revision=3").unwrap() < current.find("?revision=2").unwrap());
    let old = get("?revision=2", form);
    assert_status(&old, 200);
    assert!(old.contains("<h2>Revision 2</h2>"));
    assert!(old.contains("<code>SELECT item_id FROM inventory_v1 ORDER BY item_id</code>"));
    assert!(!old.contains("id=\"report-editor\""));
    let edit = get("?revision=2&edit=true", form);
    assert_status(&edit, 200);
    assert!(edit.contains("name=\"revision\" value=\"3\""));
    assert!(edit.contains("name=\"id\" value=\"2\""));
    assert!(edit.contains("name=\"name\" maxlength=\"100\" value=\"Renamed\""));
    assert!(edit.contains("SELECT item_id FROM inventory_v1 ORDER BY item_id</textarea>"));
    assert_status(&get("?revision=2&edit=true", other), 404);
    let copy_url = format!("{path}?id=2&copy_revision=2");
    let copy = request(addr, "GET", &copy_url, form, "");
    assert_status(&copy, 200);
    assert!(copy.contains("name=\"id\" value=\"0\""));
    assert!(copy.contains("name=\"revision\" value=\"0\""));
    assert!(copy.contains("<option value=\"sql\" selected>"));
    assert!(copy.contains("SELECT item_id FROM inventory_v1 ORDER BY item_id</textarea>"));
    assert_status(
        &request(
            addr,
            "GET",
            &format!("{path}?id=2&copy_revision=1"),
            other,
            "",
        ),
        404,
    );
    assert_status(
        &request(addr, "GET", &format!("{path}?id=4"), form, ""),
        404,
    );
    assert_status(&save("id=0&revision=0&name=Renamed"), 409);
    assert_status(
        &request(
            addr,
            "GET",
            &format!("{path}?id=2&copy_revision=4"),
            form,
            "",
        ),
        404,
    );
    assert_status(&get("?revision=4", form), 404);
    assert_status(&get("?revision=2", other), 404);
    assert_status(&get("", staff), 403);
    assert_status(&get("", ""), 303);
}

fn check_portable_reports(
    addr: SocketAddr,
    path: &str,
    analyst: &str,
    analyst_token: &str,
    designer: &str,
    designer_token: &str,
) {
    let export = |revision, cookie| {
        request(
            addr,
            "GET",
            &format!("{path}/2/definicao?revision={revision}"),
            cookie,
            "",
        )
    };
    let upload = |contents: &str, cookie: &str, csrf: &str| {
        let headers = format!("{cookie}Content-Type: multipart/form-data; boundary=StudioFile\r\n");
        let body = format!(
            "--StudioFile\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{csrf}\r\n--StudioFile\r\nContent-Disposition: form-data; name=\"file\"; filename=\"report.json\"\r\nContent-Type: application/json\r\n\r\n{contents}\r\n--StudioFile--\r\n"
        );
        request(addr, "POST", &format!("{path}/importar"), &headers, &body)
    };
    let sql = export(2, analyst);
    assert_status(&sql, 200);
    let (headers, body) = sql.split_once("\r\n\r\n").unwrap();
    assert!(headers.contains("report-definition.json"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).unwrap(),
        serde_json::json!({
            "version":1,"name":"Renamed","definition":{"sql":"SELECT item_id FROM inventory_v1 ORDER BY item_id"}
        })
    );
    assert_status(&upload(body, designer, designer_token), 403);
    let restored = upload(body, analyst, analyst_token);
    assert_status(&restored, 200);
    assert!(
        restored.contains("name=\"id\" value=\"0\"")
            && restored.contains("SELECT item_id FROM inventory_v1 ORDER BY item_id</textarea>")
    );
    let blocks = export(1, analyst);
    assert_status(&blocks, 200);
    let (_, body) = blocks.split_once("\r\n\r\n").unwrap();
    assert_status(&upload(body, designer, designer_token), 200);
    assert_status(&upload(body, analyst, "invalid"), 403);
    assert_status(&export(1, designer), 403);
    assert_status(&export(99, analyst), 404);
    assert_status(
        &request(
            addr,
            "GET",
            &format!("{path}/1/definicao?revision=1"),
            analyst,
            "",
        ),
        404,
    );
    assert_status(
        &upload(&" ".repeat(32 * 1024 + 1), analyst, analyst_token),
        413,
    );
    for invalid in [
        body.replacen("\"version\":1", "\"version\":9", 1),
        body.replace("instance_id", "item_id"),
        body.replacen("\"name\":", "\"id\":2,\"name\":", 1),
        r#"{"version":1,"name":"X","definition":{"sql":"SELECT missing FROM inventory_v1"}}"#
            .into(),
    ] {
        assert_status(&upload(&invalid, analyst, analyst_token), 422);
    }
    assert_status(
        &request(addr, "GET", &format!("{path}?id=4"), analyst, ""),
        404,
    );
}

fn check_preview_csv_options(addr: SocketAddr, path: &str, form: &str, token: &str) {
    for (options, header) in [
        ("", "item_id,instance_id,home_branch_id"),
        ("&csv_semicolon=true", "item_id;instance_id;home_branch_id"),
        (
            "&csv_bom=true",
            "\u{feff}item_id,instance_id,home_branch_id",
        ),
    ] {
        let response = request(
            addr,
            "POST",
            path,
            form,
            &format!("csrf={token}&format=csv{options}"),
        );
        assert_status(&response, 200);
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        assert_eq!(body.lines().next(), Some(header));
    }
}

fn check_full_inventory_exports(
    addr: SocketAddr,
    path: &str,
    form: &str,
    token: &str,
    data: &Path,
) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch("UPDATE items SET withdrawn=1;
        WITH RECURSIVE seq(n) AS (VALUES(2) UNION ALL SELECT n+1 FROM seq WHERE n<1250)
        INSERT INTO items(id,instance_id,home_branch,holding_branch,policy_id,withdrawn)
        SELECT n,instance_id,home_branch,holding_branch,policy_id,n<=1000 FROM seq,items WHERE id=1").unwrap();
    let post = |format: &str, extras: &str| {
        let body = format!("csrf={token}&format={format}&{extras}");
        request(addr, "POST", path, form, &body)
    };
    let count = |extras: &str| post("count", extras);
    let all = r#"definition={"version":1,"columns":["instance_id"],"filter":null}"#;
    let browse = post("browse", all);
    assert_status(&browse, 200);
    let (_, next) = browse.split_once(r#"name="after" value="100""#).unwrap();
    assert!(next.contains(r#"name="id" value="0""#));
    for (extras, retained, withdrawn) in [
        ("after=1200", 250, 0),
        ("value=1", 0, 1000),
        ("value=42", 0, 0),
        (all, 250, 1000),
    ] {
        let response = count(extras);
        assert_status(&response, 200);
        let total = retained + withdrawn;
        assert!(response.contains(&format!("Matching items: <strong>{total}</strong>")));
        for (label, value) in [("Not withdrawn", retained), ("Withdrawn", withdrawn)] {
            assert!(response.contains(&format!(
                r#"<meter aria-label="{label}" min="0" max="{}" value="{value}">"#,
                total.max(1)
            )));
        }
    }
    assert_status(&count(r#"definition={"version":1,"columns":[]}"#), 422);
    assert_status(&count("mode=sql"), 400);
    let run = |format: &str, extras: &str| post(&format!("full_{format}"), extras);
    for (format, separator, options, prefix) in [
        ("csv", ',', "", ""),
        ("csv", ';', "&csv_semicolon=true&csv_bom=true", "\u{feff}"),
        ("tsv", '\t', "&csv_semicolon=true&csv_bom=true", ""),
    ] {
        let response = run(format, &format!("after=1200{options}"));
        assert_status(&response, 200);
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.contains(&format!("inventory-full.{format}")));
        let mut lines = body.split_terminator("\r\n");
        let headings = ["item_id", "instance_id", "home_branch_id"].join(&separator.to_string());
        assert_eq!(lines.next().unwrap(), format!("{prefix}{headings}"));
        for id in 1001..=1250 {
            assert_eq!(
                lines.next().unwrap(),
                format!("{id}{separator}1{separator}2")
            );
        }
        assert_eq!(lines.next(), None);
        let empty = run(format, &format!("value=42{options}"));
        assert_status(&empty, 200);
        assert!(empty.ends_with(&format!("\r\n\r\n{prefix}{headings}\r\n")));
    }
    for (params, expected) in [
        (
            "after=1200",
            (1001..=1250).map(|id| [id, 1, 2]).collect::<Vec<_>>(),
        ),
        ("value=42", vec![]),
    ] {
        let response = run("json", params);
        assert_status(&response, 200);
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.contains("inventory-full.json") && headers.contains("application/json"));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(body).unwrap(),
            serde_json::json!({
                "version":1,"scope":"full_inventory","columns":["item_id","instance_id","home_branch_id"],"rows":expected
            })
        );
    }
    for format in ["csv", "tsv", "json"] {
        assert_status(&run(format, "mode=sql"), 400);
    }
    let reports = [
        (9, "subject_id", "full_subjects"),
        (10, "language_code", "full_work_languages"),
        (11, "relation_property", "full_work_relations"),
    ]
    .map(|(version, field, scope)| {
        let definition = format!(r#"definition={{"version":{version},"columns":["{field}"]}}"#);
        let response = run("json", &definition);
        assert_status(&response, 200);
        assert!(response.contains(&format!(r#""scope":"{scope}""#)));
        definition
    });
    db.execute("DELETE FROM staff_permissions WHERE permission='report_export' AND staff_id=(SELECT id FROM staff_accounts WHERE login='analyst')",[]).unwrap();
    for format in ["csv", "tsv", "json"] {
        assert_status(&run(format, ""), 403);
        for definition in &reports {
            assert_status(&run(format, definition), 403);
        }
    }
}

/// Median, 95th percentile and maximum of 30 requests of `path`, in microseconds, with the
/// body size and how often `marker` occurs in the last answer.
fn measure_page(address: SocketAddr, cookie: &str, label: &str, path: &str, marker: &str) {
    let mut micros = Vec::new();
    let mut last = String::new();
    for _ in 0..30 {
        let one = Instant::now();
        last = request(address, "GET", path, cookie, "");
        micros.push(one.elapsed().as_micros());
    }
    micros.sort_unstable();
    let status = last.split(' ').nth(1).unwrap_or("?").to_owned();
    let body = last
        .split_once("\r\n\r\n")
        .map_or(0, |(_, body)| body.len());
    println!(
        "P3W\t{label}\tstatus={status}\tp50_us={}\tp95_us={}\tmax_us={}\tbody_bytes={body}\tmarker_count={}",
        micros[micros.len() / 2],
        micros[micros.len() * 95 / 100],
        micros[micros.len() - 1],
        last.matches(marker).count()
    );
}

/// The Pass 3 measurement (v7.5 audit, document 80, M-1), kept as a bench for W1-20: staff
/// pages of a real server over libraries of three sizes, seeded with fictional rows. The
/// "patron search by card" line must stay below 5 ms in every size
/// (docs/specs/circulation/patrons.md, item 10). Prints numbers; asserts nothing about
/// speed, because CI machines vary.
#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn p3_measure_staff_pages() {
    for patrons in [1_000_u32, 20_000, 100_000] {
        let data = tempfile::tempdir().unwrap();
        let ana = library(data.path());
        let store = open(data.path());
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: "med".to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: with_split_out(
                    [
                        Permission::StaffInterface,
                        Permission::Circulation,
                        Permission::Patrons,
                        Permission::Vendors,
                    ]
                    .into(),
                ),
            }),
        );
        store.shutdown().unwrap();
        let vendors = patrons / 10;
        let seeding = Instant::now();
        {
            let connection = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
            connection
                .execute(
                    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
                     INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id,
                                          enrolled, expires, reading_history)
                     SELECT printf('V%06d', i), 'Volume' || (i % 97), 'Leitor ' || i,
                            p.branch_id, p.category_id, p.enrolled, p.expires, p.reading_history
                     FROM n, (SELECT * FROM patrons ORDER BY id LIMIT 1) p",
                    [patrons],
                )
                .unwrap();
            connection
                .execute(
                    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
                     INSERT INTO vendors (name, active, notes)
                     SELECT printf('Fornecedor %06d', i), 1, '' FROM n",
                    [vendors],
                )
                .unwrap();
        }
        println!(
            "P3W\tseed\tpatrons={patrons}\tvendors={vendors}\tseed_ms={}",
            seeding.elapsed().as_millis()
        );
        let (_server, address) = start(data.path());
        let cookie = sign_in(address, "med");
        let size = format!("{patrons} patrons");
        measure_page(
            address,
            &cookie,
            &format!("{size}: staff home"),
            "/equipe",
            "<a ",
        );
        measure_page(
            address,
            &cookie,
            &format!("{size}: patron search by card"),
            &format!("/equipe/leitores?q=V{:06}", patrons / 2),
            "/equipe/leitores/",
        );
        measure_page(
            address,
            &cookie,
            &format!("{size}: patron search by a name every patron has"),
            "/equipe/leitores?q=Leitor",
            "/equipe/leitores/",
        );
        measure_page(
            address,
            &cookie,
            &format!("{size}: patron search by a name one patron has"),
            &format!("/equipe/leitores?q=Leitor+{}", patrons - 1),
            "/equipe/leitores/",
        );
        measure_page(
            address,
            &cookie,
            &format!("{size}: patron record"),
            &format!("/equipe/leitores/{ana}"),
            "<section",
        );
        measure_page(
            address,
            &cookie,
            &format!("{vendors} vendors: vendor list"),
            "/equipe/aquisicao/fornecedores",
            "/equipe/aquisicao/fornecedores/",
        );
    }
}
