// SPDX-License-Identifier: GPL-3.0-or-later
//! What a desk did without the server, on its staff pages and through the running server
//! (docs/specs/circulation/offline.md, items 27 to 36). Every patron is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::io::{Cursor, Read as _};
use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, ItemData, NewInstance, NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::{SignedDuration, Timestamp};

const PATH: &str = "/equipe/circulacao/offline";
const MODULES: &str = "/equipe/admin/modulos";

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

/// Who asks, with the session.
struct Person {
    address: SocketAddr,
    cookie: String,
}

/// What an address answered.
struct Answer {
    status: u16,
    location: String,
    cookies: Vec<String>,
    body: Vec<u8>,
}

impl Answer {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    #[track_caller]
    fn is(self, status: u16) -> Self {
        assert_eq!(self.status, status, "{}", self.text());
        self
    }

    #[track_caller]
    fn says(self, texts: &[&str]) -> Self {
        let body = self.text();
        for text in texts {
            assert!(body.contains(text), "{text} is not in {body}");
        }
        self
    }

    #[track_caller]
    fn never(self, texts: &[&str]) -> Self {
        let body = self.text();
        for text in texts {
            assert!(!body.contains(text), "{text} is in {body}");
        }
        self
    }
}

const BOUNDARY: &str = "elzevir-offline-boundary";

impl Person {
    fn send(&self, path: &str, form: Option<(&str, &[u8])>) -> Answer {
        let config = ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_mins(1)))
            .build();
        let agent = ureq::Agent::new_with_config(config);
        let mut request = ureq::http::Request::builder()
            .method(if form.is_some() { "POST" } else { "GET" })
            .uri(format!("http://{}{path}", self.address))
            .header("Host", "localhost")
            .header("Accept", "text/html");
        if !self.cookie.is_empty() {
            request = request.header("Cookie", &self.cookie);
        }
        let answer = match form {
            Some((kind, body)) => {
                agent.run(request.header("Content-Type", kind).body(body).unwrap())
            }
            None => agent.run(request.body(()).unwrap()),
        };
        let (parts, mut body) = answer.unwrap().into_parts();
        let header = |name| {
            let all = parts.headers.get_all(name).iter();
            all.map(|value| value.to_str().unwrap().to_owned())
        };
        let answer = Answer {
            status: parts.status.as_u16(),
            location: header("location").next().unwrap_or_default(),
            cookies: header("set-cookie").collect(),
            body: body.read_to_vec().unwrap(),
        };
        drop(body);
        answer
    }

    fn get(&self, path: &str) -> Answer {
        self.send(path, None)
    }

    fn post(&self, path: &str, form: &str) -> Answer {
        self.send(
            path,
            Some(("application/x-www-form-urlencoded", form.as_bytes())),
        )
    }

    fn csrf(&self, path: &str) -> String {
        hidden(&self.get(path).is(200).text(), "csrf")
    }

    fn sign_in(address: SocketAddr, login: &str) -> Self {
        let mut person = Self {
            address,
            cookie: String::new(),
        };
        let page = person.get("/equipe/login");
        let csrf = hidden(&page.text(), "csrf");
        person.cookie = cookie(&page, "elzevir_login_csrf");
        let form = format!("login={login}&password=synthetic-password&csrf={csrf}");
        let signed = person.post("/equipe/login", &form).is(303);
        person.cookie = cookie(&signed, "elzevir_session");
        person
    }

    /// Sends `file` as the desk of `branch`.
    fn upload(&self, branch: i64, file: &[u8]) -> Answer {
        let csrf = self.csrf(PATH);
        let mut body = Vec::new();
        for (name, value) in [("csrf", csrf), ("biblioteca", branch.to_string())] {
            body.extend_from_slice(
                format!(
                    "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n\
                     {value}\r\n"
                )
                .as_bytes(),
            );
        }
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"arquivo\"; \
                 filename=\"balcao.csv\"\r\nContent-Type: text/csv\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(file);
        body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
        let kind = format!("multipart/form-data; boundary={BOUNDARY}");
        self.send(PATH, Some((&kind, &body)))
    }

    /// Confirms the preview at `address`, and gives the page of the file.
    fn confirm(&self, address: &str) -> String {
        let page = self.get(address).is(200).text();
        let form = format!(
            "csrf={}&envio={}",
            hidden(&page, "csrf"),
            hidden(&page, "envio")
        );
        let done = self.post("/equipe/circulacao/offline/conferir", &form);
        done.is(303).location
    }

    /// Switches the module of the offline desks.
    fn switch(&self, on: bool) -> Answer {
        let page = self
            .get(&format!("{MODULES}?modulo=offline"))
            .is(200)
            .text();
        let form = format!(
            "csrf={}&modulo=offline&ligar={}&row_version={}",
            hidden(&page, "csrf"),
            if on { "sim" } else { "nao" },
            hidden(&page, "row_version")
        );
        self.post(MODULES, &form)
    }
}

/// The value of the hidden field `name`.
#[track_caller]
fn hidden(page: &str, name: &str) -> String {
    let Some((_, after)) = page.split_once(&format!("name=\"{name}\" value=\"")) else {
        panic!("no field {name} in {page}");
    };
    after.split_once('"').unwrap().0.to_owned()
}

fn cookie(answer: &Answer, name: &str) -> String {
    (answer.cookies.iter())
        .map(|cookie| cookie.split(';').next().unwrap())
        .find(|cookie| cookie.split_once('=').is_some_and(|(key, _)| key == name))
        .unwrap()
        .to_owned()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// Three accounts: `all` may do everything, `desk` only sends, and `none` only lends.
fn accounts(store: &ElzevirStore) {
    for (login, permissions) in [
        ("all", Permission::ALL.into()),
        ("desk", vec![Permission::OfflineOperations]),
        ("none", vec![Permission::OperateDesk]),
    ] {
        let mut permissions = permissions;
        permissions.push(Permission::StaffInterface);
        submit(
            store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: permissions.into_iter().collect(),
            }),
        );
    }
}

/// One book with four Items.
fn book(store: &ElzevirStore) {
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        store,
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
    for barcode in ["0001", "0002", "0003", "0004"] {
        submit(
            store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance,
                item: ItemData {
                    barcode: Some(barcode.to_owned()),
                    ..ItemData::new("B1", "P1")
                },
            }))),
        );
    }
}

/// The accounts, two branches, one book with the Items 0001 to 0004, and two patrons.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    accounts(&store);
    let names = [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::Branch, "B2", "Bairro"),
        (CodeTable::ItemType, "P1", "Livros"),
    ]
    .map(|(table, code, name)| NamedCode {
        table,
        code: code.to_owned(),
        name: name.to_owned(),
    });
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(names.to_vec())),
    );
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2099, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    for (card, surname) in [("A1", "Ficticia Ana"), ("B2", "Ficticia Bia")] {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: card.to_owned(),
                surname: surname.to_owned(),
                first_name: None,
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: BranchId(1),
                category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::Kept,
                extra: Vec::new(),
            }))),
        );
    }
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [
                ("issuelength", "14"),
                ("lengthunit", "days"),
                ("maxissueqty", "50"),
            ]
            .map(|(rule, value)| (rule.to_owned(), Some(value.to_owned())))
            .into(),
        })),
    );
    book(&store);
    store.shutdown().unwrap();
}

/// A moment of `hours` ago, as a spreadsheet has it.
fn ago(hours: i64) -> String {
    let zone = jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap();
    let at = Timestamp::now() - SignedDuration::from_hours(hours);
    at.to_zoned(zone).strftime("%Y-%m-%d %H:%M:%S").to_string()
}

const HEADINGS: &str = "Date and time,Operation,Card number,Barcode or amount\n";

/// What the other pages say of the module, off and then on.
fn starts_off_and_is_switched_on(all: &Person) {
    // It starts off: the address is not there, and neither is the permission.
    all.get(PATH).is(404);
    all.get("/equipe/admin/perfis")
        .is(200)
        .never(&["offline_operations"]);
    all.get("/equipe/admin/escolhas")
        .is(200)
        .never(&["offline_oldest_days"]);
    all.get("/equipe/modulo/circulacao").is(200).never(&[PATH]);
    all.switch(true).is(303);
    all.get("/equipe/admin/perfis")
        .is(200)
        .says(&["offline_operations"]);
    all.get("/equipe/admin/escolhas")
        .is(200)
        .says(&["offline_oldest_days"]);
    all.get("/equipe/modulo/circulacao").is(200).says(&[PATH]);
}

/// Items 55 to 57: the desktop window sends its journal as any other file, and learns that it
/// was received only after a person confirmed it.
#[test]
fn the_desktop_window_learns_when_its_file_was_received() {
    const WINDOW: &str = "/equipe/circulacao/offline/janela";
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let all = Person::sign_in(address, "all");
    all.get(WINDOW).is(404);
    all.switch(true).is(303);
    Person::sign_in(address, "none").get(WINDOW).is(403);
    let nobody = Person {
        address,
        cookie: String::new(),
    };
    assert_eq!(nobody.get(WINDOW).is(303).location, "/equipe/login");

    let desk = Person::sign_in(address, "desk");
    let lines: Vec<String> = (0..10)
        .map(|minute| format!("{} 0\treturn\t{minute:04}\n", ago(20 - minute)))
        .collect();
    let file = format!("Version=1.0\tGenerator=elzevir-desktop\n{}", lines.concat());
    let digest = elzevir_app::offline::file_digest(file.as_bytes());
    let asked = format!("{WINDOW}?resumo={digest}");
    let ready = |person: &Person| -> serde_json::Value {
        serde_json::from_slice(&person.get(&asked).is(200).body).unwrap()
    };
    let before = ready(&desk);
    assert_eq!(before["received"], false);
    assert_eq!(before["branches"].as_array().unwrap().len(), 2);
    assert!(!before["csrf"].as_str().unwrap().is_empty());

    let preview = desk.upload(1, file.as_bytes()).is(303).location;
    assert_eq!(ready(&desk)["received"], false, "not confirmed yet");
    desk.confirm(&preview);
    assert_eq!(ready(&desk)["received"], true);
    // Without a file to ask about, nothing was received.
    desk.get(WINDOW).is(200).says(&["\"received\":false"]);
}

/// Items 27 to 32 and 34: the module is switched on, a file is sent, what waits is decided,
/// and only then can the module be switched off.
#[test]
fn a_file_is_sent_confirmed_and_decided() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let all = Person::sign_in(address, "all");
    starts_off_and_is_switched_on(&all);
    let desk = Person::sign_in(address, "desk");
    let none = Person::sign_in(address, "none");
    none.get(PATH).is(403).says(&["Offline operations"]);
    desk.get(PATH)
        .is(200)
        .says(&["No line waits", "No file was sent"]);

    // The hub counts what waits at the active branch, which is the second one here.
    // A file that is no table of these is refused whole, and says why.
    desk.upload(2, b"Date and time,Operation\n1,2\n")
        .is(422)
        .says(&["no column", "Card number"]);
    let sheet = format!(
        "{HEADINGS}{},Checkout,A1,0001\n{},Empréstimo,X9,0002\n{},nonsense,A1,0003\n",
        ago(30),
        ago(29),
        ago(28)
    );
    let preview = desk.upload(2, sheet.as_bytes()).is(303).location;
    desk.get(&preview).is(200).says(&[
        "Checkouts: 2",
        "1 line could not be read",
        "neither a checkout, a return nor a payment",
        "Nothing was recorded yet",
        "<button type=\"submit\" autofocus>",
    ]);
    // Nobody else confirms it, and nothing was written: who tries is told why.
    let gone = "That file is no longer here to be confirmed";
    let back = all.get(&preview).is(303).location;
    let told = all.get(&back).is(422).says(&[gone]);
    let (page, token) = preview.split_once("?envio=").unwrap();
    let form = format!("csrf={}&envio={token}", hidden(&told.text(), "csrf"));
    let back = all.post(page, &form).is(303).location;
    all.get(&back).is(422).says(&[gone]);
    desk.get(PATH).is(200).says(&["No file was sent"]);
    let file = desk.confirm(&preview);
    assert_eq!(file, format!("{PATH}/arquivos/1"));
    // A second click goes to the same file.
    assert_eq!(desk.confirm(&preview), file);
    desk.get(&file).is(200).says(&[
        "Lines in the file: 3",
        "Recorded: 1",
        "Waiting for a person: 1",
        "Could not be read: 1",
        "No patron has this card number",
    ]);
    // Sent again, it repeats nothing, and says so.
    let again = desk.upload(2, sheet.as_bytes()).is(303).location;
    let second = desk.confirm(&again);
    assert_eq!(second, format!("{PATH}/arquivos/2"));
    desk.get(&second).is(200).says(&[
        "had already been sent on",
        "Already here from another file: 2",
    ]);

    desk.get(PATH).is(200).says(&["1 line waits", "2 files"]);
    all.get("/equipe/modulo/circulacao")
        .is(200)
        .says(&["1 operation done without the server waits"]);
    all.switch(false)
        .is(409)
        .says(&["It cannot be switched off yet", "See what waits"]);
    let line = format!("{PATH}/linhas/2");
    let page = desk.get(&line).is(200).says(&[
        "X9",
        "No patron has this card number",
        "Dom Casmurro",
        "aria-invalid=\"true\"",
    ]);
    let csrf = hidden(&page.text(), "csrf");
    // With another wrong card it still waits, and what was typed stays.
    desk.post(
        &line,
        &format!("csrf={csrf}&acao=aplicar&cartao=Y8&codigo=0002"),
    )
    .is(409)
    .says(&["the line still waits", "value=\"Y8\""]);
    let done = desk
        .post(
            &line,
            &format!("csrf={csrf}&acao=aplicar&cartao=B2&codigo=0002"),
        )
        .is(303);
    assert_eq!(done.location, PATH);
    desk.get(PATH)
        .is(200)
        .says(&["Recorded: Checkout of", "No line waits"]);
    desk.get(&line).is(200).never(&["X9", "name=\"acao\""]);
    // The loan says where it came from, only while the module is on.
    all.get("/equipe/leitores/2")
        .is(200)
        .says(&["made without the server, sent on"]);
    all.switch(false).is(303);
    all.get("/equipe/leitores/2")
        .is(200)
        .says(&["Dom Casmurro"])
        .never(&["made without the server"]);
    all.get(&file).is(404);
    drop(server);
}

/// Items 32 and 21: what waits is accepted, or closed with a reason, and the page goes to the
/// next one.
#[test]
fn what_waits_is_accepted_or_closed_with_a_reason() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let all = Person::sign_in(address, "all");
    all.switch(true).is(303);
    let old = 24 * 40;
    let sheet = format!(
        "{HEADINGS}{},Checkout,A1,0001\n{},Checkout,B2,0002\n",
        ago(old),
        ago(old - 1)
    );
    let preview = all.upload(1, sheet.as_bytes()).is(303).location;
    let file = all.confirm(&preview);
    let line = |number| format!("{PATH}/linhas/{number}");
    let page = all
        .get(&line(1))
        .is(200)
        .says(&["older than the library takes", "value=\"too_old\""]);
    let csrf = hidden(&page.text(), "csrf");
    all.post(
        &line(1),
        &format!("csrf={csrf}&acao=aplicar&cartao=A1&codigo=0001"),
    )
    .is(409);
    let next = all
        .post(
            &line(1),
            &format!("csrf={csrf}&acao=aplicar&cartao=A1&codigo=0001&aceito=too_old"),
        )
        .is(303);
    assert_eq!(next.location, line(2));
    all.get(&line(2)).is(200).says(&["Recorded: Checkout of"]);
    all.post(&line(2), &format!("csrf={csrf}&acao=encerrar&motivo=+"))
        .is(409)
        .says(&["say why the line is closed"]);
    all.post(
        &line(2),
        &format!("csrf={csrf}&acao=encerrar&motivo=Repetida"),
    )
    .is(303);
    // Decided, nobody decides it again.
    all.post(&line(2), &format!("csrf={csrf}&acao=encerrar&motivo=Outra"))
        .is(409)
        .says(&["Another person already decided"]);
    all.get(&file)
        .is(200)
        .says(&["Closed without recording: 1", "Repetida", "by all"]);
    // Neither without the token of the session, nor with an unknown action.
    all.post(&line(2), "csrf=x&acao=encerrar&motivo=y").is(403);
    all.post(&line(2), &format!("csrf={csrf}&acao=apagar"))
        .is(400);
    all.get(&line(99)).is(404);
    drop(server);
}

/// Items 10 and 33: the spreadsheet handed out has the headings the reader takes.
#[test]
fn the_spreadsheet_to_fill_in_is_the_one_that_is_read() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let all = Person::sign_in(address, "all");
    all.get(&format!("{PATH}/planilha")).is(404);
    all.switch(true).is(303);
    let book = all.get(&format!("{PATH}/planilha")).is(200).body;
    let mut zip = zip::ZipArchive::new(Cursor::new(&book)).unwrap();
    let mut sheet = String::new();
    zip.by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut sheet)
        .unwrap();
    assert!(sheet.contains("<t>Date and time</t>"), "{sheet}");
    all.upload(1, &book)
        .is(422)
        .says(&["no line besides the headings"]);
    drop(server);
}
