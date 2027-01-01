// SPDX-License-Identifier: GPL-3.0-or-later
//! The ages of a patron category through the running server: their page, the patron's form
//! and the record (docs/specs/circulation/category-ages.md, items 1 to 18).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::category_ages::{AgeRange, CategoryAges};
use elzevir_domain::patron::{Enrolment, PatronCategoryId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan as _;
use jiff::civil::date;
use running_server::{between, header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const AGES: &str = "/equipe/leitores/categorias/1/idades";

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// `ana` works at the desk and edits patrons, `caio` only works at the desk. The categories
/// "Aluno" and "Juvenil", and Bia, a fictitious patron of the first who is 14 years old.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [("ana", Some(Permission::EditPatrons)), ("caio", None)] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: [Permission::OperateDesk, Permission::StaffInterface]
                    .into_iter()
                    .chain(permission)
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
    assert_eq!(category.0, 1);
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Juvenil".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    );
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            preferred_name: None,
            second_email: None,
            external_id: None,
            cardnumber: "00012345".to_owned(),
            surname: "Lima".to_owned(),
            first_name: Some("Bia".to_owned()),
            cpf: None,
            date_of_birth: Some(jiff::Zoned::now().date() - 14.years()),
            email: Some("bia@example.org".to_owned()),
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 20),
            expires: Some(date(2099, 1, 1)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    assert_eq!(patron.0, 1);
    store.shutdown().unwrap();
}

fn status(response: &str) -> u16 {
    response
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap()
}

fn csrf(page: &str) -> &str {
    between(page, "name=\"csrf\" value=\"", '"')
}

/// Posts `fields` to `path` with the token of the session.
fn post(address: SocketAddr, (path, session): (&str, &str), token: &str, fields: &str) -> String {
    request(
        address,
        "POST",
        path,
        &format!("{session}{FORM}"),
        &format!("csrf={token}{fields}"),
    )
}

/// Items 1 to 3: who may open the page, what it keeps, and what it refuses.
#[test]
fn the_staff_give_a_category_its_ages() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let (ana, _) = sign_in(address, "ana", PASSWORD);
    let (caio, _) = sign_in(address, "caio", PASSWORD);
    assert_eq!(status(&request(address, "GET", AGES, &caio, "")), 403);
    let missing = "/equipe/leitores/categorias/99/idades";
    assert_eq!(status(&request(address, "GET", missing, &ana, "")), 404);
    let list = request(address, "GET", "/equipe/leitores/categorias", &ana, "");
    assert!(list.contains(&format!("href=\"{AGES}\"")), "{list}");
    let page = request(address, "GET", AGES, &ana, "");
    assert!(page.contains("Ages: Aluno"), "{page}");
    let token = csrf(&page).to_owned();

    // What was typed stays beside the reason.
    for (fields, reason) in [
        ("&de=151&ate=7", "from 0 to 150"),
        ("&de=dez&ate=7", "from 0 to 150"),
        ("&de=13&ate=7", "above the second"),
        ("&depois=2", "fill in the greatest age"),
        ("&ate=7&depois=1", "cannot come next"),
    ] {
        let refused = post(address, (AGES, &ana), &token, fields);
        assert_eq!(status(&refused), 422, "{refused}");
        assert!(refused.contains(reason), "{reason}: {refused}");
    }
    let refused = post(address, (AGES, &ana), &token, "&de=13&ate=7&depois=2");
    for typed in [
        "name=\"de\" value=\"13\"",
        "name=\"ate\" value=\"7\"",
        "value=\"2\" selected",
    ] {
        assert!(refused.contains(typed), "{typed}: {refused}");
    }
    assert_eq!(status(&post(address, (AGES, &ana), "x", "&ate=12")), 403);
    assert_eq!(
        status(&post(address, (AGES, &caio), &token, "&ate=12")),
        403
    );

    let saved = post(address, (AGES, &ana), &token, "&de=&ate=12&depois=2");
    assert_eq!(status(&saved), 303, "{saved}");
    let page = request(
        address,
        "GET",
        header(&saved, "location").unwrap(),
        &ana,
        "",
    );
    for kept in [
        "role=\"status\"",
        "name=\"ate\" value=\"12\"",
        "value=\"2\" selected",
    ] {
        assert!(page.contains(kept), "{kept}: {page}");
    }
    let trail = "/equipe/leitores/categorias/1/historico";
    let history = request(address, "GET", trail, &ana, "");
    assert!(
        history.contains("Ages of the category changed"),
        "{history}"
    );
}

/// Items 5, 6 and 9: the form says the ages and refuses who does not fit; the record warns.
#[test]
fn the_form_and_the_record_say_the_ages() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let (ana, _) = sign_in(address, "ana", PASSWORD);
    let (caio, _) = sign_in(address, "caio", PASSWORD);
    let record = request(address, "GET", "/equipe/leitores/1", &ana, "");
    assert!(!record.contains("years old: the category"), "{record}");
    let token = csrf(&request(address, "GET", AGES, &ana, "")).to_owned();
    let saved = post(address, (AGES, &ana), &token, "&ate=12&depois=2");
    assert_eq!(status(&saved), 303, "{saved}");

    let warning = "14 years old: the category Aluno is for people up to 12 years old.";
    let record = request(address, "GET", "/equipe/leitores/1", &ana, "");
    assert!(record.contains(warning), "{record}");
    assert!(
        record.contains("href=\"/equipe/leitores/1/editar\">Change the category"),
        "{record}"
    );
    // Who only works at the desk reads it, with nowhere to go.
    let record = request(address, "GET", "/equipe/leitores/1", &caio, "");
    assert!(record.contains(warning), "{record}");
    assert!(!record.contains("Change the category"), "{record}");

    let new = request(address, "GET", "/equipe/leitores/novo", &ana, "");
    assert!(new.contains("Aluno (up to 12 years old)"), "{new}");
    let born = jiff::Zoned::now().date() - 13.years();
    let typed = format!("&cardnumber=2&surname=Souza&branch=1&date_of_birth={born}");
    let refused = post(
        address,
        ("/equipe/leitores/novo", &ana),
        &token,
        &format!("{typed}&category=1"),
    );
    assert_eq!(status(&refused), 422, "{refused}");
    assert!(
        refused.contains("The age of this person is not one of the category"),
        "{refused}"
    );
    assert!(refused.contains("value=\"Souza\""), "{refused}");
    let done = post(
        address,
        ("/equipe/leitores/novo", &ana),
        &token,
        &format!("{typed}&category=2"),
    );
    assert_eq!(status(&done), 303, "{done}");
}

/// Items 10 to 13: the counts open the page, the page the change of all of them with the
/// next category filled in, and the change leaves nobody to count.
#[test]
fn who_grew_is_counted_and_changed_at_once() {
    const PAGE: &str = "/equipe/leitores/idades";
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let (ana, _) = sign_in(address, "ana", PASSWORD);
    let (caio, _) = sign_in(address, "caio", PASSWORD);
    let get = |path: &str| request(address, "GET", path, &ana, "");
    assert_eq!(status(&request(address, "GET", PAGE, &caio, "")), 403);
    let empty = get(PAGE);
    assert_eq!(status(&empty), 200, "{empty}");
    assert!(empty.contains("No category says its ages yet."), "{empty}");
    let token = csrf(&get(AGES)).to_owned();

    // Without a next category the page tells, and the hub has no work to tell of.
    let saved = post(address, (AGES, &ana), &token, "&ate=12");
    assert_eq!(status(&saved), 303, "{saved}");
    let page = get(PAGE);
    assert!(page.contains("Patrons of Biblioteca Central "), "{page}");
    assert!(page.contains("ages=over\">Change them"), "{page}");
    assert!(!get("/equipe").contains("over the ages of their category"));

    let saved = post(address, (AGES, &ana), &token, "&ate=12&depois=2");
    assert_eq!(status(&saved), 303, "{saved}");
    let count = format!("href=\"{PAGE}\">1 patron over the ages of their category</a>");
    for home in ["/equipe", "/equipe/modulo/leitores"] {
        let home = get(home);
        assert!(home.contains(&count), "{home}");
    }
    assert!(!request(address, "GET", "/equipe", &caio, "").contains(PAGE));
    let page = get(PAGE);
    assert!(page.contains("Change to Juvenil"), "{page}");
    let link = between(&page, "<a href=\"/equipe/leitores/lotes/novo?", '"').replace("&#38;", "&");
    assert_eq!(
        link,
        "way=filter&branch=1&category=1&ages=over&what=category&new_category=2"
    );
    let form = get(&format!("/equipe/leitores/lotes/novo?{link}"));
    for filled in [
        "value=\"over\" selected",
        "name=\"what\" value=\"category\" checked",
        "<option value=\"2\" selected>Juvenil",
    ] {
        assert!(form.contains(filled), "{filled}: {form}");
    }
    assert!(!form.contains("name=\"seen\""), "no preview yet: {form}");

    let new = "/equipe/leitores/lotes/novo";
    let wrong = link.replace("ages=over", "ages=beside");
    let refused = post(
        address,
        (new, &ana),
        &token,
        &format!("&{wrong}&moved_to=2"),
    );
    assert_eq!(status(&refused), 422, "{refused}");
    // The category next is for older people than Bia: the preview says so.
    let next = "/equipe/leitores/categorias/2/idades";
    let saved = post(address, (next, &ana), &token, "&de=15");
    assert_eq!(status(&saved), 303, "{saved}");
    let link = format!("&{link}&moved_to=2");
    let preview = post(address, (new, &ana), &token, &link);
    assert!(
        preview.contains("1 of them would be outside the ages of Juvenil"),
        "{preview}"
    );
    let done = post(address, (new, &ana), &token, &format!("{link}&seen=1"));
    assert_eq!(status(&done), 303, "{done}");
    assert!(!get("/equipe").contains("over the ages of their category"));
}

/// Items 16 and 17: the choice says how many would change, and once it is on the server
/// changes them when it starts, in a batch without a staff member that may be undone.
#[test]
fn the_library_may_let_elzevir_change_them() {
    const PAGE: &str = "/equipe/leitores/idades";
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let database = data.path().join("elzevir.db");
    let store = || ElzevirStore::open(&database, &StoreConfig::default(), ElzevirHandler).unwrap();
    let before = store();
    submit(
        &before,
        WriteCommand::Staff(StaffCommand::Create {
            login: "rui".to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [Permission::CirculationPolicy, Permission::StaffInterface]
                .into_iter()
                .collect(),
        }),
    );
    submit(
        &before,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::SetAges {
            category: PatronCategoryId(1),
            ages: CategoryAges {
                range: AgeRange {
                    from: None,
                    to: Some(12),
                },
                next: Some(PatronCategoryId(2)),
            },
            read: None,
        })),
    );
    before.shutdown().unwrap();
    {
        let (_server, address) = start(data.path());
        let (rui, _) = sign_in(address, "rui", PASSWORD);
        let choices = "/equipe/admin/escolhas";
        let page = request(address, "GET", choices, &rui, "");
        let version = between(&page, "name=\"row_version\" value=\"", '"');
        let preview = post(
            address,
            (choices, &rui),
            csrf(&page),
            &format!(
                "&row_version={version}&action=preview&value=yes\
                 &choice=circulation.enrolment.category_change_by_age"
            ),
        );
        let text = "1 patron goes to the next category in the next hour";
        assert!(preview.contains(text), "{preview}");
        let (ana, _) = sign_in(address, "ana", PASSWORD);
        let page = request(address, "GET", PAGE, &ana, "");
        assert!(page.contains("Change to Juvenil"), "{page}");
        assert!(!page.contains("change them by itself"), "{page}");
    }
    let chosen = store();
    submit(
        &chosen,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![(
                Choice(ChoiceKey::CategoryChangeByAge),
                ChoiceValue::Boolean(true),
            )],
        }),
    );
    chosen.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let (ana, _) = sign_in(address, "ana", PASSWORD);
    let get = |path: &str| request(address, "GET", path, &ana, "");
    let batch = "/equipe/leitores/lotes/1";
    let done = (0..200).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        status(&get(batch)) == 200 && !get("/equipe").contains("over the ages of")
    });
    assert!(done, "the run of the start changed nobody");
    let page = get(batch);
    assert!(page.contains("Lima, Bia"), "{page}");
    assert!(page.contains("/lotes/1/desfazer"), "{page}");
    assert!(get("/equipe/leitores/1").contains("Juvenil"));
    let history = get("/equipe/leitores/1/historico");
    assert!(history.contains("Changed in batch 1:"), "{history}");
    assert!(history.contains("Juvenil"), "{history}");
    let page = get(PAGE);
    assert!(page.contains("change them by itself"), "{page}");
}
