// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice that an enrolment is about to end on the staff screens and on the patron's
//! account, through the running server (docs/specs/circulation/expiry-notices.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{between, header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const CHOICES: &str = "/equipe/admin/escolhas";
const CATEGORIES: &str = "/equipe/leitores/categorias";
const NOTICE_BOX: &str = "name=\"inscricao\"";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

struct Library {
    category: PatronCategoryId,
    patron: PatronId,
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

/// `ana` does everything these screens ask for; the fictitious patron Bia Souza, card
/// 00012345, has no e-mail address and an enrolment that ends on 2027-01-20.
fn library(data: &Path) -> Library {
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
                Permission::CirculationPolicy,
                Permission::NoticesPolicy,
            ]
            .into(),
        }),
    );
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
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "00012345".to_owned(),
            surname: "Souza".to_owned(),
            first_name: Some("Bia".to_owned()),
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
            enrolled: date(2026, 1, 20),
            expires: Some(date(2027, 1, 20)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron,
            password_hash: Some(hash_password(PASSWORD).unwrap()),
        }),
    );
    store.shutdown().unwrap();
    Library { category, patron }
}

/// The patron's session on the OPAC.
fn patron_session(address: SocketAddr) -> String {
    let page = request(address, "GET", "/conta/entrar", "", "");
    let cookie = between(header(&page, "set-cookie").unwrap(), "", ';').to_owned();
    let signed = request(
        address,
        "POST",
        "/conta/entrar",
        &format!("Cookie: {cookie}\r\n{FORM}"),
        &format!(
            "csrf={}&card=00012345&password={PASSWORD}",
            between(&page, "name=\"csrf\" value=\"", '"')
        ),
    );
    let session = signed
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .starts_with("set-cookie: elzevir_patron=")
                .then(|| between(line, ": ", ';').to_owned())
        })
        .unwrap();
    format!("Cookie: {session}\r\n")
}

/// Saves the choice of the notice at `days`.
fn choose(address: SocketAddr, staff: (&str, &str), days: &str) {
    let value = format!("value=number&amount={days}");
    save(address, staff, "membership_expiry_days_notice", &value);
}

/// Saves the choice `key` of the group "Enrolment", from the version the page shows.
fn save(address: SocketAddr, (session, csrf): (&str, &str), key: &str, value: &str) {
    let page = request(address, "GET", CHOICES, session, "");
    let version = between(&page, "name=\"row_version\" value=\"", '"');
    let saved = request(
        address,
        "POST",
        CHOICES,
        &format!("{session}{FORM}"),
        &format!(
            "csrf={csrf}&row_version={version}&action=save&{value}\
             &choice=circulation.enrolment.{key}"
        ),
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
}

/// Items 1, 2 and 8: the message shows on the patron's screens only while the library sends
/// the notice, and a patron asks for it on their account.
#[test]
fn a_patron_asks_for_the_notice_while_the_library_sends_it() {
    let data = tempfile::tempdir().unwrap();
    let Library { patron, .. } = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let reader = patron_session(address);
    let edit = format!("/equipe/leitores/{}/editar", patron.0);
    let shown = || {
        [
            request(address, "GET", &edit, &staff, ""),
            request(address, "GET", "/conta", &reader, ""),
        ]
        .map(|page| {
            assert!(page.starts_with("HTTP/1.0 200 "), "{page}");
            page.contains(NOTICE_BOX)
        })
    };
    assert_eq!(shown(), [false, false]);
    choose(address, (&staff, &csrf), "30");
    let page = request(address, "GET", CHOICES, &staff, "");
    assert!(
        page.contains("In force: 30, saved by the library"),
        "{page}"
    );
    assert_eq!(shown(), [true, true]);

    let account = request(address, "GET", "/conta", &reader, "");
    let saved = request(
        address,
        "POST",
        "/conta/avisos",
        &format!("{reader}{FORM}"),
        &format!(
            "csrf={}&dias=3&inscricao=1",
            between(&account, "name=\"csrf\" value=\"", '"')
        ),
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    let checked = "name=\"inscricao\" value=\"1\" checked";
    for (path, session) in [("/conta", &reader), (edit.as_str(), &staff)] {
        let page = request(address, "GET", path, session, "");
        assert!(page.contains(checked), "{path}: {page}");
    }
    // Off again: no box, and the form saved without it keeps what the patron chose.
    choose(address, (&staff, &csrf), "0");
    assert_eq!(shown(), [false, false]);
    let saved = request(
        address,
        "POST",
        "/conta/avisos",
        &format!("{reader}{FORM}"),
        &format!(
            "csrf={}&dias=3",
            between(&account, "name=\"csrf\" value=\"", '"')
        ),
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    choose(address, (&staff, &csrf), "15");
    let page = request(address, "GET", "/conta", &reader, "");
    assert!(page.contains(checked), "{page}");
    drop(server);
}

/// Items 3, 6 and 7: a category that requires the notice, and the notice printed with the
/// day the enrolment ends for a patron without an address.
#[test]
fn a_category_requires_the_notice_and_the_desk_prints_it() {
    let data = tempfile::tempdir().unwrap();
    let Library { category, .. } = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    choose(address, (&staff, &csrf), "30");
    let checked = "name=\"expiry_notice\" value=\"1\" checked";
    let categories = || request(address, "GET", CATEGORIES, &staff, "");
    let page = categories();
    assert!(
        page.contains("Always tell these patrons that their enrolment is about to end"),
        "{page}"
    );
    assert!(!page.contains(checked), "{page}");
    let saved = request(
        address,
        "POST",
        CATEGORIES,
        &format!("{staff}{FORM}"),
        &format!(
            "csrf={csrf}&id={}&name=Adulto&months=12&until=&guarantee=never&expiry_notice=1\
             &guarantees_limit=&family_limit=&action=update",
            category.0
        ),
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    assert!(categories().contains(checked));
    let history = format!("{CATEGORIES}/{}/historico", category.0);
    let history = request(address, "GET", &history, &staff, "");
    assert!(history.starts_with("HTTP/1.0 200 "), "{history}");
    assert!(history.contains("ana"), "{history}");
    let texts = request(address, "GET", "/equipe/admin/avisos", &staff, "");
    assert!(
        texts.contains("Notice that an enrolment is about to end"),
        "{texts}"
    );
    drop(server);

    // The run of a fixed day, thirty days before the end.
    let store = open(data.path());
    let run = submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::QueueExpiryNotices {
            at: "2026-12-21T08:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            phone: false,
        }),
    );
    assert!(
        matches!(
            run,
            WriteOutput::Circulation(CirculationOutput::ExpiryNoticesQueued { queued: 1 })
        ),
        "{run:?}"
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let (staff, _) = sign_in(address, "ana", PASSWORD);
    let print = request(address, "GET", "/equipe/circulacao/avisos", &staff, "");
    for said in ["Bia Souza", "Your enrolment at Biblioteca Central ends on"] {
        assert!(print.contains(said), "{said}: {print}");
    }
    assert!(print.contains("2027"), "{print}");
    drop(server);
}

/// Items 11 to 13: the record and the patron's account warn within the days chosen, the
/// record offers the renewal to who edits patrons, and an enrolment that ended is told as
/// such. The day it ends is counted from the day of the run, so that day does not matter.
#[test]
fn the_record_and_the_account_warn_that_the_enrolment_is_about_to_end() {
    let data = tempfile::tempdir().unwrap();
    let Library { patron, .. } = library(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "mesa".to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [Permission::StaffInterface, Permission::OperateDesk].into(),
        }),
    );
    store.shutdown().unwrap();
    let until = |day: &str| {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .execute("UPDATE patrons SET expires = ?1", [day])
            .unwrap();
    };
    // Within the most days the choice takes, and far from the thirty it starts with.
    let ends = (jiff::Zoned::now().date() + jiff::Span::new().days(1_000)).to_string();
    until(&ends);
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let (desk, _) = sign_in(address, "mesa", PASSWORD);
    let reader = patron_session(address);
    let record = format!("/equipe/leitores/{}", patron.0);
    let page = |path: &str, session: &str| {
        let page = request(address, "GET", path, session, "");
        assert!(page.starts_with("HTTP/1.0 200 "), "{page}");
        page
    };
    // Thirty days, Koha's default, are not near.
    let warned = &format!("The enrolment ends on {ends}.");
    let told = &format!("Your enrolment ends on {ends}. Please talk to the library to renew it.");
    assert!(!page(&record, &staff).contains(warned));
    assert!(!page("/conta", &reader).contains(told));

    save(
        address,
        (&staff, &csrf),
        "notify_borrower_departure",
        "value=number&amount=3650",
    );
    let renew = format!("formaction=\"{record}/matricula\"");
    let seen = page(&record, &staff);
    assert!(seen.contains(warned), "{seen}");
    assert!(seen.contains(&renew), "{seen}");
    // It stops nothing: the patron is still in good standing.
    assert!(seen.contains("class=\"situation-clear\""), "{seen}");
    let seen = page(&record, &desk);
    assert!(seen.contains(warned), "{seen}");
    assert!(!seen.contains(&renew), "{seen}");
    let seen = page("/conta", &reader);
    assert!(seen.contains(told), "{seen}");
    let trail = page(CHOICES, &staff);
    assert!(trail.contains("In force: 3650"), "{trail}");

    until("2020-01-31");
    let seen = page(&record, &staff);
    assert!(!seen.contains("The enrolment ends on"), "{seen}");
    assert!(seen.contains("enrolment ended on 2020-01-31"), "{seen}");
    let seen = page("/conta", &reader);
    assert!(
        seen.contains("Your enrolment ended on 2020-01-31."),
        "{seen}"
    );
    drop(server);
}
