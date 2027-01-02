// SPDX-License-Identifier: GPL-3.0-or-later
//! A self-service station through the running server: the library authorizes a browser, and a
//! patron borrows, renews and returns at it (docs/specs/circulation/self-service.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader as _, ItemData, ItemNotes, ItemStatus,
    NewInstance, NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionName,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::holds::{HoldLevel, HoldRequest};
use elzevir_app::modules::{ModuleCommand, ModuleSettings as _};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_data::module::Module;
use elzevir_domain::catalog::Money;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::Enrolment;
use elzevir_domain::policy::MoneyLimit;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{between, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const LIST: &str = "/equipe/admin/estacoes";
const STATION: &str = "/autoatendimento";

/// Three copies of one book, and Bia, a fictional patron with card 00012345, who may have two
/// loans at once. `chefe` keeps the stations.
fn library(data: &Path, module: bool) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let submit = |command| store.submit(command).unwrap().wait().unwrap();
    for (login, permission) in [
        ("chefe", Permission::SelfCheckTerminals),
        ("balcao", Permission::OperateDesk),
    ] {
        submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [Permission::StaffInterface, permission].into(),
        }));
    }
    for (table, name) in [
        (CodeTable::Branch, "Central"),
        (CodeTable::ItemType, "Livros"),
    ] {
        submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table,
                code: name.to_owned(),
                name: name.to_owned(),
            },
        ])));
    }
    three_copies(&store);
    patron(&store);
    let rule = |kind: &str, value: &str| (kind.to_owned(), Some(value.to_owned()));
    submit(WriteCommand::Circulation(CirculationCommand::SetRules(
        RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                rule("issuelength", "7"),
                rule("maxissueqty", "2"),
                rule("renewalsallowed", "1"),
                rule("renewalperiod", "7"),
            ],
        },
    )));
    if module {
        let states = store.modules().unwrap();
        let off = (states.iter()).find(|state| state.module == Module::SelfService);
        submit(WriteCommand::Modules(ModuleCommand::Switch {
            module: Module::SelfService,
            on: true,
            row_version: off.unwrap().row_version,
        }));
    }
    store.shutdown().unwrap();
}

fn three_copies(store: &ElzevirStore) {
    let submit = |command| store.submit(command).unwrap().wait().unwrap();
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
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
    for barcode in ["0001", "0002", "0003"] {
        submit(WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(
            NewItem {
                instance,
                item: ItemData {
                    issue_statement: None,
                    enumeration: None,
                    chronology: None,
                    barcode: Some(barcode.to_owned()),
                    inventory_number: None,
                    home_branch: "Central".to_owned(),
                    holding_branch: "Central".to_owned(),
                    item_type: "Livros".to_owned(),
                    call_number: None,
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status: ItemStatus::default(),
                    acquired_on: None,
                    notes: ItemNotes::default(),
                    origin: elzevir_app::catalog::ItemOrigin::default(),
                },
            },
        ))));
    }
}

fn patron(store: &ElzevirStore) {
    let submit = |command| store.submit(command).unwrap().wait().unwrap();
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(WriteCommand::Patrons(
        PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "00012345".to_owned(),
            surname: "Lima".to_owned(),
            first_name: Some("Bia".to_owned()),
            preferred_name: None,
            cpf: None,
            external_id: None,
            date_of_birth: None,
            email: None,
            second_email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: store.codes().unwrap().branches.first().unwrap().id,
            category,
            enrolled: date(2026, 1, 31),
            // Never past, whatever the day the test runs on.
            expires: Some(date(2099, 12, 31)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        })),
    )) else {
        panic!("no patron");
    };
    submit(WriteCommand::Patrons(PatronCommand::SetPassword {
        patron,
        password_hash: Some(hash_password(PASSWORD).unwrap()),
    }));
}

fn has_status(response: &str, status: u16) -> bool {
    response.starts_with(&format!("HTTP/1.0 {status} "))
}

fn says(response: &str, status: u16, text: &str) {
    assert!(
        has_status(response, status) && response.contains(text),
        "{text}: {response}"
    );
}

fn csrf(page: &str) -> &str {
    between(page, "name=\"csrf\" value=\"", '"')
}

/// The pair of the cookie `name` the response set.
fn cookie(response: &str, name: &str) -> String {
    let wanted = format!("set-cookie: {name}=");
    let line = (response.lines()).find(|line| line.to_ascii_lowercase().starts_with(&wanted));
    let line = line.unwrap_or_else(|| panic!("no cookie {name}: {response}"));
    let pair = line.split_once(": ").unwrap().1;
    pair.split_once(';').unwrap().0.to_owned()
}

/// The staff's browser.
struct Staff {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Staff {
    fn at(address: SocketAddr, login: &str) -> Self {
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

    /// The page the browser goes to after a form that was done.
    fn done(&self, path: &str, body: &str) -> String {
        let answer = self.post(path, body);
        assert!(has_status(&answer, 303), "{answer}");
        let to = answer.split_once("location: ").unwrap().1;
        self.get(to.lines().next().unwrap())
    }

    fn post(&self, path: &str, body: &str) -> String {
        let headers = format!("{}{FORM}", self.session);
        let body = format!("csrf={}&{body}", self.csrf);
        request(self.address, "POST", path, &headers, &body)
    }

    /// A new code for the station 1.
    fn code(&self) -> String {
        let page = self.post(&format!("{LIST}/1"), "acao=codigo");
        says(&page, 200, "Code of this station:");
        // The page has other words in bold, above it.
        between(&page, "Code of this station: <strong>", '<').to_owned()
    }
}

/// The browser of a station.
struct Kiosk {
    address: SocketAddr,
    cookies: Vec<String>,
    /// The last page it showed.
    page: String,
}

impl Kiosk {
    fn new(address: SocketAddr) -> Self {
        let mut kiosk = Self {
            address,
            cookies: Vec::new(),
            page: String::new(),
        };
        kiosk.open(STATION);
        kiosk
    }

    fn headers(&self) -> String {
        format!("Cookie: {}\r\n{FORM}", self.cookies.join("; "))
    }

    fn open(&mut self, path: &str) {
        self.page = request(self.address, "GET", path, &self.headers(), "");
    }

    fn send(&mut self, what: &str, body: &str) {
        let body = format!("csrf={}&{body}", csrf(&self.page));
        let path = format!("{STATION}/{what}");
        self.page = request(self.address, "POST", &path, &self.headers(), &body);
    }

    /// This browser, authorized with `code`.
    fn authorized(address: SocketAddr, code: &str) -> Self {
        let mut kiosk = Self::new(address);
        says(&kiosk.page, 200, "not a self-service station yet");
        kiosk.cookies = vec![cookie(&kiosk.page, "elzevir_patron_csrf")];
        kiosk.send("autorizar", &format!("codigo={}", code.to_lowercase()));
        kiosk.cookies = vec![cookie(&kiosk.page, "elzevir_station")];
        kiosk.open(STATION);
        kiosk
    }

    fn enter(&mut self, password: &str) {
        self.send("entrar", &format!("cartao=00012345&senha={password}"));
        if has_status(&self.page, 200) {
            self.cookies.truncate(1);
            self.cookies
                .push(cookie(&self.page, "elzevir_station_visit"));
        }
    }

    fn read(&mut self, act: &str, barcode: &str) {
        self.send("exemplar", &format!("acao={act}&exemplar={barcode}"));
    }
}

const NEW: &str = "nome=Entrada&filial=1&empresta=sim&recebe=sim&identifica=senha&segundos=60&devendo=sim\
                   &ligada=sim&acao=salvar";

#[test]
fn the_module_opens_the_stations_and_only_who_keeps_them_sees_them() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path(), false);
    let (_server, address) = start(dir.path());
    for path in [LIST, "/equipe/admin/estacoes/nova"] {
        assert!(has_status(&Staff::at(address, "chefe").get(path), 404));
    }
    assert!(has_status(&request(address, "GET", STATION, "", ""), 404));
}

#[test]
fn a_patron_borrows_renews_and_returns_at_a_station() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path(), true);
    let (_server, address) = start(dir.path());
    assert!(has_status(&Staff::at(address, "balcao").get(LIST), 403));
    let chief = Staff::at(address, "chefe");
    let refused = chief.post(
        &format!("{LIST}/nova"),
        &NEW.replace("segundos=60", "segundos=5"),
    );
    says(&refused, 422, "the time is from 15 to 600 seconds");
    let refused = chief.post(
        &format!("{LIST}/nova"),
        &NEW.replace("&empresta=sim&recebe=sim", ""),
    );
    says(&refused, 422, "choose at least one thing");
    says(
        &chief.done(&format!("{LIST}/nova"), NEW),
        200,
        "Now give a code",
    );
    says(
        &chief.post(&format!("{LIST}/nova"), NEW),
        422,
        "another station is named Entrada",
    );

    // A wrong code opens nothing, and the right one works once.
    let code = chief.code();
    let mut lost = Kiosk::new(address);
    lost.cookies = vec![cookie(&lost.page, "elzevir_patron_csrf")];
    lost.send("autorizar", "codigo=22222222");
    says(&lost.page, 422, "No station waits for this code");
    let mut kiosk = Kiosk::authorized(address, &code);
    says(&kiosk.page, 200, "Borrow or return books here");
    lost.cookies = vec![cookie(&lost.page, "elzevir_patron_csrf")];
    lost.send("autorizar", &format!("codigo={code}"));
    says(&lost.page, 422, "No station waits for this code");
    says(&chief.get(LIST), 200, "Authorized since");

    kiosk.enter("outra");
    says(&kiosk.page, 422, "Card or password not recognized");
    kiosk.enter(PASSWORD);
    says(&kiosk.page, 200, "Hello, Bia");
    assert!(!kiosk.page.contains("Lima"), "{}", kiosk.page);
    assert!(kiosk.page.contains("no-store"), "{}", kiosk.page);

    kiosk.read("emprestar", "nada");
    says(&kiosk.page, 422, "No book has this barcode");
    kiosk.read("emprestar", "0001");
    says(&kiosk.page, 200, "Dom Casmurro: borrowed, until");
    kiosk.read("emprestar", "0001");
    says(&kiosk.page, 200, "is already with you");
    kiosk.read("renovar", "0001");
    says(&kiosk.page, 200, "Dom Casmurro: renewed, until");
    kiosk.read("renovar", "0001");
    says(&kiosk.page, 422, "as many times as it can be");
    kiosk.read("renovar", "0002");
    says(&kiosk.page, 422, "not on loan to you");
    kiosk.open("/autoatendimento?emprestimos=1");
    says(&kiosk.page, 200, "Your loans");

    // The visit ends, with what was lent and without the patron's name.
    kiosk.send("sair", "");
    says(&kiosk.page, 200, "You borrowed 1 book");
    assert!(!kiosk.page.contains("Bia"), "{}", kiosk.page);
    kiosk.open(STATION);
    says(&kiosk.page, 200, "Your library card");
    kiosk.read("emprestar", "0002");
    says(&kiosk.page, 422, "Time ran out");

    // Nobody identifies to give back, and nobody is named.
    kiosk.read("devolver", "0001");
    says(&kiosk.page, 200, "Dom Casmurro: returned");
    assert!(!kiosk.page.contains("Bia"), "{}", kiosk.page);

    // A form of another page is not answered, and another browser is no station.
    let forged = request(
        address,
        "POST",
        "/autoatendimento/exemplar",
        &kiosk.headers(),
        "csrf=outro&acao=devolver&exemplar=0001",
    );
    assert!(has_status(&forged, 403), "{forged}");

    // What was done says the station, not a person.
    let history = chief.get(&format!("{LIST}/historico"));
    for line in ["added", "Code given", "A browser was authorized"] {
        says(&history, 200, line);
    }

    // Without its authorization the screen asks for a code again.
    says(
        &chief.done(&format!("{LIST}/1"), "acao=desautorizar"),
        200,
        "no longer this station",
    );
    kiosk.open(STATION);
    says(&kiosk.page, 200, "not a self-service station yet");
}

#[test]
fn a_station_does_only_what_the_library_lets_it() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path(), true);
    let (_server, address) = start(dir.path());
    let chief = Staff::at(address, "chefe");
    let card_alone = NEW
        .replace("&recebe=sim", "")
        .replace("identifica=senha", "identifica=cartao&mostra=sim");
    chief.post(&format!("{LIST}/nova"), &card_alone);
    let mut kiosk = Kiosk::authorized(address, &chief.code());
    says(&kiosk.page, 200, "Borrow books here");
    assert!(!kiosk.page.contains("name=\"senha\""), "{}", kiosk.page);
    kiosk.send("entrar", "cartao=99999");
    says(&kiosk.page, 422, "Card not recognized");
    kiosk.enter("");
    says(&kiosk.page, 200, "You have nothing on loan");
    for (barcode, status, text) in [
        ("0001", 200, "borrowed, until"),
        ("0002", 200, "borrowed, until"),
        ("0003", 422, "reached the limit"),
    ] {
        kiosk.read("emprestar", barcode);
        says(&kiosk.page, status, text);
    }
    // It takes nothing back, whatever its browser sends.
    kiosk.read("devolver", "0001");
    assert!(!kiosk.page.contains("returned"), "{}", kiosk.page);

    // Turned off in the middle of a visit, it says so and lends nothing more.
    let off = card_alone.replace("&ligada=sim", "&row_version=1");
    says(
        &chief.done(&format!("{LIST}/1"), &off),
        200,
        "Station saved",
    );
    kiosk.open(STATION);
    says(&kiosk.page, 200, "closed for now");
}

/// What the test adds to the library before the server starts.
fn adds(data: &Path, commands: impl FnOnce(&ElzevirStore) -> Vec<WriteCommand>) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for command in commands(&store) {
        store.submit(command).unwrap().wait().unwrap();
    }
    store.shutdown().unwrap();
}

fn rules(values: &[(&str, &str)]) -> WriteCommand {
    let values = (values.iter())
        .map(|(kind, value)| ((*kind).to_owned(), Some((*value).to_owned())))
        .collect();
    WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
        scope: RuleScopeKey::default(),
        values,
    }))
}

#[test]
fn a_patron_reads_several_books_in_one_go_and_sees_their_holds() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path(), true);
    adds(dir.path(), |store| {
        let hold = HoldRequest {
            send: None,
            patron: elzevir_domain::patron::PatronId(1),
            barcode: "0003".to_owned(),
            level: HoldLevel::Item,
            pickup: store.codes().unwrap().branches.first().unwrap().id,
            from: None,
            until: None,
            note: None,
            at: jiff::Zoned::now(),
            by_patron: false,
            exception: None,
        };
        vec![
            rules(&[
                ("reservesallowed", "5"),
                ("onshelfholds", "1"),
                ("rental_fee", "1.50"),
            ]),
            WriteCommand::Circulation(CirculationCommand::PlaceHold(hold)),
            // The fee of the first book is a debt, which does not stop the second.
            WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
                values: [(
                    Choice(ChoiceKey::AllFinesNeedOverride),
                    ChoiceValue::Boolean(false),
                )]
                .into(),
            }),
        ]
    });
    let (_server, address) = start(dir.path());
    let chief = Staff::at(address, "chefe");
    chief.post(&format!("{LIST}/nova"), NEW);
    let mut kiosk = Kiosk::authorized(address, &chief.code());
    kiosk.enter(PASSWORD);
    // Nobody of this category reads several, whatever the browser sends.
    assert!(!kiosk.page.contains("name=\"exemplares\""));
    kiosk.send("exemplares", "exemplares=0001+0002");
    assert!(!kiosk.page.contains("Borrowed now"), "{}", kiosk.page);
    assert!(!kiosk.page.contains("come to"), "{}", kiosk.page);

    let named = NEW.replace("&acao=salvar", "&varios=1&acao=salvar&row_version=1");
    says(
        &chief.done(&format!("{LIST}/1"), &named),
        200,
        "Station saved",
    );
    kiosk.send("sair", "");
    kiosk.open(STATION);
    kiosk.enter(PASSWORD);
    says(&kiosk.page, 200, "name=\"exemplares\"");
    says(&kiosk.page, 200, "See my holds");
    kiosk.open("/autoatendimento?reservas=1");
    says(&kiosk.page, 200, "Your holds");
    says(&kiosk.page, 200, "Dom Casmurro");

    // One question for what the two cost, and nothing lent before the answer.
    kiosk.send("exemplares", "exemplares=0001%0D%0A0002+0001%0Anada");
    says(
        &kiosk.page,
        200,
        "come to 3.00. Do you want to borrow them?",
    );
    says(&kiosk.page, 200, "nada: ");
    assert!(!kiosk.page.contains("Borrowed now"), "{}", kiosk.page);
    // A price that is not the one of now asks again.
    kiosk.send("exemplares", "exemplares=0001+0002&aceitos=150+100");
    says(&kiosk.page, 200, "Dom Casmurro: borrowed, until");
    says(&kiosk.page, 200, "come to 1.50.");
    let many = ["0002"; 51].iter().enumerate();
    let many: Vec<String> = many.map(|(n, read)| format!("{read}{n}")).collect();
    kiosk.send("exemplares", &format!("exemplares={}", many.join("+")));
    says(&kiosk.page, 422, "read at most 50 books in one go");
    kiosk.send("sair", "");
    says(&kiosk.page, 200, "You borrowed 1 book");
}

/// Bia in the OPAC, on her own telephone: the line of her cookie.
fn own_telephone(address: SocketAddr) -> String {
    let form = request(address, "GET", "/conta/entrar", "", "");
    let headers = format!("Cookie: {}\r\n{FORM}", cookie(&form, "elzevir_patron_csrf"));
    let body = format!("csrf={}&card=00012345&password={PASSWORD}", csrf(&form));
    let signed = request(address, "POST", "/conta/entrar", &headers, &body);
    assert!(has_status(&signed, 303), "{signed}");
    format!("Cookie: {}\r\n{FORM}", cookie(&signed, "elzevir_patron"))
}

#[test]
fn a_patron_borrows_on_their_own_telephone_where_the_library_lets_it() {
    const OWN: &str = "/conta/emprestar";
    let dir = tempfile::tempdir().unwrap();
    library(dir.path(), true);
    {
        let (_server, address) = start(dir.path());
        let bia = own_telephone(address);
        assert!(has_status(&request(address, "GET", OWN, &bia, ""), 404));
        let account = request(address, "GET", "/conta", &bia, "");
        assert!(!account.contains(OWN), "{account}");
        let sent = request(address, "POST", OWN, &bia, "csrf=x&exemplar=0001");
        assert!(has_status(&sent, 404), "{sent}");
    }
    adds(dir.path(), |_| {
        let value = ChoiceValue::Option(OptionName("item_branch"));
        let values = [(Choice(ChoiceKey::OwnDeviceLoans), value)].into();
        vec![WriteCommand::CirculationSettings(
            CirculationSettingsCommand::MigrateKoha { values },
        )]
    });
    let (_server, address) = start(dir.path());
    let out = request(address, "GET", OWN, "", "");
    assert!(
        has_status(&out, 303) && out.contains("/conta/entrar"),
        "{out}"
    );
    let bia = own_telephone(address);
    says(
        &request(address, "GET", "/conta", &bia, ""),
        200,
        "href=\"/conta/emprestar\"",
    );
    let page = request(address, "GET", OWN, &bia, "");
    says(&page, 200, "With the book in your hands");
    says(&page, 200, "no-store");
    let forged = request(address, "POST", OWN, &bia, "csrf=outro&exemplar=0001");
    assert!(has_status(&forged, 403), "{forged}");
    let read = |barcode: &str| {
        let body = format!("csrf={}&exemplar={barcode}", csrf(&page));
        request(address, "POST", OWN, &bia, &body)
    };
    says(&read("nada"), 422, "No book has this barcode");
    says(&read(""), 422, "No book has this barcode");
    says(&read("0001"), 200, "Dom Casmurro: borrowed, until");
    says(&read("0001"), 200, "See or renew it in my account");
    says(&read("0002"), 200, "borrowed, until");
    says(&read("0003"), 422, "reached the limit");

    let history = Staff::at(address, "balcao").get("/equipe/leitores/1/historico");
    says(&history, 200, "the patron, on their own device");
}

#[test]
fn who_owes_says_yes_to_it_on_their_own_telephone_where_the_library_lets_it() {
    const OWN: &str = "/conta/emprestar";
    let dir = tempfile::tempdir().unwrap();
    library(dir.path(), true);
    adds(dir.path(), |_| {
        let on = [
            (
                ChoiceKey::OwnDeviceLoans,
                ChoiceValue::Option(OptionName("item_branch")),
            ),
            (ChoiceKey::OwnDeviceWithDebt, ChoiceValue::Boolean(true)),
            // Nobody goes over a debt where the desk may not.
            (ChoiceKey::AllowFineOverride, ChoiceValue::Boolean(true)),
            (
                ChoiceKey::CheckoutDebtLimit,
                ChoiceValue::MoneyLimit(MoneyLimit::Above(Money(500))),
            ),
        ];
        let values = on
            .into_iter()
            .map(|(key, value)| (Choice(key), value))
            .collect();
        vec![WriteCommand::CirculationSettings(
            CirculationSettingsCommand::MigrateKoha { values },
        )]
    });
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO account_lines
                 (patron_id, branch_id, debit_type, amount, outstanding, created_at, updated_at)
             SELECT id, branch_id, 'MANUAL', 900, 900, '2026-11-01T10:00:00-03:00',
                    '2026-11-01T10:00:00-03:00' FROM patrons",
        )
        .unwrap();
    let (_server, address) = start(dir.path());
    let bia = own_telephone(address);
    let page = request(address, "GET", OWN, &bia, "");
    let read = |fields: &str| {
        let body = format!("csrf={}&exemplar=0001{fields}", csrf(&page));
        request(address, "POST", OWN, &bia, &body)
    };
    let asked = read("");
    // It asks, and refuses nothing.
    says(&asked, 200, "You owe more than the library lets for a loan");
    says(&asked, 200, "name=\"divida\" value=\"1\"");
    says(&read("&divida=1"), 200, "Dom Casmurro: borrowed, until");
}
