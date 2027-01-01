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
use elzevir_app::patron_fields::{FieldChange, FieldKind, FieldOption, PatronFieldSpec};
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
        52,
        "50 shown and the category, to choose who and to give"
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
    // The History of the batches, from the page of any of them (history.md, item 13).
    let trail = "/equipe/historico/patron-batches";
    assert!(batch.contains(&format!("href=\"{trail}\"")), "{batch}");
    let trail = ana.page(trail);
    for said in ["Added", "Changed: “1”", "Cancelled: “1”"] {
        assert!(trail.contains(said), "{said}: {trail}");
    }
    assert!(
        ana.page("/equipe/leitores/1/historico")
            .contains("Batch 1 undone:")
    );
    let again = ana.post(&format!("{LIST}/1/desfazer"), "");
    assert_eq!(status(&again), 409, "{again}");
    assert!(again.contains("had already been undone"));
}

/// An end typed ten years too early says, before anything is written, how many people the
/// library would erase the next day (item 8a).
#[test]
fn an_end_in_the_past_says_who_would_be_anonymized() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    std::fs::write(
        dir.path().join("elzevir.toml"),
        "[privacy]\nanonymize_expired_days = 365\n",
    )
    .unwrap();
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding,
                 created_at, updated_at)
             VALUES (1, 'MANUAL', 'RETURNED', 500, 500, '2026-12-01T10:00:00Z',
                 '2026-12-01T10:00:00Z')",
            [],
        )
        .unwrap();
    let (_server, address) = start(dir.path());
    let ana = Desk::new(address, "ana");
    let said = "59 of them would be anonymized at the next daily run";
    let preview =
        |expires: &str| ana.post(NEW, &format!("way=filter&category=1&expires={expires}"));
    let past = preview("2016-12-31");
    assert!(past.contains("Change 60 patrons"), "{past}");
    assert!(past.contains(said), "{past}");
    let coming = preview("2099-12-31");
    assert!(!coming.contains("would be anonymized"), "{coming}");
}

/// Adds a second category and branch, two additional fields and notices of the new category
/// to the library; the classes are options 1 and 2 of field 1.
fn grow(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Leste".to_owned(),
        }),
    );
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Professor".to_owned(),
            enrolment: Enrolment::Until(date(2099, 6, 30)),
        })),
    );
    let field = |name: &str, kind, unique| {
        PatronCommand::ChangeField(Box::new(FieldChange::Create(PatronFieldSpec {
            purpose: None,
            name: name.to_owned(),
            kind,
            repeatable: false,
            unique,
            required: false,
            categories: Vec::new(),
            opac_shown: false,
            searchable: false,
            printed_on_cards: false,
        })))
    };
    let options = ["7A", "8A"].map(|label| FieldOption {
        id: None,
        label: label.to_owned(),
    });
    for command in [
        field("Turma", FieldKind::List(options.to_vec()), false),
        field("Matrícula", FieldKind::TEXT, true),
    ] {
        submit(&store, WriteCommand::Patrons(command));
    }
    store.shutdown().unwrap();
}

/// Items 22, 25 and 26: the category asks once what the patrons take from it, the preview
/// and the History name everything, and the undoing gives it back.
#[test]
fn a_category_asks_once_and_is_said_by_its_name() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    grow(dir.path());
    let (_server, address) = start(dir.path());
    let ana = Desk::new(address, "ana");
    let who = "way=cards&cards=1%0D%0A2&what=category";
    for (new, why) in [("", "The new category is missing"), ("9", "category")] {
        let refused = ana.post(NEW, &format!("{who}&new_category={new}"));
        assert_eq!(status(&refused), 422, "{refused}");
        assert!(refused.contains(why), "{refused}");
    }

    let asked = ana.post(NEW, &format!("{who}&new_category=2"));
    assert_eq!(status(&asked), 200, "{asked}");
    assert!(asked.contains("End the enrolment on 2099-06-30"), "{asked}");
    assert!(asked.contains("Use the notices of the category in place of each"));
    assert!(
        !asked.contains("name=\"seen\""),
        "no preview before the answer"
    );

    let answered = format!("{who}&new_category=2&moved_to=2&take_expiry=1");
    let preview = ana.post(NEW, &answered);
    assert!(preview.contains("Change 2 patrons"), "{preview}");
    assert!(preview.contains("Aluno, enrolled until 2098-12-31"));
    assert!(preview.contains("Professor, enrolled until 2099-06-30"));
    let again = between(&preview, "name=\"take_expiry\" value=\"1\"", '>');
    assert_eq!(again, "", "the button sends the answer again");
    assert!(
        preview.contains("name=\"take_expiry\" value=\"1\" checked"),
        "and the question stays, to answer otherwise"
    );

    let done = ana.post(NEW, &format!("{answered}&seen=2"));
    assert_eq!(status(&done), 303, "{done}");
    let batch = ana.page(&format!("{LIST}/1"));
    assert!(
        batch.contains("Category: Professor, with the enrolment until 2099-06-30"),
        "{batch}"
    );
    let history = ana.page("/equipe/leitores/1/historico");
    assert!(history.contains("Changed in batch 1:"), "{history}");
    for said in ["Aluno", "Professor", "2098-12-31", "2099-06-30"] {
        assert!(history.contains(said), "{said}: {history}");
    }
    assert_eq!(status(&ana.post(&format!("{LIST}/1/desfazer"), "")), 303);
    let preview = ana.post(NEW, &answered);
    assert!(preview.contains("Aluno, enrolled until 2098-12-31"));
}

/// Items 21, 23 and 24: only the option marked counts, a field with a value of each patron
/// is not offered, and leaving a field empty is said on purpose.
#[test]
fn a_branch_and_a_field_change_by_their_names() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    grow(dir.path());
    let (_server, address) = start(dir.path());
    let ana = Desk::new(address, "ana");
    let form = ana.page(NEW);
    assert!(form.contains("value=\"field-1\""), "{form}");
    assert!(!form.contains("value=\"field-2\""), "{form}");

    let who = "way=cards&cards=1%0D%0A2&expires=2099-12-31&new_category=2";
    let branch = format!("{who}&what=branch&new_branch=2");
    let preview = ana.post(NEW, &branch);
    assert!(preview.contains("Biblioteca Central") && preview.contains("Biblioteca Leste"));
    assert_eq!(status(&ana.post(NEW, &format!("{branch}&seen=2"))), 303);
    assert!(ana.page(LIST).contains("Home branch: Biblioteca Leste"));

    let field = format!("{who}&what=field-1");
    for wrong in ["", "&value-1=2&clear-1=1"] {
        let refused = ana.post(NEW, &format!("{field}{wrong}"));
        assert_eq!(status(&refused), 422, "{refused}");
        assert!(refused.contains("Give Turma a value"), "{refused}");
    }
    for (value, said) in [
        ("&value-1=2", "Turma: 8A"),
        ("&clear-1=1", "Turma: (blank)"),
    ] {
        let done = ana.post(NEW, &format!("{field}{value}&seen=2"));
        assert_eq!(status(&done), 303, "{done}");
        assert!(ana.page(LIST).contains(said), "{said}");
        let history = ana.page("/equipe/leitores/1/historico");
        assert!(history.contains(said), "{history}");
    }
    for unknown in ["field-2", "field-9", "field-x", "other"] {
        let refused = ana.post(NEW, &format!("{who}&what={unknown}&value-2=x"));
        assert_eq!(status(&refused), 422, "{unknown}: {refused}");
    }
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
