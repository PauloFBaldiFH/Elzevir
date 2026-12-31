// SPDX-License-Identifier: GPL-3.0-or-later
//! The repositories to harvest under the import, through the running server and a
//! repository that stands in for another library (docs/specs/catalog/oai-harvesting.md,
//! section 3). Every record is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::io::{BufRead, BufReader, Write as _};
use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::harvest_sources::RUNS_SHOWN;
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{between, header, request, sign_in, start};

const LIST: &str = "/equipe/acervo/importar/repositorios";
const NEW: &str = "/equipe/acervo/importar/repositorios/novo";
const PASSWORD: &str = "synthetic-password";

/// Whoever keeps the list, whoever only imports, and whoever does neither.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let accounts: [(&str, &[Permission]); 3] = [
        (
            "chefe",
            &[
                Permission::Cataloguing,
                Permission::CatalogServers,
                Permission::Tasks,
            ],
        ),
        ("acervo", &[Permission::Cataloguing]),
        ("balcao", &[Permission::OperateDesk]),
    ];
    for (login, permissions) in accounts {
        store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: permissions
                    .iter()
                    .copied()
                    .chain([Permission::StaffInterface])
                    .collect(),
            }))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
}

/// Another library's repository: it answers with what `answer` holds, and keeps what it was
/// asked.
struct Other {
    address: String,
    answer: Arc<Mutex<String>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Other {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/oai", listener.local_addr().unwrap());
        let answer = Arc::new(Mutex::new(String::new()));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (says, hears) = (Arc::clone(&answer), Arc::clone(&asked));
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 0 && !line.trim_end().is_empty() {
                    line.clear();
                }
                hears.lock().unwrap().push(first);
                let answer = says.lock().unwrap().clone();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{answer}",
                    answer.len()
                )
                .unwrap();
            }
        });
        Self {
            address,
            answer,
            asked,
        }
    }

    fn says(&self, records: &str) {
        *self.answer.lock().unwrap() = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <OAI-PMH xmlns=\"http://www.openarchives.org/OAI/2.0/\"><ListRecords>{records}\
             </ListRecords></OAI-PMH>"
        );
    }

    fn last_asked(&self) -> String {
        self.asked.lock().unwrap().last().unwrap().clone()
    }
}

fn marc(number: u8, title: &str) -> String {
    format!(
        "<record><header><identifier>oai:rede:{number}</identifier></header><metadata>\
         <record xmlns=\"http://www.loc.gov/MARC21/slim\">\
         <leader>00000nam a2200000 a 4500</leader>\
         <controlfield tag=\"001\">{number}</controlfield>\
         <datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">{title}</subfield>\
         </datafield></record></metadata></record>"
    )
}

fn person(number: u8, name: &str) -> String {
    format!(
        "<record><header><identifier>oai:rede:{number}</identifier></header><metadata>\
         <record xmlns=\"http://www.loc.gov/MARC21/slim\">\
         <leader>00000nz  a2200000n  4500</leader>\
         <controlfield tag=\"001\">{number}</controlfield>\
         <datafield tag=\"100\" ind1=\"1\" ind2=\" \"><subfield code=\"a\">{name}</subfield>\
         </datafield></record></metadata></record>"
    )
}

fn deleted(number: u8) -> String {
    format!(
        "<record><header status=\"deleted\"><identifier>oai:rede:{number}</identifier></header>\
         </record>"
    )
}

struct Desk {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Desk {
    fn sign_in(address: SocketAddr, login: &str) -> Self {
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

    /// Asks for a harvest and waits for its end: the page of the repository.
    fn harvest(&self, page: &str, more: &str) -> String {
        let asked = self.post(page, &format!("acao=coletar{more}"));
        assert!(has_status(&asked, 303), "{asked}");
        self.wait(page, "hx-trigger=\"every 3s\"", false)
    }

    /// The page once it has `part`, or once it no longer has it.
    fn wait(&self, page: &str, part: &str, has: bool) -> String {
        let deadline = Instant::now() + Duration::from_secs(40);
        loop {
            let shown = self.get(page);
            if shown.contains(part) == has {
                return shown;
            }
            assert!(Instant::now() < deadline, "{shown}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn has_status(response: &str, status: u16) -> bool {
    response.starts_with(&format!("HTTP/1.0 {status} "))
}

fn all(page: &str, parts: &[&str]) {
    for part in parts {
        assert!(page.contains(part), "{part}: {page}");
    }
}

/// The form of a repository, as it is posted.
fn typed(name: &str, address: &str, more: &str) -> String {
    format!(
        "nome={name}&endereco={}&formato=marcxml&conjunto=&acao=salvar{more}",
        elzevir_web_templates::url_encode(address)
    )
}

#[test]
fn a_repository_is_harvested_reviewed_and_told_apart_from_what_is_here() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let other = Other::start();
    let (_server, address) = start(data.path());
    let chief = Desk::sign_in(address, "chefe");

    all(
        &chief.get("/equipe/acervo/importar"),
        &["href=\"/equipe/acervo/importar/repositorios\""],
    );
    all(&chief.get(LIST), &["No repository", NEW]);
    let saved = chief.post(NEW, &typed("Rede", &other.address, "&rede=sim"));
    assert!(has_status(&saved, 303), "{saved}");
    let page = header(&saved, "location")
        .unwrap()
        .split('?')
        .next()
        .unwrap();
    all(
        &chief.get(page),
        &["No harvest yet", "name=\"desde\" value=\"\""],
    );

    // The first harvest brings everything, and nothing enters the catalog by itself.
    other.says(&[marc(1, "O farol"), marc(2, "O cais")].concat());
    let done = chief.harvest(page, "&desde=");
    all(&done, &["Finished", "2 records for the batch", "chefe"]);
    let first = other.last_asked();
    assert!(
        first.contains("metadataPrefix=marcxml") && !first.contains("from="),
        "{first}"
    );
    assert!(!done.contains("name=\"desde\" value=\"\""), "{done}");
    assert!(!chief.get("/equipe/acervo").contains("O farol"));
    let batch = done
        .split("href=\"")
        .filter_map(|rest| rest.split('"').next())
        .find(|url| url.starts_with("/equipe/acervo/importar/") && !url.starts_with(LIST))
        .unwrap();
    let revision = |page: &str| between(page, "name=\"revision\" value=\"", '"').to_owned();
    let asked = format!("revision={}", revision(&chief.get(batch)));
    let previewed = chief.post(&format!("{batch}/prever"), &asked);
    all(&previewed, &["O farol", "O cais"]);
    let asked = format!("revision={}", revision(&previewed));
    let confirmed = chief.post(&format!("{batch}/confirmar"), &asked);
    assert!(has_status(&confirmed, 303), "{confirmed}");

    // The next asks since the day before, and leaves out what did not change.
    let day = between(&done, "name=\"desde\" value=\"", '"').to_owned();
    other.says(&[marc(1, "O farol"), marc(2, "O cais novo")].concat());
    let done = chief.harvest(page, &format!("&desde={day}"));
    all(&done, &["1 record for the batch", "1 is the same as here"]);
    assert!(other.last_asked().contains(&format!("from={day}")));
    other.says(&marc(1, "O farol"));
    let done = chief.harvest(page, "&desde=");
    all(&done, &["Nothing new"]);
    let done = chief.harvest(page, "&desde=&tudo=sim");
    assert_eq!(done.matches("1 record for the batch").count(), 2, "{done}");

    // What it deleted waits for a decision.
    other.says(&[deleted(1), deleted(9)].concat());
    let done = chief.harvest(page, "&desde=");
    // The lists say how much of them the page shows.
    all(
        &done,
        &[
            "1 record</p>",
            &format!("Last harvests (up to {RUNS_SHOWN})"),
            "Deleted at the repository",
            "2 were deleted there",
            "aria-label=\"Keep O farol\"",
        ],
    );
    let kept = chief.post(page, "acao=manter&registro=oai%3Arede%3A1");
    assert!(has_status(&kept, 303), "{kept}");
    assert!(!chief.get(page).contains("Keep O farol"));

    // Whoever only imports harvests, but does not change the list, and the batch of
    // another person is not theirs to open.
    let cataloguer = Desk::sign_in(address, "acervo");
    let seen = cataloguer.get(page);
    all(&seen, &["value=\"coletar\"", "With whoever asked"]);
    assert!(!seen.contains("value=\"salvar\""), "{seen}");
    assert!(!cataloguer.get(LIST).contains(NEW));
    for refused in [
        cataloguer.get(NEW),
        cataloguer.post(page, &typed("Outra", &other.address, "&row_version=1")),
        cataloguer.post(page, "row_version=1&acao=apagar"),
        Desk::sign_in(address, "balcao").get(LIST),
    ] {
        assert!(has_status(&refused, 403), "{refused}");
    }

    all(
        &chief.get(&format!("{LIST}/historico")),
        &[
            "Repository “Rede” added",
            "Harvest of “Rede” asked for",
            "A record that “Rede” deleted was kept here",
        ],
    );
}

/// Items 19 and 20: the day's harvest waits for whoever turned it on, who sees it on arrival.
#[test]
fn a_daily_harvest_waits_for_whoever_turned_it_on() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let other = Other::start();
    let (_server, address) = start(data.path());
    let chief = Desk::sign_in(address, "chefe");
    // 25 is the number of the task.
    let run = || chief.post("/equipe/admin/tarefas", "tarefa=25");
    all(
        &run(),
        &["No repository is marked to be harvested every day"],
    );

    let refused = chief.post(
        NEW,
        &typed("Rede", &other.address, "&diaria=sim&aviso=acervo"),
    );
    assert!(has_status(&refused, 422), "{refused}");
    all(&refused, &["write an e-mail address", "value=\"acervo\""]);
    let daily = "&rede=sim&diaria=sim&aviso=acervo%40rede.example";
    let saved = chief.post(NEW, &typed("Rede", &other.address, daily));
    assert!(has_status(&saved, 303), "{saved}");
    let page = header(&saved, "location")
        .unwrap()
        .split('?')
        .next()
        .unwrap();
    all(
        &chief.get(page),
        &["The batches wait for chefe", "acervo@rede.example"],
    );
    all(&chief.get(LIST), &["Harvested every day"]);
    assert!(!chief.get("/equipe").contains("harvested batch"));

    other.says(&marc(1, "O farol"));
    let asked = run();
    assert!(has_status(&asked, 200), "{asked}");
    // The library has no mail server here, and the page says that the message did not go.
    let shown = chief.wait(page, "could not be sent", true);
    all(&shown, &["The server, every day", "1 record for the batch"]);
    let home = chief.get("/equipe");
    all(&home, &["1 harvested batch to check", LIST]);
    let cataloguer = Desk::sign_in(address, "acervo");
    assert!(!cataloguer.get("/equipe").contains("harvested batch"));
}

/// Section 5: authorities wait in a batch of their own, and what changed there is shown.
#[test]
fn a_repository_of_authorities_is_harvested_reviewed_and_followed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let other = Other::start();
    let (_server, address) = start(data.path());
    let chief = Desk::sign_in(address, "chefe");

    let of_authorities = "&rede=sim&guarda=authorities&diaria=sim";
    let refused = chief.post(
        NEW,
        &typed("Nomes", &other.address, of_authorities).replace("marcxml", "oai_dc"),
    );
    assert!(has_status(&refused, 422), "{refused}");
    all(
        &refused,
        &[
            "does not describe authorities",
            "value=\"authorities\" checked",
        ],
    );
    let saved = chief.post(NEW, &typed("Nomes", &other.address, of_authorities));
    assert!(has_status(&saved, 303), "{saved}");
    let page = header(&saved, "location").unwrap();
    let page = page.split('?').next().unwrap();
    let shown = chief.get(page);
    all(&shown, &["Authorities (names and subjects)"]);
    assert!(!shown.contains("name=\"tudo\""), "{shown}");

    other.says(&[person(1, "Lima, Ana"), marc(2, "O farol")].concat());
    chief.post("/equipe/admin/tarefas", "tarefa=25");
    let done = chief.wait(page, "1 authority for the batch", true);
    all(&done, &["not a MARC21 authority that can enter"]);
    all(&chief.get("/equipe"), &["1 harvested batch to check"]);

    let batch = done
        .split("href=\"")
        .filter_map(|rest| rest.split('"').next())
        .find(|url| url.starts_with("/equipe/importar/autoridades/"))
        .unwrap();
    let opened = chief.get(batch);
    all(&opened, &["See what will enter from autoridades-1.xml"]);
    let hidden = |page: &str, name: &str| {
        let value = between(page, &format!("name=\"{name}\" value=\""), '"');
        let value = value.replace("&quot;", "\"").replace("&#34;", "\"");
        elzevir_web_templates::url_encode(&value)
    };
    let plan = format!(
        "revision={}&plan={}",
        hidden(&opened, "revision"),
        hidden(&opened, "plan")
    );
    let reviewed = chief.post(batch, &plan);
    assert!(has_status(&reviewed, 200), "{reviewed}");
    let confirm = format!("{plan}&confirm={}", hidden(&reviewed, "confirm"));
    let confirmed = chief.post(batch, &confirm);
    all(&confirmed, &["Authorities confirmed"]);
    // The list is read from the index, which the server fills after the import.
    chief.wait("/equipe/acervo/autoridades?q=Lima", "Lima, Ana", true);
    assert!(!chief.get("/equipe").contains("harvested batch"));

    other.says(&person(1, "Lima, Ana Maria"));
    let done = chief.harvest(page, "&desde=");
    all(
        &done,
        &[
            "Authorities that changed in the repository",
            "1 changed there and stayed here as it was",
            "Lima, Ana Maria",
            "aria-label=\"Mark Lima, Ana as seen\"",
        ],
    );
    let seen = chief.post(page, "acao=manter&registro=oai%3Arede%3A1");
    assert!(has_status(&seen, 303), "{seen}");
    assert!(!chief.get(page).contains("Mark Lima, Ana as seen"));
}

#[test]
fn what_cannot_be_harvested_is_said_with_the_way_out() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let other = Other::start();
    let (_server, address) = start(data.path());
    let chief = Desk::sign_in(address, "chefe");

    for (posted, said) in [
        (
            typed("Rede", "ftp://rede.example/oai", ""),
            "starts with http://",
        ),
        (
            typed("Rede", "https://rede.example/oai?verb=Identify", ""),
            "only up to the question mark",
        ),
        (typed("+", &other.address, ""), "the name has 1 to 200"),
    ] {
        let refused = chief.post(NEW, &posted);
        assert!(has_status(&refused, 422), "{refused}");
        all(
            &refused,
            &[said, "aria-invalid=\"true\"", "data-unsaved=\"true\""],
        );
    }

    // An address inside the network is asked only when somebody said it may be.
    let saved = chief.post(NEW, &typed("Rede", &other.address, ""));
    let page = header(&saved, "location")
        .unwrap()
        .split('?')
        .next()
        .unwrap();
    all(
        &chief.harvest(page, "&desde="),
        &[
            "The repository did not answer on page 1",
            "say so in its data",
        ],
    );
    assert!(other.asked.lock().unwrap().is_empty());

    let changed = chief.post(
        page,
        &typed("Rede", &other.address, "&row_version=1&rede=sim"),
    );
    assert!(has_status(&changed, 303), "{changed}");
    let stale = chief.post(page, &typed("Outra", &other.address, "&row_version=1"));
    assert!(has_status(&stale, 422), "{stale}");
    all(
        &stale,
        &[
            "someone changed this repository meanwhile",
            "value=\"Outra\"",
            "value=\"2\"",
        ],
    );
    *other.answer.lock().unwrap() = "<html>Hello</html>".to_owned();
    all(
        &chief.harvest(page, "&desde="),
        &["is not the OAI protocol"],
    );
    let no_day = chief.post(page, "acao=coletar&desde=2026-02-30");
    assert!(has_status(&no_day, 422), "{no_day}");
    all(&no_day, &["the day does not exist"]);

    let paused = chief.post(
        page,
        &typed(
            "Rede",
            &other.address,
            "&row_version=2&rede=sim&pausado=sim",
        ),
    );
    assert!(has_status(&paused, 303), "{paused}");
    all(&chief.get(page), &["This repository is paused"]);
    let refused = chief.post(page, "acao=coletar&desde=");
    all(&refused, &["the repository is paused"]);
    let removed = chief.post(page, "row_version=3&acao=apagar");
    assert!(has_status(&removed, 303), "{removed}");
    all(&chief.get(LIST), &["No repository"]);
    assert!(has_status(&chief.get(page), 404));
}
