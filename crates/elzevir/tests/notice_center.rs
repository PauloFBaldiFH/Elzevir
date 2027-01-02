// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice center and the "Notices sent" section of the patron record, through the
//! running server (docs/specs/circulation/notices.md, items 41 to 50; evolution roadmap
//! item W2-25).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::notices::{NoticeFailure, NoticeId, NoticeOutcome};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const PAGE: &str = "/equipe/circulacao/central-de-avisos";

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn patron(store: &ElzevirStore, card: &str, name: &str, email: Option<&str>) -> PatronId {
    let named = |found: rusqlite::Result<i64>| found.unwrap();
    let (branch, category) = store
        .readers()
        .read(|c| {
            Ok::<_, rusqlite::Error>((
                named(c.query_row("SELECT id FROM branches", [], |row| row.get(0))),
                named(c.query_row("SELECT id FROM patron_categories", [], |row| row.get(0))),
            ))
        })
        .unwrap();
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: card.to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some(name.to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: email.map(str::to_owned),
            phone: None,
            mobile_number: None,
            address: None,
            branch: elzevir_domain::catalog::BranchId(branch),
            category: elzevir_domain::patron::PatronCategoryId(category),
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    patron
}

/// The loans the overdue notices 1 and 62 are about, not returned: what they tell is true.
fn lend_behind(connection: &rusqlite::Connection) {
    connection
        .execute_batch(
            "INSERT INTO works (id, title) VALUES (1, 'Obra fictícia');
             INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Obra fictícia');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');",
        )
        .unwrap();
    for (item, notice) in [(1, 1), (2, 62)] {
        let due = "2026-11-30T23:59:00-03:00[America/Sao_Paulo]";
        for sql in [
            "INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
             SELECT ?1, 1, 'FICT-' || ?1, id, id, 1 FROM branches WHERE ?2 > 0 AND ?3 <> ''",
            "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             SELECT ?1, patron_id, branch_id, '2026-11-16T10:00:00-03:00[America/Sao_Paulo]',
                    ?3, 0 FROM notices WHERE id = ?2",
            "INSERT INTO notice_items (notice_id, item_id, due) VALUES (?2, ?1, ?3)",
        ] {
            connection
                .execute(sql, rusqlite::params![item, notice, due])
                .unwrap();
        }
    }
}

/// Ana, whose notice the mail server refused, Bia, whose notices on paper wait, and
/// Caio, whose e-mail notice waits, all fictitious; one account at the desk and one that
/// only catalogues.
fn library(data: &Path) -> [PatronId; 3] {
    std::fs::write(data.join("elzevir.toml"), "").unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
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
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    );
    let ana = patron(&store, "00012345", "Ana", Some("ana@exmaple.org"));
    let bia = patron(&store, "00012346", "Bia", None);
    let caio = patron(&store, "00012347", "Caio", Some("caio@example.org"));
    for (login, permissions) in [
        (
            "balcao",
            [Permission::StaffInterface, Permission::OperateDesk],
        ),
        (
            "acervo",
            [Permission::StaffInterface, Permission::Cataloguing],
        ),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: permissions.into_iter().collect(),
            }),
        );
    }
    // What the daily run queues, written as it writes it.
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let queue = |id: i64, patron: PatronId, transport: &str, to: Option<&str>| {
        connection
            .execute(
                "INSERT INTO notices (id, patron_id, kind, level, branch_id, transport,
                                      to_address, day, created_at)
                 SELECT ?1, ?2, 'OVERDUE', 1, id, ?3, ?4, '2026-12-01',
                        '2026-12-01T08:00:00-03:00[America/Sao_Paulo]' FROM branches",
                rusqlite::params![id, patron.0, transport, to],
            )
            .unwrap();
    };
    queue(1, ana, "email", Some("ana@exmaple.org"));
    // Every other notice of Bia's is of another day: 60 of them, more than a page.
    for id in 2..=61 {
        connection
            .execute(
                "INSERT INTO notices (id, patron_id, kind, branch_id, transport, day, created_at)
                 SELECT ?1, ?2, 'DUE', id, 'print', '2026-12-02',
                        '2026-12-02T08:00:00-03:00[America/Sao_Paulo]' FROM branches",
                rusqlite::params![id, bia.0],
            )
            .unwrap();
    }
    queue(62, caio, "email", Some("caio@example.org"));
    lend_behind(&connection);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::MarkNotice {
            notice: NoticeId(1),
            outcome: NoticeOutcome::NotDelivered(NoticeFailure::Refused { code: Some(550) }),
            at: "2026-12-03T08:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        }),
    );
    store.shutdown().unwrap();
    [ana, bia, caio]
}

fn status(response: &str) -> &str {
    response.split(' ').nth(1).unwrap()
}

/// How many entries of `kind` the log has for `patron`.
fn logged(data: &Path, kind: &str, patron: PatronId) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit_log l JOIN audit_entities e ON e.audit_seq = l.seq
             WHERE l.kind = ?1 AND e.entity_kind = 5 AND e.entity_id = ?2",
            rusqlite::params![kind, patron.0],
            |row| row.get(0),
        )
        .unwrap()
}

/// notices.md, items 21b and 45a: one that waits for a mailbox says so, and those that failed
/// for the library's own fault go again with one press.
#[test]
fn what_failed_for_the_librarys_fault_is_sent_again_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let [_, _, caio] = library(dir.path());
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    // The last one is about a loan the patron asked to forget: it cannot go again.
    for (id, kind) in [
        (101, "WELCOME"),
        (102, "WELCOME"),
        (103, "WELCOME"),
        (104, "CHECKIN"),
    ] {
        connection
            .execute(
                "INSERT INTO notices (id, patron_id, kind, branch_id, transport, to_address, day,
                                      created_at)
                 SELECT ?1, ?2, ?3, id, 'email', 'caio@example.org', '2026-12-' || (?1 - 90),
                        '2026-12-01T08:00:00-03:00[America/Sao_Paulo]' FROM branches",
                rusqlite::params![id, caio.0, kind],
            )
            .unwrap();
    }
    drop(connection);
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let refused = NoticeOutcome::NotDelivered(NoticeFailure::NotAccepted { code: 554 });
    for (id, outcome) in [
        (101, refused),
        (102, refused),
        (104, refused),
        (103, NoticeOutcome::Postponed { code: Some(450) }),
    ] {
        submit(
            &store,
            WriteCommand::Circulation(CirculationCommand::MarkNotice {
                notice: NoticeId(id),
                outcome,
                at: jiff::Zoned::now(),
            }),
        );
    }
    store.shutdown().unwrap();
    let (_server, address) = start(dir.path());
    let (desk, csrf) = sign_in(address, "balcao", PASSWORD);
    let get = |path: &str| request(address, "GET", path, &desk, "");

    let waiting = get(&format!("{PAGE}?estado=a-enviar"));
    assert!(
        waiting.contains("Waits: refused for now since"),
        "{waiting}"
    );
    assert!(!waiting.contains("name=\"todos\""), "{waiting}");
    let failed = get(&format!("{PAGE}?estado=falharam"));
    assert!(
        failed.contains("Send again the 2 that may go now"),
        "{failed}"
    );

    let post = |token: &str| {
        request(
            address,
            "POST",
            PAGE,
            &format!("{desk}{FORM}"),
            &format!("csrf={token}&todos=1&estado=falharam&pagina=1"),
        )
    };
    assert_eq!(status(&post("forged")), "403");
    let resent = post(&csrf);
    assert_eq!(status(&resent), "200", "{resent}");
    assert!(
        resent.contains("2 notices wait to go out again."),
        "{resent}"
    );
    // The one with a wrong address stays, and the button is gone.
    assert!(resent.contains("ana@exmaple.org"), "{resent}");
    assert!(!resent.contains("name=\"todos\""), "{resent}");
}

#[test]
fn a_failed_notice_shows_its_reason_and_is_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let [ana, bia, _] = library(dir.path());
    let (_server, address) = start(dir.path());
    let (desk, csrf) = sign_in(address, "balcao", PASSWORD);
    let get = |path: &str| request(address, "GET", path, &desk, "");

    // Reached from the hub of Circulation, and never kept by the browser.
    let hub = get("/equipe/modulo/circulacao");
    assert!(hub.contains(&format!("href=\"{PAGE}\"")), "{hub}");
    let failed = get(&format!("{PAGE}?estado=falharam"));
    assert_eq!(status(&failed), "200", "{failed}");
    assert_eq!(header(&failed, "cache-control"), Some("no-store"));
    assert!(failed.contains("ana@exmaple.org"), "{failed}");
    assert!(failed.contains("550"), "the reason says the server's code");
    assert!(failed.contains("name=\"aviso\" value=\"1\""), "{failed}");
    assert!(!failed.contains("Bia"), "only the failed ones");
    assert!(
        !failed.contains("caio@example.org"),
        "an address shows only where it has to be corrected"
    );
    // The opening is logged for who was named, and only for them.
    assert_eq!(logged(dir.path(), "patrons.view_notices", ana), 1);
    assert_eq!(logged(dir.path(), "patrons.view_notices", bia), 0);

    let post = |notice: i64, token: &str| {
        request(
            address,
            "POST",
            PAGE,
            &format!("{desk}{FORM}"),
            &format!("csrf={token}&aviso={notice}&estado=falharam&pagina=1"),
        )
    };
    assert_eq!(status(&post(1, "forged")), "403");
    let resent = post(1, &csrf);
    assert_eq!(status(&resent), "200", "{resent}");
    assert!(resent.contains("codes-saved"), "{resent}");
    assert!(!resent.contains("ana@exmaple.org"), "it left the failed");
    // A second press, or a page read before, changes nothing and says so.
    let again = post(1, &csrf);
    assert_eq!(status(&again), "422");
    assert!(again.contains("codes-refused"), "{again}");
    assert_eq!(status(&post(999, &csrf)), "422");

    // The failure and the new try are in the patron's History, in words.
    let history = get(&format!("/equipe/leitores/{}/historico", ana.0));
    assert!(history.contains("A notice failed to go out"), "{history}");
    assert!(
        history.contains("A notice put to go out again"),
        "{history}"
    );
}

#[test]
fn the_list_pages_filters_and_says_what_waits_for_a_mail_server() {
    let dir = tempfile::tempdir().unwrap();
    let [ana, bia, _] = library(dir.path());
    let (_server, address) = start(dir.path());
    let (desk, _) = sign_in(address, "balcao", PASSWORD);
    let get = |path: &str| request(address, "GET", path, &desk, "");

    let first = get(PAGE);
    assert!(first.contains("Notices 1 to 50 of 62"), "{first}");
    assert!(first.contains(&format!("{PAGE}?pagina=2")), "{first}");
    // The server has no mail section: Caio's notice waits, and the page says why.
    assert!(first.contains("[notices.email]"), "{first}");
    // The runs of the day are above the list.
    assert!(first.contains("Overdue notices"), "{first}");
    // The library never turned the expired holds run on: it is off, not missed.
    assert!(
        first.contains("A hold waiting to be picked up stays until the staff cancel it"),
        "{first}"
    );
    let second = get(&format!("{PAGE}?pagina=2"));
    assert!(second.contains("Notices 51 to 62 of 62"), "{second}");
    // Past the end goes to the last page; a filter the page never writes is refused.
    let past = get(&format!("{PAGE}?pagina=9"));
    assert_eq!(status(&past), "303");
    assert_eq!(
        header(&past, "location"),
        Some(format!("{PAGE}?pagina=2").as_str())
    );
    assert_eq!(status(&get(&format!("{PAGE}?estado=pendentes"))), "400");

    let paper = get(&format!("{PAGE}?canal=papel&leitor={}", bia.0));
    assert!(paper.contains("Notices 1 to 50 of 60"), "{paper}");
    assert!(!paper.contains("[notices.email]"), "{paper}");
    assert!(paper.contains(&format!("href=\"/equipe/leitores/{}\"", bia.0)));
    let phone = get(&format!("{PAGE}?canal=telefone"));
    assert!(phone.contains("No notice matches"), "{phone}");

    // The patron record has the patron's own, with the reason, and the way to all.
    let record = get(&format!("/equipe/leitores/{}", ana.0));
    // Notices sent are enough for the record to have the section Notices.
    assert!(record.contains("data-section-to=\"avisos\""), "{record}");
    let section = record.split("id=\"avisos-enviados\"").nth(1).unwrap();
    let section = section.split("</section>").next().unwrap();
    assert!(section.contains("550"), "{section}");
    assert!(section.contains(&format!("{PAGE}?leitor={}", ana.0)));
    let record = get(&format!("/equipe/leitores/{}", bia.0));
    let section = record.split("id=\"avisos-enviados\"").nth(1).unwrap();
    let section = section.split("</section>").next().unwrap();
    assert_eq!(section.matches("<th scope=\"row\">").count(), 5);
}

#[test]
fn who_does_not_work_the_desk_gets_the_refusal_page() {
    let dir = tempfile::tempdir().unwrap();
    let [ana, ..] = library(dir.path());
    let (_server, address) = start(dir.path());
    let (cataloguer, csrf) = sign_in(address, "acervo", PASSWORD);
    let page = request(
        address,
        "GET",
        PAGE,
        &format!("{cataloguer}Accept: text/html\r\n"),
        "",
    );
    assert_eq!(status(&page), "403");
    assert!(!page.contains("Silva, Ana"), "{page}");
    assert!(page.contains("<h1"), "the refusal explains itself: {page}");
    let posted = request(
        address,
        "POST",
        PAGE,
        &format!("{cataloguer}{FORM}"),
        &format!("csrf={csrf}&aviso=1"),
    );
    assert_eq!(status(&posted), "403");
    assert_eq!(logged(dir.path(), "circ.resend_notice", ana), 0);
    let signed_out = request(address, "GET", PAGE, "", "");
    assert_eq!(header(&signed_out, "location"), Some("/equipe/login"));
}

/// The runs of the history, by task: the day and how each ended.
fn runs(data: &Path) -> BTreeMap<String, Vec<(String, Option<String>)>> {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = connection
        .prepare("SELECT task, day, outcome FROM task_runs ORDER BY id")
        .unwrap();
    let mut found: BTreeMap<String, Vec<(String, Option<String>)>> = BTreeMap::new();
    for row in statement
        .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))
        .unwrap()
    {
        let (task, run) = row.unwrap();
        found.entry(task).or_default().push(run);
    }
    found
}

/// The history of the tasks (docs/specs/operations/tasks.md, items 3, 7, 8, 10 and 11).
#[test]
fn a_started_server_records_each_task_and_a_restart_repeats_none_of_the_day() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    // A server that was turned off in the middle of the fines.
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO task_runs (task, day, started_at)
             VALUES ('fines', '2026-12-01', '2026-12-01T11:00:00Z')",
            [],
        )
        .unwrap();
    for round in 1..=2 {
        let (_server, _) = start(dir.path());
        // The closing of accounts goes at the end of every round; only the retention, once a
        // day, comes after it.
        let deadline = Instant::now() + Duration::from_mins(1);
        let found = loop {
            let found = runs(dir.path());
            let ended = |task: &str| {
                found
                    .get(task)
                    .map_or(0, |runs| runs.iter().filter(|run| run.1.is_some()).count())
            };
            if ended("account_closing") == round && ended("patrons.retention") > 0 {
                break found;
            }
            assert!(Instant::now() < deadline, "{found:?}");
            std::thread::sleep(Duration::from_millis(50));
        };
        // The tasks this library did not turn on have no line.
        assert_eq!(
            found.keys().map(String::as_str).collect::<Vec<_>>(),
            [
                "account_closing",
                "any_edition_requests",
                "auto_renewals",
                "due_notices",
                // A work whose embargo ended comes out whatever the library chose.
                "embargoes",
                // Holds past their day in the queue end whatever the library chose.
                "expired_holds",
                "fines",
                "overdue_notices",
                "patrons.retention",
                "suspended_holds",
                // The search follows the places of some days whatever the library chose.
                "temporary_places",
                "unused_images",
            ]
        );
        assert_eq!(found["fines"].len(), round + 1);
        assert_eq!(found["fines"][0].1.as_deref(), Some("interrupted"));
        for (task, runs) in &found {
            let ended = &runs[usize::from(task == "fines")..];
            assert!(
                ended.iter().all(|run| run.1.as_deref() == Some("done")),
                "{task}: {runs:?}"
            );
        }
        // One line a day, whatever the hour the test runs at.
        for task in ["auto_renewals", "due_notices", "overdue_notices"] {
            let days: BTreeSet<&String> = found[task].iter().map(|run| &run.0).collect();
            assert_eq!(found[task].len(), days.len(), "{task}");
        }
    }
}
