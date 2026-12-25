// SPDX-License-Identifier: GPL-3.0-or-later
//! A reader's own lists in their account through the running server
//! (docs/specs/opac/lists.md, items 15, 17 to 19, 22 and 23).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration helpers fail the test on error"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, InstanceChange, InstanceUpdate, WorkChange,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::patron_lists::{
    PatronListChange, PatronListCommand, PatronListOutput, PatronLists,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::record_lists::ListId;
use elzevir_app::staff::hash_password;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_domain::record_list::{ListName, ListSort};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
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

/// A branch, one category, three readers with an OPAC password: Ana (card 000123), Bia
/// (000456) and Caio (000789), and three fictional records: 1 "A fictional novel", 2 "A
/// fictional atlas" and 3 "A hidden almanac", hidden from the OPAC. Ana keeps "Reading
/// club" with records 1 and 2, then 3 after it was hidden, shared with Bia; the share is
/// written here until sharing arrives (part b3).
fn library(data: &Path) -> ListId {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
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
            name: "Leitores".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let mut patrons = Vec::new();
    for (card, first_name) in [("000123", "Ana"), ("000456", "Bia"), ("000789", "Caio")] {
        let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: card.to_owned(),
                surname: "Souza".to_owned(),
                first_name: Some(first_name.to_owned()),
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
        patrons.push(patron);
    }
    for title in ["A fictional novel", "A fictional atlas", "A hidden almanac"] {
        let record = new_record(vec![WorkChange::Title(title.into())], vec![]).unwrap();
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
        );
    }
    let PatronListOutput::Saved(club) = store
        .change_patron_list(PatronListCommand {
            patron: PatronId(patrons[0].0),
            change: PatronListChange::Create {
                name: ListName::parse("Reading club").unwrap(),
                sort: ListSort::Title,
                instances: vec![InstanceId(1), InstanceId(2), InstanceId(3)],
            },
            at: Timestamp::from_second(1_796_000_000).unwrap(),
        })
        .unwrap()
    else {
        panic!("no list");
    };
    let hidden = InstanceId(3);
    let version = store.instance(hidden).unwrap().unwrap().version;
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance: hidden,
            row_version: version,
            changes: vec![InstanceChange::OpacHidden(true)],
        }))),
    );
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO record_list_sharees (list_id, patron_id, accepted_at) VALUES (?1, ?2, 0)",
            [club.0, patrons[1].0],
        )
        .unwrap();
    club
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

/// Waits until the index answers `query` with a hit, since the server indexes after it
/// starts listening.
fn indexed(address: SocketAddr, query: &str) {
    let deadline = Instant::now() + Duration::from_mins(1);
    while !get(address, &format!("/search?q={query}"), "").contains("href=\"/record/") {
        assert!(Instant::now() < deadline, "{query} was never indexed");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The records a page shows, in order.
fn shown(page: &str) -> Vec<i64> {
    page.split("class=\"result-title\" href=\"/record/")
        .skip(1)
        .map(|rest| rest.split_once('"').unwrap().0.parse().unwrap())
        .collect()
}

#[test]
fn a_reader_makes_a_list_and_only_its_owner_and_sharees_see_it() {
    let data = tempfile::tempdir().unwrap();
    let club = library(data.path());
    let (_server, address) = start(data.path());
    indexed(address, "atlas");
    let page = format!("/conta/listas/{}", club.0);
    assert_eq!(
        location(&get(address, "/conta/listas", "")),
        "/conta/entrar"
    );
    assert_eq!(location(&get(address, &page, "")), "/conta/entrar");

    let ana = reader(address, "000123");
    assert!(get(address, "/conta", &ana).contains("href=\"/conta/listas\""));
    let mine = get(address, "/conta/listas", &ana);
    assert_status(&mine, 200);
    assert!(
        mine.contains("Reading club") && mine.contains("2 titles"),
        "{mine}"
    );
    let token = csrf(&mine).to_owned();
    creates_a_list_named_once(address, &ana, &token);

    // The owner sees what the OPAC shows, in the list's sort, and the forms.
    let owned = get(address, &page, &ana);
    assert_status(&owned, 200);
    assert_eq!(shown(&owned), vec![2, 1], "the hidden record is left out");
    assert!(owned.contains("value=\"dados\"") && owned.contains("value=\"remover\""));
    assert!(owned.contains(&format!("action=\"{page}/apagar\"")));
    assert!(owned.contains(&format!("href=\"{page}/cite\"")), "{owned}");
    let cited = get(address, &format!("{page}/cite"), &ana);
    assert_status(&cited, 200);
    assert_eq!(cited.matches("class=\"card-reference\"").count(), 2);
    assert!(cited.to_lowercase().contains("cache-control: no-store"));

    a_stranger_finds_nothing(address, &page);
    let (bia, bia_token) = a_sharee_sees_without_changing(address, &page);

    // Ana lets the people she shares it with change titles; Bia takes one out.
    let saved = post(
        address,
        &page,
        &ana,
        &format!("csrf={token}&acao=dados&nome=Reading+club&ordem=title&quem=todos"),
    );
    assert_eq!(location(&saved), format!("{page}?aviso=salva"));
    assert!(get(address, &page, &bia).contains("value=\"remover\""));
    let removed = post(
        address,
        &page,
        &bia,
        &format!("csrf={bia_token}&acao=remover&registro=1"),
    );
    assert_eq!(location(&removed), format!("{page}?aviso=removidos"));
    assert_eq!(shown(&get(address, &page, &ana)), vec![2]);

    // A name the owner cannot take shows the form again with the reason.
    let renamed = post(
        address,
        &page,
        &ana,
        &format!("csrf={token}&acao=dados&nome=para+ler&ordem=title&quem=todos"),
    );
    assert_status(&renamed, 422);
    assert!(
        renamed.contains("Another list already has this name."),
        "{renamed}"
    );

    let deleted = post(
        address,
        &format!("{page}/apagar"),
        &ana,
        &format!("csrf={token}"),
    );
    assert_eq!(location(&deleted), "/conta/listas?apagada=Reading+club");
    let after = get(address, "/conta/listas?apagada=Reading+club", &ana);
    assert!(
        after.contains("The list “Reading club” was deleted."),
        "{after}"
    );
    assert_status(&get(address, &page, &ana), 404);
    assert_status(&get(address, &page, &bia), 404);
}

/// Ana makes "Para ler", and cannot make it twice, case aside (items 2 and 15).
fn creates_a_list_named_once(address: SocketAddr, ana: &str, token: &str) {
    assert_status(
        &post(
            address,
            "/conta/listas",
            ana,
            "csrf=x&nome=Novas&ordem=title",
        ),
        403,
    );
    let created = post(
        address,
        "/conta/listas",
        ana,
        &format!("csrf={token}&nome=Para+ler&ordem=author"),
    );
    assert_status(&created, 303);
    let new_page = location(&created).to_owned();
    assert!(new_page.ends_with("?aviso=criada"), "{new_page}");
    let fresh = get(address, &new_page, ana);
    assert!(fresh.contains("The list is ready."), "{fresh}");
    let again = post(
        address,
        "/conta/listas",
        ana,
        &format!("csrf={token}&nome=PARA+LER&ordem=title"),
    );
    assert_status(&again, 422);
    assert!(
        again.contains("Another list already has this name."),
        "{again}"
    );
    assert!(again.contains("value=\"PARA LER\""), "the name stays");
}

/// Caio neither owns nor shares the list: it does not exist for him (item 17).
fn a_stranger_finds_nothing(address: SocketAddr, page: &str) {
    let caio = reader(address, "000789");
    let none = get(address, "/conta/listas", &caio);
    assert!(none.contains("You have no lists yet.") && !none.contains("Reading club"));
    let caio_token = csrf(&none).to_owned();
    assert_status(&get(address, page, &caio), 404);
    assert_status(&get(address, &format!("{page}/cite"), &caio), 404);
    for (path, body) in [
        (
            page.to_owned(),
            format!("csrf={caio_token}&acao=remover&registro=1"),
        ),
        (format!("{page}/apagar"), format!("csrf={caio_token}")),
    ] {
        assert_status(&post(address, &path, &caio, &body), 404);
    }
}

/// Bia shares the list: she sees it, by Ana's given name, and cannot change it yet
/// (item 18). Her session and form token.
fn a_sharee_sees_without_changing(address: SocketAddr, page: &str) -> (String, String) {
    let bia = reader(address, "000456");
    let hers = get(address, "/conta/listas", &bia);
    assert!(
        hers.contains("Shared with me") && hers.contains("Shared by Ana"),
        "{hers}"
    );
    let bia_token = csrf(&hers).to_owned();
    let shared = get(address, page, &bia);
    assert_status(&shared, 200);
    assert_status(&get(address, &format!("{page}/cite"), &bia), 200);
    assert!(!shared.contains("value=\"dados\"") && !shared.contains("value=\"remover\""));
    assert!(!shared.contains("/apagar"));
    assert_status(
        &post(
            address,
            page,
            &bia,
            &format!("csrf={bia_token}&acao=remover&registro=1"),
        ),
        403,
    );
    assert_status(
        &post(
            address,
            &format!("{page}/apagar"),
            &bia,
            &format!("csrf={bia_token}"),
        ),
        403,
    );
    (bia, bia_token)
}

/// The sign-in page that leads back to `back`, then the reader signing in on it: the
/// session's `Cookie:` line and where the sign-in led.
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

#[test]
fn a_reader_saves_titles_to_a_list_after_signing_in() {
    let data = tempfile::tempdir().unwrap();
    let club = library(data.path());
    let (_server, address) = start(data.path());
    indexed(address, "atlas");
    let adding = "/conta/listas/adicionar?registro=1&registro=2";

    // Each result and the record page lead to "Save to a list" (item 19).
    let results = get(address, "/search?q=fictional", "");
    assert!(results.contains("form=\"opac-save-selected\""), "{results}");
    assert!(results.contains("action=\"/conta/listas/adicionar\""));
    assert!(results.contains("href=\"/conta/listas/adicionar?registro=1\""));
    assert!(get(address, "/record/2", "").contains("href=\"/conta/listas/adicionar?registro=2\""));

    // A visitor signs in first and comes back to the page; only pages of the account are
    // places to come back to.
    let visitor = get(address, adding, "");
    let sign_in = location(&visitor).to_owned();
    assert_eq!(
        sign_in,
        "/conta/entrar?voltar=%2Fconta%2Flistas%2Fadicionar%3Fregistro%3D1%26registro%3D2"
    );
    let (caio, back) = reader_back(address, "000789", &sign_in);
    assert_eq!(back, adding);
    let (_, elsewhere) = reader_back(
        address,
        "000789",
        "/conta/entrar?voltar=https%3A%2F%2Fexample.org%2Fconta%2F",
    );
    assert_eq!(elsewhere, "/conta");

    // Caio has no list yet: "New list…" is chosen, and saving makes it.
    let page = get(address, adding, &caio);
    assert_status(&page, 200);
    assert!(page.contains("A fictional novel") && page.contains("A fictional atlas"));
    assert!(page.contains("value=\"nova\" checked"), "{page}");
    assert!(!page.contains("Reading club"));
    let token = csrf(&page).to_owned();
    let records = "registro=1&registro=2";
    let unnamed = post(
        address,
        "/conta/listas/adicionar",
        &caio,
        &format!("csrf={token}&{records}&lista=nova&nome=+"),
    );
    assert_status(&unnamed, 422);
    assert!(unnamed.contains("The list needs a name."), "{unnamed}");
    let saved = post(
        address,
        "/conta/listas/adicionar",
        &caio,
        &format!("csrf={token}&{records}&lista=nova&nome=Ferias"),
    );
    let list = location(&saved).to_owned();
    assert!(list.ends_with("?aviso=adicionados"), "{list}");
    let shown_list = get(address, &list, &caio);
    assert!(shown_list.contains("The titles were saved to this list."));
    assert_eq!(shown(&shown_list), vec![2, 1]);

    refusals_of_saving(address, &caio, &token, club);
    saving_to_owned_and_shared_lists(address, club);
}

/// What "Save to a list" refuses: no title, a malformed request, a hidden record, a
/// forged form and a list the reader neither owns nor shares (item 19).
fn refusals_of_saving(address: SocketAddr, caio: &str, token: &str, club: ListId) {
    let nothing = get(address, "/conta/listas/adicionar", caio);
    assert_status(&nothing, 400);
    assert!(
        nothing.contains("Check at least one title first."),
        "{nothing}"
    );
    assert_status(
        &get(address, "/conta/listas/adicionar?registro=x", caio),
        400,
    );
    assert_status(
        &get(address, "/conta/listas/adicionar?registro=3", caio),
        404,
    );
    let path = "/conta/listas/adicionar";
    assert_status(
        &post(
            address,
            path,
            caio,
            "csrf=x&registro=1&lista=nova&nome=Outra",
        ),
        403,
    );
    assert_status(
        &post(
            address,
            path,
            caio,
            &format!("csrf={token}&registro=3&lista=nova&nome=Outra"),
        ),
        404,
    );
    assert_status(
        &post(
            address,
            path,
            caio,
            &format!("csrf={token}&registro=1&lista={}", club.0),
        ),
        404,
    );
}

/// Ana's own list is offered and chosen; Bia, whom Ana shares it with, may not add to it
/// while only its owner changes titles (items 18 and 19).
fn saving_to_owned_and_shared_lists(address: SocketAddr, club: ListId) {
    let ana = reader(address, "000123");
    let page = get(address, "/conta/listas/adicionar?registro=1", &ana);
    assert!(
        page.contains(&format!("value=\"{}\" checked> Reading club", club.0)),
        "{page}"
    );
    let token = csrf(&page).to_owned();
    let saved = post(
        address,
        "/conta/listas/adicionar",
        &ana,
        &format!("csrf={token}&registro=1&lista={}", club.0),
    );
    assert_eq!(
        location(&saved),
        format!("/conta/listas/{}?aviso=adicionados", club.0)
    );

    let bia = reader(address, "000456");
    let hers = get(address, "/conta/listas/adicionar?registro=1", &bia);
    assert!(!hers.contains("Reading club") && hers.contains("value=\"nova\" checked"));
    let bia_token = csrf(&hers).to_owned();
    assert_status(
        &post(
            address,
            "/conta/listas/adicionar",
            &bia,
            &format!("csrf={bia_token}&registro=1&lista={}", club.0),
        ),
        403,
    );
}

/// The value of the invitation link's box, and its path on the OPAC.
fn invitation_link(page: &str) -> (String, String) {
    let link = page
        .split_once("id=\"own-list-link\" type=\"text\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned();
    let path = link
        .strip_prefix("https://opac.example.org")
        .unwrap()
        .to_owned();
    (link, path)
}

#[test]
fn an_owner_shares_a_list_by_a_link_that_works_once() {
    let data = tempfile::tempdir().unwrap();
    let club = library(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[opac]\nlist_sharing = true\naddress = \"https://opac.example.org/\"\n",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let page = format!("/conta/listas/{}", club.0);

    // Ana makes a link and sees it once; the page then counts it as waiting (item 22).
    let ana = reader(address, "000123");
    let owned = get(address, &page, &ana);
    assert!(owned.contains("value=\"compartilhar\""), "{owned}");
    assert!(!owned.contains("is waiting") && !owned.contains("are waiting"));
    let token = csrf(&owned).to_owned();
    let made = post(
        address,
        &page,
        &ana,
        &format!("csrf={token}&acao=compartilhar"),
    );
    assert_status(&made, 200);
    assert!(made.contains("Here is the link."), "{made}");
    let (link, path) = invitation_link(&made);
    assert_eq!(link.len(), "https://opac.example.org".len() + path.len());
    assert!(path.starts_with("/conta/listas/convite?chave="), "{path}");
    assert_eq!(path.len(), "/conta/listas/convite?chave=".len() + 64);
    let again = get(address, &page, &ana);
    assert!(again.contains("One link is waiting."), "{again}");
    assert!(!again.contains(&path), "the link shows once");

    // Bia shares the list: no "Share", and the link is not hers to accept.
    let bia = reader(address, "000456");
    let hers = get(address, &page, &bia);
    assert!(!hers.contains("value=\"compartilhar\""));
    let bia_token = csrf(&get(address, "/conta/listas", &bia)).to_owned();
    assert_status(
        &post(
            address,
            &page,
            &bia,
            &format!("csrf={bia_token}&acao=compartilhar"),
        ),
        403,
    );
    let shared_already = get(address, &path, &bia);
    assert_status(&shared_already, 409);
    assert!(shared_already.contains("This list is already shared with you."));
    let yours = get(address, &path, &ana);
    assert_status(&yours, 409);
    assert!(
        yours.contains("This list is already yours.")
            && yours.contains(&format!("href=\"{page}\""))
    );

    caio_accepts_the_link(address, &path, &page);

    // Cancelling makes every waiting link stop working.
    let second = post(
        address,
        &page,
        &ana,
        &format!("csrf={token}&acao=compartilhar"),
    );
    let (_, second_path) = invitation_link(&second);
    let cancelled = post(
        address,
        &page,
        &ana,
        &format!("csrf={token}&acao=cancelar_convites"),
    );
    assert_eq!(
        location(&cancelled),
        format!("{page}?aviso=convites_cancelados")
    );
    let gone = get(address, &second_path, &bia);
    assert_status(&gone, 410);
    assert!(gone.contains("This link no longer works; ask for a new one."));
}

/// Caio signs in from the link, comes back to it, accepts it, and the link stops
/// working (item 23).
fn caio_accepts_the_link(address: SocketAddr, path: &str, page: &str) {
    let visitor = get(address, path, "");
    let sign_in = location(&visitor).to_owned();
    assert!(
        sign_in.starts_with("/conta/entrar?voltar=%2Fconta%2Flistas%2Fconvite%3Fchave%3D"),
        "{sign_in}"
    );
    let (caio, back) = reader_back(address, "000789", &sign_in);
    assert_eq!(back, path);
    let invited = get(address, path, &caio);
    assert_status(&invited, 200);
    assert!(
        invited.contains("Ana shares the list “Reading club” with you."),
        "{invited}"
    );
    let token = csrf(&invited).to_owned();
    let key = path.split_once("chave=").unwrap().1;
    assert_status(
        &post(
            address,
            "/conta/listas/convite",
            &caio,
            &format!("csrf=x&chave={key}"),
        ),
        403,
    );
    let accepted = post(
        address,
        "/conta/listas/convite",
        &caio,
        &format!("csrf={token}&chave={key}"),
    );
    assert_eq!(location(&accepted), format!("{page}?aviso=aceita"));
    let shared = get(address, &format!("{page}?aviso=aceita"), &caio);
    assert!(
        shared.contains("The list is now shared with you."),
        "{shared}"
    );
    assert!(get(address, "/conta/listas", &caio).contains("Shared by Ana"));
    let used = get(address, path, &caio);
    assert_status(&used, 410);
    assert_status(
        &get(address, "/conta/listas/convite?chave=nothing", &caio),
        410,
    );
}

#[test]
fn sharing_is_off_unless_the_library_turns_it_on() {
    let data = tempfile::tempdir().unwrap();
    let club = library(data.path());
    let (_server, address) = start(data.path());
    let page = format!("/conta/listas/{}", club.0);
    let ana = reader(address, "000123");
    let owned = get(address, &page, &ana);
    assert!(!owned.contains("value=\"compartilhar\""));
    let token = csrf(&owned).to_owned();
    for action in [
        "compartilhar",
        "cancelar_convites",
        "remover_pessoa&leitor=2",
        "passar&leitor=2",
    ] {
        assert_status(
            &post(address, &page, &ana, &format!("csrf={token}&acao={action}")),
            404,
        );
    }
    // Bia keeps the list shared with her, without "Leave this list" (item 21).
    let bia = reader(address, "000456");
    let hers = get(address, &page, &bia);
    assert!(hers.contains("Reading club") && !hers.contains("value=\"sair\""));
    let bia_token = csrf(&get(address, "/conta/listas", &bia)).to_owned();
    assert_status(
        &post(address, &page, &bia, &format!("csrf={bia_token}&acao=sair")),
        404,
    );
    let key = "0".repeat(64);
    assert_status(
        &get(address, &format!("/conta/listas/convite?chave={key}"), &ana),
        404,
    );
}

/// The library file that lets patrons share lists.
fn sharing_on(data: &Path) {
    std::fs::write(
        data.join("elzevir.toml"),
        "[opac]\nlist_sharing = true\naddress = \"https://opac.example.org/\"\n",
    )
    .unwrap();
}

/// The patron numbers the owner's page sends back for its sharees.
fn sharee_numbers(page: &str) -> Vec<String> {
    page.split("name=\"leitor\" value=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().to_owned())
        .collect()
}

#[test]
fn the_owner_passes_the_list_on_and_the_new_owner_removes_them() {
    let data = tempfile::tempdir().unwrap();
    let club = library(data.path());
    sharing_on(data.path());
    let (_server, address) = start(data.path());
    let page = format!("/conta/listas/{}", club.0);

    // Ana sees Bia among the people who share the list, once per form (item 24).
    let ana = reader(address, "000123");
    let owned = get(address, &page, &ana);
    assert!(
        owned.contains("People who share it") && owned.contains("<strong>Bia</strong>"),
        "{owned}"
    );
    assert!(owned.contains("since ") && !owned.contains("value=\"sair\""));
    let numbers = sharee_numbers(&owned);
    assert_eq!(numbers.len(), 2, "{numbers:?}");
    let bia_number = numbers[0].clone();
    let token = csrf(&owned).to_owned();
    let refused = post(address, &page, &ana, &format!("csrf={token}&acao=sair"));
    assert_status(&refused, 422);
    assert!(refused.contains("The owner cannot leave the list; delete it or pass it on."));
    let nobody = post(
        address,
        &page,
        &ana,
        &format!("csrf={token}&acao=passar&leitor=999"),
    );
    assert_status(&nobody, 422);
    assert!(nobody.contains("This person no longer shares the list."));
    assert_status(
        &post(
            address,
            &page,
            &ana,
            &format!("csrf={token}&acao=passar&leitor=Bia"),
        ),
        400,
    );

    // Bia sees no one and cannot remove anyone.
    let bia = reader(address, "000456");
    let hers = get(address, &page, &bia);
    assert!(!hers.contains("People who share it") && hers.contains("value=\"sair\""));
    let bia_token = csrf(&get(address, "/conta/listas", &bia)).to_owned();
    assert_status(
        &post(
            address,
            &page,
            &bia,
            &format!("csrf={bia_token}&acao=remover_pessoa&leitor={bia_number}"),
        ),
        403,
    );

    // Ana passes the list to Bia and still shares it (item 25).
    let passed = post(
        address,
        &page,
        &ana,
        &format!("csrf={token}&acao=passar&leitor={bia_number}"),
    );
    assert_eq!(location(&passed), format!("{page}?aviso=passada"));
    let now_shared = get(address, &format!("{page}?aviso=passada"), &ana);
    assert!(
        now_shared.contains("The list was passed on; you still share it.")
            && now_shared.contains("Shared by Bia")
            && now_shared.contains("value=\"sair\""),
        "{now_shared}"
    );
    let now_hers = get(address, &page, &bia);
    assert!(
        now_hers.contains("value=\"compartilhar\"") && now_hers.contains("<strong>Ana</strong>")
    );

    // Bia stops sharing it with Ana, who no longer finds it.
    let ana_number = sharee_numbers(&now_hers)[0].clone();
    let removed = post(
        address,
        &page,
        &bia,
        &format!("csrf={bia_token}&acao=remover_pessoa&leitor={ana_number}"),
    );
    assert_eq!(location(&removed), format!("{page}?aviso=pessoa_removida"));
    assert!(
        get(address, &format!("{page}?aviso=pessoa_removida"), &bia)
            .contains("The list is no longer shared with this person.")
    );
    assert_status(&get(address, &page, &ana), 404);
}

#[test]
fn a_sharee_leaves_a_list() {
    let data = tempfile::tempdir().unwrap();
    let club = library(data.path());
    sharing_on(data.path());
    let (_server, address) = start(data.path());
    let page = format!("/conta/listas/{}", club.0);
    let bia = reader(address, "000456");
    let token = csrf(&get(address, "/conta/listas", &bia)).to_owned();
    let left = post(address, &page, &bia, &format!("csrf={token}&acao=sair"));
    assert_eq!(location(&left), "/conta/listas?saiu=Reading+club");
    let lists = get(address, "/conta/listas?saiu=Reading+club", &bia);
    assert!(
        lists.contains("You no longer share the list “Reading club”.")
            && !lists.contains("Shared by Ana"),
        "{lists}"
    );
    assert_status(&get(address, &page, &bia), 404);
    assert_status(
        &post(address, &page, &bia, &format!("csrf={token}&acao=sair")),
        404,
    );
    let ana = reader(address, "000123");
    assert!(!get(address, &page, &ana).contains("People who share it"));
}
