// SPDX-License-Identifier: GPL-3.0-or-later
//! The screen of the servers records are copied from, through the running server
//! (docs/specs/catalog/copy-cataloging.md, section 1, items 6b to 6h).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::time::Duration;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::server_discovery::{
    DiscoveryCommand, Progress, Published, Reservation, Verdict, gather, server_key,
};
use elzevir_app::source_health::{
    DaySums, Health, Heard, Misconfigured, PauseReason, Sign, Standing,
};
use elzevir_app::source_search::NoAnswer;
use elzevir_app::source_servers::{ServerCommand, ServerId, SourceServers, read_list};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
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

    /// Ticks or unticks a box of the choice, or takes every mark away.
    fn choose(&self, body: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/json\r\nx-elzevir-csrf: {}\r\n",
            self.session, self.csrf
        );
        let path = "/equipe/acervo/servidores-da-busca";
        request(self.address, "POST", path, &headers, body)
    }

    /// Sends a file to be read.
    fn upload(&self, file: &str) -> String {
        let headers = format!(
            "{}Content-Type: multipart/form-data; boundary=frontier\r\n",
            self.session
        );
        let body = format!(
            "--frontier\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{}\r\n\
             --frontier\r\nContent-Disposition: form-data; name=\"arquivo\"; \
             filename=\"list\"\r\n\r\n{file}\r\n--frontier--\r\n",
            self.csrf
        );
        let path = format!("{LIST}/importar");
        request(self.address, "POST", &path, &headers, &body)
    }

    /// Confirms the preview of `page` with the servers in `chosen`.
    fn confirm(&self, page: &str, chosen: &[usize]) -> String {
        let list = between(page, "name=\"lista\" value=\"", '"');
        let mut body = vec![format!("lista={}", encoded(&unescaped(list)))];
        body.extend(chosen.iter().map(|place| format!("servidor={place}")));
        self.post(&format!("{LIST}/importar/confirmar"), &body.join("&"))
    }

    fn add(&self, name: &str, more: &str) -> String {
        self.post(&format!("{LIST}/novo"), &fields(name, more))
    }
}

/// The text of an attribute.
fn unescaped(attribute: &str) -> String {
    [
        ("&#34;", "\""),
        ("&#39;", "'"),
        ("&#60;", "<"),
        ("&#62;", ">"),
        ("&#38;", "&"),
    ]
    .iter()
    .fold(attribute.to_owned(), |text, (escape, plain)| {
        text.replace(escape, plain)
    })
}

/// `text` as a form writes it.
fn encoded(text: &str) -> String {
    let bytes: Vec<String> = text.bytes().map(|byte| format!("%{byte:02X}")).collect();
    bytes.concat()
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
fn the_attributes_of_a_server_are_kept_shown_and_in_its_history() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");

    let blank = ana.get(&format!("{LIST}/novo"));
    assert!(
        blank.contains("<details class=\"server-attributes\">"),
        "folded while there are none: {blank}"
    );
    assert!(blank.contains("placeholder=\"1=7 5=1\""), "{blank}");

    // Koha's way of writing them is read, and a field of the other records is not.
    ana.add(
        "Alfa",
        "em_uso=1&atributos=@attr 4=1&atributos_title=1=4, 5=100&atributos_name=1=1002",
    );
    let page = ana.get(&format!("{LIST}/1"));
    assert!(
        page.contains("<details class=\"server-attributes\" open>"),
        "{page}"
    );
    assert!(page.contains("name=\"atributos\" value=\"4=1\""), "{page}");
    assert!(
        page.contains("name=\"atributos_title\" value=\"1=4 5=100\""),
        "{page}"
    );
    assert!(
        page.contains("name=\"atributos_name\" value=\"\""),
        "{page}"
    );

    ana.post(
        &format!("{LIST}/1"),
        &format!("row_version=1&{}", fields("Alfa", "")),
    );
    let page = ana.get(&format!("{LIST}/1"));
    assert!(page.contains("name=\"atributos\" value=\"\""), "{page}");
    let history = ana.get(&format!("{LIST}/1/historico"));
    assert!(history.contains("Search attributes"), "{history}");
}

/// docs/specs/catalog/copy-cataloging.md, items 10 to 11c.
#[test]
fn the_password_of_a_server_is_typed_once_and_never_shown() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    let state = |page: &str| -> &'static str {
        if page.contains("The password is kept.") {
            "kept"
        } else if page.contains("This server needs its password") {
            "needed"
        } else {
            "none"
        }
    };
    let edit = |version: u8, more: &str| {
        let body = format!("row_version={version}&{}", fields("Alfa", more));
        ana.post(&format!("{LIST}/1"), &body)
    };

    ana.add("Alfa", "em_uso=1&grupo=g1&login=library&senha=hush hush");
    let page = ana.get(&format!("{LIST}/1"));
    assert_eq!(state(&page), "kept", "{page}");
    assert!(page.contains("name=\"login\" value=\"library\""), "{page}");
    assert!(page.contains("name=\"grupo\" value=\"g1\""), "{page}");

    // A blank field keeps it, and another address needs it again.
    let page = edit(1, "login=library&limite=20");
    assert!(page.contains("“Alfa”"), "{page}");
    assert_eq!(state(&ana.get(&format!("{LIST}/1"))), "kept");
    let page = edit(2, "login=library&host=other.example.org");
    assert!(page.starts_with("HTTP/1.0 422"), "{page}");
    assert!(
        page.contains("the address changed, and the password"),
        "{page}"
    );
    let password = between(&page, "name=\"senha\"", '>');
    assert!(password.contains("aria-invalid=\"true\""), "{password}");

    // A refusal of another field asks for it again, without showing it.
    let page = edit(2, "login=library&porta=x&senha=hush hush");
    assert!(page.contains("Type it once more before saving."), "{page}");
    assert!(!page.contains("hush"), "{page}");

    // In an exported list it is only needed, and in the list the server says so.
    let exported = ana.get(&format!("{LIST}/exportar?formato=json"));
    assert!(exported.contains("\"needs_password\": true"), "{exported}");
    assert!(!exported.contains("hush"), "{exported}");
    std::fs::remove_dir_all(data.path().join("server-passwords")).unwrap();
    ana.add("Beta", "em_uso=1");
    let list = ana.get(LIST);
    assert!(list.contains("needs its password"), "{list}");
    assert!(list.contains("A search asks 1 of them."), "{list}");
    assert_eq!(state(&ana.get(&format!("{LIST}/1"))), "needed");

    // Saying it takes none ends the wait.
    edit(2, "login=&sem_senha=1");
    let page = ana.get(&format!("{LIST}/1"));
    assert_eq!(state(&page), "none", "{page}");
    assert!(!page.contains("sem_senha"), "{page}");
    let history = ana.get(&format!("{LIST}/1/historico"));
    assert!(history.contains("g1 / library"), "{history}");
    assert!(history.contains("Password"), "{history}");
    assert!(!history.contains("hush"), "{history}");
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
            "atributos_title=1=titulo",
            "atributos_title",
            "“1=titulo” is not a list of attributes",
        ),
        (
            "atributos=4",
            "atributos",
            "“4” is not a list of attributes",
        ),
        (
            "atributos_isbn=5=100",
            "atributos_isbn",
            "need a pair that starts with 1",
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
    for path in [
        LIST.to_owned(),
        format!("{LIST}/novo"),
        format!("{LIST}/importar"),
        format!("{LIST}/exportar"),
        format!("{LIST}/1"),
    ] {
        let page = cataloguer.get(&path);
        assert!(page.starts_with("HTTP/1.0 403"), "{path}: {page}");
    }
    assert!(cataloguer.add("Alfa", "").starts_with("HTTP/1.0 403"));
    assert!(cataloguer.upload("[]").starts_with("HTTP/1.0 403"));
    let forged = Person {
        csrf: "forged".to_owned(),
        ..Person::of(address, "ana")
    };
    assert!(forged.add("Alfa", "").starts_with("HTTP/1.0 403"));
    assert!(forged.upload("[]").starts_with("HTTP/1.0 403"));
    let confirmed = forged.post(&format!("{LIST}/importar/confirmar"), "lista=[]&servidor=1");
    assert!(confirmed.starts_with("HTTP/1.0 403"));
    assert!(forged.get(LIST).contains("No server yet."));
}

/// What a server answers to each message of one conversation.
type Conversation = &'static [&'static [u8]];

/// A Z39.50 server on this computer that takes one conversation, then closes.
fn neighbour(answers: Conversation) -> u16 {
    taking(vec![answers])
}

/// A Z39.50 server on this computer that takes one conversation after the other.
fn taking(conversations: Vec<Conversation>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for answers in conversations {
            let (mut stream, _) = listener.accept().unwrap();
            let mut message = vec![0_u8; 4096];
            for answer in answers {
                // Each request of the client is one short write.
                if stream.read(&mut message).unwrap_or(0) == 0 {
                    break;
                }
                stream.write_all(answer).unwrap();
            }
        }
    });
    port
}

const GREETING: &[u8] = include_bytes!("../../elzevir-sources/tests/data/z3950-init-accepted.ber");
const FOUND: &[u8] = include_bytes!("../../elzevir-sources/tests/data/z3950-search-found.ber");
const RECORDS: &[u8] = include_bytes!("../../elzevir-sources/tests/data/z3950-present-records.ber");
const REFUSED: &[u8] =
    include_bytes!("../../elzevir-sources/tests/data/z3950-search-diagnostic.ber");

#[test]
fn a_test_reads_one_record_and_saves_nothing() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");

    // A server not yet in the list, with a word of the operator's.
    let port = neighbour(&[GREETING, FOUND, RECORDS]);
    let here = format!("rede=1&host=127.0.0.1&porta={port}&testar=digitado&palavra=rio");
    let page = ana.add("Vizinha", &here);
    assert!(page.starts_with("HTTP/1.0 200"), "{page}");
    assert!(page.contains("It works. The search for “rio”"), "{page}");
    assert!(page.contains("<li>Read a record: "), "{page}");
    assert!(page.contains("which is not saved yet"), "{page}");
    assert!(page.contains("data-unsaved=\"true\""));
    assert!(page.contains("name=\"nome\" value=\"Vizinha\""));
    assert!(names(&ana.get(LIST)).is_empty());

    // From the list, as it is kept, and in the step it stops at.
    let port = neighbour(&[GREETING, REFUSED]);
    ana.add("Vizinha", &format!("rede=1&host=127.0.0.1&porta={port}"));
    let list = ana.get(LIST);
    assert!(list.contains("aria-label=\"Test: Vizinha\""), "{list}");
    let page = ana.post(&format!("{LIST}/1"), "testar=guardado");
    assert!(
        page.contains("The test stopped at “Search”. The server refused"),
        "{page}"
    );
    assert!(page.contains("(stopped here)</li></ol>"), "{page}");
    assert!(page.contains("data-unsaved=\"false\""), "{page}");
    assert!(!page.contains("which is not saved yet"));

    // Nothing listens there any more.
    let page = ana.post(&format!("{LIST}/1"), "testar=guardado");
    assert!(page.contains("The test stopped at “Connect”"), "{page}");
    assert!(page.contains(&format!("127.0.0.1:{port}/livros")), "{page}");
    // A test is no change: the History holds the adding alone.
    let history = ana.get(&format!("{LIST}/1/historico"));
    assert_eq!(
        history.matches("class=\"history-when\"").count(),
        1,
        "{history}"
    );
}

/// What the searches found out of the servers of the list, written while the program is
/// not running: `Quiet` (1) is paused, `Gone` (2) has a wrong name, `Well` (3) answers.
fn searched(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let now = Timestamp::now();
    let later = now + SignedDuration::from_mins(4 * 60 + 30);
    let yesterday = (now - SignedDuration::from_hours(24))
        .to_zoned(TimeZone::UTC)
        .date();
    let paused = Standing::Paused {
        why: PauseReason::Failures,
        until: later,
    };
    let wrong = Standing::Misconfigured(Misconfigured::NoAddress);
    let answered = DaySums::of(Sign::Answered, Duration::from_millis(800));
    let silent = DaySums::of(Sign::Silent(NoAnswer::Broken), Duration::from_secs(2));
    let heard = [
        (
            1,
            Health::kept(paused, 3, 1, Some(later)),
            answered.and(silent),
        ),
        (2, Health::kept(wrong, 4, 1, None), silent),
        (3, Health::default(), answered),
    ];
    let heard = heard.map(|(id, health, sums)| Heard {
        server: ServerId(id),
        health,
        day: yesterday,
        sums,
    });
    store
        .change_server(None, ServerCommand::Heard(heard.to_vec()))
        .unwrap();
    store.shutdown().unwrap();
}

#[test]
fn a_server_left_alone_says_why_and_is_asked_again_once_it_answers() {
    let data = tempfile::tempdir().unwrap();
    let quiet = taking(vec![&[GREETING, REFUSED], &[GREETING, FOUND, RECORDS]]);
    {
        let (_server, address) = library(data.path());
        let ana = Person::of(address, "ana");
        let here = format!("em_uso=1&rede=1&host=127.0.0.1&porta={quiet}");
        ana.add("Quiet", &here);
        ana.add("Gone", "em_uso=1");
        ana.add("Well", "em_uso=1");
        let page = ana.get(&format!("{LIST}/1"));
        assert!(page.contains("Nothing stands in the way"), "{page}");
        assert!(page.contains("No search asked it in the last 90 days."));
        assert!(!page.contains("Try now"), "{page}");
        assert!(!ana.get(LIST).contains("not asked now: see why"));
    }
    searched(data.path());
    let (_server, address) = start(data.path());
    let ana = Person::of(address, "ana");

    // The list says who and why, and shows only them.
    let list = ana.get(LIST);
    assert!(
        list.contains("2 servers are not asked now: see why"),
        "{list}"
    );
    assert!(list.contains("paused: several times without an answer"));
    assert!(list.contains("to correct: the address"));
    assert!(list.contains("aria-label=\"Try now: Quiet\">Try now</button>"));
    assert!(list.contains("aria-label=\"Test: Well\">Test</button>"));
    let alone = ana.get(&format!("{LIST}?situacao=parados"));
    assert_eq!(names(&alone), ["Quiet", "Gone"]);
    assert!(alone.contains("Status: Not asked now"), "{alone}");

    // The page says it in full, with the days.
    let page = ana.get(&format!("{LIST}/1"));
    let again = "A search asks it again in 4 h.";
    assert!(page.contains(again), "{page}");
    assert!(page.contains("Next step: use “Try now”"), "{page}");
    assert!(page.contains("the servers of the same provider are asked one at a time"));
    assert!(page.contains("it answered 1 of the 2 times a search asked it"));
    let line = "<td>1</td><td>800 ms</td><td>0</td><td>0</td><td>1</td><td>0</td><td>0</td>";
    assert_eq!(page.matches(line).count(), 2, "a day and the total: {page}");
    let gone = ana.get(&format!("{LIST}/2"));
    assert!(gone.contains("correct the server above and save"), "{gone}");

    // Refused, it stays as it was; so does it when other fields are what works.
    let page = ana.post(&format!("{LIST}/1"), "testar=guardado");
    assert!(page.contains("The test stopped at “Search”"), "{page}");
    assert!(page.contains(again), "{page}");
    let port = neighbour(&[GREETING, FOUND, RECORDS]);
    let typed = format!("rede=1&host=127.0.0.1&porta={port}&testar=digitado");
    let page = ana.post(&format!("{LIST}/1"), &fields("Quiet", &typed));
    assert!(page.contains("It works."), "{page}");
    assert!(page.contains(again), "{page}");

    // Once it answers, the next search asks it.
    let page = ana.post(&format!("{LIST}/1"), "testar=guardado");
    assert!(page.contains("It works."), "{page}");
    assert!(page.contains("The next search asks this server again."));
    assert!(page.contains("Nothing stands in the way"), "{page}");
    assert!(!page.contains("Try now"), "{page}");
    let list = ana.get(LIST);
    assert!(
        list.contains("1 server is not asked now: see why"),
        "{list}"
    );
}

/// The box of the exception of the library's own network, ticked.
const EXCEPTION: &str =
    "name=\"rede\" value=\"1\" aria-describedby=\"server-own-network-hint\" checked";

/// docs/specs/catalog/copy-cataloging.md, items 22 to 22b.
#[test]
fn a_server_inside_the_library_is_asked_once_the_screen_says_it_is() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    let port = neighbour(&[GREETING, FOUND, RECORDS]);
    // Saving refuses nothing; the search and the test say what happened and what to do.
    let here = format!("host=localhost&porta={port}");
    ana.add("Inside", &format!("em_uso=1&{here}"));
    let search = || Person::of(address, "cata").get("/equipe/acervo/fontes/1?title=rio");
    let answer = search();
    assert!(
        answer.contains("Not asked: the server’s address is inside a private network."),
        "{answer}"
    );
    let page = ana.post(&format!("{LIST}/1"), "testar=guardado");
    assert!(
        page.contains("The test stopped at “Find the address”"),
        "{page}"
    );
    assert!(
        page.contains("“localhost” leads to an address inside"),
        "{page}"
    );
    // It says nothing of the server, so nothing was counted.
    let page = ana.get(&format!("{LIST}/1"));
    assert!(
        page.contains("No search asked it in the last 90 days."),
        "{page}"
    );
    assert!(!page.contains(EXCEPTION), "{page}");

    let typed = format!("row_version=1&rede=1&{here}");
    ana.post(&format!("{LIST}/1"), &fields("Inside", &typed));
    assert!(ana.get(&format!("{LIST}/1")).contains(EXCEPTION));
    let answer = search();
    assert!(answer.starts_with("HTTP/1.0 200"), "{answer}");
    assert!(!answer.contains("Not asked"), "{answer}");
    let history = ana.get(&format!("{LIST}/1/historico"));
    assert!(
        history.contains("On the library’s own network"),
        "{history}"
    );
}

/// An SRU server on this computer that answers every request with `answer`.
fn catalog(answer: String) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = vec![0_u8; 4096];
            // The connection a test opens only to time it says nothing.
            if stream.read(&mut request).unwrap_or(0) > 0 {
                stream.write_all(answer.as_bytes()).unwrap();
            }
        }
    });
    port
}

/// docs/specs/catalog/copy-cataloging.md, item 19a.
#[test]
fn the_address_a_server_moved_to_is_suggested_and_never_adopted() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    let none =
        "<searchRetrieveResponse><numberOfRecords>0</numberOfRecords></searchRetrieveResponse>";
    let new = catalog(format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{none}",
        none.len()
    ));
    let there = format!("http://127.0.0.1:{new}/cat");
    let old = catalog(format!(
        "HTTP/1.1 301 Moved\r\nLocation: {there}?operation=searchRetrieve\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n"
    ));
    let here = format!("http://127.0.0.1:{old}/sru");
    ana.add(
        "Old",
        &format!("em_uso=1&protocolo=sru&rede=1&url={here}&indice_title=dc.title"),
    );
    assert!(!ana.get(LIST).contains("moved: see the new address"));

    let answer = Person::of(address, "cata").get("/equipe/acervo/fontes/1?title=rio");
    assert!(answer.starts_with("HTTP/1.0 200"), "{answer}");
    assert!(ana.get(LIST).contains("moved: see the new address"));
    let page = ana.get(&format!("{LIST}/1"));
    let says = format!("moved for good to “{there}”");
    assert!(page.contains(&says), "{page}");
    assert!(page.contains(&format!("name=\"url\" value=\"{here}\"")));
    // The link fills the form in and saves nothing.
    let page = ana.get(&format!("{LIST}/1?endereco=novo"));
    assert!(
        page.contains(&format!("name=\"url\" value=\"{there}\"")),
        "{page}"
    );
    assert!(page.contains("data-unsaved=\"true\""), "{page}");
    let kept = ana.get(&format!("{LIST}/1"));
    assert!(kept.contains(&format!("name=\"url\" value=\"{here}\"")));

    // Saved, there is nothing left to suggest.
    let typed = format!("row_version=1&protocolo=sru&rede=1&url={there}&indice_title=dc.title");
    ana.post(&format!("{LIST}/1"), &fields("Old", &typed));
    let list = ana.get(LIST);
    assert!(list.contains(&there), "{list}");
    assert!(!list.contains("moved: see the new address"));
}

#[test]
fn a_test_that_cannot_start_says_what_to_correct() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    let page = ana.add("Vizinha", "porta=muitas&testar=digitado");
    assert!(page.starts_with("HTTP/1.0 422"), "{page}");
    assert!(page.contains("Not tested: the port “muitas”"), "{page}");
    let word = "a".repeat(101);
    let page = ana.add("Vizinha", &format!("testar=digitado&palavra={word}"));
    assert!(page.contains("Not tested: the word to look for"), "{page}");

    let cata = Person::of(address, "cata");
    let page = cata.add("Vizinha", "testar=digitado");
    assert!(page.starts_with("HTTP/1.0 403"), "{page}");
}

/// The servers a search asks, by the names of their answers' places.
fn asked(page: &str) -> Vec<&str> {
    page.split("draft-source-name\">")
        .skip(1)
        .map(|slot| slot.split('<').next().unwrap())
        .collect()
}

#[test]
fn each_operator_chooses_which_servers_the_search_asks() {
    const STATION: &str = "/equipe/acervo/nova";
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    let cata = Person::of(address, "cata");
    assert!(!cata.get(STATION).contains("draft-station"));

    ana.add("Alfa", "em_uso=1");
    ana.add("Beta", "");
    ana.add("Gama", "em_uso=1");
    ana.add("Nomes", "em_uso=1&tipo=authority");
    let page = cata.get(STATION);
    assert_eq!(asked(&page), ["Alfa", "Gama"], "{page}");
    assert!(page.contains("Servers asked: 2 of 3"), "{page}");
    assert!(!page.contains("draft-choice-reset"));

    // Each box is kept at once, for this operator alone.
    let kept = cata.choose(r#"{"records":"bibliographic","server":2,"asked":true}"#);
    assert_eq!(asked(&kept), ["Alfa", "Beta", "Gama"], "{kept}");
    cata.choose(r#"{"records":"bibliographic","server":1,"asked":false}"#);
    let page = cata.get(STATION);
    assert_eq!(asked(&page), ["Beta", "Gama"]);
    assert!(page.contains("draft-choice-reset"), "{page}");
    let list = ana.get(LIST);
    assert!(list.contains("aria-label=\"Stop asking: Alfa\""), "{list}");
    assert!(list.contains("aria-label=\"Ask: Beta\""), "{list}");

    // The search asks what was chosen, and the first server was not.
    let ask = |server| cata.get(&format!("/equipe/acervo/fontes/{server}?title=rio"));
    assert!(ask(1).starts_with("HTTP/1.0 404"));

    // Hidden by the library: gone from the choice, whatever the mark says.
    ana.post(
        &format!("{LIST}/2/situacao"),
        "situacao=hidden&row_version=1",
    );
    let page = cata.get(STATION);
    assert_eq!(asked(&page), ["Gama"]);
    assert!(page.contains("Servers asked: 1 of 2"), "{page}");

    // With no box ticked the page says so, and one step brings the library's list back.
    let none = cata.choose(r#"{"records":"bibliographic","server":3,"asked":false}"#);
    assert!(asked(&none).is_empty());
    assert!(none.contains("No server is asked."), "{none}");
    let back = cata.choose(r#"{"records":"bibliographic"}"#);
    assert_eq!(asked(&back), ["Alfa", "Gama"]);
    assert!(!back.contains("draft-choice-reset"));

    // A server deleted meanwhile, somebody who does not catalogue, and a wrong kind.
    let gone = cata.choose(r#"{"records":"bibliographic","server":99,"asked":true}"#);
    assert!(gone.contains("this server is no longer"), "{gone}");
    let ana_chooses = ana.choose(r#"{"records":"bibliographic","server":1,"asked":false}"#);
    assert!(ana_chooses.starts_with("HTTP/1.0 403"), "{ana_chooses}");
    let wrong = cata.choose(r#"{"records":"books","server":1,"asked":false}"#);
    assert!(wrong.starts_with("HTTP/1.0 422"), "{wrong}");
    // A choice is a preference of a person, not a change of the server.
    let history = ana.get(&format!("{LIST}/1/historico"));
    assert_eq!(history.matches("class=\"history-when\"").count(), 1);
}

#[test]
fn a_list_exported_here_enters_another_library_and_none_is_in_use() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    ana.add("Alfa", "em_uso=1");
    ana.add(
        "Beta",
        "em_uso=1&rede=1&protocolo=sru&url=https%3A%2F%2Fsru.example.org%2Fa&indice_any=cql.any",
    );
    let other_data = tempfile::tempdir().unwrap();
    let (_other_server, other_address) = library(other_data.path());
    let rui = Person::of(other_address, "rui");
    for (format, content_type) in [("json", "application/json"), ("csv", "text/csv")] {
        let answer = ana.get(&format!("{LIST}/exportar?formato={format}"));
        assert!(
            header(&answer, "content-type")
                .unwrap()
                .starts_with(content_type),
            "{answer}"
        );
        assert_eq!(
            header(&answer, "content-disposition"),
            Some(&*format!(
                "attachment; filename=\"elzevir-servers.{format}\""
            ))
        );
        let (_, file) = answer.split_once("\r\n\r\n").unwrap();
        assert!(!file.contains("network"), "{file}");
        let preview = rui.upload(file);
        assert!(preview.starts_with("HTTP/1.0 200"), "{preview}");
        // Reading it enters nothing, so the second format still finds both new.
        assert!(
            preview.contains("2 servers in the file: 2 new"),
            "{preview}"
        );
        if format == "csv" {
            let none = rui.confirm(&preview, &[]);
            assert!(none.starts_with("HTTP/1.0 422"), "{none}");
            assert!(none.contains("no new server is ticked"), "{none}");
            let entered = rui.confirm(&preview, &[2]);
            assert!(entered.contains("1 server entered"), "{entered}");
            assert_eq!(names(&entered), ["Beta"]);
            assert!(entered.contains("A search asks 0 of them"), "{entered}");
        }
    }
    let page = rui.get(&format!("{LIST}/1"));
    assert!(page.contains("value=\"cql.any\""), "{page}");
    // The exception is of the network it was given in.
    assert!(ana.get(&format!("{LIST}/2")).contains(EXCEPTION));
    assert!(!page.contains(EXCEPTION), "{page}");
    let history = rui.get(&format!("{LIST}/1/historico"));
    assert!(history.contains("Server imported from a file"), "{history}");
}

#[test]
fn the_preview_explains_each_server_that_does_not_enter() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    ana.add("Alfa", "em_uso=1");
    let page = ana.upload(concat!(
        "name;kind;host;port;database;password\r\n",
        "Same;z3950;z.example.org;210;livros;hush\r\n",
        "Alfa;z3950;z.example.org;211;livros;\r\n",
        "Twice;z3950;Z.example.org;211;livros;\r\n",
        "Port;z3950;z.example.org;99999;livros;\r\n",
        "<b>Kind</b>;ftp;z.example.org;210;livros;\r\n",
    ));
    for text in [
        "5 servers in the file: 1 new, 2 left out as repeated and 2 with a problem.",
        "their content was not read: password.",
        "Already on the list, with the name “Alfa”.",
        "The same as no. 2 of this file.",
        "Alfa (2)",
        "In the file its name is “Alfa”.",
        "The port “99999” is not",
        "The “kind” field says “ftp”. Write one of these: z3950, sru.",
        "&#60;b&#62;Kind",
    ] {
        assert!(page.contains(text), "{text}: {page}");
    }
    assert!(!page.contains("hush"));

    let koha = ana.upload(concat!(
        "CREATE TABLE `z3950servers` (`id` int, `host` text, `db` text, `password` text, ",
        "`servername` text, `syntax` text, `servertype` text, `recordtype` text);\n",
        "INSERT INTO `z3950servers` VALUES ",
        "(1,'k.example.org','a','hush','Koha','USMARC','zed','biblio'),",
        "(2,'k.example.org','b',NULL,'Text','SUTRS','zed','biblio');\n",
    ));
    assert!(
        koha.contains("It needs a password, which no file brings."),
        "{koha}"
    );
    assert!(
        koha.contains("Elzevir does not read the record format"),
        "{koha}"
    );
    assert!(!koha.contains("hush"));

    for (file, why) in [
        ("Dear library,", "the file has no list of servers"),
        ("[\n{]", "line 2 of the file is incomplete"),
        (&*"x".repeat(1024 * 1024 + 1), "more than 1 MiB"),
    ] {
        let refused = ana.upload(file);
        assert!(refused.starts_with("HTTP/1.0 422"), "{refused}");
        assert!(refused.contains(why), "{why}: {refused}");
    }
    assert_eq!(names(&ana.get(LIST)), ["Alfa"]);
}

/// Whether a box of a server of `page` comes ticked.
fn ticked(page: &str) -> bool {
    let mut boxes = page.split("name=\"servidor\"").skip(1);
    boxes.any(|rest| rest.split('>').next().unwrap().contains(" checked"))
}

/// docs/specs/catalog/copy-cataloging.md, item 40a.
#[test]
fn the_public_servers_come_unticked_and_only_the_chosen_enter() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    let empty = ana.get(LIST);
    assert!(
        empty.contains("shows public servers to choose from"),
        "{empty}"
    );
    let import = ana.get(&format!("{LIST}/importar"));
    assert!(
        import.contains("/equipe/admin/servidores/lista-inicial"),
        "{import}"
    );

    let page = ana.get(&format!("{LIST}/lista-inicial"));
    let new = page.matches("name=\"servidor\"").count();
    assert!(new > 100, "{new}");
    assert!(!ticked(&page), "none is ticked");
    assert!(
        page.contains("Published at www.z-brary.com. Last answered on 2026"),
        "{page}"
    );

    // The second of the list enters, listed and not in use.
    let row = page.split("name=\"servidor\" value=\"2\"").nth(1).unwrap();
    let name = between(row, "<th scope=\"row\">", '<').to_owned();
    ana.confirm(&page, &[2]);
    let list = ana.get(LIST) + &ana.get(&format!("{LIST}?tipo=authority"));
    assert!(list.contains(&name), "{name}: {list}");
    assert!(list.contains("No search asks a server.") || !list.contains("A search asks 1"));
    let again = ana.get(&format!("{LIST}/lista-inicial"));
    assert_eq!(again.matches("name=\"servidor\"").count(), new - 1);
}

/// A discovery that read every page, tested two servers and was stopped, in a library that
/// is closed. Nothing is left to ask, so going on with it uses no network.
fn discovered(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let list = r#"[
        {"name": "Biblioteca Alfa", "kind": "z3950", "host": "alfa.example.br", "database": "books", "country": "BR"},
        {"name": "Biblioteca Beta", "kind": "z3950", "host": "beta.example.br", "database": "books", "country": "BR"}
    ]"#;
    let lines = read_list(list.as_bytes()).unwrap().lines;
    let published = lines.into_iter().map(|line| Published {
        entry: line.entry.unwrap(),
        place: "https://www.z-brary.com/b".to_owned(),
    });
    let found = gather(published.collect(), &[]);
    let keys: Vec<String> = found.iter().map(|one| server_key(&one.entry)).collect();
    let countries = vec!["BR".to_owned()];
    let say = |staff, command| {
        store
            .change_server(staff, ServerCommand::Discovery(command))
            .unwrap();
    };
    let ana = Some(StaffId(1));
    say(ana, DiscoveryCommand::Start { countries });
    let mut found = Some(found);
    for page in 0..Progress::all_pages() {
        // The second page does not answer.
        let found = (page != 1).then(|| found.take().unwrap_or_default());
        say(None, DiscoveryCommand::PageRead { page, found });
    }
    let verdicts = [
        Verdict::Reserved(Reservation::Slow),
        Verdict::NeedsPassword("no guests".to_owned()),
    ];
    for (key, verdict) in keys.into_iter().zip(verdicts) {
        let day = jiff::civil::date(2026, 12, 23);
        say(None, DiscoveryCommand::Tested { key, verdict, day });
    }
    say(ana, DiscoveryCommand::Pause);
    store.shutdown().unwrap();
}

/// Items 41 to 41e.
#[test]
fn what_a_discovery_found_enters_only_when_somebody_chooses_it() {
    let dir = tempfile::tempdir().unwrap();
    let (server, address) = library(dir.path());
    let ana = Person::of(address, "ana");
    let discover = format!("{LIST}/descobrir");
    assert!(ana.get(LIST).contains(&discover));
    let page = ana.get(&discover);
    assert!(page.contains("value=\"comecar\""), "{page}");
    assert!(!page.contains("value=\"pausar\""), "{page}");
    let refused = ana.post(&discover, "acao=comecar&paises=BR%2C+Portugal");
    assert!(refused.contains(" 422 "), "{refused}");
    assert!(refused.contains("Portugal”"), "{refused}");
    assert!(refused.contains("value=\"BR, Portugal\""), "{refused}");
    let cata = Person::of(address, "cata");
    assert!(!cata.get(&discover).contains("value=\"comecar\""));
    drop(server);

    discovered(dir.path());
    let (_server, address) = start(dir.path());
    let ana = Person::of(address, "ana");
    let page = ana.get(&discover);
    for said in [
        "Stopped for now.",
        "1 page did not answer",
        "2 of 2 servers tested.",
        "Only servers of: BR.",
        "Can be used (1)",
        "Need a password (1)",
        "more than 5 seconds",
        "value=\"continuar\"",
    ] {
        assert!(page.contains(said), "{said}: {page}");
    }
    assert_eq!(page.matches("name=\"servidor\"").count(), 1);
    assert!(!ticked(&page), "none is ticked");
    let others = ana.get(&format!("{discover}?resultado=password"));
    assert!(others.contains("Biblioteca Beta"), "{others}");
    assert!(others.contains("“no guests”"), "{others}");

    ana.confirm(&page, &[1]);
    assert!(ana.get(LIST).contains("Biblioteca Alfa"));
    assert!(!ana.get(&discover).contains("name=\"servidor\""));

    let on = ana.post(&discover, "acao=continuar");
    assert!(!on.contains("value=\"continuar\""), "{on}");
}
