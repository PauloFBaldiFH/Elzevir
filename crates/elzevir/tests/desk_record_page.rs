// SPDX-License-Identifier: GPL-3.0-or-later
//! The minimal record of the desk and the cataloger's list, through the running server
//! (docs/specs/circulation/desk-record.md; evolution roadmap item W3-18).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const PAGE: &str = "/equipe/circulacao/registro-minimo";
const LIST: &str = "/equipe/acervo/registros-minimos";
const PASSWORD: &str = "synthetic-password";

/// Two staff accounts and a policy, and a branch when asked.
fn library(data: &Path, branch: bool) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let submit = |command| store.submit(command).unwrap().wait().unwrap();
    for (login, permission) in [
        ("balcao", Permission::FastCataloging),
        ("catalogo", Permission::Cataloguing),
        ("caixa", Permission::OperateDesk),
    ] {
        submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [Permission::StaffInterface, permission].into(),
        }));
    }
    let mut codes = vec![(CodeTable::ItemType, "Livros")];
    if branch {
        codes.push((CodeTable::Branch, "Central"));
    }
    for (table, name) in codes {
        submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table,
                code: name.to_owned(),
                name: name.to_owned(),
            },
        ])));
    }
    store.shutdown().unwrap();
}

struct Person {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Person {
    fn new(address: SocketAddr, login: &str) -> Self {
        let (session, csrf) = sign_in(address, login, PASSWORD);
        Self {
            address,
            session,
            csrf,
        }
    }

    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.session, "")
    }

    fn post(&self, path: &str, body: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.session
        );
        let body = format!("csrf={}&{body}", self.csrf);
        request(self.address, "POST", path, &headers, &body)
    }
}

fn has_status(response: &str, status: u16) -> bool {
    response.starts_with(&format!("HTTP/1.0 {status} "))
}

/// Where a redirection leads.
fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            name.eq_ignore_ascii_case("location").then_some(value)
        })
        .unwrap_or_else(|| panic!("no redirection: {response}"))
}

/// Asks the public search for `title` until the answer has it, or not, as `expected`.
fn public_search(address: SocketAddr, title: &str, expected: bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let found = request(address, "GET", &format!("/api/v1/search?q={title}"), "", "");
        // The answer repeats the search itself, so only its results count.
        if found.contains("\"total\":0") != expected {
            return;
        }
        assert!(Instant::now() < deadline, "{expected}: {found}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The input called `name`, up to the end of its tag.
fn input<'a>(page: &'a str, name: &str) -> &'a str {
    let (_, rest) = page
        .split_once(&format!("name=\"{name}\""))
        .unwrap_or_else(|| panic!("{name}: {page}"));
    rest.split_once('>').unwrap().0
}

#[test]
fn a_book_is_registered_at_the_desk_and_reviewed_in_the_catalog() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), true);
    let (_server, address) = start(data.path());
    let desk = Person::new(address, "balcao");

    // The only policy is already chosen, and the first field is the barcode's.
    let page = desk.get(PAGE);
    assert!(has_status(&page, 200), "{page}");
    assert!(input(&page, "codigo").contains("autofocus"), "{page}");
    assert!(!page.contains("<option value=\"\""), "{page}");
    assert!(!page.contains(LIST), "the desk does not review");
    // A code read elsewhere goes to its field.
    let isbn = desk.get(&format!("{PAGE}?codigo=9788535902778"));
    assert!(input(&isbn, "isbn").contains("value=\"9788535902778\""));
    assert!(input(&isbn, "codigo").contains("value=\"\""));
    let label = desk.get(&format!("{PAGE}?codigo=0042"));
    assert!(input(&label, "codigo").contains("value=\"0042\""));

    // A mistake keeps what was typed and puts the focus on it.
    let wrong = desk.post(PAGE, "codigo=AB-0042&titulo=&isbn=123&politica=1");
    assert!(has_status(&wrong, 422), "{wrong}");
    assert!(input(&wrong, "codigo").contains("value=\"AB-0042\""));
    assert!(input(&wrong, "titulo").contains("autofocus"));
    assert!(wrong.contains("desk-record-error-isbn"));

    let sent = "codigo=AB-0042&titulo=Mareluz&autor=&isbn=&politica=1";
    let created = desk.post(PAGE, sent);
    assert!(has_status(&created, 303), "{created}");
    let page = desk.get(location(&created));
    assert!(
        page.contains("Created: “Mareluz”, barcode AB-0042."),
        "{page}"
    );
    // Sent twice, it answers the same and creates nothing.
    assert_eq!(location(&desk.post(PAGE, sent)), location(&created));

    let alike = desk.post(PAGE, "codigo=ab0042&titulo=Outro&politica=1");
    assert!(has_status(&alike, 409), "{alike}");
    assert!(alike.contains("name=\"confirmado\" value=\"alike_barcode\""));
    assert!(input(&alike, "codigo").contains("autofocus"));
    let taken = desk.post(
        PAGE,
        "codigo=AB-0042&titulo=Outro&politica=1&confirmado=alike_barcode",
    );
    assert!(has_status(&taken, 409), "{taken}");
    assert!(taken.contains("Nothing was created: the barcode AB-0042"));
    let anyway = desk.post(
        PAGE,
        "codigo=ab0042&titulo=Outro&politica=1&confirmado=alike_barcode",
    );
    assert!(has_status(&anyway, 303), "{anyway}");

    review(address);
}

/// The cataloger's side: the count, the list, and what the public sees after each answer.
fn review(address: SocketAddr) {
    public_search(address, "Mareluz", false);
    let cataloger = Person::new(address, "catalogo");
    let hub = cataloger.get("/equipe/modulo/catalogo");
    assert!(hub.contains(LIST), "{hub}");
    let list = cataloger.get(LIST);
    assert!(has_status(&list, 200), "{list}");
    assert!(list.contains("Mareluz") && list.contains("AB-0042") && list.contains("balcao"));

    let shown = cataloger.post(LIST, "instancia=1&pagina=1&linha=0&mostrar=1");
    let list = cataloger.get(location(&shown));
    assert!(list.contains("Off the list: Mareluz."), "{list}");
    assert!(list.contains("Outro"));
    public_search(address, "Mareluz", true);
    let kept = cataloger.post(LIST, "instancia=2&pagina=1&linha=0&mostrar=0");
    assert!(has_status(&kept, 303), "{kept}");
    public_search(address, "Outro", false);
    let again = cataloger.post(LIST, "instancia=2&pagina=1&linha=0&mostrar=1");
    assert!(has_status(&again, 409), "{again}");
    assert!(again.contains("Nothing changed"), "{again}");
    public_search(address, "Outro", false);

    let history = cataloger.get("/equipe/acervo/instancia/2/historico");
    assert!(
        history.contains("Created at the desk, as a minimal record"),
        "{history}"
    );
}

#[test]
fn each_page_asks_for_its_permission_and_a_branch() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), false);
    let (_server, address) = start(data.path());
    let loans = Person::new(address, "caixa");
    assert!(has_status(&loans.get(PAGE), 403));
    assert!(has_status(&loans.get(LIST), 403));
    let body = "codigo=1&titulo=Mareluz&politica=1";
    assert!(has_status(&loans.post(PAGE, body), 403));

    let desk = Person::new(address, "balcao");
    assert!(has_status(&desk.get(LIST), 403));
    let page = desk.get(PAGE);
    assert!(page.contains("An Item needs a branch"), "{page}");
    assert!(has_status(&desk.post(PAGE, body), 409));
    let forged = request(
        address,
        "POST",
        PAGE,
        &format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            desk.session
        ),
        "csrf=forged&codigo=1&titulo=Mareluz&politica=1",
    );
    assert!(has_status(&forged, 403), "{forged}");
    // Whoever catalogs creates them too.
    assert!(has_status(&Person::new(address, "catalogo").get(PAGE), 200));
}
