// SPDX-License-Identifier: GPL-3.0-or-later
//! The screen of the servers records are copied from, through the running server
//! (docs/specs/catalog/copy-cataloging.md, section 1, items 6b to 6h).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{Server, between, header, request, sign_in, start};

const LIST: &str = "/equipe/admin/servidores";
const PASSWORD: &str = "synthetic-password";

/// A library whose `elzevir.toml` names no server, with two people who keep the list and
/// one who only catalogues.
fn library(data: &Path) -> (Server, SocketAddr) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("ana", Permission::CatalogServers),
        ("rui", Permission::CatalogServers),
        ("cata", Permission::Cataloguing),
    ] {
        store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
    start(data)
}

struct Person {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Person {
    fn of(address: SocketAddr, login: &str) -> Self {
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

    /// Sends a form; an answer that leads to another page is followed.
    fn post(&self, path: &str, body: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.session
        );
        let body = format!("csrf={}&{body}", self.csrf);
        let answer = request(self.address, "POST", path, &headers, &body);
        match header(&answer, "location") {
            Some(page) => self.get(page),
            None => answer,
        }
    }

    fn add(&self, name: &str, more: &str) -> String {
        self.post(&format!("{LIST}/novo"), &fields(name, more))
    }
}

/// A Z39.50 server as the form sends it, with `more` for the fields that differ.
fn fields(name: &str, more: &str) -> String {
    let mut fields = vec![
        ("nome", name),
        ("tipo", "bibliographic"),
        ("protocolo", "z3950"),
        ("limite", "10"),
        ("host", "z.example.org"),
        ("porta", "210"),
        ("bases", "livros"),
        ("sintaxe", "usmarc"),
        ("caracteres", "auto"),
        ("url", ""),
        ("versao", "1.2"),
        ("esquema", "marcxml"),
        ("indice_any", ""),
        ("indice_name", ""),
    ];
    let more: Vec<(&str, &str)> = more
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .collect();
    fields.retain(|(name, _)| more.iter().all(|(other, _)| other != name));
    fields.extend(more);
    fields
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// The names of the rows, in the order shown.
fn names(page: &str) -> Vec<&str> {
    page.split("vendor-name\" href=\"")
        .skip(1)
        .map(|row| between(row, ">", '<'))
        .collect()
}

#[test]
fn the_list_is_kept_filtered_and_ordered_on_the_screen() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");

    let empty = ana.get(LIST);
    assert!(empty.contains("No server yet. Next step:"), "{empty}");

    // A server added is asked from the next search on, unless the box is not ticked.
    let page = ana.add("Alfa", "em_uso=1&pais=br");
    assert!(page.contains("“Alfa” is on the list."), "{page}");
    ana.add("Beta", "em_uso=1&pais=US&bases=um, dois");
    ana.add("Gama", "pais=US");
    let page = ana.add(
        "Nomes",
        "em_uso=1&tipo=authority&protocolo=sru&url=https://sru.example.org/nomes&indice_name=local.name&indice_isbn=x",
    );
    // An index of the other kind of records is not of this server; the tab shown is its own.
    assert!(page.contains("Authority records (1)"), "{page}");
    assert_eq!(names(&page), ["Nomes"]);

    let page = ana.get(LIST);
    assert_eq!(names(&page), ["Alfa", "Beta", "Gama"]);
    assert!(page.contains("3 of 3 servers shown. A search asks 2 of them."));
    assert!(page.contains("z.example.org:210/um, dois"), "{page}");

    // Moving, changing the state and hiding return to the list with its filters.
    let page = ana.post(&format!("{LIST}/2/mover?"), "passo=sobe");
    assert_eq!(names(&page), ["Beta", "Alfa", "Gama"]);
    assert!(page.contains("changed places"), "{page}");
    // At the top, only the way down is left, and the focus is on it.
    assert!(
        page.contains("aria-label=\"Move down: Beta\" autofocus"),
        "{page}"
    );
    let page = ana.post(
        &format!("{LIST}/2/situacao?pais=US"),
        "row_version=1&situacao=hidden",
    );
    assert_eq!(names(&page), ["Gama"]);
    assert!(page.contains("Show the hidden one"), "{page}");
    assert!(!page.contains("Move up"), "a filtered list offers no move");
    assert_eq!(
        names(&ana.get(&format!("{LIST}?situacao=hidden"))),
        ["Beta"]
    );
    assert_eq!(names(&ana.get(&format!("{LIST}?nome=ALFA"))), ["Alfa"]);
    let none = ana.get(&format!("{LIST}?nome=zeta"));
    assert!(none.contains("No server matches these filters."), "{none}");

    // The page of a server says its state, and its History what each change did.
    assert!(ana.get(&format!("{LIST}/2")).contains("Hidden: the server"));
    ana.post(
        &format!("{LIST}/2"),
        &format!(
            "row_version=2&{}",
            fields("Beta", "limite=25&bases=um, dois&pais=US")
        ),
    );
    let history = ana.get(&format!("{LIST}/2/historico"));
    for line in [
        "Server added",
        "Moved up in the order",
        "Hidden",
        "10 s",
        "25 s",
    ] {
        assert!(history.contains(line), "{line}: {history}");
    }
    assert!(!history.contains("Other change"), "{history}");

    // Removing says what is left, and the address of the server leads to the list.
    let page = ana.post(&format!("{LIST}/2/remover"), "row_version=3");
    assert!(page.contains("“Beta” deleted from the list."), "{page}");
    let gone = ana.get(&format!("{LIST}/2"));
    assert!(gone.starts_with("HTTP/1.0 404"), "{gone}");
    assert!(gone.contains("no longer on the list"), "{gone}");
}

#[test]
fn a_refusal_keeps_what_was_typed_and_marks_the_field() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    ana.add("Alfa", "em_uso=1");

    for (more, field, said) in [
        ("limite=dez", "limite", "“dez” is not a whole number"),
        ("limite=90", "limite", "“90” is not a whole number"),
        ("porta=0", "porta", "“0” is not a number from 1"),
        (
            "host=z.example.org:210",
            "host",
            "z.example.org:210” is not",
        ),
        ("bases=", "bases", "each database needs a name"),
        ("pais=BRA", "pais", "“BRA” is not a country"),
        (
            "caracteres=iso-5426",
            "caracteres",
            "ISO 5426 character set",
        ),
        (
            "tipo=authority&sintaxe=unimarc",
            "sintaxe",
            "authority records in MARC 21 only",
        ),
        (
            "protocolo=sru&url=sru.example.org",
            "url",
            "is not an SRU address",
        ),
        (
            "protocolo=sru&url=https://sru.example.org&esquema=",
            "esquema",
            "the record schema needs",
        ),
    ] {
        let page = ana.add("Outro nome", more);
        assert!(page.starts_with("HTTP/1.0 422"), "{more}: {page}");
        assert!(page.contains(said), "{more}: {page}");
        assert!(page.contains("value=\"Outro nome\""), "{more}: {page}");
        let marked = page
            .split("aria-invalid=\"true\"")
            .next()
            .unwrap()
            .rsplit("name=\"")
            .next()
            .unwrap();
        assert!(
            marked.starts_with(&format!("{field}\"")),
            "{more}: {marked}"
        );
    }
    let taken = ana.add("Alfa", "em_uso=1");
    assert!(
        taken.contains("already has a Z39.50 server named “Alfa”"),
        "{taken}"
    );
    // The same name in the other protocol is another origin.
    let sru = ana.add("Alfa", "protocolo=sru&url=https://sru.example.org");
    assert_eq!(names(&sru), ["Alfa", "Alfa"]);
}

#[test]
fn two_people_editing_one_server_get_the_conflict_notice() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    let rui = Person::of(address, "rui");
    ana.add("Alfa", "em_uso=1");
    let one = format!("{LIST}/1");

    let opened = format!("row_version=1&{}", fields("Alfa", "limite=20"));
    ana.post(&one, &opened);
    let refused = rui.post(
        &one,
        &format!("row_version=1&{}", fields("Alfa", "porta=2100")),
    );
    assert!(refused.starts_with("HTTP/1.0 422"), "{refused}");
    assert!(refused.contains("ana changed this server on "), "{refused}");
    // The difference is shown field by field, and what was typed stays.
    assert!(refused.contains("<td>20 s</td><td>10 s</td>"), "{refused}");
    assert!(
        refused.contains("<td>z.example.org:210</td><td>z.example.org:2100</td>"),
        "{refused}"
    );
    assert!(
        refused.contains("name=\"porta\" value=\"2100\""),
        "{refused}"
    );
    // Saving again starts from the version kept now, so it is a decision.
    assert!(
        refused.contains("name=\"row_version\" value=\"2\""),
        "{refused}"
    );
    let saved = rui.post(
        &one,
        &format!("row_version=2&{}", fields("Alfa", "porta=2100")),
    );
    assert!(saved.contains("“Alfa” saved."), "{saved}");
    // A button of an old list changes nothing and says who was there before.
    let stale = ana.post(&format!("{one}/situacao?"), "row_version=1&situacao=hidden");
    assert!(stale.starts_with("HTTP/1.0 422"), "{stale}");
    assert!(stale.contains("rui changed this server on "), "{stale}");
    assert_eq!(names(&stale), ["Alfa"]);
}

#[test]
fn only_who_keeps_the_list_opens_it_and_a_forged_form_changes_nothing() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let cataloguer = Person::of(address, "cata");
    for path in [LIST.to_owned(), format!("{LIST}/novo"), format!("{LIST}/1")] {
        let page = cataloguer.get(&path);
        assert!(page.starts_with("HTTP/1.0 403"), "{path}: {page}");
    }
    assert!(cataloguer.add("Alfa", "").starts_with("HTTP/1.0 403"));
    let forged = Person {
        csrf: "forged".to_owned(),
        ..Person::of(address, "ana")
    };
    assert!(forged.add("Alfa", "").starts_with("HTTP/1.0 403"));
    assert!(forged.get(LIST).contains("No server yet."));
}
