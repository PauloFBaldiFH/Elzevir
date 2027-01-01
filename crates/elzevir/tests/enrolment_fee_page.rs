// SPDX-License-Identifier: GPL-3.0-or-later
//! The enrolment fee through the running server: every screen says the amount before it is
//! charged, and no screen speaks of it while no category has one
//! (docs/specs/circulation/enrolment-fee.md, items 2 and 10 to 14).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{CategoryChange, PatronCommand, PatronFields, ReadingHistory};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_domain::self_renewal::SelfRenewal;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan as _;
use jiff::civil::date;
use running_server::{between, header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const RULES: &str = "/equipe/admin/regras";
const BATCH: &str = "/equipe/leitores/lotes/novo";

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// `ana` works with patrons and the rules, `caio` with patrons alone. The categories Aluno
/// (1), Professor (2) and Em análise (3), where who registers on the portal waits, and Bia,
/// a fictitious pupil with card 00012345, whose enrolment ends in five days.
fn library(data: &Path) {
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let caio = [
        Permission::StaffInterface,
        Permission::EditPatrons,
        Permission::OperateDesk,
    ];
    for (login, permissions) in [
        ("ana", Permission::ALL.into_iter().collect()),
        ("caio", caio.into_iter().collect()),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions,
            }),
        );
    }
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    );
    let run = |command| submit(&store, WriteCommand::Patrons(command));
    for name in ["Aluno", "Professor", "Em análise"] {
        run(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: name.to_owned(),
            enrolment: Enrolment::Months(12),
        }));
    }
    run(PatronCommand::ChangeCategory(
        CategoryChange::SetSelfRenewal {
            category: PatronCategoryId(1),
            rule: SelfRenewal {
                offered: true,
                days_before: Some(30),
                ..SelfRenewal::default()
            },
            read: None,
        },
    ));
    run(PatronCommand::Add(Box::new(PatronFields {
        preferred_name: None,
        second_email: None,
        external_id: None,
        cardnumber: "00012345".to_owned(),
        surname: "Lima".to_owned(),
        first_name: Some("Bia".to_owned()),
        cpf: None,
        date_of_birth: None,
        email: None,
        phone: None,
        mobile_number: None,
        address: None,
        branch: BranchId(1),
        category: PatronCategoryId(1),
        enrolled: date(2026, 1, 20),
        expires: Some(jiff::Zoned::now().date() + 5.days()),
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    })));
    run(PatronCommand::SetPassword {
        patron: PatronId(1),
        password_hash: Some(hash_password(PASSWORD).unwrap()),
    });
    store.shutdown().unwrap();
    std::fs::write(
        data.join("elzevir.toml"),
        "[opac]\nself_registration = true\nself_registration_category = \"Em análise\"\n",
    )
    .unwrap();
}

struct Desk {
    address: SocketAddr,
    session: (String, String),
}

impl Desk {
    fn new(address: SocketAddr, login: &str) -> Self {
        Self {
            address,
            session: sign_in(address, login, PASSWORD),
        }
    }

    fn page(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.session.0, "")
    }

    /// Posts and goes on to the page the answer leads to.
    fn post(&self, path: &str, fields: &str) -> String {
        let (cookies, csrf) = &self.session;
        let headers = format!("{cookies}{FORM}");
        let body = format!("csrf={csrf}&{fields}");
        let done = request(self.address, "POST", path, &headers, &body);
        match header(&done, "location") {
            Some(next) => self.page(next),
            None => done,
        }
    }

    /// Sets the fee of a category on the rules screen.
    fn fee(&self, category: i64, fee: &str) {
        let page = self.page(&format!("{RULES}?category={category}"));
        assert!(page.contains("Enrolment fee"), "{page}");
        let fields = format!("branch=0&category={category}&policy=0&v.enrolment_fee={fee}");
        let saved = self.post(RULES, &fields);
        let kept = format!("name=\"v.enrolment_fee\" value=\"{fee}\"");
        assert!(saved.contains(&kept), "{saved}");
    }
}

fn csrf(page: &str) -> &str {
    between(page, "name=\"csrf\" value=\"", '"')
}

fn cookie(response: &str, name: &str) -> String {
    let set = format!("set-cookie: {name}=");
    let line = response
        .lines()
        .find(|line| line.to_ascii_lowercase().starts_with(&set))
        .unwrap();
    let value = line.split_once(": ").unwrap().1.split_once(';').unwrap().0;
    format!("Cookie: {value}\r\n")
}

/// Signs Bia in on the portal.
fn bia(address: SocketAddr) -> String {
    let page = request(address, "GET", "/conta/entrar", "", "");
    let headers = format!("{}{FORM}", cookie(&page, "elzevir_patron_csrf"));
    let fields = format!("csrf={}&card=00012345&password={PASSWORD}", csrf(&page));
    let answer = request(address, "POST", "/conta/entrar", &headers, &fields);
    cookie(&answer, "elzevir_patron")
}

#[test]
fn every_screen_says_the_fee_before_it_is_charged() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let (ana, caio, portal) = (
        Desk::new(address, "ana"),
        Desk::new(address, "caio"),
        bia(address),
    );
    let chosen = "way=cards&cards=00012345&what=category&new_category=2&moved_to=2";
    let screens = || {
        [
            ("the registration form", ana.page("/equipe/leitores/novo")),
            ("the edit form", ana.page("/equipe/leitores/1/editar")),
            ("the record", ana.page("/equipe/leitores/1")),
            ("the categories", ana.page("/equipe/leitores/categorias")),
            ("the batch", ana.post(BATCH, chosen)),
            (
                "the renewal",
                request(address, "GET", "/conta/inscricao", &portal, ""),
            ),
            (
                "the registration",
                request(address, "GET", "/conta/cadastro", "", ""),
            ),
        ]
    };
    // Item 2: with no amount no screen speaks of a fee.
    for (screen, page) in screens() {
        assert!(!page.contains("nrolment fee"), "{screen}: {page}");
        assert!(!page.contains("fee of"), "{screen}: {page}");
        assert!(!page.contains("The library charges"), "{screen}: {page}");
    }

    ana.fee(1, "5.00");
    ana.fee(2, "12.34");
    ana.fee(3, "2.00");
    let said = [
        "Professor, enrolment fee 12.34",
        "Professor, enrolment fee 12.34",
        "Renew enrolment (fee of 5.00)",
        "Enrolment fee: 12.34",
        "Enrolment fee: 12.34 added to the account of each patron who changes",
        "The library charges 5.00 for the enrolment",
        "The library charges 2.00 for the enrolment",
    ];
    for ((screen, page), text) in screens().into_iter().zip(said) {
        assert!(page.contains(text), "{screen}, {text}: {page}");
    }
    // Item 14: the way to the rules is for who may change them.
    let way = "href=\"/equipe/admin/regras?category=2\"";
    assert!(ana.page("/equipe/leitores/categorias").contains(way));
    let list = caio.page("/equipe/leitores/categorias");
    assert!(list.contains("Enrolment fee: 12.34"), "{list}");
    assert!(!list.contains(way), "{list}");

    // Item 11: the message says what went to the account, where it is owed.
    let renewed = caio.post("/equipe/leitores/1/matricula", "");
    assert!(
        renewed.contains("The fee of 5.00 was added to the account."),
        "{renewed}"
    );
    let owed: (String, i64) = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT debit_type, outstanding FROM account_lines WHERE patron_id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(owed, ("ACCOUNT_RENEW".to_owned(), 500));
}

/// Item 10: while a change of category charges nothing, the form of who is on file and the
/// batch name no amount, and a registration still does.
#[test]
fn a_change_that_charges_nothing_names_no_fee() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO circulation_rules (category_id, kind, value)
             VALUES (2, 'enrolment_fee', '12.34');
             UPDATE circulation_settings SET fee_on_category_change = 0;",
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let ana = Desk::new(address, "ana");
    let fee = "enrolment fee 12.34";
    assert!(ana.page("/equipe/leitores/novo").contains(fee));
    for path in ["/equipe/leitores/1/editar", BATCH] {
        let page = ana.page(path);
        assert!(page.contains("Professor"), "{page}");
        assert!(!page.contains(fee), "{page}");
    }
}
