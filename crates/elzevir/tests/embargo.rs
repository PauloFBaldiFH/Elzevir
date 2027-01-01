// SPDX-License-Identifier: GPL-3.0-or-later
//! A work under embargo asked for at every public address of the running server, before its
//! day and after (docs/specs/repository/academic-output.md, sections 2, 3 and 9).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use elzevir_app::catalog::{CatalogCommand, WorkChange};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::creating::new_record;
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{header, request, routed_addresses, sign_in, start};
use rusqlite::Connection;

/// The title of the work, which nobody outside may read before its day.
const TITLE: &str = "Zefirologia do litoral";
/// What its file says.
const BYTES: &str = "%PDF-1.7 zefiro reservado";
/// Another record, which is public all along.
const OTHER: &str = "Anais do litoral";

fn repository(data: &Path, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .arg("repository")
        .arg("--data-dir")
        .arg(data)
        .args(["--min-free-bytes", "0"])
        .args(args)
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{args:?}: {error}");
    let text = String::from_utf8(output.stdout).unwrap();
    text.trim_end().to_owned()
}

/// A library with the two records, the first with a deposit of one file: the deposit and the
/// address of its file.
fn library(data: &Path) -> (String, String) {
    let oai = "[oai]\nenabled = true\nrepository_identifier = \"biblioteca.example\"\n\
               base_url = \"https://biblioteca.example/oai\"\nrepository_name = \"Exemplo\"\n\
               admin_email = [\"admin@biblioteca.example\"]\n\
               [sru]\nenabled = true\nbase_url = \"https://biblioteca.example/sru\"\n\
               title = \"Exemplo\"\n";
    std::fs::write(data.join("elzevir.toml"), oai).unwrap();
    std::fs::File::create(data.join("elzevir.lock")).unwrap();
    let database = data.join("elzevir.db");
    let store = ElzevirStore::open(&database, &StoreConfig::default(), ElzevirHandler).unwrap();
    let submit = |command| store.submit(command).unwrap().wait().unwrap();
    for title in [TITLE, OTHER] {
        let record = new_record(vec![WorkChange::Title(title.to_owned())], Vec::new()).unwrap();
        submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record,
        ))));
    }
    submit(WriteCommand::Staff(StaffCommand::Create {
        login: "ana".to_owned(),
        password_hash: hash_password("synthetic-password").unwrap(),
        permissions: Permission::ALL.into_iter().collect(),
    }));
    store.shutdown().unwrap();
    let deposit = repository(data, &["draft", "1"]);
    let file = repository(data, &["add-file", &deposit, "Tese", "primary", "public"]);
    let bytes = data.join("tese.pdf");
    std::fs::write(&bytes, BYTES).unwrap();
    let upload = [
        "upload",
        &deposit,
        &file,
        bytes.to_str().unwrap(),
        "--name",
        "tese.pdf",
        "--media-type",
        "application/pdf",
        "--operation",
        "00000000000000000000000000000001",
    ];
    repository(data, &upload);
    let file = format!("/repository/{deposit}/files/{file}/versions/1");
    (deposit, file)
}

/// Every public address, for the record, for its deposit and in each way the public asks.
fn public_requests(deposit: &str, file: &str) -> BTreeSet<String> {
    const ASKED: [&str; 13] = [
        "",
        "?q=zefirologia",
        "?q=litoral&sort=title",
        "?q=",
        "?escopo=repositorios&q=",
        "?format=ris",
        "?format=bibtex",
        "?format=mods",
        "?format=dc",
        "?campo=titulo&de=zefir",
        "?verb=ListRecords&metadataPrefix=marcxml",
        "?verb=ListRecords&metadataPrefix=oai_dc",
        "?version=1.1&operation=searchRetrieve&query=litoral&recordSchema=marcxml",
    ];
    let private = ["/equipe", "/conta", "/api/v1/patron", "/api/v1/staff"];
    let mut asked: BTreeSet<String> = routed_addresses()
        .into_iter()
        .filter(|address| !private.iter().any(|area| address.starts_with(area)))
        .flat_map(|address| ASKED.map(|query| format!("{address}{query}")))
        .collect();
    asked.insert(format!("/repository/{deposit}"));
    asked.insert(file.to_owned());
    asked.insert(format!("{file}?view=1"));
    for prefix in ["marcxml", "marc21", "oai_dc", "bibframe"] {
        asked.insert(format!("{HARVESTED}&metadataPrefix={prefix}"));
        for verb in ["ListRecords", "ListIdentifiers"] {
            asked.insert(format!("/oai?verb={verb}&metadataPrefix={prefix}"));
        }
    }
    asked
}

const HARVESTED: &str = "/oai?verb=GetRecord&identifier=biblioteca.example:1";

/// The addresses whose answer has `text`.
fn saying(address: SocketAddr, asked: &BTreeSet<String>, text: &str) -> BTreeSet<String> {
    let answers = |path: &&String| request(address, "GET", path, "", "").contains(text);
    asked.iter().filter(answers).cloned().collect()
}

#[track_caller]
fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn finds(address: SocketAddr, text: &str) -> bool {
    let answer = request(address, "GET", &format!("/api/v1/search?q={text}"), "", "");
    answer.contains("\"instance\":")
}

/// Somebody of the staff at the screen of a deposit.
struct Desk {
    address: SocketAddr,
    path: String,
    session: String,
    token: String,
}

impl Desk {
    fn new(address: SocketAddr, deposit: &str) -> Self {
        let (session, token) = sign_in(address, "ana", "synthetic-password");
        let path = format!("/equipe/repositorio/{deposit}");
        Self {
            address,
            path,
            session,
            token,
        }
    }

    fn sends(&self, form: &str) -> String {
        let form = format!("csrf={}&{form}", self.token);
        let head = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.session
        );
        request(self.address, "POST", &self.path, &head, &form)
    }

    /// What the page has in the form of the embargo, to be sent back with a change of it.
    fn read(&self) -> String {
        let page = request(self.address, "GET", &self.path, &self.session, "");
        let (_, after) = page.split_once("name=\"read\" value=\"").unwrap();
        after.split('"').next().unwrap().to_owned()
    }

    #[track_caller]
    fn does(&self, form: &str) {
        let answer = self.sends(form);
        let done = answer.starts_with("HTTP/1.0 303 ") || answer.starts_with("HTTP/1.0 200 ");
        assert!(done, "{form}: {answer}");
    }

    #[track_caller]
    fn is_refused(&self, form: &str, words: &str) {
        let answer = self.sends(form);
        assert!(answer.starts_with("HTTP/1.0 4"), "{form}: {answer}");
        assert!(answer.contains(words), "{form}: {answer}");
    }
}

#[test]
fn a_work_under_embargo_leaves_by_no_public_address_before_its_day() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let (deposit, file) = library(data);
    let asked = public_requests(&deposit, &file);
    let (server, address) = start(data);
    let desk = Desk::new(address, &deposit);
    desk.does("action=licence&licence=CC+BY+4.0");
    desk.does("action=publish");
    wait_until("the index has the record", || finds(address, "zefirologia"));
    // While it is public many addresses tell it, so silence afterwards means something.
    let told = saying(address, &asked, TITLE);
    assert!(told.len() > 20, "{told:?}");
    let harvested = format!("{HARVESTED}&metadataPrefix=oai_dc");
    assert!(told.contains(&harvested), "{told:?}");
    let given = saying(address, &asked, BYTES);
    assert_eq!(given, [file.clone(), format!("{file}?view=1")].into());
    let public = request(address, "GET", "/record/1", "", "");
    assert!(public.contains("https://creativecommons.org/licenses/by/4.0/"));
    let core = request(address, "GET", &harvested, "", "");
    let rights = "<dc:rights>https://creativecommons.org/licenses/by/4.0/</dc:rights>";
    assert!(core.contains(rights), "{core}");

    let embargo = "action=embargo&last_day=2099-12-30&reason=patent&words=";
    desk.is_refused(embargo, "Withdraw it first");
    desk.does("action=withdraw");
    desk.does(embargo);
    wait_until("the index lost the record", || {
        !finds(address, "zefirologia")
    });
    for text in [TITLE, BYTES, "zefir"] {
        let asked: BTreeSet<String> = asked
            .iter()
            // What was typed comes back in the page that found nothing.
            .filter(|path| text != "zefir" || !path.contains("zefir"))
            .cloned()
            .collect();
        assert_eq!(saying(address, &asked, text), BTreeSet::new(), "{text}");
    }
    let gone = request(address, "GET", &harvested, "", "");
    assert!(gone.contains("status=\"deleted\""), "{gone}");
    assert!(finds(address, "anais"));

    // Nobody opens it by another way.
    desk.is_refused("action=publish", "under embargo");
    let edited = "UPDATE instances SET opac_hidden = 0 WHERE id = 1";
    let database = Connection::open(data.join("elzevir.db")).unwrap();
    database.execute(edited, []).unwrap();
    let hidden = "SELECT opac_hidden FROM instances WHERE id = 1";
    let hidden: bool = database.query_row(hidden, [], |row| row.get(0)).unwrap();
    assert!(hidden);
    drop(server);

    // The day comes while the server is off, and the first round of the tasks opens it.
    let past = "UPDATE repo_embargoes SET last_day = '2026-01-01'";
    database.execute(past, []).unwrap();
    let (_server, address) = start(data);
    let page = format!("/repository/{deposit}");
    wait_until("the deposit opened", || {
        request(address, "GET", &page, "", "").starts_with("HTTP/1.0 200 ")
    });
    assert!(request(address, "GET", &file, "", "").contains(BYTES));
    wait_until("the index has it again", || finds(address, "zefirologia"));
    let back = request(address, "GET", &harvested, "", "");
    assert!(back.contains(TITLE), "{back}");
    let kinds = "SELECT group_concat(kind) FROM (SELECT kind FROM audit_log
                 WHERE kind LIKE 'repository.%embargo' ORDER BY seq)";
    let kinds: String = database.query_row(kinds, [], |row| row.get(0)).unwrap();
    assert_eq!(kinds, "repository.embargo,repository.end_embargo");
}

#[test]
fn a_record_may_show_with_the_day_and_without_the_files() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let (deposit, file) = library(data);
    let asked = public_requests(&deposit, &file);
    let (_server, address) = start(data);
    let desk = Desk::new(address, &deposit);
    let day = "action=embargo&last_day=2099-12-30";
    desk.is_refused(&format!("{day}&reason=other&words=+"), "Say the reason");
    desk.is_refused(
        "action=embargo&last_day=2026-01-01&reason=author&words=",
        "before today",
    );
    desk.does(&format!("{day}&reason=author&words=&shows_record=yes"));
    let page = request(address, "GET", "/record/1", "", "");
    assert!(page.contains(TITLE), "{page}");
    assert!(page.contains("The full text opens on"), "{page}");
    assert_eq!(saying(address, &asked, BYTES), BTreeSet::new());
    assert_eq!(
        saying(address, &asked, &deposit),
        BTreeSet::new(),
        "nobody learns the address of the deposit"
    );
    let core = request(
        address,
        "GET",
        &format!("{HARVESTED}&metadataPrefix=oai_dc"),
        "",
        "",
    );
    for told in [
        "<dc:rights>info:eu-repo/semantics/embargoedAccess</dc:rights>",
        "<dc:date>info:eu-repo/date/embargoEnd/2099-12-31</dc:date>",
    ] {
        assert!(core.contains(told), "{told}: {core}");
    }

    // Lifting it says why, and leaves the deposit as a draft.
    desk.is_refused("action=lift&words=+", "Say the reason");
    let read = desk.read();
    desk.does(&format!(
        "action=lift&words=The+chapter+came+out&read={read}"
    ));
    desk.is_refused(
        &format!("action=lift&words=Again&read={read}"),
        "unavailable",
    );
    let answer = request(address, "GET", &file, "", "");
    assert!(answer.starts_with("HTTP/1.0 404 "), "{answer}");
    assert_eq!(header(&answer, "content-disposition"), None);
    desk.does("action=publish");
    assert!(request(address, "GET", &file, "", "").contains(BYTES));
}

#[test]
fn the_second_of_two_people_is_told_and_keeps_what_was_typed() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let (deposit, _) = library(data);
    let (_server, address) = start(data);
    let desk = Desk::new(address, &deposit);
    let form = |day: &str, words: &str, read: &str| {
        format!("action=embargo&last_day={day}&reason=author&words={words}&read={read}")
    };
    desk.does(&form("2099-12-30", "First", ""));
    let read = desk.read();
    desk.does(&form("2099-12-30", "Second", &read));
    let late = form("2098-01-02", "Third", &read);
    desk.is_refused(&late, "someone changed this meanwhile");
    let page = desk.sends(&late);
    assert!(page.starts_with("HTTP/1.0 409 "), "{page}");
    for kept in ["value=\"2098-01-02\"", "value=\"Third\""] {
        assert!(page.contains(kept), "{kept}: {page}");
    }
    let now = request(address, "GET", &desk.path, &desk.session, "");
    assert!(now.contains("value=\"Second\""), "{now}");
    // Sent again with what the refusal read, it is kept.
    desk.does(&form("2098-01-02", "Third", &desk.read()));
    desk.is_refused(
        &format!("action=lift&words=Out&read={read}"),
        "value=\"Out\"",
    );
    desk.does("action=licence&licence=CC0+1.0&read=");
    let late = "action=licence&licence=CC+BY+4.0&read=";
    desk.is_refused(late, "someone changed this meanwhile");
}
