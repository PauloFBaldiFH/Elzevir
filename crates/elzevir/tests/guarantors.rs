// SPDX-License-Identifier: GPL-3.0-or-later
//! The guarantors on the screens, through the running server
//! (docs/specs/circulation/guarantors.md, items 1, 2, 4 and 6).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::net::SocketAddr;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::guarantor::GuaranteeRule;
use elzevir_domain::patron::{Enrolment, PatronCategoryId};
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
    let deadline = Instant::now() + Duration::from_secs(10);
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

type Response = ureq::http::Response<String>;

fn request(address: SocketAddr, path: &str, cookie: &str, form: Option<&str>) -> Response {
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_mins(1)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let method = if form.is_some() { "POST" } else { "GET" };
    let mut request = ureq::http::Request::builder()
        .method(method)
        .uri(format!("http://{address}{path}"))
        .header("Host", "localhost");
    if !cookie.is_empty() {
        request = request.header("Cookie", cookie);
    }
    let response = match form {
        Some(body) => agent.run(
            request
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(body)
                .unwrap(),
        ),
        None => agent.run(request.body(()).unwrap()),
    }
    .unwrap_or_else(|e| panic!("{method} {path}: {e}"));
    let (parts, mut body) = response.into_parts();
    Response::from_parts(
        parts,
        body.read_to_string()
            .unwrap_or_else(|e| panic!("{method} {path}: {e}")),
    )
}

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A staff member who manages patrons and one who only lends; a category of adults and
/// one of minors who need a guarantor; an adult and a minor. Returns the minor's id.
fn library(data: &Path) -> i64 {
    let store = open(data);
    for (login, permission) in [
        ("pat", Permission::Patrons),
        ("circ", Permission::Circulation),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [
                    Permission::StaffInterface,
                    Permission::Circulation,
                    permission,
                ]
                .into(),
            }),
        );
    }
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let category = |name: &str| {
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: name.to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        category
    };
    let adults = category("Adulto");
    let minors = category("Infantil");
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(
            CategoryChange::SetGuarantee {
                category: minors,
                rule: GuaranteeRule::Required,
                may_guarantee: false,
                limits: elzevir_domain::guarantor::GuaranteeLimits::default(),
            },
        )),
    );
    let mut minor = 0;
    for (card, category) in [("M1", adults), ("C1", minors)] {
        let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(fields(card, branch, category)))),
        ) else {
            panic!("not added");
        };
        minor = patron.0;
    }
    store.shutdown().unwrap();
    minor
}

fn fields(card: &str, branch: BranchId, category: PatronCategoryId) -> PatronFields {
    PatronFields {
        cardnumber: card.to_owned(),
        surname: "Silva".to_owned(),
        first_name: Some(card.to_owned()),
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
    }
}

fn csrf(page: &str) -> &str {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn session_cookie(response: &Response, name: &str) -> String {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|value| value.to_str().unwrap().split(';').next().unwrap())
        .find(|cookie| cookie.split_once('=').is_some_and(|(key, _)| key == name))
        .unwrap()
        .to_owned()
}

fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "/equipe/login", "", None);
    let cookie = session_cookie(&page, "elzevir_login_csrf");
    let form = format!(
        "login={login}&password=synthetic-password&csrf={}",
        csrf(page.body())
    );
    let signed = request(address, "/equipe/login", &cookie, Some(&form));
    assert_status(&signed, 303);
    session_cookie(&signed, "elzevir_session")
}

fn assert_status(response: &Response, expected: u16) {
    assert_eq!(response.status().as_u16(), expected, "{}", response.body());
}

#[test]
fn the_staff_sets_relationships_rules_and_guarantors_on_the_screens() {
    let data = tempfile::tempdir().unwrap();
    let minor = library(data.path());
    let (server, address) = start(data.path());
    let pat = sign_in(address, "pat");
    let circ = sign_in(address, "circ");
    let form = format!("/equipe/leitores/{minor}/fiadores");
    assert_status(&request(address, &form, &circ, None), 403);

    // The list of relationships (item 1) and a category's rule (item 2).
    let categories = request(address, "/equipe/leitores/categorias", &pat, None);
    let token = csrf(categories.body()).to_owned();
    let saved = request(
        address,
        "/equipe/leitores/categorias",
        &pat,
        Some(&format!(
            "csrf={token}&action=relationships&relationships=mother%0Afather"
        )),
    );
    assert_status(&saved, 303);
    let page = request(address, "/equipe/leitores/categorias", &pat, None);
    assert!(page.body().contains("mother\nfather"), "{}", page.body());
    assert!(page.body().contains("value=\"required\" selected"));

    // The minor's page says a guarantor is missing (item 5).
    let record = request(address, &format!("/equipe/leitores/{minor}"), &pat, None);
    assert_status(&record, 200);
    assert!(
        record.body().contains("requires a guarantor"),
        "{}",
        record.body()
    );

    // An unknown card number is refused, and the form keeps what was typed.
    let refused = request(
        address,
        &form,
        &pat,
        Some(&format!(
            "csrf={token}&card.0=NOPE&rel.0=mother&outside_name=&outside_rel=mother"
        )),
    );
    assert_status(&refused, 422);
    assert!(refused.body().contains("No patron has that card number"));
    assert!(refused.body().contains("value=\"NOPE\""));

    let stored = request(
        address,
        &form,
        &pat,
        Some(&format!(
            "csrf={token}&card.0=M1&rel.0=mother&outside_name=Rita+Souza&outside_rel=father"
        )),
    );
    assert_status(&stored, 303);
    let record = request(address, &format!("/equipe/leitores/{minor}"), &pat, None);
    assert!(record.body().contains("M1 Silva"), "{}", record.body());
    assert!(record.body().contains("Rita Souza"));
    assert!(!record.body().contains("requires a guarantor"));

    // Removing the last one is refused for a category that requires one (item 4).
    let emptied = request(
        address,
        &form,
        &pat,
        Some(&format!("csrf={token}&outside_name=&outside_rel=mother")),
    );
    assert_status(&emptied, 422);
    assert!(emptied.body().contains("keep at least one"));
    drop(server);
}
