// SPDX-License-Identifier: GPL-3.0-or-later
//! The reminder of a hold waiting for pickup on the staff screens and on the patron's
//! account, through the running server (docs/specs/circulation/hold-reminder.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod event_notices_page;
mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, ItemData, ItemNotes, ItemStatus, NewInstance, NewItem,
    NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::due_notice::{DueNotice, DueNotices};
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{between, header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const CHOICES: &str = "/equipe/admin/escolhas";
const CENTER: &str = "/equipe/circulacao/central-de-avisos";
const REMINDER_BOX: &str = "name=\"lembrete\"";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

struct Library {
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
/// 00012345, has no e-mail address and a hold of "Dom Casmurro" waiting until 2099-12-23,
/// far enough for the server's own runs, by the real clock, never to find it past.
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
            preferred_name: None,
            second_email: None,
            external_id: None,
            cardnumber: "00012345".to_owned(),
            surname: "Souza".to_owned(),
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
    let instance = record(&store);
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, found, waiting_since, expires_on)
             SELECT ?1, instance_id, id, ?2, 0, '2026-12-10', '2026-12-10T10:00:00Z', 'W',
                    '2099-12-17', '2099-12-23'
             FROM items WHERE instance_id = ?3",
            [patron.0, branch.0, instance],
        )
        .unwrap();
    Library { patron }
}

/// A fictitious record with one Item.
fn record(store: &ElzevirStore) -> i64 {
    for (table, code) in [(CodeTable::Branch, "B1"), (CodeTable::ItemType, "P1")] {
        submit(
            store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: code.to_owned(),
            }])),
        );
    }
    let title = "Dom Casmurro".to_owned();
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: title.clone(),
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
                title,
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: ItemData {
                issue_statement: None,
                enumeration: None,
                chronology: None,
                barcode: Some("90001".to_owned()),
                inventory_number: None,
                home_branch: "B1".to_owned(),
                holding_branch: "B1".to_owned(),
                item_type: "P1".to_owned(),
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
        }))),
    );
    instance.0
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

/// Saves the choice at `days`, from the version the page shows.
fn choose(address: SocketAddr, (session, csrf): (&str, &str), days: &str) {
    let page = request(address, "GET", CHOICES, session, "");
    let version = between(&page, "name=\"row_version\" value=\"", '"');
    let saved = request(
        address,
        "POST",
        CHOICES,
        &format!("{session}{FORM}"),
        &format!(
            "csrf={csrf}&row_version={version}&action=save&value=number&amount={days}\
             &choice=circulation.hold_notices.hold_reminder_days"
        ),
    );
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
}

/// Items 1, 2 and 12: the choice says where Koha keeps it, the message shows on the
/// patron's screens only while the library sends the reminder, and the notice center says
/// that a library with zero days keeps the run off.
#[test]
fn a_patron_asks_for_the_reminder_while_the_library_sends_it() {
    let data = tempfile::tempdir().unwrap();
    let Library { patron } = library(data.path());
    let (server, address) = start(data.path());
    let (staff, csrf) = sign_in(address, "ana", PASSWORD);
    let reader = patron_session(address);
    let edit = format!("/equipe/leitores/{}/editar", patron.0);
    let get = |path: &str, session: &str| {
        let page = request(address, "GET", path, session, "");
        assert!(page.starts_with("HTTP/1.0 200 "), "{path}: {page}");
        page
    };
    let shown = || {
        [(edit.as_str(), &staff), ("/conta", &reader)]
            .map(|(path, session)| get(path, session).contains(REMINDER_BOX))
    };
    let run_is_off = || {
        let page = get(CENTER, &staff);
        let (_, after) = page.split_once("Reminders of holds still waiting").unwrap();
        let (row, _) = after.split_once("</li>").unwrap_or((after, ""));
        row.contains("Off in this library: the number of days is zero")
    };
    assert_eq!(shown(), [false, false]);
    assert!(run_is_off());
    let page = get(CHOICES, &staff);
    assert!(
        page.contains(
            "In Koha, an option of the script misc/cronjobs/holds/holds_reminder.pl, \
             not a preference."
        ),
        "{page}"
    );
    choose(address, (&staff, &csrf), "2");
    assert!(get(CHOICES, &staff).contains("In force: 2, saved by the library"));
    assert_eq!(shown(), [true, true]);
    assert!(!run_is_off());

    let account = get("/conta", &reader);
    let ask = |fields: &str| {
        let saved = request(
            address,
            "POST",
            "/conta/avisos",
            &format!("{reader}{FORM}"),
            &format!(
                "csrf={}&dias=3{fields}",
                between(&account, "name=\"csrf\" value=\"", '"')
            ),
        );
        assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
    };
    ask("&lembrete=1");
    let checked = "name=\"lembrete\" value=\"1\" checked";
    for (path, session) in [("/conta", &reader), (edit.as_str(), &staff)] {
        assert!(get(path, session).contains(checked), "{path}");
    }
    // Off again: no box, and the form saved without it keeps what the patron chose.
    choose(address, (&staff, &csrf), "0");
    assert_eq!(shown(), [false, false]);
    ask("");
    choose(address, (&staff, &csrf), "3");
    assert!(get("/conta", &reader).contains(checked));
    ask("");
    assert!(!get("/conta", &reader).contains(checked));
    drop(server);
}

/// Items 5 to 8: the reminder is printed with the hold and its last day for a patron
/// without an address, and leaves the page once the hold no longer waits.
#[test]
fn the_desk_prints_the_reminder_only_while_the_hold_waits() {
    let data = tempfile::tempdir().unwrap();
    let Library { patron } = library(data.path());
    let store = open(data.path());
    let notices = DueNotices {
        hold_reminder: Some(DueNotice::email(false)),
        ..DueNotices::default()
    };
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetDueNotices {
            patron,
            notices,
            read: None,
        }),
    );
    let sql = |statement: &str| {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .execute_batch(statement)
            .unwrap();
    };
    sql("UPDATE circulation_settings SET hold_reminder_days = 2");
    // The run of a fixed day, two days before the last.
    let run = submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::QueueHoldReminders {
            at: "2099-12-21T08:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        }),
    );
    assert!(
        matches!(
            run,
            WriteOutput::Circulation(CirculationOutput::HoldRemindersQueued {
                queued: 1,
                dropped: 0,
                ..
            })
        ),
        "{run:?}"
    );
    store.shutdown().unwrap();
    // The server's own run, today, must not take the reminder for a past one.
    sql("UPDATE circulation_settings SET hold_reminder_days = 0");
    let (server, address) = start(data.path());
    let (staff, _) = sign_in(address, "ana", PASSWORD);
    let get = |path| request(address, "GET", path, &staff, "");
    let texts = get("/equipe/admin/avisos");
    assert!(
        texts.contains("Reminder of a hold still waiting"),
        "{texts}"
    );
    let print = get("/equipe/circulacao/avisos");
    for said in [
        "Bia Souza",
        "Your hold still waits at Biblioteca Central until",
        "Dom Casmurro",
        "90001",
    ] {
        assert!(print.contains(said), "{said}: {print}");
    }
    sql("DELETE FROM holds");
    let print = get("/equipe/circulacao/avisos");
    assert!(!print.contains("Dom Casmurro"), "{print}");
    drop(server);
}
