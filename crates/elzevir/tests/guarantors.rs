// SPDX-License-Identifier: GPL-3.0-or-later
//! The guarantors on the screens, through the running server
//! (docs/specs/circulation/guarantors.md, items 1, 2, 4, 6, 13 and 14).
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
use elzevir_app::patron_erasure::ErasureCommand;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::guarantor::{GuaranteeRule, Guarantor};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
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
        ("pat", Permission::EditPatrons),
        ("circ", Permission::OperateDesk),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [
                    Permission::StaffInterface,
                    Permission::OperateDesk,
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
    // Somebody saves the list from a page opened before another person's change: nothing of
    // theirs is undone, and what was typed stays.
    let older = categories
        .body()
        .split_once("name=\"relationships\"")
        .unwrap()
        .0;
    let read = older.rsplit_once("name=\"read\" value=\"").unwrap().1;
    let read = read.split_once('"').unwrap().0;
    let list = format!("csrf={token}&action=relationships&read={read}&relationships=tutor");
    for _ in 0..2 {
        let late = request(address, "/equipe/leitores/categorias", &pat, Some(&list));
        assert_status(&late, 409);
        let typed = format!("value=\"{read}\">");
        for part in [typed.as_str(), ">tutor</textarea>", "role=\"alert\""] {
            assert!(late.body().contains(part), "{part}: {}", late.body());
        }
    }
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

/// A dependent registered from the guarantor's record: the form comes with the contact the
/// library copies, names the guarantor, and one save enrols and links (items 16 to 19).
#[test]
fn a_dependent_is_registered_with_the_contact_of_the_guarantor() {
    let data = tempfile::tempdir().unwrap();
    let minor = library(data.path());
    let database = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    database
        .execute_batch(
            "UPDATE patrons SET email = 'mother@example.org', phone = '3333-0000',
                    address = 'Rua Fictícia, 1' WHERE cardnumber = 'M1';
             UPDATE circulation_settings SET patron_hidden_fields = 'phone';
             INSERT INTO patron_relationships (name) VALUES ('mother'), ('father');",
        )
        .unwrap();
    let adult: i64 = database
        .query_row(
            "SELECT id FROM patrons WHERE cardnumber = 'M1'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let (server, address) = start(data.path());
    let pat = sign_in(address, "pat");
    let circ = sign_in(address, "circ");
    let form = format!("/equipe/leitores/novo?fiador={adult}");
    let page = |path: &str| request(address, path, &pat, None);

    // The way in shows on the record of who may be a guarantor, to who edits patrons.
    let record = format!("/equipe/leitores/{adult}");
    assert!(page(&record).body().contains(&form));
    assert!(
        !request(address, &record, &circ, None)
            .body()
            .contains(&form)
    );
    let dependent = page(&format!("/equipe/leitores/{minor}"));
    assert!(!dependent.body().contains("novo?fiador="));
    assert_status(&request(address, &form, &circ, None), 403);
    assert_status(&page("/equipe/leitores/novo?fiador=999"), 404);
    // A category that does not let its patrons be guarantors (edge case 18).
    let refused = page(&format!("/equipe/leitores/novo?fiador={minor}"));
    assert!(refused.body().contains("cannot be a guarantor"));

    // Koha's default copies the contact and not the surname; a field the library leaves out
    // is not copied, and only a category that has guarantors is offered.
    let opened = page(&form);
    assert_status(&opened, 200);
    let body = opened.body();
    assert!(body.contains("<h1>New dependent</h1>"), "{body}");
    assert!(body.contains("value=\"mother@example.org\""));
    assert!(body.contains("Rua Fictícia, 1</textarea>"));
    assert!(!body.contains("3333-0000"));
    assert!(body.contains("name=\"surname\" value=\"\""));
    assert!(body.contains("Infantil</option>") && !body.contains("Adulto</option>"));
    let token = csrf(body).to_owned();
    let (branch, minors): (i64, i64) = database
        .query_row(
            "SELECT branch_id, category_id FROM patrons WHERE id = ?1",
            [minor],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let save = |relationship: &str, name: &str, op: &str| {
        request(
            address,
            "/equipe/leitores/novo",
            &pat,
            Some(&format!(
                "csrf={token}&guarantor={adult}&relationship={relationship}&cardnumber=C2\
                 &surname=Silva&first_name={name}&email=mother%40example.org\
                 &branch={branch}&category={minors}&op={op}"
            )),
        )
    };

    // Nothing is stored when the link is refused, and the form keeps what was typed.
    let refused = save("aunt", "Lia", "save");
    assert_status(&refused, 422);
    assert!(refused.body().contains("<h1>New dependent</h1>"));
    assert!(refused.body().contains("value=\"Lia\""));
    let stored = || -> i64 {
        database
            .query_row("SELECT count(*) FROM patrons", [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(stored(), 2);
    // A possible duplicate asks first, the guarantor kept.
    let asked = save("mother", "C1", "save");
    assert_status(&asked, 409);
    assert!(
        asked
            .body()
            .contains(&format!("name=\"guarantor\" value=\"{adult}\""))
    );
    assert!(asked.body().contains("value=\"mother\" selected"));
    assert_eq!(stored(), 2);

    let saved = save("mother", "Lia", "save");
    assert_status(&saved, 303);
    let location = saved.headers()["location"].to_str().unwrap().to_owned();
    let child = page(&location);
    assert!(child.body().contains("Guarantor (mother)"));
    assert!(child.body().contains("M1 Silva"));
    assert!(page(&record).body().contains("Lia Silva"));
    // The entry is in the History of both.
    for patron in [location.trim_end_matches("?novo=1"), record.as_str()] {
        let history = page(&format!("{patron}/historico"));
        assert!(
            history.body().contains("Enrolled with a guarantor"),
            "{}",
            history.body()
        );
    }
    drop(server);
}

/// The library with the adult as the minor's guarantor, both with an OPAC password, and a
/// fine of 3.00 on the minor. Returns the minor's id.
fn family(data: &Path) -> i64 {
    let minor = library(data);
    let adult: i64 = rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT id FROM patrons WHERE cardnumber = 'M1'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let store = open(data);
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetGuarantors {
            patron: PatronId(minor),
            guarantors: vec![Guarantor::Patron {
                patron: PatronId(adult),
                relationship: String::new(),
            }],
            read: None,
        }),
    );
    for patron in [adult, minor] {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::SetPassword {
                patron: PatronId(patron),
                password_hash: Some(hash_password("synthetic-password").unwrap()),
            }),
        );
    }
    store.shutdown().unwrap();
    // A fixture: the store has no command that charges by hand.
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding,
                 created_at, updated_at)
             VALUES (?1, 'OVERDUE', 'RETURNED', 300, 300, '2026-11-01T10:00:00-03:00[America/Sao_Paulo]',
                 '2026-11-01T10:00:00-03:00[America/Sao_Paulo]')",
            [minor],
        )
        .unwrap();
    minor
}

/// The OPAC session of the patron with `card`.
fn opac_sign_in(address: SocketAddr, card: &str) -> String {
    let page = request(address, "/conta/entrar", "", None);
    let cookie = session_cookie(&page, "elzevir_patron_csrf");
    let form = format!(
        "csrf={}&card={card}&password=synthetic-password",
        csrf(page.body())
    );
    let signed = request(address, "/conta/entrar", &cookie, Some(&form));
    assert_status(&signed, 303);
    session_cookie(&signed, "elzevir_patron")
}

#[test]
fn the_guarantee_lets_the_guarantor_see_on_the_opac() {
    let data = tempfile::tempdir().unwrap();
    let minor = family(data.path());
    let (server, address) = start(data.path());
    let mother = opac_sign_in(address, "M1");
    let child = opac_sign_in(address, "C1");

    // Nothing is shown before the guarantee chooses; only a guarantee is asked (item 13).
    let page = request(address, "/conta", &mother, None);
    assert_status(&page, 200);
    assert!(
        !page.body().contains("Guarantee: C1 Silva"),
        "{}",
        page.body()
    );
    assert!(!page.body().contains("guarantor-view-title"));
    let own = request(address, "/conta", &child, None);
    assert!(
        own.body().contains("guarantor-view-title"),
        "{}",
        own.body()
    );
    let token = csrf(own.body()).to_owned();
    assert_status(
        &request(
            address,
            "/conta/fiadores",
            &child,
            Some("csrf=wrong&multas=1"),
        ),
        403,
    );
    let chosen = request(
        address,
        "/conta/fiadores",
        &child,
        Some(&format!("csrf={token}&multas=1")),
    );
    assert_status(&chosen, 303);

    // The guarantor sees the fines only (item 14).
    let page = request(address, "/conta", &mother, None);
    assert!(
        page.body().contains("Guarantee: C1 Silva"),
        "{}",
        page.body()
    );
    assert!(page.body().contains("Owes 3.00."));
    assert!(!page.body().contains("No loans."));

    // The staff turn the loans on and the fines off (item 13).
    let pat = sign_in(address, "pat");
    let form = format!("/equipe/leitores/{minor}/fiadores");
    let staff_page = request(address, &form, &pat, None);
    let token = csrf(staff_page.body()).to_owned();
    let set = request(
        address,
        &format!("{form}/visao"),
        &pat,
        Some(&format!("csrf={token}&emprestimos=1")),
    );
    assert_status(&set, 303);
    let staff_page = request(address, &form, &pat, None);
    assert!(
        staff_page
            .body()
            .contains("name=\"emprestimos\" value=\"1\" checked"),
        "{}",
        staff_page.body()
    );
    let page = request(address, "/conta", &mother, None);
    assert!(page.body().contains("No loans."), "{}", page.body());
    assert!(!page.body().contains("Owes 3.00."));
    drop(server);
}

/// Whoever anonymizes a guarantor reads first whom they leave without one, on the edit form
/// and beside a request to erase the data (item 7).
#[test]
fn anonymizing_a_guarantor_says_who_is_left_without_one() {
    let data = tempfile::tempdir().unwrap();
    let minor = library(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "lei".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::EditPatrons,
                Permission::OperateDesk,
                Permission::AnonymizePatrons,
            ]
            .into(),
        }),
    );
    let mother = PatronId(minor - 1);
    for command in [
        PatronCommand::SetRelationships {
            names: vec!["mother".to_owned()],
            read: None,
        },
        PatronCommand::SetGuarantors {
            patron: PatronId(minor),
            guarantors: vec![Guarantor::Patron {
                patron: mother,
                relationship: "mother".to_owned(),
            }],
            read: None,
        },
        PatronCommand::Erasure(ErasureCommand::Ask {
            patron: mother,
            at: "2026-12-28T12:00:00Z".parse().unwrap(),
        }),
    ] {
        submit(&store, WriteCommand::Patrons(command));
    }
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let lei = sign_in(address, "lei");
    let warning = "This patron answers for: C1 Silva.";
    let of_mother = format!("/equipe/leitores/{}/editar", mother.0);
    for path in [of_mother.as_str(), "/equipe/leitores/alteracoes"] {
        let page = request(address, path, &lei, None);
        assert_eq!(page.status().as_u16(), 200, "{path}: {}", page.body());
        assert!(page.body().contains(warning), "{path}: {}", page.body());
    }
    let of_minor = format!("/equipe/leitores/{minor}/editar");
    let page = request(address, &of_minor, &lei, None);
    assert_status(&page, 200);
    assert!(!page.body().contains("answers for"), "{}", page.body());
    drop(server);
}
