// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff suggesting a purchase for a patron or the library and working the worklist,
//! through the running server (docs/specs/acquisitions/suggestions.md, items 12, 15 to 17
//! and 20).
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

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, WorkChange};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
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

/// A buyer (circulation and purchase suggestions) and a desk clerk (circulation only), a
/// branch, a category, Ana (card 000123, with an OPAC password) and one fictional record,
/// "A fictional novel". The reader may have one open suggestion. Returns Ana's id.
fn library(data: &Path) -> i64 {
    std::fs::write(data.join("elzevir.toml"), "[suggestions]\nmax_open = 1\n").unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        (
            "buyer",
            vec![Permission::OperateDesk, Permission::PurchaseSuggestions],
        ),
        ("desk", vec![Permission::OperateDesk]),
    ] {
        let mut granted = vec![Permission::StaffInterface];
        granted.extend(permissions);
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: granted.into_iter().collect(),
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
            patron: ana,
            password_hash: Some(hash_password("leitura-segura").unwrap()),
        }),
    );
    let record = new_record(vec![WorkChange::Title("A fictional novel".into())], vec![]).unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
    );
    store.shutdown().unwrap();
    ana.0
}

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

fn csrf(page: &str) -> &str {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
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

/// Signs a staff member in; the `Cookie:` line of the session.
fn staff(address: SocketAddr, login: &str) -> String {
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

/// Waits until the index answers `query` with a hit, since the server indexes after it
/// starts listening.
fn indexed(address: SocketAddr, query: &str) {
    let deadline = Instant::now() + Duration::from_mins(1);
    while !get(address, &format!("/search?q={query}"), "").contains("href=\"/record/") {
        assert!(Instant::now() < deadline, "{query} was never indexed");
        std::thread::sleep(Duration::from_millis(50));
    }
}

const FORM_PATH: &str = "/equipe/aquisicao/sugestoes/nova";
const WORKLIST: &str = "/equipe/aquisicao/sugestoes";

#[test]
fn the_staff_suggest_for_a_patron_and_for_the_library() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (_server, address) = start(data.path());
    let desk = staff(address, "desk");
    assert_status(&get(address, FORM_PATH, &desk), 403);
    let record = get(address, &format!("/equipe/leitores/{ana}"), &desk);
    assert!(!record.contains(FORM_PATH), "{record}");

    let buyer = staff(address, "buyer");
    let record = get(address, &format!("/equipe/leitores/{ana}"), &buyer);
    let link = format!("{FORM_PATH}?leitor={ana}");
    assert!(record.contains(&link), "{record}");
    let form = get(address, &link, &buyer);
    assert_status(&form, 200);
    assert!(
        form.contains("name=\"cartao\" value=\"000123\"") && form.contains("Souza, Ana"),
        "{form}"
    );
    assert!(
        form.contains("name=\"series\""),
        "the staff see every field"
    );
    assert_status(
        &get(address, &format!("{FORM_PATH}?leitor=999"), &buyer),
        404,
    );
    let token = csrf(&form).to_owned();

    assert_status(
        &post(address, FORM_PATH, &buyer, "csrf=x&cartao=000123&title=T"),
        403,
    );
    let unknown = post(
        address,
        FORM_PATH,
        &buyer,
        &format!("csrf={token}&cartao=999999&title=Other"),
    );
    assert_status(&unknown, 422);
    assert!(
        unknown.contains("No patron with this card number"),
        "{unknown}"
    );

    indexed(address, "fictional+novel");
    let body = format!("csrf={token}&cartao=000123&title=A+fictional+novel");
    let warned = post(address, FORM_PATH, &buyer, &body);
    assert_status(&warned, 200);
    assert!(
        warned.contains("The catalog already has this title.") && warned.contains("/record/1"),
        "{warned}"
    );
    let saved = post(address, FORM_PATH, &buyer, &format!("{body}&confirmar=1"));
    assert_eq!(location(&saved), format!("{WORKLIST}?aviso=salva"));
    assert!(get(address, location(&saved), &buyer).contains("Suggestion saved."));
    let again = post(address, FORM_PATH, &buyer, &format!("{body}&confirmar=1"));
    assert_status(&again, 422);
    assert!(
        again.contains("You already made this suggestion."),
        "{again}"
    );

    // The reader's limit of one open suggestion is the OPAC's only.
    let second = post(
        address,
        FORM_PATH,
        &buyer,
        &format!("csrf={token}&cartao=000123&title=Another+title&confirmar=1"),
    );
    assert_eq!(location(&second), format!("{WORKLIST}?aviso=salva"));
    let library_own = post(
        address,
        FORM_PATH,
        &buyer,
        &format!("csrf={token}&cartao=&title=For+the+library&confirmar=1"),
    );
    assert_eq!(location(&library_own), format!("{WORKLIST}?aviso=salva"));

    let reader = reader(address, "000123");
    let list = get(address, "/conta/sugestoes", &reader);
    assert!(
        list.contains("A fictional novel") && list.contains("Another title"),
        "{list}"
    );
    assert!(!list.contains("For the library"), "{list}");
}

/// The ids of the worklist rows on `page`, in the order shown.
fn row_ids(page: &str) -> Vec<String> {
    page.split("name=\"id\" value=\"")
        .skip(1)
        .map(|rest| rest.split_once('"').unwrap().0.to_owned())
        .collect()
}

/// The tab of `status` shows `count` suggestions.
fn counted(page: &str, status: &str, count: u32) -> bool {
    page.contains(&format!(
        "{status} <span class=\"worklist-count\">{count}</span>"
    ))
}

#[test]
fn the_staff_change_status_archive_and_delete_selected_rows() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    assert_status(&get(address, WORKLIST, &staff(address, "desk")), 403);
    let buyer = staff(address, "buyer");
    let token = csrf(&get(address, FORM_PATH, &buyer)).to_owned();
    for (card, title) in [("000123", "Livro+um"), ("", "Livro+dois")] {
        let body = format!("csrf={token}&cartao={card}&title={title}&confirmar=1");
        assert_status(&post(address, FORM_PATH, &buyer, &body), 303);
    }
    let pending = get(address, WORKLIST, &buyer);
    assert_status(&pending, 200);
    assert!(counted(&pending, "Pending", 2), "{pending}");
    assert!(
        pending.contains("Souza, Ana") && pending.contains("Suggested by the library"),
        "{pending}"
    );
    let ids = row_ids(&pending);
    assert_eq!(ids.len(), 2, "{pending}");
    // The Acquisitions hub page counts the pending tab, with no patron (interface §22
    // items 14 and 19); with every suggestion declined, the line goes.
    let hub = |buyer: &str| get(address, "/equipe/modulo/aquisicoes", buyer);
    let counted_hub = hub(&buyer);
    let main = counted_hub.split_once("<main").unwrap().1;
    assert!(
        main.contains(&format!(
            "<a href=\"{WORKLIST}\">2 purchase suggestions to evaluate</a>"
        )) && !main.contains("Souza"),
        "{main}"
    );
    let selected = ids
        .iter()
        .map(|id| format!("&id={id}"))
        .collect::<Vec<_>>()
        .concat();

    let change = |body: &str| post(address, WORKLIST, &buyer, &format!("csrf={token}{body}"));
    assert_status(
        &post(
            address,
            WORKLIST,
            &buyer,
            &format!("csrf=x{selected}&acao=apagar"),
        ),
        403,
    );
    let none = change("&acao=estado&novo_estado=accepted");
    assert_status(&none, 422);
    assert!(none.contains("Select at least one suggestion."), "{none}");
    let ordered = change(&format!("{selected}&acao=estado&novo_estado=ordered"));
    assert_status(&ordered, 422);
    assert!(ordered.contains("only through an order"), "{ordered}");
    assert_status(&change(&format!("{selected}&acao=voar")), 400);

    let rejected = change(&format!(
        "{selected}&acao=estado&novo_estado=rejected&motivo=outro&outro_motivo=Fora+do+perfil&nota="
    ));
    assert_eq!(
        location(&rejected),
        format!("{WORKLIST}?estado=pending&aviso=estado")
    );
    let after = get(address, location(&rejected), &buyer);
    assert!(
        after.contains("Status changed.") && after.contains("No suggestions here."),
        "{after}"
    );
    assert!(counted(&after, "Declined", 2), "{after}");
    assert!(!hub(&buyer).contains("to evaluate"));
    let declined = get(address, &format!("{WORKLIST}?estado=rejected"), &buyer);
    assert!(declined.contains("Reason: Fora do perfil"), "{declined}");

    let first = format!("&id={}", ids.first().unwrap());
    let archived = change(&format!("{first}&estado=rejected&acao=arquivar"));
    assert_eq!(
        location(&archived),
        format!("{WORKLIST}?estado=rejected&aviso=arquivadas")
    );
    let shown = get(address, location(&archived), &buyer);
    assert_eq!(row_ids(&shown).len(), 1, "{shown}");
    let with_archived = get(
        address,
        &format!("{WORKLIST}?estado=rejected&arquivadas=1"),
        &buyer,
    );
    assert_eq!(row_ids(&with_archived).len(), 2, "{with_archived}");
    assert!(
        with_archived.contains(">Archived</span>"),
        "{with_archived}"
    );

    let deleted = change(&format!(
        "{selected}&estado=rejected&arquivadas=1&acao=apagar"
    ));
    assert_eq!(
        location(&deleted),
        format!("{WORKLIST}?estado=rejected&arquivadas=1&aviso=apagadas")
    );
    let empty = get(address, location(&deleted), &buyer);
    assert!(
        empty.contains("Suggestions deleted.") && row_ids(&empty).is_empty(),
        "{empty}"
    );
    let list = get(address, "/conta/sugestoes", &reader(address, "000123"));
    assert!(!list.contains("Livro um"), "{list}");
}

/// The value of the `responsavel` option labelled `login` on `page`.
fn manager_id(page: &str, login: &str) -> String {
    let before = page.split_once(&format!("\">{login}</option>")).unwrap().0;
    before.rsplit_once("value=\"").unwrap().1.to_owned()
}

#[test]
fn the_staff_edit_a_suggestion_and_choose_its_manager() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let buyer = staff(address, "buyer");
    let token = csrf(&get(address, FORM_PATH, &buyer)).to_owned();
    let body = format!("csrf={token}&cartao=000123&title=Livro+um&confirmar=1");
    assert_status(&post(address, FORM_PATH, &buyer, &body), 303);
    let worklist = get(address, WORKLIST, &buyer);
    let id = row_ids(&worklist).first().unwrap().clone();
    let path = format!("{WORKLIST}/{id}");
    assert!(worklist.contains(&format!("href=\"{path}\"")), "{worklist}");

    assert_status(&get(address, &path, &staff(address, "desk")), 403);
    assert_status(&get(address, &format!("{WORKLIST}/999"), &buyer), 404);
    let page = get(address, &path, &buyer);
    assert_status(&page, 200);
    assert!(
        page.contains("Souza, Ana") && page.contains("by buyer."),
        "{page}"
    );
    let buyer_id = manager_id(&page, "buyer");
    assert!(!page.contains(">desk</option>"), "only who may manage");

    assert_status(&post(address, &path, &buyer, "csrf=x&title=Livro+um"), 403);
    let empty = post(
        address,
        &path,
        &buyer,
        &format!("csrf={token}&title=&nota_equipe=Pedir+or%C3%A7amento"),
    );
    assert_status(&empty, 422);
    assert!(empty.contains(">Pedir orçamento</textarea>"), "{empty}");
    let stranger = post(
        address,
        &path,
        &buyer,
        &format!("csrf={token}&title=Livro+um&responsavel=999"),
    );
    assert_status(&stranger, 422);
    assert!(
        stranger.contains("cannot manage purchase suggestions"),
        "{stranger}"
    );
    assert_status(
        &post(
            address,
            &path,
            &buyer,
            &format!("csrf={token}&title=T&responsavel=x"),
        ),
        400,
    );

    let saved = post(
        address,
        &path,
        &buyer,
        &format!(
            "csrf={token}&title=Livro+um%2C+2%C2%AA+edi%C3%A7%C3%A3o&author=Lima%2C+Rosa\
             &responsavel={buyer_id}&nota_equipe=Pedir+or%C3%A7amento"
        ),
    );
    assert_eq!(location(&saved), format!("{path}?aviso=salva"));
    let page = get(address, location(&saved), &buyer);
    assert!(
        page.contains("Suggestion saved.")
            && page.contains("<h1>Livro um, 2ª edição</h1>")
            && page.contains(">Pedir orçamento</textarea>")
            && page.contains("Last edited on"),
        "{page}"
    );
    assert!(
        page.contains(&format!("value=\"{buyer_id}\" selected>buyer")),
        "{page}"
    );
    let worklist = get(address, WORKLIST, &buyer);
    assert!(worklist.contains("Managed by buyer"), "{worklist}");

    let cleared = post(
        address,
        WORKLIST,
        &buyer,
        &format!("csrf={token}&id={id}&acao=responsavel&responsavel="),
    );
    assert_eq!(
        location(&cleared),
        format!("{WORKLIST}?estado=pending&aviso=responsavel")
    );
    let worklist = get(address, location(&cleared), &buyer);
    assert!(
        worklist.contains("Manager changed.") && !worklist.contains("Managed by buyer"),
        "{worklist}"
    );
}

/// Waits until the worklist's search for `query` shows `count` rows, since the server
/// indexes suggestions after each command.
fn searched(address: SocketAddr, cookie: &str, query: &str, count: usize) -> String {
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let page = get(address, &format!("{WORKLIST}?busca={query}"), cookie);
        if row_ids(&page).len() == count {
            return page;
        }
        assert!(Instant::now() < deadline, "{query}: {page}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_staff_search_suggestions_by_words_isbn_and_card() {
    // Item 25, through the acquisitions index that the server keeps.
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let buyer = staff(address, "buyer");
    let token = csrf(&get(address, FORM_PATH, &buyer)).to_owned();
    for (card, fields) in [
        ("000123", "title=Rios+do+interior&author=Clara+Mendes"),
        ("", "title=Hist%C3%B3rias+da+lagoa&isbn=85-7232-040-x"),
    ] {
        let body = format!("csrf={token}&cartao={card}&{fields}&confirmar=1");
        assert_status(&post(address, FORM_PATH, &buyer, &body), 303);
    }
    let found = searched(address, &buyer, "MENDES+rios", 1);
    assert!(found.contains("Rios do interior"), "{found}");
    assert!(counted(&found, "Pending", 1), "{found}");
    assert!(found.contains("value=\"MENDES rios\""), "{found}");
    let found = searched(address, &buyer, "historias", 1);
    assert!(found.contains("Histórias da lagoa"), "{found}");
    let found = searched(address, &buyer, "857232040X", 1);
    assert!(found.contains("Histórias da lagoa"), "{found}");
    let found = searched(address, &buyer, "000123", 1);
    assert!(found.contains("Rios do interior"), "{found}");
    let none = searched(address, &buyer, "serra", 0);
    assert!(
        none.contains("No suggestion on this tab matches “serra”."),
        "{none}"
    );
    assert!(none.contains("Clear search"), "{none}");

    // A change made from a search comes back to it.
    let id = row_ids(&searched(address, &buyer, "lagoa", 1)).remove(0);
    let archived = post(
        address,
        WORKLIST,
        &buyer,
        &format!("csrf={token}&id={id}&estado=pending&busca=lagoa&acao=arquivar"),
    );
    assert_eq!(
        location(&archived),
        format!("{WORKLIST}?estado=pending&busca=lagoa&aviso=arquivadas")
    );
}

/// Gives the buyer `budgets`, an active budget with a fund anyone may use and one only its
/// owner (the desk clerk) may use, an inactive budget with one fund, and three currencies:
/// BRL active, USD at 5.4321 and EUR archived (budgets.md, item 21).
fn acquisitions(data: &Path) {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_permissions (staff_id, permission)
                 SELECT id, 'budgets' FROM staff_accounts WHERE login = 'buyer';
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0),
                        (2, 'Livros 2025', '2025-01-01', '2025-12-31', 0, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access, owner_id)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone', NULL),
                        (2, 1, 'RAR', 'rar', 'Raros', 0, 'owner',
                            (SELECT id FROM staff_accounts WHERE login = 'desk')),
                        (3, 2, 'OLD', 'old', 'Antigo', 0, 'anyone', NULL);
             INSERT INTO currencies VALUES ('BRL', 'R$', 1, 1, 100000, 'active'),
                 ('USD', 'US$', 1, 0, 543210, 'offered'),
                 ('EUR', '€', 1, 0, 600000, 'archived');",
        )
        .unwrap();
}

#[test]
fn the_staff_give_a_suggestion_a_fund_and_a_price() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    acquisitions(data.path());
    let (_server, address) = start(data.path());
    let buyer = staff(address, "buyer");
    let token = csrf(&get(address, FORM_PATH, &buyer)).to_owned();
    let body = format!("csrf={token}&cartao=000123&title=Livro+um&quantity=2&confirmar=1");
    assert_status(&post(address, FORM_PATH, &buyer, &body), 303);
    let id = row_ids(&get(address, WORKLIST, &buyer))
        .first()
        .unwrap()
        .clone();
    let path = format!("{WORKLIST}/{id}");

    let page = get(address, &path, &buyer);
    assert!(
        page.contains(
            "<optgroup label=\"Livros 2027\"><option value=\"1\">LIV – Livros</option></optgroup>"
        ) && !page.contains("RAR")
            && !page.contains("OLD"),
        "only funds the buyer may use, in active budgets: {page}"
    );
    assert!(
        page.contains("value=\"BRL\" selected")
            && page.contains("value=\"USD\"")
            && !page.contains("value=\"EUR\"")
            && page.contains("No price yet."),
        "{page}"
    );

    let save = |extra: &str| {
        post(
            address,
            &path,
            &buyer,
            &format!("csrf={token}&title=Livro+um&quantity=2{extra}"),
        )
    };
    let bad = save("&fundo=1&preco=dez&moeda=USD");
    assert_status(&bad, 422);
    assert!(
        bad.contains("Type the price as a number") && bad.contains("value=\"dez\""),
        "the typed price stays: {bad}"
    );
    let theirs = save("&fundo=2&preco=10.50");
    assert_status(&theirs, 422);
    assert!(
        theirs.contains("You may not order from that fund."),
        "{theirs}"
    );

    let saved = save("&fundo=1&preco=10.50&moeda=USD");
    assert_eq!(location(&saved), format!("{path}?aviso=salva"));
    let page = get(address, &path, &buyer);
    // 10.50 * 2 * 5.4321 = 114.0741.
    assert!(
        page.contains("<option value=\"1\" selected>LIV – Livros</option>")
            && page.contains("name=\"preco\" value=\"10.50\"")
            && page.contains("value=\"USD\" selected")
            && page.contains("Total: 114.07 BRL"),
        "{page}"
    );
    let cleared = save("&fundo=&preco=");
    assert_eq!(location(&cleared), format!("{path}?aviso=salva"));
    let page = get(address, &path, &buyer);
    assert!(
        page.contains("No price yet.") && page.contains("name=\"preco\" value=\"\""),
        "{page}"
    );
}

#[test]
fn the_staff_give_a_new_suggestion_a_fund_and_a_price() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    acquisitions(data.path());
    let (_server, address) = start(data.path());
    let buyer = staff(address, "buyer");
    let form = get(address, FORM_PATH, &buyer);
    assert!(
        form.contains(
            "<optgroup label=\"Livros 2027\"><option value=\"1\">LIV – Livros</option></optgroup>"
        ) && !form.contains("RAR")
            && form.contains("value=\"BRL\" selected")
            && form.contains("No price yet."),
        "the new suggestion's form offers the buyer's funds: {form}"
    );
    let token = csrf(&form).to_owned();
    let create = |extra: &str| {
        post(
            address,
            FORM_PATH,
            &buyer,
            &format!("csrf={token}&title=Livro+dois&quantity=2&confirmar=1{extra}"),
        )
    };
    let bad = create("&fundo=1&preco=dez&moeda=USD");
    assert_status(&bad, 422);
    assert!(
        bad.contains("Type the price as a number")
            && bad.contains("value=\"dez\"")
            && bad.contains("value=\"Livro dois\"")
            && bad.contains("<option value=\"1\" selected>"),
        "what was typed stays: {bad}"
    );
    let theirs = create("&fundo=2&preco=10.50");
    assert_status(&theirs, 422);
    assert!(
        theirs.contains("You may not order from that fund.") && theirs.contains("value=\"10.50\""),
        "{theirs}"
    );
    assert!(row_ids(&get(address, WORKLIST, &buyer)).is_empty());

    let saved = create("&fundo=1&preco=10.50&moeda=USD");
    assert_status(&saved, 303);
    let ids = row_ids(&get(address, WORKLIST, &buyer));
    assert_eq!(ids.len(), 1);
    let page = get(address, &format!("{WORKLIST}/{}", ids[0]), &buyer);
    // 10.50 * 2 * 5.4321 = 114.0741.
    assert!(
        page.contains("<option value=\"1\" selected>LIV – Livros</option>")
            && page.contains("value=\"USD\" selected")
            && page.contains("Total: 114.07 BRL"),
        "{page}"
    );
}

#[test]
fn the_staff_filter_the_worklist_by_fund_and_see_each_total() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    acquisitions(data.path());
    let (_server, address) = start(data.path());
    let buyer = staff(address, "buyer");
    let token = csrf(&get(address, FORM_PATH, &buyer)).to_owned();
    for extra in [
        "&title=Com+fundo&quantity=2&fundo=1&preco=10.50&moeda=USD",
        "&title=Sem+fundo&preco=3",
    ] {
        let body = format!("csrf={token}&confirmar=1{extra}");
        assert_status(&post(address, FORM_PATH, &buyer, &body), 303);
    }

    let all = get(address, WORKLIST, &buyer);
    assert_eq!(row_ids(&all).len(), 2, "{all}");
    assert!(
        all.contains("Fund: LIV – Livros · Total: 114.07 BRL") && all.contains("Total: 3.00 BRL"),
        "each row shows its fund and total: {all}"
    );
    assert!(
        all.contains("<option value=\"\">Every fund</option><option value=\"nenhum\">No fund</option><optgroup label=\"Livros 2027\"><option value=\"1\">LIV – Livros</option></optgroup>")
            && !all.contains("RAR – Raros"),
        "the filter offers the funds suggestions name: {all}"
    );

    let with_fund = get(address, &format!("{WORKLIST}?fundo=1"), &buyer);
    assert!(
        with_fund.contains("Com fundo")
            && !with_fund.contains("Sem fundo")
            && counted(&with_fund, "Pending", 1)
            && with_fund.contains("<option value=\"1\" selected>LIV – Livros</option>")
            && with_fund.contains("estado=accepted&#38;fundo=1")
            && with_fund.contains("<input type=\"hidden\" name=\"fundo\" value=\"1\">"),
        "the tabs, counts and the selection form keep the filter: {with_fund}"
    );
    let without = get(address, &format!("{WORKLIST}?fundo=nenhum"), &buyer);
    assert!(
        without.contains("Sem fundo")
            && !without.contains("Com fundo")
            && without.contains("<option value=\"nenhum\" selected>"),
        "{without}"
    );
    let unnamed = get(address, &format!("{WORKLIST}?fundo=2"), &buyer);
    assert!(
        row_ids(&unnamed).is_empty()
            && unnamed.contains("<option value=\"2\" selected>RAR – Raros</option>"),
        "a fund no suggestion names still shows as the one filtered by: {unnamed}"
    );

    let id = row_ids(&with_fund).first().unwrap().clone();
    let archived = post(
        address,
        WORKLIST,
        &buyer,
        &format!("csrf={token}&estado=pending&fundo=1&id={id}&acao=arquivar"),
    );
    assert_eq!(
        location(&archived),
        format!("{WORKLIST}?estado=pending&fundo=1&aviso=arquivadas")
    );
}
