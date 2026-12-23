// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing many patrons at once through the running server: preview, change, History and
//! undoing (docs/specs/circulation/patron-batches.md; evolution roadmap item W2-23).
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
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{between, header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const LIST: &str = "/equipe/leitores/lotes";
const NEW: &str = "/equipe/leitores/lotes/novo";

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// `ana` edits patrons and works at the desk, `caio` only works at the desk; sixty
/// fictitious pupils, cards 1 to 60, enrolled until the end of 2098.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        (
            "ana",
            vec![Permission::OperateDesk, Permission::EditPatrons],
        ),
        ("caio", vec![Permission::OperateDesk]),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: permissions
                    .into_iter()
                    .chain([Permission::StaffInterface])
                    .collect(),
            }),
        );
    }
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Aluno".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    for card in 1..=60 {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                preferred_name: None,
                second_email: None,
                external_id: None,
                cardnumber: card.to_string(),
                surname: format!("Aluno{card:02}"),
                first_name: Some("Bia".to_owned()),
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch,
                category,
                enrolled: date(2026, 1, 20),
                expires: Some(date(2098, 12, 31)),
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        );
    }
    store.shutdown().unwrap();
}

fn status(response: &str) -> u16 {
    between(response, "HTTP/1.0 ", ' ').parse().unwrap()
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

    fn post(&self, path: &str, fields: &str) -> String {
        let (cookies, csrf) = &self.session;
        request(
            self.address,
            "POST",
            path,
            &format!("{cookies}{FORM}"),
            &format!("csrf={csrf}&{fields}"),
        )
    }
}

/// The journey of the card: a filter, the preview with its number, the change, the batch's
/// page, the History of a patron and the undoing.
#[test]
fn a_class_is_extended_and_given_back() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    let (_server, address) = start(dir.path());
    let ana = Desk::new(address, "ana");
    let empty = ana.page(LIST);
    assert_eq!(status(&empty), 200, "{empty}");
    assert!(empty.contains(NEW), "the list leads to a new change");

    let filter = "way=filter&category=1&expires=2099-12-31";
    let preview = ana.post(NEW, filter);
    assert_eq!(status(&preview), 200, "{preview}");
    assert!(preview.contains("Change 60 patrons"), "{preview}");
    assert!(preview.contains("name=\"seen\" value=\"60\""));
    assert_eq!(
        preview.matches("Aluno").count(),
        51,
        "50 shown and the category"
    );
    assert!(
        ana.page(LIST).contains("No change of many patrons yet"),
        "a preview writes nothing"
    );

    let done = ana.post(NEW, &format!("{filter}&seen=60"));
    assert_eq!(status(&done), 303, "{done}");
    assert_eq!(
        header(&done, "location"),
        Some("/equipe/leitores/lotes/1?feito=1")
    );
    let batch = ana.page(&format!("{LIST}/1"));
    assert!(batch.contains("60 of 60 patrons changed"), "{batch}");
    assert!(batch.contains("2098-12-31") && batch.contains("2099-12-31"));
    assert!(batch.contains("?pagina=2") && batch.contains("Undo for 60 patrons"));
    assert!(ana.page(LIST).contains("60 of 60 patrons changed"));

    // The same button pressed twice changes nothing: nobody is left to change.
    let twice = ana.post(NEW, &format!("{filter}&seen=60"));
    assert_eq!(status(&twice), 409, "{twice}");
    assert!(!ana.page(LIST).contains(&format!("{LIST}/2\"")));

    let history = ana.page("/equipe/leitores/1/historico");
    assert!(history.contains("Changed in batch 1:"), "{history}");
    assert!(history.contains("2098-12-31") && history.contains("2099-12-31"));

    let undone = ana.post(&format!("{LIST}/1/desfazer"), "");
    assert_eq!(status(&undone), 303, "{undone}");
    let batch = ana.page(&format!("{LIST}/1"));
    assert!(batch.contains("Undone on"), "{batch}");
    assert!(!batch.contains("Undo for"));
    assert!(
        ana.page("/equipe/leitores/1/historico")
            .contains("Batch 1 undone:")
    );
    let again = ana.post(&format!("{LIST}/1/desfazer"), "");
    assert_eq!(status(&again), 409, "{again}");
    assert!(again.contains("had already been undone"));
}

/// A list says who was not found; the preview that moved comes back; and what is out of
/// measure or without permission is refused with its reason.
#[test]
fn a_list_says_who_is_nobody_and_refusals_explain_themselves() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    let (_server, address) = start(dir.path());
    let ana = Desk::new(address, "ana");
    let list = "way=cards&cards=3%0D%0A4%0D%0AX9%0D%0A3&expires=2099-12-31";
    let preview = ana.post(NEW, list);
    assert!(preview.contains("Change 2 patrons"), "{preview}");
    assert!(preview.contains("<code>X9</code>"));
    let moved = ana.post(NEW, &format!("{list}&seen=3"));
    assert_eq!(status(&moved), 409, "{moved}");
    assert!(moved.contains("The preview said 3 patrons, and now 2 would change"));
    for (fields, why) in [
        (
            "way=cards&cards=&expires=2099-12-31",
            "No patron was chosen",
        ),
        ("way=filter&expires=2099-12-31", "No patron was chosen"),
        (
            "way=cards&cards=3&expires=",
            "The new end of the enrolment is missing",
        ),
        (
            "way=cards&cards=3&expires=amanha",
            "A date could not be read",
        ),
    ] {
        let refused = ana.post(NEW, fields);
        assert_eq!(status(&refused), 422, "{fields}: {refused}");
        assert!(refused.contains(why), "{fields}: {refused}");
    }
    assert_eq!(status(&ana.page(&format!("{LIST}/9"))), 404);
    assert_eq!(status(&ana.post(&format!("{LIST}/9/desfazer"), "")), 404);
    let caio = Desk::new(address, "caio");
    for path in [LIST, NEW] {
        assert_eq!(status(&caio.page(path)), 403, "{path}");
    }
    assert_eq!(status(&caio.post(NEW, list)), 403);
    let forged = request(
        address,
        "POST",
        NEW,
        &format!("{}{FORM}", ana.session.0),
        &format!("csrf=wrong&{list}&seen=2"),
    );
    assert_eq!(status(&forged), 403);
}
