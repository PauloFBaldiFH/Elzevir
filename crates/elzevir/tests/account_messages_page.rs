// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages about a patron's account on the staff screens, through the running server
//! (docs/specs/circulation/account-messages.md). The patron's own screens are proven where
//! they are tested: `own_password_page.rs`, `password_recovery_page.rs` and
//! `self_registration_page.rs`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::notices::NoticeQueue;
use elzevir_app::patrons::{CategoryChange, PatronCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web_templates::I18n;
use jiff::tz::TimeZone;
use running_server::{between, header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const CHOICES: &str = "/equipe/admin/escolhas";
const CENTER: &str = "/equipe/circulacao/central-de-avisos";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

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

/// `ana` does everything these screens ask for, in a library with one branch and one
/// category and no patron yet.
fn library(data: &Path) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "ana".to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::EditPatrons,
                Permission::OperateDesk,
                Permission::ReceivePayments,
                Permission::WriteOff,
                Permission::CirculationPolicy,
                Permission::NoticesPolicy,
            ]
            .into(),
        }),
    );
    let WriteOutput::Catalog(CatalogOutput::Branch(_)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    );
    store.shutdown().unwrap();
}

fn sql(data: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(data.join("elzevir.db")).unwrap()
}

/// The kinds of the notices queued so far, the oldest first.
fn kinds(data: &Path) -> Vec<String> {
    let sql = sql(data);
    let mut statement = sql.prepare("SELECT kind FROM notices ORDER BY id").unwrap();
    let kinds = statement.query_map([], |row| row.get(0)).unwrap();
    kinds.map(Result::unwrap).collect()
}

/// The staff's requests, with their session and its token.
struct Desk {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Desk {
    fn get(&self, path: &str) -> String {
        let page = request(self.address, "GET", path, &self.session, "");
        assert!(page.starts_with("HTTP/1.0 200 "), "{path}: {page}");
        page
    }

    fn post(&self, path: &str, fields: &str, status: u16) -> String {
        let answer = request(
            self.address,
            "POST",
            path,
            &format!("{}{FORM}", self.session),
            &format!("csrf={}&{fields}", self.csrf),
        );
        assert!(
            answer.starts_with(&format!("HTTP/1.0 {status} ")),
            "{path}: {answer}"
        );
        answer
    }

    /// Sends the account form of `record`, with the name that the page just read gives it
    /// (account.md, item 37).
    fn account(&self, record: &str, fields: &str, status: u16) {
        let page = self.get(record);
        let send = between(&page, "name=\"send\" value=\"", '"');
        let fields = format!("desk=1&send={send}&{fields}");
        self.post(&format!("{record}/conta"), &fields, status);
    }

    /// Saves the yes-or-no choice `key` at yes, from the version the page shows.
    fn turn_on(&self, key: &str) {
        let page = self.get(CHOICES);
        let version = between(&page, "name=\"row_version\" value=\"", '"');
        self.post(
            CHOICES,
            &format!(
                "row_version={version}&action=save&value=yes\
                 &choice=circulation.account_messages.{key}"
            ),
            303,
        );
    }

    /// Adds a patron with an e-mail address, on the form; the record's address.
    fn add(&self, card: &str) -> String {
        let added = self.post(
            "/equipe/leitores/novo",
            &format!(
                "cardnumber={card}&surname=Souza&first_name=Bia&branch=1&category=1\
                 &email=bia%40example.org&op=save-anyway"
            ),
            303,
        );
        between(header(&added, "location").unwrap(), "", '?').to_owned()
    }
}

/// Items 1 to 5 and 7: the staff add a patron, set and take away the password, and record a
/// payment and a write-off. Each message goes only while its choice is at yes, and the
/// notice center lists them.
#[test]
fn what_the_staff_do_to_an_account_is_told_to_the_patron() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let (session, csrf) = sign_in(address, "ana", PASSWORD);
    let desk = Desk {
        address,
        session,
        csrf,
    };
    // A new library sends no welcome.
    desk.add("1001");
    assert_eq!(kinds(data.path()), [""; 0]);
    let page = desk.get(CHOICES);
    for preference in [
        "AutoEmailNewUser",
        "NotifyPasswordChange",
        "AutomaticEmailReceipts",
    ] {
        assert!(page.contains(preference), "{preference}");
    }

    desk.turn_on("welcome_email");
    let record = desk.add("1002");
    assert_eq!(kinds(data.path()), ["WELCOME"]);
    let password = format!("{record}/senha");
    // Refused, set, and taken away: only the new password is told.
    desk.post(&password, "password=curta", 422);
    desk.post(&password, "password=leitura-segura", 303);
    desk.post(&password, "password=&remove=1", 303);
    assert_eq!(kinds(data.path()), ["WELCOME", "PASSWORD_CHANGE"]);

    let patron: i64 = record.rsplit('/').next().unwrap().parse().unwrap();
    sql(data.path())
        .execute(
            "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding,
                                        branch_id, created_at, updated_at)
             VALUES (?1, 'OVERDUE', 'RETURNED', 900, 900, 1,
                     '2026-12-01T10:00:00-03:00[America/Bahia]',
                     '2026-12-01T10:00:00-03:00[America/Bahia]')",
            [patron],
        )
        .unwrap();
    desk.account(&record, "op=pay&amount=1", 200);
    assert_eq!(
        kinds(data.path()).len(),
        2,
        "a new library sends no receipt"
    );
    desk.turn_on("payment_receipt_email");
    desk.account(&record, "op=pay&amount=99", 422);
    desk.account(&record, "op=pay&amount=2.50", 200);
    desk.account(&record, "op=writeoff&amount=5.50", 200);
    assert_eq!(
        kinds(data.path())[2..],
        ["ACCOUNT_PAYMENT", "ACCOUNT_WRITEOFF"]
    );

    let center = desk.get(CENTER);
    for name in [
        "Welcome to a new patron",
        "Warning that the password changed",
        "Receipt of a payment",
        "Receipt of a write-off",
    ] {
        assert!(center.contains(name), "{name}: {center}");
    }
    drop(server);

    // What each says when it goes out.
    let t = I18n::english().unwrap();
    let mails: Vec<(String, String)> = open(data.path())
        .pending_emails(10)
        .unwrap()
        .iter()
        .map(|notice| elzevir_web::notice_text(&t, notice, &TimeZone::UTC))
        .collect();
    let said = [
        ("Welcome to Biblioteca Central", "Your card number is 1002."),
        (
            "The password of your account at Biblioteca Central changed",
            "If you did not change it or ask for the change, please contact the library.",
        ),
        (
            "Your payment at Biblioteca Central",
            "We received your payment of 2.50. It went to:",
        ),
        (
            "Charges written off at Biblioteca Central",
            "Biblioteca Central wrote off 5.50 of what you owed. It went to:",
        ),
    ];
    assert_eq!(mails.len(), said.len());
    for ((subject, body), (title, text)) in mails.iter().zip(said) {
        assert_eq!(subject, title);
        assert!(body.contains("Dear Bia Souza,"), "{body}");
        assert!(body.contains(text), "{body}");
        assert!(
            !body.contains("leitura-segura") && !body.contains('{'),
            "{body}"
        );
    }
    for (mail, line) in [(2, "2.50 paid, 5.50 left"), (3, "5.50 paid, 0.00 left")] {
        assert!(mails[mail].1.contains(line), "{}", mails[mail].1);
    }
}

/// Item 6: the texts are among those the library changes and previews; the receipt's lines
/// are of a fictional account.
#[test]
fn the_library_previews_the_texts_of_the_account_messages() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let (session, csrf) = sign_in(address, "ana", PASSWORD);
    let desk = Desk {
        address,
        session,
        csrf,
    };
    for (kind, body, shown) in [
        ("WELCOME", "Card+%7Bcard%7D", "Card "),
        (
            "PASSWORD_CHANGE",
            "Changed+at+%7Blibrary%7D",
            "Changed at Biblioteca Central",
        ),
        (
            "ACCOUNT_PAYMENT",
            "Paid+%7Bamount%7D%0A%7Blines%7D",
            " paid, ",
        ),
        (
            "ACCOUNT_WRITEOFF",
            "Off+%7Bamount%7D%0A%7Blines%7D",
            " paid, ",
        ),
    ] {
        let page = desk.post(
            "/equipe/admin/avisos/textos/previa",
            &format!("kind={kind}&subject=Notice&body={body}"),
            200,
        );
        let (_, preview) = page.split_once("id=\"notice-preview\"").unwrap();
        let (preview, _) = preview.split_once("</section>").unwrap();
        assert!(preview.contains(shown), "{kind}: {preview}");
        // A placeholder of another notice is refused, as the save refuses it.
        desk.post(
            "/equipe/admin/avisos/textos/previa",
            &format!("kind={kind}&subject=Notice&body=%7Bissue%7D"),
            422,
        );
    }
    assert_eq!(kinds(data.path()), [""; 0]);
    drop(server);
}
