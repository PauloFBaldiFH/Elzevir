// SPDX-License-Identifier: GPL-3.0-or-later
//! A module that is off is absent (docs/specs/operations/modules.md): each of its
//! addresses answers what an address that never existed answers, and the other pages say
//! nothing of it.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod fictional_catalog;
mod files_desk;
mod partner_systems;

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use elzevir::partner_answers::PartnerDoor;
use elzevir::partner_systems::PartnerDirectory;
use elzevir_app::cash::{CashCommand, CashDesk as _, CashOutput, CashRegisterId, RegisterDetails};
use elzevir_app::catalog::CatalogReader as _;
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionName,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteRefusal};
use elzevir_app::courses::{
    CourseCommand, CourseDesk as _, CourseDetails, CourseId, OfferingDetails,
};
use elzevir_app::edi::{
    EdiCommand, EdiConnectionId, EdiError, EdiOutput, EdiServer, EdiServers, ServerSecret,
    ServerTrouble,
};
use elzevir_app::interlibrary::partner_mail::{AskMail, AskMessage};
use elzevir_app::interlibrary::partners::{PartnerCommand, PartnerDetails, Partners as _};
use elzevir_app::interlibrary::requests::{
    Asker, RequestCommand, RequestDetails, Requests as _, WorkAsked,
};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::modules::ModuleSwitches;
use elzevir_app::notices::MailNowError;
use elzevir_app::offline::{OfflineDesk as _, SentFile, file_digest};
use elzevir_app::repository as r;
use elzevir_app::staff::{Permission, StaffDirectory as _, StaffId, StaffIdentity, hash_password};
use elzevir_data::module::{MODULES, Module};
use elzevir_domain::catalog::Money;
use elzevir_domain::interlibrary::RequestKind;
use elzevir_domain::offline::{OfflineAct, OfflineLine, identified};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web::{AppState, OpacPorts, SelfServiceDesk, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use fictional_catalog::{BOOKS, stock};
use http_body_util::BodyExt as _;
use serde_json::Value;
use tower::ServiceExt as _;

/// The deposit of the first record, published with one public file.
const DEPOSIT: r::DepositId = r::DepositId(9);
const FILE: r::FileId = r::FileId(1);
const BYTES: &[u8] = b"%PDF-1.7";

struct NoCounters;
impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

/// The public side of the repository, over the real metadata.
struct Public(Arc<ElzevirStore>);

impl r::DiscoveryReader for Public {
    fn published_deposits(
        &self,
        instances: &[r::InstanceId],
    ) -> r::Result<BTreeMap<r::InstanceId, r::PublishedDeposit>> {
        self.0.published_deposits(instances)
    }

    fn deposit_states(
        &self,
        instances: &[r::InstanceId],
    ) -> r::Result<BTreeMap<r::InstanceId, r::DepositState>> {
        self.0.deposit_states(instances)
    }

    fn collection_names(
        &self,
        collections: &[r::DigitalCollectionId],
    ) -> r::Result<BTreeMap<r::DigitalCollectionId, String>> {
        self.0.collection_names(collections)
    }
}

impl r::PublicRepository for Public {
    fn for_instance(&self, instance: r::InstanceId) -> r::Result<Option<r::DepositId>> {
        self.0.readers().published_deposit(instance)
    }

    fn opens_on(&self, instance: r::InstanceId) -> r::Result<Option<jiff::civil::Date>> {
        self.0.readers().embargoed_until(instance)
    }
    fn page(&self, id: r::DepositId) -> r::Result<r::DepositPage> {
        let (deposit, visible) = self.0.readers().repository_snapshot(id)?;
        deposit.public_page(visible, |_| true)
    }

    fn download(&self, version: r::VersionRef) -> r::Result<r::Download> {
        let (deposit, visible) = self.0.readers().repository_snapshot(version.deposit)?;
        deposit.public_download(visible, version.file, Some(version.seq), |_| {
            Ok(Box::new(BYTES))
        })
    }

    fn play(&self, version: r::VersionRef) -> r::Result<r::Playing> {
        let (deposit, visible) = self.0.readers().repository_snapshot(version.deposit)?;
        deposit.public_playing(visible, version, |_| {
            Ok(Box::new(std::io::Cursor::new(BYTES)))
        })
    }
}

struct Site {
    app: Router,
    modules: ModuleSwitches,
    store: Arc<ElzevirStore>,
    /// The session of an account with every permission.
    admin: String,
    instance: i64,
    dir: tempfile::TempDir,
    /// Where the partners with a system are asked.
    partners: Arc<PartnerDirectory>,
    line: partner_systems::Line,
}

/// A mail server nothing is sent to: with none, no partner is asked by e-mail and the
/// address of it is not there.
struct NoMail;

impl AskMail for NoMail {
    fn send_ask(&self, _: &AskMessage) -> Result<(), MailNowError> {
        Ok(())
    }
}

/// What an address answered.
#[derive(Debug, PartialEq, Eq)]
struct Answer {
    status: StatusCode,
    headers: Vec<(String, String)>,
    body: String,
}

async fn site() -> Site {
    let mut site = tokio::task::block_in_place(built);
    site.admin = site.sign_in("fictional-admin").await;
    site
}

/// Patrons borrow on their own device, so that its address is there while the module is on.
fn lend_on_own_devices(store: &ElzevirStore) {
    let own_device = ChoiceValue::Option(OptionName("item_branch"));
    let choices = CirculationSettingsCommand::MigrateKoha {
        values: [(Choice(ChoiceKey::OwnDeviceLoans), own_device)].into(),
    };
    let choices = WriteCommand::CirculationSettings(choices);
    store.submit(choices).unwrap().wait().unwrap();
}

/// The servers of vendors, when no connection has one.
struct NoServers;

impl EdiServers for NoServers {
    fn server(&self, _: EdiConnectionId) -> Result<Option<EdiServer>, EdiError> {
        Ok(None)
    }

    fn change_server(
        &self,
        _: StaffId,
        _: EdiCommand,
        _: Option<&ServerSecret>,
    ) -> Result<EdiOutput, EdiError> {
        Err(EdiError::Denied)
    }

    fn try_server(&self, _: &EdiServer) -> Result<usize, ServerTrouble> {
        Err(ServerTrouble::NoSecret)
    }
}

/// An account with every permission.
fn administrator(store: &ElzevirStore) -> StaffIdentity {
    let create = WriteCommand::Staff(StaffCommand::Create {
        login: "fictional-admin".into(),
        password_hash: hash_password("s3cret").unwrap(),
        permissions: Permission::ALL.into(),
    });
    store.submit(create).unwrap().wait().unwrap();
    let account = store.by_login("fictional-admin").unwrap().unwrap();
    StaffIdentity {
        id: account.id,
        login: account.login,
        permissions: account.permissions,
    }
}

fn built() -> Site {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    );
    let store = Arc::new(store.unwrap());
    let index = Arc::new(stock(dir.path(), &store, &BOOKS));
    let account = administrator(&store);
    let desk = files_desk::files_desk(&store);
    let instance = publish(&*desk, &account);
    let modules = store.module_switches();
    modules.set(Module::Offline, true);
    receive_offline(&store, account.id);
    modules.set(Module::Cash, true);
    open_register(&store, account.id);
    modules.set(Module::CourseReserves, true);
    keep_course(&store, account.id);
    modules.set(Module::InterlibraryLoan, true);
    keep_partner(&store, account.id);
    lend_on_own_devices(&store);
    let line = partner_systems::Line::default();
    let partners = partner_systems::directory(&store, dir.path(), &line);
    let state = AppState::new(
        Arc::clone(&store) as _,
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::clone(&store) as _,
            index,
        },
        StaffPorts {
            listing: Arc::clone(&store) as _,
            records: Arc::clone(&store) as _,
            editor: Arc::clone(&store) as _,
            suggestions: Arc::clone(&store) as _,
            items: Arc::clone(&store) as _,
            statements: Arc::clone(&store) as _,
            history: Arc::clone(&store) as _,
            authorities: Arc::clone(&store) as _,
            work_lists: Arc::clone(&store) as _,
        },
        I18n::english().unwrap(),
        WebConfig::default(),
    )
    .with_repository_desk(desk)
    .with_repository(Arc::new(Public(Arc::clone(&store))))
    .with_staff_profiles(Arc::clone(&store) as _)
    .with_patrons(Arc::clone(&store) as _)
    .with_loans(Arc::clone(&store) as _)
    .with_reports(Arc::clone(&store) as _)
    .with_contents(Arc::clone(&store) as _)
    .with_cords(Arc::clone(&store) as _)
    .with_pending(Arc::clone(&store) as _)
    .with_trail(Arc::clone(&store) as _)
    .with_module_settings(Arc::clone(&store) as _)
    .with_circulation_settings(Arc::clone(&store) as _)
    .with_offline_desk(Arc::clone(&store) as _)
    .with_cash_desk(Arc::clone(&store) as _)
    .with_sales_desk(Arc::clone(&store) as _)
    .with_self_service(SelfServiceDesk::new(
        Arc::clone(&store) as _,
        Arc::clone(&store) as _,
        Arc::clone(&store) as _,
    ))
    .with_rotations(Arc::clone(&store) as _)
    .with_edi(Arc::clone(&store) as _)
    .with_edi_servers(Arc::new(NoServers))
    .with_home_delivery(Arc::clone(&store) as _)
    .with_article_copies(Arc::clone(&store) as _)
    .with_course_desk(Arc::clone(&store) as _)
    .with_online_collection(Arc::clone(&store) as _)
    .with_staff_api(
        Arc::clone(&store) as _,
        Arc::clone(&store) as _,
        Arc::clone(&store) as _,
    )
    .with_partners(Arc::clone(&partners) as _)
    .with_partner_systems(Arc::clone(&partners) as _)
    .with_partner_answers(Arc::new(PartnerDoor(Arc::clone(&store) as _)))
    .with_interlibrary_requests(Arc::clone(&store) as _)
    .with_request_batches(Arc::clone(&store) as _)
    .with_own_interlibrary_requests(Arc::clone(&store) as _)
    .with_ask_mail(Arc::new(NoMail))
    .with_patron_accounts(Arc::clone(&store) as _)
    .with_reading_lists(Arc::clone(&store) as _);
    let state = state.with_module_switches(modules.clone());
    Site {
        app: router(state),
        modules,
        store,
        admin: String::new(),
        instance,
        dir,
        partners,
        line,
    }
}

/// Opens a cash register, so that it and its session have an address.
fn open_register(store: &ElzevirStore, actor: StaffId) {
    let desk = store.codes().unwrap().branches.first().unwrap().id;
    let register = RegisterDetails {
        name: "Fictional drawer".to_owned(),
        description: String::new(),
        float: Money(0),
    };
    let added = store.change_cash(actor, CashCommand::AddRegister { desk, register });
    let register = CashRegisterId(1);
    assert_eq!(added.unwrap(), CashOutput::Register(register));
    let float = Money(0);
    let open = CashCommand::Open {
        desk,
        register,
        float,
    };
    store.change_cash(actor, open).unwrap();
}

/// Keeps a course with one period, so that both have an address.
fn keep_course(store: &ElzevirStore, actor: StaffId) {
    let details = CourseDetails {
        name: "Fictional course".to_owned(),
        ..CourseDetails::default()
    };
    store
        .change_course(actor, CourseCommand::AddCourse(details))
        .unwrap();
    let details = OfferingDetails {
        term: String::new(),
        class: String::new(),
        first: jiff::civil::date(2026, 11, 1),
        last: None,
        places: None,
        instructors: vec!["Fictional teacher".to_owned()],
        staff_note: String::new(),
        public_note: String::new(),
        is_on: true,
    };
    let course = CourseId(1);
    let added = store.change_course(actor, CourseCommand::AddOffering { course, details });
    added.unwrap();
}

/// Keeps a partner library and what it asks for, so that both have an address.
fn keep_partner(store: &ElzevirStore, actor: StaffId) {
    let details = PartnerDetails {
        name: "Fictional partner".to_owned(),
        in_use: true,
        ..PartnerDetails::default()
    };
    let partner = store
        .change_partner(actor, PartnerCommand::Add(details))
        .unwrap();
    let details = RequestDetails {
        work: WorkAsked {
            title: "Fictional book".to_owned(),
            ..WorkAsked::default()
        },
        branch: store.codes().unwrap().branches.first().unwrap().id,
        needed_by: None,
        note: String::new(),
    };
    let asked = RequestCommand::Create {
        asker: Asker::Partner(partner),
        kind: RequestKind::Loan,
        details,
        on: jiff::civil::date(2026, 12, 1),
        past_limit: false,
        terms: None,
    };
    store.write_request(actor, asked).unwrap();
}

/// Receives a file of an offline desk with one line, so that both have an address.
fn receive_offline(store: &ElzevirStore, actor: StaffId) {
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    let line = OfflineLine {
        at: jiff::civil::date(2026, 12, 1).at(10, 0, 0, 0),
        act: OfflineAct::Return {
            barcode: "not-there".to_owned(),
        },
    };
    let file = SentFile {
        branch,
        digest: file_digest(b"fictional"),
        lines: identified(branch, vec![line]),
        read: 1,
        unread: 0,
        at: jiff::Zoned::now(),
    };
    store.receive(actor, file).unwrap();
}

/// Publishes a deposit of the first record and gives the number of its Instance.
fn publish(desk: &dyn r::RepositoryDesk, account: &StaffIdentity) -> i64 {
    let actor = r::Operator::try_from(account).unwrap();
    let instance = (1..100)
        .map(r::InstanceId)
        .find(|id| desk.draft(actor, DEPOSIT, *id).is_ok())
        .expect("a record");
    let file = r::FileDescription {
        id: FILE,
        label: "Full text".to_owned(),
        role: r::FileRole::Primary,
        access: r::FileAccess::Public,
    };
    desk.change(actor, DEPOSIT, r::DeskEdit::File(file))
        .unwrap();
    let upload = r::Upload {
        operation: r::OperationId(1),
        deposit: DEPOSIT,
        file: FILE,
        expected_current_seq: None,
        display_name: "text.pdf".to_owned(),
        media_type: "application/pdf".to_owned(),
    };
    desk.upload(actor, upload, &mut &BYTES[..]).unwrap();
    desk.change(actor, DEPOSIT, r::DeskEdit::Publish).unwrap();
    instance.0
}

impl Site {
    async fn send(&self, method: &str, path: &str, cookie: &str, form: &str) -> Answer {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "library.example.org")
            .header(header::ACCEPT, "text/html")
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(form.to_owned()))
            .unwrap();
        let answer = self.app.clone().oneshot(request).await.unwrap();
        let (parts, body) = answer.into_parts();
        let body = body.collect().await.unwrap().to_bytes();
        Answer {
            status: parts.status,
            headers: parts
                .headers
                .iter()
                // It counts the letters of the address in the page.
                .filter(|(name, _)| *name != header::CONTENT_LENGTH)
                .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
                .collect(),
            // The page of an address nothing answers names the address.
            body: String::from_utf8_lossy(&body).replace(path, "ADDRESS"),
        }
    }

    async fn get(&self, path: &str) -> Answer {
        self.send("GET", path, &self.admin, "").await
    }

    async fn sign_in(&self, login: &str) -> String {
        let page = self.send("GET", "/equipe/login", "", "").await;
        let cookie = page.cookie("elzevir").expect("a cookie for the form");
        let csrf = page.body.split_once("name=\"csrf\" value=\"").unwrap().1;
        let csrf = csrf.split_once('"').unwrap().0;
        let form = format!("login={login}&password=s3cret&csrf={csrf}");
        let signed = self.send("POST", "/equipe/login", &cookie, &form).await;
        signed.cookie("elzevir_session=").expect("a session")
    }

    /// An address of `route`, with the numbers of what the library has.
    fn address(&self, route: &str) -> String {
        if route.starts_with("/equipe/circulacao/offline") {
            return route.replace("{file}", "1").replace("{line}", "1");
        }
        if route.starts_with("/equipe/circulacao/caixa") {
            return route.replace("{register}", "1").replace("{session}", "1");
        }
        if route.starts_with("/equipe/circulacao/agendamentos") {
            return (route.replace("{booking}", "1")).replace("{instance}", "1");
        }
        if route.starts_with("/equipe/circulacao/pedidos-de-devolucao") {
            return route.replace("{hold}", "1");
        }
        if route.starts_with("/equipe/aquisicao/edi") {
            return route.replace("{message}", "1").replace("{connection}", "1");
        }
        if route.contains("/{id}/edifact") {
            return route.replace("{id}", "1").replace("{order}", "1");
        }
        if route.starts_with("/equipe/admin/rodizios") {
            return route.replace("{rotation}", "1");
        }
        if route.starts_with("/equipe/circulacao/vendas")
            || route.starts_with("/equipe/admin/artigos")
        {
            return route.replace("{sale}", "1").replace("{article}", "1");
        }
        if route.starts_with("/equipe/admin/estacoes") || route.contains("/entrega-em-casa") {
            return route.replace("{id}", "1");
        }
        if route.starts_with("/equipe/circulacao/parceiras") {
            return route.replace("{partner}", "1");
        }
        if route.starts_with("/equipe/acervo-online") {
            return [
                "{agreement}",
                "{platform}",
                "{package}",
                "{list}",
                "{title}",
            ]
            .iter()
            .fold(route.to_owned(), |route, name| route.replace(name, "1"));
        }
        if route.starts_with("/equipe/circulacao/emprestimo-entre-bibliotecas")
            || route.starts_with("/equipe/circulacao/copias")
            || route.starts_with("/conta/pedidos-a-outras-bibliotecas")
        {
            return route.replace("{request}", "1");
        }
        let of_courses = [
            "/equipe/circulacao/cursos",
            "/bibliografias",
            "/api/v1/reading-lists",
        ];
        if of_courses.iter().any(|area| route.starts_with(area)) {
            return ["{course}", "{offering}", "{instance}", "{id}"]
                .iter()
                .fold(route.to_owned(), |route, name| route.replace(name, "1"));
        }
        let hex = |id: u128| format!("{id:032x}");
        let address = route
            .replace("{instance}", &self.instance.to_string())
            .replace("{deposit}", &hex(DEPOSIT.0))
            .replace("{file}", &hex(FILE.0))
            .replace("{seq}", "1")
            .replace("{account}", "1")
            .replace("{id}", "1")
            .replace("{work}", "1");
        assert!(!address.contains('{'), "fill in the parameter of {route}");
        address
    }
}

impl Answer {
    fn cookie(&self, start: &str) -> Option<String> {
        self.headers
            .iter()
            .filter(|(name, _)| name == "set-cookie")
            .map(|(_, value)| value.split(';').next().unwrap().to_owned())
            .find(|cookie| cookie.starts_with(start))
    }
}

/// An address that never existed, on the same side of the system as `address`.
fn never(address: &str) -> &'static str {
    if address.starts_with("/equipe/modulo/") {
        // One route draws every hub, so it is there for any name.
        "/equipe/modulo/never-existed"
    } else if address.starts_with("/equipe/repositorio/") {
        // The menu is of the repository there, whether the module of the works sent is on.
        "/equipe/repositorio/never/existed"
    } else if address.starts_with("/equipe/") {
        "/equipe/never-existed"
    } else if address.starts_with("/api/") {
        "/api/v1/never-existed"
    } else {
        "/never-existed"
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn each_address_of_a_module_that_is_off_never_existed() {
    let site = site().await;
    tokio::task::block_in_place(|| partner_systems::with_system(&site));
    // Switched on, the addresses are there, so the test below asks for real ones.
    for info in MODULES {
        site.modules.set(info.module, true);
        for route in info.routes {
            let address = site.address(route);
            let answers = [
                site.get(&address).await.status,
                site.send("POST", &address, &site.admin, "").await.status,
            ];
            assert!(
                answers
                    .iter()
                    .any(|status| *status != StatusCode::NOT_FOUND),
                "{address}: {answers:?}"
            );
        }
    }
    for info in MODULES {
        site.modules.set(info.module, false);
        let hub = info.hub.map(hub_page);
        let addresses = info.routes.iter().map(|route| site.address(route));
        for address in addresses.chain(hub) {
            for who in [site.admin.as_str(), ""] {
                for method in ["GET", "HEAD", "POST", "DELETE"] {
                    let answer = site.send(method, &address, who, "").await;
                    let nothing = site.send(method, never(&address), who, "").await;
                    assert_eq!(answer.status, nothing.status, "{method} {address}");
                    if method == "GET" {
                        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{address}");
                    }
                    assert_eq!(answer.headers, nothing.headers, "{method} {address}");
                    let lines = answer.body.lines().zip(nothing.body.lines());
                    for (here, there) in lines {
                        assert_eq!(here, there, "{method} {address}");
                    }
                }
            }
        }
        site.modules.set(info.module, true);
    }
}

fn registry() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/elzevir/staff-screens.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn hub_page(key: &str) -> String {
    let registry = registry();
    let hubs = registry.get("hubs").unwrap().as_array().unwrap();
    let hub = hubs
        .iter()
        .find(|hub| hub.get("key").unwrap() == key)
        .unwrap();
    hub.get("route").unwrap().as_str().unwrap().to_owned()
}

/// What only the offline desks put in a page.
const OFFLINE_MARKS: [&str; 3] = [
    "/equipe/circulacao/offline",
    "offline_operations",
    "offline_oldest_days",
];

/// The pages that would name the offline desks say nothing of them while they are off
/// (docs/specs/circulation/offline.md, item 27).
#[tokio::test(flavor = "multi_thread")]
async fn the_other_pages_say_nothing_of_offline_desks_that_are_off() {
    let site = site().await;
    let pages = [
        ("/equipe/modulo/circulacao", 0),
        ("/equipe/admin/perfis", 1),
        ("/equipe/admin/escolhas", 2),
    ];
    for on in [false, true] {
        site.modules.set(Module::Offline, on);
        for (page, mark) in pages {
            let answer = site.get(page).await;
            assert_eq!(answer.status, StatusCode::OK, "{page}");
            let mark = OFFLINE_MARKS.get(mark).unwrap();
            assert_eq!(answer.body.contains(mark), on, "{mark} in {page}");
        }
    }
}

/// The Report Studio offers the kinds of row and the ready reports of the courses only while the
/// module is on (docs/specs/operations/reports.md, "Courses in a report").
#[tokio::test(flavor = "multi_thread")]
async fn the_studio_says_nothing_of_courses_that_are_off() {
    let site = site().await;
    let pages = [
        ("/equipe/relatorios/estudio/blocos", "course_"),
        ("/equipe/relatorios/estudio/blocos", "\"courses\""),
        ("/equipe/relatorios/estudio/modelos", "course-items"),
        ("/equipe/relatorios/estudio/sql", "course_period"),
    ];
    for on in [false, true] {
        site.modules.set(Module::CourseReserves, on);
        for (page, mark) in pages {
            let answer = site.get(page).await;
            assert_eq!(answer.status, StatusCode::OK, "{page}");
            assert_eq!(answer.body.contains(mark), on, "{mark} in {page}");
        }
    }
}

/// As above, for the requests between libraries and their partners.
#[tokio::test(flavor = "multi_thread")]
async fn the_studio_says_nothing_of_requests_that_are_off() {
    let site = site().await;
    let pages = [
        ("/equipe/relatorios/estudio/blocos", "interlibrary_"),
        ("/equipe/relatorios/estudio/blocos", "partner_"),
        (
            "/equipe/relatorios/estudio/modelos",
            "interlibrary-partners",
        ),
        ("/equipe/relatorios/estudio/sql", "partner_library"),
    ];
    for on in [false, true] {
        site.modules.set(Module::InterlibraryLoan, on);
        for (page, mark) in pages {
            let answer = site.get(page).await;
            assert_eq!(answer.status, StatusCode::OK, "{page}");
            assert_eq!(answer.body.contains(mark), on, "{mark} in {page}");
        }
    }
}

/// What only the repository puts in a page.
const MARKS: [&str; 6] = [
    "/repository",
    "/deposito",
    "novo=deposito",
    "/equipe/repositorio",
    "/equipe/modulo/repositorio",
    "value=\"repositorios\"",
];

#[tokio::test(flavor = "multi_thread")]
async fn the_other_pages_say_nothing_of_a_repository_that_is_off() {
    let site = site().await;
    let registry = registry();
    let screens = registry.get("screens").unwrap().as_array().unwrap();
    let mut pages: Vec<String> = screens
        .iter()
        .filter(|screen| screen.get("from").is_none())
        .map(|screen| screen.get("route").unwrap().as_str().unwrap().to_owned())
        .filter(|route| !route.contains('{') && *route != hub_page("repository"))
        .collect();
    let instance = site.instance;
    pages.extend([
        "/".to_owned(),
        "/search?q=varanda".to_owned(),
        "/search?escopo=repositorios".to_owned(),
        "/search?advanced=1&escopo=repositorios".to_owned(),
        format!("/record/{instance}"),
        "/equipe/acervo?novo=deposito".to_owned(),
        "/equipe/acervo?escopo=repositorios".to_owned(),
        format!("/equipe/acervo/cordas/instancia-{instance}"),
        format!("/equipe/acervo/instancia/{instance}/exclusao"),
        format!("/equipe/acervo/instancia/{instance}/citacao"),
        // The exports, which carry the address of the deposit (item 17).
        format!("/equipe/acervo/instancia/{instance}/bibframe?format=turtle"),
        format!("/equipe/acervo/instancia/{instance}/bibframe?format=rdfxml"),
        format!("/equipe/acervo/instancia/{instance}/marc?format=marcxml"),
    ]);
    let marked = |answer: &Answer| MARKS.into_iter().find(|mark| answer.body.contains(mark));
    let mut with_marks = 0;
    let mut before = Vec::new();
    for page in &pages {
        let answer = site.get(page).await;
        with_marks += usize::from(marked(&answer).is_some());
        if page.contains("format=") {
            assert!(marked(&answer).is_some(), "{page}: {}", answer.body);
        }
        before.push(answer.status);
    }
    assert!(with_marks > 20, "the marks are in {with_marks} pages");
    // The register of deposits has a History only while they exist.
    let history = "/equipe/historico/deposits";
    assert_eq!(site.get(history).await.status, StatusCode::OK);
    site.modules.set(Module::Repository, false);
    assert_eq!(site.get(history).await.status, StatusCode::NOT_FOUND);
    for (page, status) in pages.iter().zip(before) {
        let answer = site.get(page).await;
        assert_eq!(answer.status, status, "{page}");
        if let Some(mark) = marked(&answer) {
            let (before, after) = answer.body.split_once(mark).unwrap();
            let start = before.len().saturating_sub(200);
            let near = before.get(start..).unwrap_or_default();
            let end = after.get(..100).unwrap_or_default();
            panic!("{page}: {near}{mark}{end}");
        }
    }
    // Switched on again, everything is where it was.
    site.modules.set(Module::Repository, true);
    let record = site.get(&format!("/record/{instance}")).await;
    assert!(record.body.contains("/repository/0000"), "{}", record.body);
}

/// One command of each kind the repository has, all well formed.
fn every_command(instance: i64) -> Vec<r::RepositoryAction> {
    use r::RepositoryAction as Action;
    let version = r::VersionRef {
        deposit: DEPOSIT,
        file: FILE,
        seq: 1,
    };
    let upload = r::Upload {
        operation: r::OperationId(2),
        deposit: DEPOSIT,
        file: FILE,
        expected_current_seq: Some(1),
        display_name: "again.pdf".to_owned(),
        media_type: "application/pdf".to_owned(),
    };
    let object = r::ObjectInfo {
        hash: r::ObjectHash([7; 32]),
        bytes: 3,
    };
    let extra = r::FileDescription {
        id: r::FileId(2),
        label: "Tables".to_owned(),
        role: r::FileRole::Supplement,
        access: r::FileAccess::Public,
    };
    let collection = r::DigitalCollectionId(5);
    let edit = |edit| Action::Edit(DEPOSIT, edit);
    vec![
        Action::Collection(collection, "Theses".to_owned()),
        Action::Draft(r::DepositId(10), r::InstanceId(instance)),
        Action::Version(upload, object),
        Action::Download(version),
        Action::Verify(version, r::Integrity::Missing),
        edit(r::Edit::AddFile(extra)),
        edit(r::Edit::Join(collection)),
        edit(r::Edit::Publish(version)),
        edit(r::Edit::Withdraw),
        edit(r::Edit::Retire(version, true)),
        edit(r::Edit::Move(FILE, r::Step::Later)),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn the_writer_refuses_each_command_of_a_module_that_is_off() {
    let site = site().await;
    let send = |action| {
        let account = site.store.by_login("fictional-admin").unwrap().unwrap();
        let actor = r::Operator::try_from(&StaffIdentity {
            id: account.id,
            login: account.login,
            permissions: account.permissions,
        })
        .unwrap();
        let command = r::RepositoryCommand {
            actor,
            at: 1_800_000_001,
            action,
        };
        assert_eq!(
            Module::of_command(command.kind()),
            Some(Module::Repository),
            "{}",
            command.kind()
        );
        let command = WriteCommand::Repository(Box::new(command));
        let pending = site.store.submit_as(account.id.0, command);
        pending.unwrap().wait()
    };
    tokio::task::block_in_place(|| {
        let commands = every_command(site.instance);
        let before = site.store.digest().unwrap();
        site.modules.set(Module::Repository, false);
        for action in &commands {
            let answer = send(action.clone());
            assert!(
                matches!(
                    answer,
                    Err(CommandFailed::Rejected(WriteRefusal::ModuleOff(
                        Module::Repository
                    )))
                ),
                "{action:?}: {answer:?}"
            );
            assert_eq!(site.store.digest().unwrap(), before, "{action:?}");
        }
        // The commands of the rest of the system go on.
        let other = WriteCommand::Staff(StaffCommand::Create {
            login: "fictional-other".into(),
            password_hash: hash_password("s3cret").unwrap(),
            permissions: Permission::ALL.into(),
        });
        site.store.submit(other).unwrap().wait().unwrap();
        // Switched on again, the same commands are heard: one of them creates a collection.
        site.modules.set(Module::Repository, true);
        let before = site.store.digest().unwrap();
        send(commands.into_iter().next().unwrap()).unwrap();
        assert_ne!(site.store.digest().unwrap(), before);
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn the_filters_of_a_repository_that_is_off_find_nothing() {
    let site = site().await;
    let title = |answer: &Answer| answer.body.contains(BOOKS[0].title);
    let listing = "/equipe/acervo?f=deposit:any";
    let scope = "/equipe/busca?escopo=repositorios&q=";
    let shown = site.get(listing).await;
    assert!(shown.body.contains("Digital deposit"), "{}", shown.body);
    assert_eq!(site.get(scope).await.status, StatusCode::SEE_OTHER);
    site.modules.set(Module::Repository, false);
    for filter in ["deposit:any", "deposit:published", "file_format:pdf"] {
        let hidden = site.get(&format!("/equipe/acervo?f={filter}")).await;
        assert_eq!(hidden.status, StatusCode::OK);
        assert!(!hidden.body.contains("Digital deposit"), "{}", hidden.body);
        // Not the whole catalog, or a batch asked from it would change every record.
        assert!(!title(&hidden), "{}", hidden.body);
    }
    assert!(title(&site.get("/equipe/acervo").await));
    // The scope of the bar is one the system never had.
    let unknown = site.get("/equipe/busca?escopo=never&q=").await;
    let gone = site.get(scope).await;
    assert_eq!((gone.status, gone.body), (unknown.status, unknown.body));
}

const MODULES_PAGE: &str = "/equipe/admin/modulos";

impl Site {
    /// Sends the form of the preview, with the token of the session.
    async fn switch(&self, on: &str, row_version: i64) -> Answer {
        let page = self.get(MODULES_PAGE).await.body;
        let csrf = page.split_once("name=\"csrf\" value=\"").unwrap().1;
        let csrf = csrf.split_once('"').unwrap().0;
        let form = format!("csrf={csrf}&modulo=repository&ligar={on}&row_version={row_version}");
        self.send("POST", MODULES_PAGE, &self.admin, &form).await
    }
}

/// The library switches a module by the page, with no restart (items 21 to 26).
#[tokio::test(flavor = "multi_thread")]
async fn the_library_switches_a_module_on_the_page() {
    let site = site().await;
    let deposit = site.address("/repository/{deposit}");
    let list = site.get(MODULES_PAGE).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
    for said in [
        "Digital repository",
        "As every library starts.",
        "Switch off…",
    ] {
        assert!(list.body.contains(said), "{said}: {}", list.body);
    }
    // Asking changes nothing, and says what would change.
    let asked = site.get(&format!("{MODULES_PAGE}?modulo=repository")).await;
    for said in [
        "1 published deposit leaves the portal",
        "keeps 0 drafts and 1 file.",
        "Nothing is deleted.",
        "name=\"row_version\" value=\"0\"",
        "name=\"ligar\" value=\"nao\"",
    ] {
        let body = asked.body.replace(['\u{2068}', '\u{2069}'], "");
        assert!(body.contains(said), "{said}: {body}");
    }
    assert_eq!(site.get(&deposit).await.status, StatusCode::OK);

    let done = site.switch("nao", 0).await;
    assert_eq!(done.status, StatusCode::SEE_OTHER, "{}", done.body);
    assert_eq!(site.get(&deposit).await.status, StatusCode::NOT_FOUND);
    let told = site.get(&format!("{MODULES_PAGE}?feito=repository")).await;
    assert!(told.body.contains("is off."), "{}", told.body);
    assert!(told.body.contains("Switch on…"), "{}", told.body);

    // From a page opened before: how it is now, and the version to decide again.
    let stale = site.switch("nao", 0).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    assert!(stale.body.contains("after you opened the page"));
    assert!(stale.body.contains("name=\"row_version\" value=\"1\""));
    let already = site.switch("nao", 1).await;
    assert_eq!(already.status, StatusCode::CONFLICT);
    assert!(already.body.contains("was already off"));
    for wrong in [
        site.switch("talvez", 1).await,
        site.send(
            "POST",
            MODULES_PAGE,
            &site.admin,
            "modulo=repository&ligar=sim&row_version=1",
        )
        .await,
    ] {
        assert!(wrong.status.is_client_error(), "{}", wrong.status);
    }
    assert!(!site.modules.is_on(Module::Repository));

    let done = site.switch("sim", 1).await;
    assert_eq!(done.status, StatusCode::SEE_OTHER, "{}", done.body);
    assert_eq!(site.get(&deposit).await.status, StatusCode::OK);

    // Both are in the History, by who did them, and nothing refused is.
    let history = site.get(&format!("{MODULES_PAGE}/historico")).await;
    assert_eq!(history.status, StatusCode::OK);
    let body = history.body.replace(['\u{2068}', '\u{2069}'], "");
    for said in ["switched off", "switched on"] {
        assert_eq!(body.matches(said).count(), 1, "{said}: {body}");
    }
    assert!(body.contains("fictional-admin"), "{body}");
}

/// Without the permission, the page explains (item 24).
#[tokio::test(flavor = "multi_thread")]
async fn who_may_not_switch_modules_is_told_why() {
    let site = site().await;
    tokio::task::block_in_place(|| {
        let create = WriteCommand::Staff(StaffCommand::Create {
            login: "fictional-cataloger".into(),
            password_hash: hash_password("s3cret").unwrap(),
            permissions: [Permission::StaffInterface, Permission::Cataloguing].into(),
        });
        site.store.submit(create).unwrap().wait().unwrap();
    });
    let cataloger = site.sign_in("fictional-cataloger").await;
    for method in ["GET", "POST"] {
        let form = "csrf=x&modulo=repository&ligar=nao&row_version=0";
        let answer = site.send(method, MODULES_PAGE, &cataloger, form).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{method}");
        let visitor = site.send(method, MODULES_PAGE, "", form).await;
        assert_eq!(visitor.status, StatusCode::SEE_OTHER, "{method}");
    }
    assert!(site.modules.is_on(Module::Repository));
}

/// Every module of the registry has its texts in both languages.
#[test]
fn every_module_has_its_texts() {
    for language in ["en", "pt-BR"] {
        let texts = std::fs::read_to_string(format!(
            "{}/../elzevir-web-templates/locales/{language}/main.ftl",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        for info in MODULES {
            let name = format!("module-{}", info.key.replace('_', "-"));
            for key in [name.clone(), format!("{name}-about")] {
                assert!(texts.contains(&format!("\n{key} = ")), "{language}: {key}");
            }
        }
    }
}
