// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron boundary over every staff route (docs/specs/circulation/lgpd.md, items 19 and
//! 28 to 30; doc 05, section 6, rule 3; evolution roadmap item W2-09): a page the screen
//! registry does not mark as showing patron data never shows a patron's name, card number or
//! ID number, and a marked page outside Patrons and Circulation shows none of them to staff
//! without the patrons permission. Through the running server, with a fictitious patron who
//! borrowed, held, suggested and keeps a list.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod common;
mod running_server;

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::CatalogReader;
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::{Cpf, Enrolment};
use elzevir_store::ElzevirStore;
use jiff::civil::date;
use running_server::{filled, request, routed_addresses, sign_in, start};
use rusqlite::Connection;
use serde_json::Value;

/// What identifies the fictitious patron on a page: surname, card number, ID number.
const IDENTIFIERS: [&str; 4] = ["Quintanilha", "Z000123", "529.982.247-25", "52998224725"];

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// The 200 records of the staff export, three staff accounts (two with every permission, and
/// one with every permission but patrons) and the patron, whose id is 1 like the first Item and record.
fn library() -> tempfile::TempDir {
    let (dir, store) = common::imported();
    for (login, permissions) in [
        ("all", Permission::ALL.to_vec()),
        ("wide", Permission::ALL.to_vec()),
        (
            "nopatrons",
            Permission::ALL
                .into_iter()
                .filter(|permission| {
                    ![
                        Permission::SeePatrons,
                        Permission::EditPatrons,
                        Permission::MergePatrons,
                        Permission::AnonymizePatrons,
                        Permission::PatronPrivacy,
                        Permission::OperateDesk,
                    ]
                    .contains(permission)
                })
                .collect(),
        ),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: permissions.into_iter().collect(),
            }),
        );
    }
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "Z000123".to_owned(),
            surname: "Quintanilha".to_owned(),
            first_name: Some("Zebedeu".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: Some(Cpf::parse("529.982.247-25").unwrap()),
            date_of_birth: None,
            email: Some("zebedeu@example.org".to_owned()),
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::Kept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    assert_eq!(patron.0, 1);
    store.shutdown().unwrap();
    fixture(&dir.path().join("elzevir.db"), branch.0);
    dir
}

/// A loan of Item 1, a hold on the record of Item 2, a purchase suggestion and a list with
/// record 1, written as a fixture while the server is stopped.
fn fixture(database: &Path, branch: i64) {
    Connection::open(database)
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 VALUES (1, 1, {branch}, '2026-12-01T10:00:00-03:00[America/Sao_Paulo]',
                         '2099-12-15T23:59:00-03:00[America/Sao_Paulo]', 0);
             INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on,
                                created_at)
                 SELECT 1, instance_id, {branch}, 1, '2026-12-01',
                        '2026-12-01T10:00:00-03:00[America/Sao_Paulo]'
                 FROM items WHERE id = 2;
             INSERT INTO suggestions (patron_id, title, status, suggested_on, branch_id)
                 VALUES (1, 'Um título sugerido', 'pending', '2026-12-01', {branch});
             INSERT INTO record_lists (id, patron_id, name, sort, published, sharees_change,
                                       created_at, changed_at)
                 VALUES (1, 1, 'Leituras', 'title', 0, 0, 1764590400, 1764590400);
             INSERT INTO record_list_entries (list_id, instance_id, added_at, added_by)
                 VALUES (1, 1, 1764590400, 1);"
        ))
        .unwrap();
}

/// The patron on every list the staff interface keeps: a hold waiting and one queued, a note
/// on a loan, notices to print and sent, a donor with a gift, a routing list, the requests
/// that wait for staff, an enrolment about to end, a batch, and cards to print.
fn on_every_list(database: &Path, branch: i64) {
    Connection::open(database)
        .unwrap()
        .execute_batch(&format!(
            "UPDATE patrons SET expires = date('now', '+10 days') WHERE id = 1;
             UPDATE loans SET due = '2026-12-02T23:59:00-03:00[America/Sao_Paulo]';
             INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority,
                                placed_on, created_at, found, waiting_since, expires_on)
                 SELECT 1, instance_id, id, {branch}, 0, '2026-12-01',
                        '2026-12-01T10:00:00-03:00[America/Sao_Paulo]', 'W', '2026-12-02',
                        '2099-12-31'
                 FROM items WHERE id = 3;
             INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on,
                                created_at)
                 VALUES (1, 1, {branch}, 1, '2026-12-01',
                         '2026-12-01T10:00:00-03:00[America/Sao_Paulo]');
             INSERT INTO loan_notes (loan_id, item_id, branch_id, note, noted_at)
                 SELECT id, item_id, branch_id, 'Folha solta', 1764590400 FROM loans;
             INSERT INTO notices (patron_id, kind, level, branch_id, transport, to_address,
                                  status, day, created_at)
                 VALUES (1, 'OVERDUE', 1, {branch}, 'print', NULL, 'pending', '2026-12-20',
                         '2026-12-20T10:00:00-03:00[America/Sao_Paulo]'),
                        (1, 'OVERDUE', 1, {branch}, 'email', 'zebedeu@example.org', 'failed',
                         '2026-12-20', '2026-12-20T10:00:00-03:00[America/Sao_Paulo]');
             INSERT INTO notice_items (notice_id, item_id, due)
                 SELECT n.id, l.item_id, l.due
                 FROM notices n JOIN loans l ON l.patron_id = n.patron_id;
             INSERT INTO donors (id, kind, patron_id, created_on)
                 VALUES (1, 'person', 1, '2026-12-01');
             INSERT INTO gift_entries (id, kind, donor_id, branch_id, received_on)
                 VALUES (1, 'gift', 1, {branch}, '2026-12-01');
             INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
                                        value_x, value_y, value_z, inner_x, inner_y, inner_z,
                                        first_issue, start_date)
                 SELECT 1, 1, {branch}, (SELECT min(id) FROM serial_frequencies),
                        (SELECT min(id) FROM serial_patterns), 1, 1, 1, 0, 0, 0,
                        '2026-01-01', '2026-01-01';
             INSERT INTO routing_lists (subscription_id) VALUES (1);
             INSERT INTO routing_list_patrons (subscription_id, patron_id, position)
                 VALUES (1, 1, 1);
             INSERT INTO serial_alerts (patron_id, subscription_id, asked_at)
                 VALUES (1, 1, 1764590400);
             INSERT INTO patron_detail_requests (patron_id, changes, asked_at)
                 VALUES (1, '{{\"phone\":\"5555\"}}', 1764590400);
             INSERT INTO patron_erasure_requests (patron_id, asked_at) VALUES (1, 1764590400);
             INSERT INTO patron_discharges (patron_id, kind, requested_at)
                 VALUES (1, 'on_date', '2026-12-01T10:00:00-03:00[America/Sao_Paulo]');
             INSERT INTO operation_batches (id, domain, change, started_at, finished_at, asked,
                                            changed)
                 VALUES (1, 'patrons', '{{\"expires\":\"2027-12-31\"}}', 1764590400,
                         1764590400, 1, 1);
             INSERT INTO patron_batch_rows (batch_id, patron_id, before, after, state)
                 VALUES (1, 1, '2026-12-31', '2027-12-31', 1);
             INSERT INTO card_batches (id, created_at, changed_at)
                 VALUES (1, '2026-12-01T10:00:00-03:00[America/Sao_Paulo]',
                         '2026-12-01T10:00:00-03:00[America/Sao_Paulo]');
             INSERT INTO card_batch_entries (batch_id, position, patron_id) VALUES (1, 1, 1);"
        ))
        .unwrap();
}

/// The staff GET routes, with `1` for each parameter, and searches for the patron's first
/// name in the catalog, the bar and the patron search: a page echoes what was typed, so the
/// search uses a word the probe does not look for, and a hit would show the surname.
fn staff_addresses() -> Vec<String> {
    routed_addresses()
        .into_iter()
        .filter(|path| path == "/equipe" || path.starts_with("/equipe/"))
        .chain(
            [
                "/equipe/busca?q=Zebedeu",
                "/equipe/acervo?q=Zebedeu",
                "/equipe/barra?q=Zebedeu",
                "/equipe/leitores?q=Zebedeu",
            ]
            .map(str::to_owned),
        )
        .collect()
}

/// The marked routes of the registry, with `1` for each parameter, and their hubs.
fn marked() -> Vec<(String, String)> {
    let registry: Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/elzevir/staff-screens.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let hub_of = |route: &str| -> String {
        registry
            .get("screens")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .find(|screen| screen["route"] == route)
            .map_or_else(String::new, |screen| {
                screen["hub"].as_str().unwrap().to_owned()
            })
    };
    let mut found = Vec::new();
    for section in ["screens", "support"] {
        for entry in registry.get(section).and_then(Value::as_array).unwrap() {
            if entry.get("patron_data") == Some(&Value::Bool(true)) {
                let route = entry.get("route").and_then(Value::as_str).unwrap();
                let hub = match entry.get("serves").and_then(Value::as_str) {
                    Some(serves) => hub_of(serves),
                    None => hub_of(route),
                };
                found.push((filled(route), hub));
            }
        }
    }
    found
}

/// Which of `addresses` answer `session` with something that names the patron.
fn naming_the_patron(address: SocketAddr, session: &str, addresses: &[String]) -> BTreeSet<String> {
    addresses
        .iter()
        .filter(|path| {
            let answer = request(
                address,
                "GET",
                path,
                &format!("{session}Accept: text/html\r\n"),
                "",
            );
            IDENTIFIERS
                .iter()
                .any(|identifier| answer.contains(identifier))
        })
        .cloned()
        .collect()
}

/// What the blocks of the lent record and of the held record say of Circulation, on a page
/// that names no patron.
fn counted_uses(address: SocketAddr, session: &str, data: &Path) -> Vec<String> {
    let connection = Connection::open(data.join("elzevir.db")).unwrap();
    [(1_i64, "loans"), (2, "holds")]
        .into_iter()
        .map(|(item, of)| {
            // The family of the Item's record, which the page starts at.
            let family: String = connection
                .query_row(
                    "SELECT coalesce('h' || works.hub_id, 'w' || works.id)
                     FROM items
                     JOIN instances ON instances.id = items.instance_id
                     JOIN works ON works.id = instances.work_id
                     WHERE items.id = ?1",
                    [item],
                    |row| row.get(0),
                )
                .unwrap();
            let page = request(
                address,
                "GET",
                &format!("/equipe/acervo?at={family}"),
                &format!("{session}Accept: text/html\r\n"),
                "",
            );
            for identifier in IDENTIFIERS {
                assert!(!page.contains(identifier), "the catalog shows {identifier}");
            }
            let (_, use_of) = page
                .split_once(&format!("data-use=\"{of}\">"))
                .unwrap_or_else(|| panic!("family {family} does not count its {of}"));
            // Without the icon and the link to the queue around the words.
            let drawn = use_of.split_once("</span>").unwrap().0;
            drawn
                .split('<')
                .map(|part| part.rsplit('>').next().unwrap())
                .collect()
        })
        .collect()
}

#[test]
fn only_marked_staff_pages_show_a_patron() {
    let data = library();
    let (server, address) = start(data.path());
    let addresses = staff_addresses();
    // The scan reached the staff area, the record included.
    assert!(addresses.len() > 300, "{}", addresses.len());
    let marked = marked();
    let is_marked = |path: &str| {
        let route = path.split('?').next().unwrap_or(path);
        marked.iter().any(|(marked, _)| marked == route)
    };
    let (session, _) = sign_in(address, "all", "synthetic-password");
    // With the patron being served, every page has the way back to them and nothing else
    // (interface §24.4, item 5, condition 1).
    let html = format!("{session}Accept: text/html\r\n");
    let record = request(address, "GET", "/equipe/leitores/1", &html, "");
    assert!(record.contains("Quintanilha"));
    let catalog = request(address, "GET", "/equipe/acervo", &html, "");
    assert!(catalog.contains("service-back"));
    assert!(!catalog.contains("/equipe/leitores/1"));
    let showing = naming_the_patron(address, &session, &addresses);
    // The probe sees the patron where it should, so its silence elsewhere means something.
    for expected in [
        "/equipe/leitores/1",
        "/equipe/leitores?q=Zebedeu",
        "/equipe/aquisicao/sugestoes",
    ] {
        assert!(
            showing.contains(expected),
            "{expected} does not show the patron"
        );
    }
    let unmarked: Vec<&String> = showing.iter().filter(|path| !is_marked(path)).collect();
    assert!(
        unmarked.is_empty(),
        "staff pages without the mark show the patron: {unmarked:?}"
    );
    // Outside Patrons and Circulation, a marked page names the patron only to staff who may
    // see patrons.
    let elsewhere: Vec<String> = addresses
        .iter()
        .filter(|path| {
            marked.iter().any(|(route, hub)| {
                route == path.split('?').next().unwrap_or(path)
                    && !["patrons", "circulation"].contains(&hub.as_str())
            })
        })
        .cloned()
        .collect();
    assert!(elsewhere.contains(&"/equipe/aquisicao/sugestoes/1".to_owned()));
    let (session, _) = sign_in(address, "nopatrons", "synthetic-password");
    let leaking = naming_the_patron(address, &session, &elsewhere);
    assert!(
        leaking.is_empty(),
        "staff without the patrons permission see the patron on {leaking:?}"
    );
    // The blocks of the catalog count the loan and the hold, and stop there (listing.md,
    // items 45m and 45n).
    let counted = counted_uses(address, &session, data.path());
    assert_eq!(counted, ["1 on loan", "1 hold"]);
    // The suggestion still says a patron made it, without naming them.
    let page = request(
        address,
        "GET",
        "/equipe/aquisicao/sugestoes/1",
        &format!("{session}Accept: text/html\r\n"),
        "",
    );
    assert!(page.contains("Suggested by a patron"), "{page}");
    drop(server);
}

/// Lists that name the patron of the fixture to an account that sees their branch, so that
/// their silence for the other account means something. A new list goes in here.
const NAMING_THE_PATRON: [&str; 16] = [
    "/equipe/aquisicao/doacoes/1",
    "/equipe/aquisicao/doadores",
    "/equipe/aquisicao/doadores/1",
    "/equipe/aquisicao/sugestoes",
    "/equipe/aquisicao/sugestoes/1",
    "/equipe/circulacao/aguardando",
    "/equipe/circulacao/avisos",
    "/equipe/circulacao/central-de-avisos",
    "/equipe/circulacao/filas/1",
    "/equipe/circulacao/notas",
    "/equipe/etiquetas/lotes/carteirinhas/1",
    "/equipe/leitores/alteracoes",
    "/equipe/leitores/lotes/1",
    "/equipe/leitores/quitacoes",
    "/equipe/periodicos/assinaturas/1",
    "/equipe/periodicos/assinaturas/1/circulacao",
];

/// Every part of the patron's record is refused to the session of `html`.
fn every_part_is_refused(address: SocketAddr, html: &str) {
    let parts: Vec<String> = routed_addresses()
        .into_iter()
        .filter(|path| path == "/equipe/leitores/1" || path.starts_with("/equipe/leitores/1/"))
        .collect();
    assert!(parts.len() > 25, "{parts:?}");
    for part in parts {
        let answer = request(address, "GET", &part, html, "");
        assert!(answer.starts_with("HTTP/1.0 403"), "{part}: {answer}");
    }
}

/// An account limited to a branch that is not the patron's, with every permission but the
/// one to see the patrons of other branches (staff-profiles.md, item 42b): no address of
/// the staff interface names the patron to it, and the record says why.
#[test]
fn no_staff_page_names_a_patron_of_a_branch_out_of_sight() {
    let data = library();
    let (branch, name): (i64, String) = Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT b.id, b.name FROM patrons p JOIN branches b ON b.id = p.branch_id
             WHERE p.id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    on_every_list(&data.path().join("elzevir.db"), branch);
    Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (9001, 'Unidade Fictícia');
             INSERT INTO staff_reach (staff_id)
                 SELECT id FROM staff_accounts WHERE login = 'all';
             INSERT INTO staff_reach_branches (staff_id, branch_id)
                 SELECT id, 9001 FROM staff_accounts WHERE login = 'all';
             DELETE FROM staff_permissions
                 WHERE permission = 'see_other_branch_patrons'
                   AND staff_id = (SELECT id FROM staff_accounts WHERE login = 'all');
             INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority,
                                placed_on, created_at, found, waiting_since, expires_on,
                                passed_on)
                 SELECT 1, instance_id, id, 9001, 0, '2026-12-01',
                        '2026-12-01T10:00:00-03:00[America/Sao_Paulo]', 'W', '2026-12-02',
                        '2099-12-31', '2026-12-02'
                 FROM items WHERE id = 2;",
        )
        .unwrap();
    let (server, address) = start(data.path());
    let naming: BTreeSet<String> = NAMING_THE_PATRON.map(str::to_owned).into();
    // An account at every branch sees the patron on the lists, on the enrolments about to end
    // and on the record, so silence for the other account means something.
    let mut lists: Vec<String> = naming.iter().cloned().collect();
    lists.extend(["/equipe/leitores/vencimentos", "/equipe/leitores/1"].map(str::to_owned));
    let (wide, _) = sign_in(address, "wide", "synthetic-password");
    assert_eq!(
        naming_the_patron(address, &wide, &lists),
        lists.into_iter().collect()
    );
    // Each of them carries the mark, which also keeps it out of the browser's cache.
    let marked: BTreeSet<String> = marked().into_iter().map(|(route, _)| route).collect();
    assert_eq!(naming.difference(&marked).next(), None);
    let (session, token) = sign_in(address, "all", "synthetic-password");
    let html = format!("{session}Accept: text/html\r\n");
    let showing = naming_the_patron(address, &session, &staff_addresses());
    assert_eq!(
        showing,
        BTreeSet::new(),
        "pages that name a patron out of sight"
    );
    // The work of the branch stays, with where the person is from in their place.
    let words = format!("A patron of {name}");
    for list in [
        "/equipe/aquisicao/sugestoes",
        "/equipe/aquisicao/sugestoes/1",
        "/equipe/circulacao/filas/1",
        "/equipe/etiquetas/lotes/carteirinhas/1",
        "/equipe/leitores/lotes/1",
        "/equipe/periodicos/assinaturas/1/circulacao",
    ] {
        let page = request(address, "GET", list, &html, "");
        assert!(page.contains(&words), "{list}: {page}");
    }
    // On the shelf of the account's own branch, among the Items that passed to the next hold
    // and among those that wait.
    let own = request(address, "GET", "/equipe/circulacao/aguardando", &html, "");
    assert_eq!(own.matches(&words).count(), 2, "{own}");
    // Another branch's shelf is refused as a page, not shown empty.
    let home = format!("/equipe/circulacao/aguardando?biblioteca={branch}");
    let shelf = request(address, "GET", &home, &html, "");
    assert!(shelf.starts_with("HTTP/1.0 403"), "{shelf}");
    // The record is refused in words, for reading and for a form made by hand.
    let record = request(address, "GET", "/equipe/leitores/1", &html, "");
    assert!(record.starts_with("HTTP/1.0 403"), "{record}");
    assert!(record.contains("Unidade Fictícia"), "{record}");
    let posted = request(
        address,
        "POST",
        "/equipe/leitores/1/cpf",
        &format!("{html}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}"),
    );
    assert!(posted.starts_with("HTTP/1.0 403"), "{posted}");
    every_part_is_refused(address, &html);
    // The search says whose patrons it looked at, the same for somebody and for nobody.
    let search = |typed: &str| {
        let path = format!("/equipe/leitores?q={typed}");
        let page = request(address, "GET", &path, &html, "");
        assert!(page.contains("Unidade Fictícia"), "{page}");
        page.matches("role=\"status\"").count()
    };
    assert_eq!(search("Zebedeu"), search("Ninguem"));
    // Nothing was opened, so the record's History has no line of this account.
    drop(server);
    let opened: i64 = Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit_log
                 WHERE kind IN ('patrons.view', 'patrons.reveal_cpf')
                   AND actor = (SELECT id FROM staff_accounts WHERE login = 'all')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(opened, 0);
}

/// The two parts of the record that only read, for an account that sees the patron: each
/// opening has its line in the History (docs/specs/circulation/guarantors.md, item 3a;
/// docs/specs/circulation/loan-simulator.md, item 3).
#[test]
fn every_part_of_a_record_that_names_the_patron_logs_its_opening() {
    let data = library();
    let (server, address) = start(data.path());
    let (session, _) = sign_in(address, "wide", "synthetic-password");
    let parts = ["/equipe/leitores/1/fiadores", "/equipe/leitores/1/simular"].map(str::to_owned);
    assert_eq!(
        naming_the_patron(address, &session, &parts),
        parts.into_iter().collect()
    );
    let nobody = request(
        address,
        "GET",
        "/equipe/leitores/999/fiadores",
        &session,
        "",
    );
    assert!(nobody.starts_with("HTTP/1.0 404"), "{nobody}");
    drop(server);
    let opened: i64 = Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit_log
                 WHERE kind = 'patrons.view'
                   AND actor = (SELECT id FROM staff_accounts WHERE login = 'wide')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(opened, 2);
}

/// The branches side by side (docs/specs/operations/branch-groups.md, items 11b and 13 to
/// 17), for an account that works at one branch and coordinates two: each number opens its
/// list only where the account opens it, and a group that sees its patrons together opens
/// the rest.
#[test]
fn a_coordinator_sees_the_work_of_the_branches_side_by_side() {
    let data = library();
    let database = data.path().join("elzevir.db");
    let query = "SELECT branch_id FROM patrons WHERE id = 1";
    let branch: i64 = Connection::open(&database)
        .unwrap()
        .query_row(query, [], |row| row.get(0))
        .unwrap();
    on_every_list(&database, branch);
    let coordinates = "INSERT INTO branches (id, name)
                 VALUES (9001, 'Unidade Fictícia'), (9002, 'Unidade Distante');
             INSERT INTO staff_reach (staff_id)
                 SELECT id FROM staff_accounts WHERE login = 'all';
             INSERT INTO staff_reach_branches (staff_id, branch_id)
                 SELECT id, 9001 FROM staff_accounts WHERE login = 'all';
             DELETE FROM staff_permissions
                 WHERE permission = 'see_other_branch_patrons'
                   AND staff_id = (SELECT id FROM staff_accounts WHERE login = 'all');
             INSERT INTO branch_groups (id, name) VALUES (1, 'Rede'), (2, 'Longe');
             INSERT INTO branch_group_members (group_id, branch_id) VALUES (1, 9001), (2, 9002);";
    let connection = Connection::open(&database).unwrap();
    connection.execute_batch(coordinates).unwrap();
    let join = "INSERT INTO branch_group_members (group_id, branch_id) VALUES (1, ?1)";
    connection.execute(join, [branch]).unwrap();
    drop(connection);

    let page = "/equipe/relatorios/unidades";
    let ending = format!("/equipe/leitores/vencimentos?biblioteca={branch}");
    let shelf = format!("<a href=\"/equipe/circulacao/aguardando?biblioteca={branch}\">1</a>");
    let overdue = format!("/equipe/circulacao/atrasados?biblioteca={branch}");
    let late = format!("<a href=\"{overdue}\">1</a>");
    let get = |address, path: &str, session: &str| request(address, "GET", path, session, "");

    // Without report branches, the page says who grants them.
    let (server, address) = start(data.path());
    let (session, _) = sign_in(address, "all", "synthetic-password");
    let empty = get(address, page, &session);
    assert!(empty.contains("no report branches"), "{empty}");
    drop(server);
    let grant = "INSERT INTO report_branch_grants (staff_id, branch_id)
             SELECT s.id, b.id FROM staff_accounts s, branches b
             WHERE s.login = 'all' AND b.id IN (?1, 9001)";
    let connection = Connection::open(&database).unwrap();
    connection.execute(grant, [branch]).unwrap();
    drop(connection);

    let (server, address) = start(data.path());
    let (session, _) = sign_in(address, "all", "synthetic-password");
    let html = format!("{session}Accept: text/html\r\n");
    let both = get(address, page, &html);
    assert!(both.contains("Unidade Fictícia"), "{both}");
    assert!(!both.contains("Unidade Distante"), "{both}");
    // The list that names no patron opens; the ones that do are only counted.
    assert!(both.contains(&late), "{both}");
    assert!(!both.contains(&shelf) && both.contains("<strong>1</strong>"));
    assert!(both.contains("value=\"1\"") && !both.contains(">Longe<"));
    let list = get(address, &overdue, &html);
    assert!(list.starts_with("HTTP/1.0 200"), "{list}");
    assert!(
        list.contains("ordem=titulo&#38;biblioteca=")
            || list.contains("ordem=titulo&amp;biblioteca="),
        "{list}"
    );
    assert!(get(address, &ending, &html).starts_with("HTTP/1.0 403"));
    assert!(get(address, "/equipe/leitores/1", &html).starts_with("HTTP/1.0 403"));
    drop(server);

    let together = "UPDATE branch_groups SET patrons_seen = 1 WHERE id = 1";
    let connection = Connection::open(&database).unwrap();
    connection.execute(together, []).unwrap();
    drop(connection);
    let (_server, address) = start(data.path());
    let (session, _) = sign_in(address, "all", "synthetic-password");
    let html = format!("{session}Accept: text/html\r\n");
    let group = get(address, &format!("{page}?grupo=1"), &html);
    assert!(group.contains(&shelf) && group.contains(&late), "{group}");
    assert!(group.contains("<option value=\"1\" selected>"), "{group}");
    assert!(get(address, &ending, &html).contains("Quintanilha"));
    assert!(get(address, "/equipe/leitores/1", &html).starts_with("HTTP/1.0 200"));
    let far = get(address, &format!("{page}?grupo=2"), &html);
    assert!(
        !far.contains("Unidade Distante") || far.contains("another group"),
        "{far}"
    );
}

/// The barcode of Item 1, on loan to the patron, and of a returnable Item whose record the
/// patron is given a hold on here, so a check-in finds it.
fn barcodes(database: &Path, branch: i64) -> [String; 2] {
    let connection = Connection::open(database).unwrap();
    let lent = connection
        .query_row("SELECT barcode FROM items WHERE id = 1", [], |row| {
            row.get(0)
        })
        .unwrap();
    let (held, instance): (String, i64) = connection
        .query_row(
            "SELECT barcode, instance_id FROM items
             WHERE withdrawn = 0 AND lost = 0 AND not_for_loan = 0
               AND id NOT IN (SELECT item_id FROM loans)
               AND instance_id NOT IN (SELECT instance_id FROM holds)
             ORDER BY id LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on,
                                created_at)
                 VALUES (1, ?1, ?2, 1, '2026-12-01',
                         '2026-12-01T10:00:00-03:00[America/Sao_Paulo]')",
            [instance, branch],
        )
        .unwrap();
    [lent, held]
}

/// The header's operations (interface §22 item 2; barcode-scan.md, item 20; evolution
/// roadmap item W2-01): what a reading in the Renewal or Check-in scope answers, as a line
/// of the result strip or as the desk without scripts, never names the patron, though the
/// loan and the hold it touches are theirs. The strip is on every staff screen.
#[test]
fn the_headers_operations_name_no_patron() {
    let data = library();
    let database = data.path().join("elzevir.db");
    let branch: i64 = Connection::open(&database)
        .unwrap()
        .query_row("SELECT min(id) FROM branches", [], |row| row.get(0))
        .unwrap();
    let [lent, held] = barcodes(&database, branch);
    let (server, address) = start(data.path());
    let (session, token) = sign_in(address, "all", "synthetic-password");
    let reading = |scope: &str, code: &str, in_place: bool| {
        let part = if in_place { "HX-Request: true\r\n" } else { "" };
        request(
            address,
            "POST",
            "/equipe/busca",
            &format!(
                "{session}{part}Accept: text/html\r\nContent-Type: application/x-www-form-urlencoded\r\n"
            ),
            &format!("csrf={token}&escopo={scope}&q={code}"),
        )
    };
    let answers = [
        // Renewed or refused, the loan is the patron's.
        reading("renovacao", &lent, true),
        reading("renovacao", &lent, false),
        // Returned: the loan ends; then not on loan.
        reading("devolucao", &lent, true),
        reading("devolucao", &lent, false),
        // The other Item answers the patron's hold.
        reading("devolucao", &held, true),
        reading("devolucao", &held, false),
    ];
    for answer in &answers {
        assert!(
            !IDENTIFIERS
                .iter()
                .any(|identifier| answer.contains(identifier)),
            "the header's answer names the patron: {answer}"
        );
    }
    // The probe reached the operations: a line, then the desk.
    assert!(answers[2].contains("strip-line"), "{}", answers[2]);
    assert!(answers[4].contains("hold"), "{}", answers[4]);
    drop(server);
}
