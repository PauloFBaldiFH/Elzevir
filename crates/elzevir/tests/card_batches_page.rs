// SPDX-License-Identifier: GPL-3.0-or-later
//! The Card batches tab and the card batch screen through the running server
//! (docs/specs/circulation/patron-cards.md, items 32, 36, 37 and 45). Fictional patrons
//! only.
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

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
    // A PDF body is not text; the tests read its headers and its first bytes.
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    String::from_utf8_lossy(&response).into_owned()
}

/// A desk clerk (circulation), a patrons clerk who also keeps the labels and cards
/// settings, a cataloguer, and three fictional patrons.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        ("desk", &[Permission::OperateDesk][..]),
        (
            "records",
            &[
                Permission::SeePatrons,
                Permission::EditPatrons,
                Permission::LabelsAndCards,
            ],
        ),
        ("cataloguer", &[Permission::Cataloguing]),
    ] {
        let mut granted = vec![Permission::StaffInterface];
        granted.extend_from_slice(permissions);
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: granted.into_iter().collect(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        assert!(matches!(created, WriteOutput::StaffCreated(_)));
    }
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
             INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                                  enrolled, expires)
                 VALUES (5, 'FIC-5', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2027-01-31'),
                        (6, 'FIC-6', 'Inventada', 'Rui', 1, 1, '2026-01-01', '2027-02-28');",
        )
        .unwrap();
}

fn csrf(page: &str) -> String {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

fn cookie(response: &str, name: &str) -> String {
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

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

/// Signs in and returns the `Cookie:` header line of the session.
fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let login_cookie = cookie(&page, "elzevir_login_csrf");
    let headers =
        format!("Cookie: {login_cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n");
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
    format!("Cookie: {}\r\n", cookie(&signed, "elzevir_session"))
}

fn encoded(fields: &[(&str, &str)]) -> String {
    let mut body = String::new();
    for (name, value) in fields {
        if !body.is_empty() {
            body.push('&');
        }
        body.push_str(name);
        body.push('=');
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() {
                body.push(char::from(byte));
            } else {
                write!(body, "%{byte:02X}").unwrap();
            }
        }
    }
    body
}

fn post(address: SocketAddr, session: &str, path: &str, fields: &[(&str, &str)]) -> String {
    let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", path, &headers, &encoded(fields))
}

fn location(response: &str) -> String {
    response
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            name.eq_ignore_ascii_case("location")
                .then(|| value.to_owned())
        })
        .unwrap()
}

/// The links of the tabs on a labels and cards page.
fn tab_links(page: &str) -> Vec<&str> {
    let tabs = page
        .split_once("<nav class=\"contents-tabs\"")
        .unwrap()
        .1
        .split_once("</nav>")
        .unwrap()
        .0;
    tabs.split("<a href=\"")
        .skip(1)
        .map(|link| link.split_once('"').unwrap().0)
        .collect()
}

const LIST: &str = "/equipe/etiquetas/lotes/carteirinhas";

#[test]
fn card_batches_need_a_permission_that_opens_patron_records() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = sign_in(address, "desk");
    let home = request(address, "GET", "/equipe/etiquetas", &desk, "");
    assert_eq!(location(&home), LIST);
    let list = request(address, "GET", LIST, &desk, "");
    assert_status(&list, 200);
    assert_eq!(tab_links(&list), [LIST], "the desk sees only Card batches");
    assert!(list.contains("The library has no card batch yet."));
    // The defaults show, but only Labels and cards changes them (item 45).
    assert!(list.contains("<dd>Patron card</dd>"), "{list}");
    assert!(list.contains("<dd>A4, 10 ID-1 cards</dd>"), "{list}");
    assert!(!list.contains("/padroes\""));
    assert_status(
        &post(
            address,
            &desk,
            &format!("{LIST}/padroes"),
            &[
                (
                    "csrf",
                    &csrf(&request(address, "GET", &format!("{LIST}/novo"), &desk, "")),
                ),
                ("desenho", "1"),
                ("folha", "1"),
            ],
        ),
        403,
    );

    let cataloguer = sign_in(address, "cataloguer");
    assert_status(&request(address, "GET", LIST, &cataloguer, ""), 403);
    let labels = request(address, "GET", "/equipe/etiquetas/lotes", &cataloguer, "");
    assert!(!tab_links(&labels).contains(&LIST));
}

#[test]
fn a_card_batch_is_created_described_listed_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "desk");
    let new = request(address, "GET", &format!("{LIST}/novo"), &session, "");
    assert_status(&new, 200);
    let token = csrf(&new);
    let refused = post(
        address,
        &session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", &"x".repeat(501))],
    );
    assert!(refused.contains("at most 500 characters"), "{refused}");
    assert_status(
        &post(
            address,
            &session,
            &format!("{LIST}/novo"),
            &[("csrf", "wrong"), ("description", "")],
        ),
        403,
    );
    let created = post(
        address,
        &session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", " Turma fictícia ")],
    );
    let batch = location(&created);
    assert_eq!(batch, format!("{LIST}/1"));
    let page = request(address, "GET", &batch, &session, "");
    assert_status(&page, 200);
    assert!(page.contains("Card batch 1"));
    assert!(page.contains("value=\"Turma fictícia\""), "trimmed");
    assert!(page.contains("by desk."));
    assert!(page.contains("This card batch has no patrons yet."));

    add(address, &session, &token, &batch, "FIC-6 FIC-5");
    let page = request(address, "GET", &batch, &session, "");
    let rui = page.find("Rui Inventada").unwrap();
    assert!(rui < page.find("Lia Fictícia").unwrap(), "in batch order");
    assert!(page.contains("href=\"/equipe/leitores/6\""));
    assert!(page.contains("FIC-6") && page.contains("Leitores") && page.contains("Central"));
    assert!(page.contains("2027-02-28"), "{page}");
    assert!(page.contains("2 entries"));

    let saved = post(
        address,
        &session,
        &batch,
        &[
            ("csrf", &token),
            ("action", "describe"),
            ("description", "Turma B"),
        ],
    );
    assert_eq!(location(&saved), format!("{batch}?salvo=1"));
    let list = request(
        address,
        "GET",
        &format!("{LIST}?filtro=turma"),
        &session,
        "",
    );
    assert!(list.contains("Turma B") && list.contains("2 entries"));
    let none = request(
        address,
        "GET",
        &format!("{LIST}?filtro=outra"),
        &session,
        "",
    );
    assert!(none.contains("No batch matches."));

    let asked = post(
        address,
        &session,
        &batch,
        &[("csrf", &token), ("action", "delete")],
    );
    assert!(asked.contains("Delete this card batch and all its entries?"));
    let deleted = post(
        address,
        &session,
        &batch,
        &[("csrf", &token), ("action", "delete-confirmed")],
    );
    assert_eq!(location(&deleted), format!("{LIST}?apagado=1"));
    let list = request(address, "GET", &location(&deleted), &session, "");
    assert!(list.contains("Card batch 1 was deleted."));
    assert_status(&request(address, "GET", &batch, &session, ""), 404);
}

#[test]
fn labels_and_cards_changes_the_card_printing_defaults() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "records");
    let list = request(address, "GET", LIST, &session, "");
    assert!(list.contains("action=\"/equipe/etiquetas/lotes/carteirinhas/padroes\""));
    let token = csrf(&list);
    let value = |name: &str| {
        let select = list.split_once(&format!("name=\"{name}\"")).unwrap().1;
        select
            .split_once("<option value=\"")
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0
            .to_owned()
    };
    let (design, sheet) = (value("desenho"), value("folha"));
    let saved = post(
        address,
        &session,
        &format!("{LIST}/padroes"),
        &[("csrf", &token), ("desenho", &design), ("folha", &sheet)],
    );
    assert_eq!(location(&saved), format!("{LIST}?padroes=salvos"));
    let shown = request(address, "GET", &location(&saved), &session, "");
    assert!(shown.contains("The card printing defaults were saved."));
    let refused = post(
        address,
        &session,
        &format!("{LIST}/padroes"),
        &[("csrf", &token), ("desenho", "999"), ("folha", &sheet)],
    );
    let shown = request(address, "GET", &location(&refused), &session, "");
    assert!(shown.contains("codes-refused"), "{shown}");
    // A forged key is not shown.
    let forged = request(
        address,
        "GET",
        &format!("{LIST}?padroes=staff-login-title"),
        &session,
        "",
    );
    assert!(!forged.contains("codes-refused"));
}

/// A new empty card batch made by `session`: its address and the session's token.
fn new_batch(address: SocketAddr, session: &str) -> (String, String) {
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/novo"),
        session,
        "",
    ));
    let created = post(
        address,
        session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", "")],
    );
    (location(&created), token)
}

/// Pastes `list` into the batch's box and returns the page.
fn add(address: SocketAddr, session: &str, token: &str, batch: &str, list: &str) -> String {
    post(
        address,
        session,
        &format!("{batch}/adicionar"),
        &[("csrf", token), ("list", list)],
    )
}

/// The entries' numbers on a batch page, in order.
fn entry_ids(page: &str) -> Vec<String> {
    page.split("name=\"entry\" value=\"")
        .skip(1)
        .map(|rest| rest.split_once('"').unwrap().0.to_owned())
        .collect()
}

/// The patrons' names of the entries on a batch page, in order.
fn entry_names(page: &str) -> Vec<String> {
    page.split("<th scope=\"row\"><a href=\"/equipe/leitores/")
        .skip(1)
        .map(|rest| {
            let name = rest.split_once("\">").unwrap().1;
            name.split_once("</a>").unwrap().0.to_owned()
        })
        .collect()
}

#[test]
fn patrons_are_added_by_their_card_numbers_old_or_new() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "desk");
    let (batch, token) = new_batch(address, &session);
    // Former cards find their patron too (item 34).
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO patron_former_cards (patron_id, cardnumber, replaced_on)
             VALUES (5, 'OLD-5', '2026-06-01')",
            [],
        )
        .unwrap();
    let added = add(
        address,
        &session,
        &token,
        &batch,
        "FIC-6\nNOPE\n OLD-5 FIC-6\n",
    );
    assert_status(&added, 200);
    assert!(
        added.contains("2 entries were added at the end of the batch."),
        "{added}"
    );
    assert!(added.contains("1 line repeated an earlier one and was added once."));
    assert!(added.contains("<li><code>NOPE</code></li>"));
    assert!(
        added.contains(">NOPE</textarea>"),
        "the lines not found stay in the box"
    );
    let empty = add(address, &session, &token, &batch, " \n ");
    assert!(empty.contains("Type or paste at least one card number."));
    assert_status(
        &post(
            address,
            &session,
            &format!("{batch}/adicionar"),
            &[("csrf", "forged"), ("list", "FIC-5")],
        ),
        403,
    );
    assert_eq!(
        entry_names(&request(address, "GET", &batch, &session, "")),
        ["Rui Inventada", "Lia Fictícia"]
    );
    let too_many = add(address, &session, &token, &batch, &"FIC-5 ".repeat(1_001));
    assert!(too_many.contains("The list has 1001 lines; add at most 1000 at a time."));
}

#[test]
fn entries_are_moved_deduplicated_and_removed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "desk");
    let (batch, token) = new_batch(address, &session);
    add(address, &session, &token, &batch, "FIC-5 FIC-6");
    add(address, &session, &token, &batch, "FIC-5");
    let page = request(address, "GET", &batch, &session, "");
    let ids = entry_ids(&page);
    assert_eq!(ids.len(), 3);
    assert_eq!(
        entry_names(&page),
        ["Lia Fictícia", "Rui Inventada", "Lia Fictícia"]
    );

    let path = format!("{batch}/entradas");
    let moved = post(
        address,
        &session,
        &path,
        &[
            ("csrf", &token),
            ("pagina", "1"),
            ("entry", &ids[1]),
            ("action", "up"),
        ],
    );
    assert_status(&moved, 200);
    assert_eq!(
        entry_names(&moved),
        ["Rui Inventada", "Lia Fictícia", "Lia Fictícia"]
    );
    assert!(
        moved.contains(&format!(
            "value=\"{}\" id=\"card-entry-{}\" aria-label=\"Rui Inventada\" checked",
            ids[1], ids[1]
        )),
        "a moved entry stays checked"
    );

    let deduplicated = post(
        address,
        &session,
        &path,
        &[("csrf", &token), ("pagina", "1"), ("action", "duplicates")],
    );
    assert!(
        deduplicated
            .contains("1 repeated entry was removed; the first entry of each patron stays.")
    );
    assert_eq!(
        entry_names(&deduplicated),
        ["Rui Inventada", "Lia Fictícia"]
    );
    let again = post(
        address,
        &session,
        &path,
        &[("csrf", &token), ("pagina", "1"), ("action", "duplicates")],
    );
    assert!(again.contains("The batch has no repeated patrons."));

    let nothing = post(
        address,
        &session,
        &path,
        &[("csrf", &token), ("pagina", "1"), ("action", "remove")],
    );
    assert!(nothing.contains("Choose at least one entry first."));
    let removed = post(
        address,
        &session,
        &path,
        &[
            ("csrf", &token),
            ("pagina", "1"),
            ("entry", &ids[1]),
            ("action", "remove"),
        ],
    );
    assert!(removed.contains("1 entry was removed."));
    assert_eq!(entry_names(&removed), ["Lia Fictícia"]);
    assert_status(
        &post(
            address,
            &session,
            &path,
            &[("csrf", &token), ("action", "sideways")],
        ),
        400,
    );
}

const CHOOSE: &str = "/equipe/etiquetas/lotes/carteirinhas/adicionar";

/// Adds a third fictional patron, Ana Fictícia (7), whom a search for "Fict" lists before
/// Lia Fictícia (5).
fn third_patron(data: &Path) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                                  enrolled, expires)
                 VALUES (7, 'FIC-7', 'Fictícia', 'Ana', 1, 1, '2026-01-01', '2027-03-31')",
            [],
        )
        .unwrap();
}

#[test]
fn the_patrons_found_and_the_patron_record_go_into_a_card_batch() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    third_patron(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "desk");
    let found = request(address, "GET", "/equipe/leitores?q=Fict", &session, "");
    let way_in = format!("{CHOOSE}?leitor=7&#38;leitor=5");
    assert!(found.contains(&format!("href=\"{way_in}\"")), "{found}");
    let chooser = request(address, "GET", &way_in.replace("&#38;", "&"), &session, "");
    assert_status(&chooser, 200);
    assert!(chooser.contains("2 patrons will be added at the end of the batch."));
    assert!(
        chooser.contains("<option value=\"new\" selected>"),
        "{chooser}"
    );
    let token = csrf(&chooser);
    let fields = [
        ("csrf", token.as_str()),
        ("leitor", "7"),
        ("leitor", "5"),
        ("batch", "new"),
        ("description", " Turma fictícia "),
    ];
    let created = post(address, &session, CHOOSE, &fields);
    assert_eq!(
        location(&created),
        format!("{LIST}/1?adicionados=2&ausentes=0")
    );
    let page = request(address, "GET", &location(&created), &session, "");
    assert!(page.contains("2 entries were added at the end of the batch."));
    assert!(page.contains("value=\"Turma fictícia\""));
    assert_eq!(entry_names(&page), ["Ana Fictícia", "Lia Fictícia"]);

    let record = request(address, "GET", "/equipe/leitores/6", &session, "");
    assert!(
        record.contains(&format!("href=\"{CHOOSE}?leitor=6\"")),
        "{record}"
    );
    let chooser = request(address, "GET", &format!("{CHOOSE}?leitor=6"), &session, "");
    assert!(chooser.contains("1 patron will be added"));
    assert!(chooser.contains("<option value=\"1\" selected>1 · Turma fictícia (2 entries)"));
    let fields = [("csrf", token.as_str()), ("leitor", "6"), ("batch", "1")];
    let added = post(address, &session, CHOOSE, &fields);
    let page = request(address, "GET", &location(&added), &session, "");
    assert_eq!(
        entry_names(&page),
        ["Ana Fictícia", "Lia Fictícia", "Rui Inventada"]
    );
}

#[test]
fn a_way_in_refuses_what_it_cannot_add() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "desk");
    let none = request(address, "GET", CHOOSE, &session, "");
    assert!(none.contains("No patron was chosen"), "{none}");
    assert!(!none.contains("name=\"batch\""));
    assert_status(
        &request(address, "GET", &format!("{CHOOSE}?leitor=x"), &session, ""),
        400,
    );
    let many: Vec<String> = (0..1001).map(|_| "leitor=5".to_owned()).collect();
    let too_many = request(
        address,
        "GET",
        &format!("{CHOOSE}?{}", many.join("&")),
        &session,
        "",
    );
    assert!(
        too_many.contains("The batch has 0 entries, and 1001 more would pass the limit"),
        "{too_many}"
    );
    let token = csrf(&request(
        address,
        "GET",
        &format!("{CHOOSE}?leitor=5"),
        &session,
        "",
    ));
    let forged = [("csrf", "wrong"), ("leitor", "5"), ("batch", "new")];
    assert_status(&post(address, &session, CHOOSE, &forged), 403);
    let gone = [("csrf", token.as_str()), ("leitor", "5"), ("batch", "9")];
    let refused = post(address, &session, CHOOSE, &gone);
    assert!(refused.contains("codes-refused"), "{refused}");
    assert!(
        refused.contains("<option value=\"new\" selected>"),
        "the choice is made again"
    );

    let cataloguer = sign_in(address, "cataloguer");
    let barred = request(
        address,
        "GET",
        &format!("{CHOOSE}?leitor=5"),
        &cataloguer,
        "",
    );
    assert_status(&barred, 403);
}

#[test]
fn a_card_batch_print_form_previews_the_cards_and_reports_what_cannot_print() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    third_patron(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                                  enrolled, expires)
                 VALUES (8, 'fic-8', 'Minúscula', 'Bia', 1, 1, '2026-01-01', '2027-04-30')",
            [],
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let session = sign_in(address, "desk");
    let (batch, token) = new_batch(address, &session);
    let fields = [
        ("csrf", token.as_str()),
        ("leitor", "6"),
        ("leitor", "8"),
        ("leitor", "7"),
        ("batch", "1"),
    ];
    assert_status(&post(address, &session, CHOOSE, &fields), 303);
    let page = request(address, "GET", &batch, &session, "");
    let form_url = format!("{batch}/impressao");
    assert!(
        page.contains(&format!("href=\"{form_url}\">Print cards…")),
        "{page}"
    );

    let form = request(address, "GET", &form_url, &session, "");
    assert_status(&form, 200);
    assert!(form.contains("Print card batch 1"));
    assert!(form.contains("selected>Patron card</option>"), "{form}");
    assert!(form.contains("selected>A4, 10 ID-1 cards</option>"));
    assert!(form.contains("<option value=\"\" selected>None: fronts only</option>"));
    assert!(form.contains("<option value=\"surname\">By surname</option>"));
    assert!(form.contains("Cards: 3. Pages: 1."), "{form}");
    assert!(form.contains("<svg"), "the first page is drawn");
    assert!(
        form.contains("Page 1, position 2 (front): card number fic-8 cannot be printed"),
        "{form}"
    );
    assert!(!form.contains("First page of backs"));

    let later = request(
        address,
        "GET",
        &format!("{form_url}?ordem=surname&inicio=10"),
        &session,
        "",
    );
    assert!(later.contains("Cards: 3. Pages: 2."), "{later}");
    assert!(later.contains("<option value=\"surname\" selected>By surname</option>"));
    // By surname Bia Minúscula comes last, after Ana Fictícia and Rui Inventada.
    assert!(
        later.contains("Page 2, position 2 (front): card number fic-8"),
        "{later}"
    );

    assert_status(
        &request(address, "GET", &format!("{LIST}/9/impressao"), &session, ""),
        404,
    );
    let cataloguer = sign_in(address, "cataloguer");
    assert_status(&request(address, "GET", &form_url, &cataloguer, ""), 403);
}

const LISTED: &str = "/equipe/etiquetas/lotes/carteirinhas/impressao";

/// The kinds of the card print entries of the audit log and the batches they name.
fn printed(data: &Path) -> Vec<Option<i64>> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = db
        .prepare(
            "SELECT json_extract(command, '$.CardBatches.Print.batch') FROM audit_log
             WHERE kind = 'cards.print' ORDER BY seq",
        )
        .unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// The response's head, in lower case.
fn head(response: &str) -> String {
    response
        .split_once("\r\n\r\n")
        .unwrap()
        .0
        .to_ascii_lowercase()
}

#[test]
fn a_card_batch_prints_as_a_pdf_and_every_print_is_audited() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "desk");
    let (batch, token) = new_batch(address, &session);
    add(address, &session, &token, &batch, "FIC-6 FIC-5");
    let form = request(address, "GET", &format!("{batch}/impressao"), &session, "");
    assert!(
        form.contains(&format!("formaction=\"{batch}/impressao/pdf\"")),
        "{form}"
    );
    let pdf = request(
        address,
        "GET",
        &format!("{batch}/impressao/pdf?inicio=3&ordem=surname"),
        &session,
        "",
    );
    assert_status(&pdf, 200);
    let head = head(&pdf);
    assert!(head.contains("content-type: application/pdf"), "{head}");
    assert!(
        head.contains("filename=\"carteirinhas-lote-1.pdf\""),
        "{head}"
    );
    assert!(head.contains("x-elzevir-card-warnings: 0"), "{head}");
    assert!(pdf.contains("%PDF-"));
    assert_eq!(printed(data.path()), [Some(1)]);

    // Print selected: the checked entries' patrons, in batch order.
    let page = request(address, "GET", &batch, &session, "");
    let entries = entry_ids(&page);
    let fields = [
        ("csrf", token.as_str()),
        ("pagina", "1"),
        ("entry", entries[1].as_str()),
        ("entry", entries[0].as_str()),
        ("action", "print"),
    ];
    let selected = post(address, &session, &format!("{batch}/entradas"), &fields);
    assert_eq!(location(&selected), format!("{LISTED}?leitor=6&leitor=5"));
    let none = [
        ("csrf", token.as_str()),
        ("pagina", "1"),
        ("action", "print"),
    ];
    let refused = post(address, &session, &format!("{batch}/entradas"), &none);
    assert!(refused.contains("codes-refused"), "{refused}");
}

#[test]
fn patrons_listed_on_the_spot_print_through_the_same_form() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    third_patron(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "desk");
    let found = request(address, "GET", "/equipe/leitores?q=Fict", &session, "");
    let listed = format!("{LISTED}?leitor=7&#38;leitor=5");
    assert!(
        found.contains(&format!("href=\"{listed}\">Print cards…")),
        "{found}"
    );
    let record = request(address, "GET", "/equipe/leitores/6", &session, "");
    assert!(
        record.contains(&format!("href=\"{LISTED}?leitor=6\"")),
        "{record}"
    );

    let form = request(address, "GET", &listed.replace("&#38;", "&"), &session, "");
    assert_status(&form, 200);
    assert!(
        form.contains("<h2 id=\"card-print-title\">Print cards</h2>"),
        "{form}"
    );
    assert!(form.contains("<input type=\"hidden\" name=\"leitor\" value=\"7\">"));
    assert!(form.contains("Cards: 2. Pages: 1."), "{form}");
    let pdf = request(
        address,
        "GET",
        &format!("{LISTED}/pdf?leitor=7&leitor=5"),
        &session,
        "",
    );
    assert_status(&pdf, 200);
    assert!(head(&pdf).contains("filename=\"carteirinhas.pdf\""));
    assert_eq!(
        printed(data.path()),
        [None],
        "an ad-hoc print names no batch"
    );

    let empty = request(address, "GET", LISTED, &session, "");
    assert!(empty.contains("No patron was chosen"), "{empty}");
    assert!(!empty.contains("/pdf\""), "no download");
    let nothing = request(
        address,
        "GET",
        &format!("{LISTED}/pdf?inicio=2"),
        &session,
        "",
    );
    assert_eq!(location(&nothing), format!("{LISTED}?inicio=2"));
    assert_status(
        &request(address, "GET", &format!("{LISTED}?leitor=x"), &session, ""),
        400,
    );
    let many: Vec<String> = (0..1001).map(|_| "leitor=5".to_owned()).collect();
    let too_many = request(
        address,
        "GET",
        &format!("{LISTED}?{}", many.join("&")),
        &session,
        "",
    );
    assert!(
        too_many.contains("1001 cards are more than one print takes"),
        "{too_many}"
    );
    assert_eq!(printed(data.path()).len(), 1, "nothing else was printed");
    let cataloguer = sign_in(address, "cataloguer");
    assert_status(
        &request(
            address,
            "GET",
            &format!("{LISTED}?leitor=5"),
            &cataloguer,
            "",
        ),
        403,
    );
}

#[test]
fn the_librarys_own_card_template_prints_the_quick_cards_instead_of_the_defaults() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[printing]\npatron_cards = \"cartoes.typ\"\n",
    )
    .unwrap();
    std::fs::write(data.path().join("cartoes.typ"), "Cartões da biblioteca\n").unwrap();
    let (_server, address) = start(data.path());
    let session = sign_in(address, "desk");
    let pdf = request(
        address,
        "GET",
        "/equipe/leitores/carteirinhas?leitor=5",
        &session,
        "",
    );
    assert_status(&pdf, 200);
    assert!(!head(&pdf).contains("x-elzevir-card-warnings"), "{pdf}");
    assert!(printed(data.path()).is_empty(), "as before part e");
}
