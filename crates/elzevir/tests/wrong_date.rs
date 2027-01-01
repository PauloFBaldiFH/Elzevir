// SPDX-License-Identifier: GPL-3.0-or-later
//! A server that starts in the wrong year: nothing that follows the date runs until somebody
//! confirms it (docs/specs/operations/clock.md). It is the probe of finding O-4 of the
//! operation audit, with its assertions turned around: the wrong date is put in what the
//! library recorded, since a test does not change the clock of the computer.
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const PAGE: &str = "/equipe/admin/saude";
const WARNING: &str =
    "Fines, suspensions, notices, automatic renewals and the tasks that delete data wait";

/// A library with one loan late, 1.00 a day, last seen working at `seen`.
fn library(data: &Path, seen: &str) {
    std::fs::write(
        data.join("elzevir.toml"),
        "[library]\ntime_zone = \"America/Sao_Paulo\"\n[covers]\nsources = []\n",
    )
    .unwrap();
    let database = data.join("elzevir.db");
    let store = ElzevirStore::open(&database, &StoreConfig::default(), ElzevirHandler).unwrap();
    for (login, permission) in [
        ("ana", Permission::Tasks),
        ("balcao", Permission::OperateDesk),
    ] {
        store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
    let due = (jiff::Zoned::now().date() - jiff::Span::new().days(3)).to_string();
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection
        .execute_batch(&format!(
            "INSERT INTO branches (id, name) VALUES (1, 'Central');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Livros');
             INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adulto', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
                 VALUES (1, 'FICT1', 'Ficticio', 1, 1, '2026-01-01', '2090-01-01');
             INSERT INTO works (id, title) VALUES (1, 'Livro inventado');
             INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Livro inventado');
             INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
                 VALUES (1, 1, 'T1', 1, 1, 1);
             INSERT INTO circulation_rules (kind, value)
                 VALUES ('fine', '1.00'), ('chargeperiod', '1'), ('lengthunit', 'days');
             INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 VALUES (1, 1, 1, '{due}T10:00:00-03:00[America/Sao_Paulo]',
                         '{due}T23:59:00-03:00[America/Sao_Paulo]', 0);
             INSERT INTO audit_log (kind, command, at) VALUES ('tasks.begin', '{{}}', '{seen}');"
        ))
        .unwrap();
}

fn count(data: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

const FINES: &str = "SELECT count(*) FROM account_lines";
const RUNS: &str = "SELECT count(*) FROM task_runs";

fn page(address: SocketAddr, login: &str, path: &str) -> (String, String) {
    let (session, csrf) = sign_in(address, login, PASSWORD);
    let headers = format!("{session}Accept: text/html\r\n");
    let page = request(address, "GET", path, &headers, "");
    (page, csrf)
}

fn fined(data: &Path) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while count(data, FINES) == 0 {
        assert!(Instant::now() < deadline, "no fine");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn nothing_follows_a_wrong_date_until_somebody_confirms_it() {
    for (seen, said) in [
        (
            "2009-01-01T12:00:00Z",
            "the last time the library worked was",
        ),
        (
            "2099-01-01T12:00:00Z",
            "but the library was already working on",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        library(data, seen);
        {
            let (_server, address) = start(data);
            let (desk, _) = page(address, "balcao", "/equipe");
            assert!(desk.contains(said) && desk.contains(WARNING), "{desk}");
            assert!(desk.contains("Tell whoever looks after the system"));
            let (health, _) = page(address, "ana", PAGE);
            assert!(health.contains("Is the date of this computer right?"));
            assert!(health.contains("The date is right"), "{health}");
        }
        // Started again in the same date, it does not take the wrong one for the usual one.
        let (_server, address) = start(data);
        let (_, csrf) = page(address, "ana", PAGE);
        assert_eq!((count(data, RUNS), count(data, FINES)), (0, 0));

        let (session, _) = sign_in(address, "balcao", PASSWORD);
        let form = |csrf: &str| format!("csrf={csrf}");
        let typed =
            |session: &str| format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
        let confirm = "/equipe/admin/saude/data";
        let refused = request(address, "POST", confirm, &typed(&session), &form(&csrf));
        assert!(refused.contains("403"), "{refused}");
        assert_eq!(count(data, FINES), 0);

        let (session, csrf) = sign_in(address, "ana", PASSWORD);
        let done = request(address, "POST", confirm, &typed(&session), &form(&csrf));
        assert!(done.starts_with("HTTP/1.0 303"), "{done}");
        fined(data);
        let (desk, _) = page(address, "balcao", "/equipe");
        assert!(!desk.contains(WARNING), "{desk}");
    }
}

/// Eighty days without the server are a school's holidays, and not a wrong date.
#[test]
fn after_long_holidays_everything_runs_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let seen = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(24 * 80);
    library(data, &seen.strftime("%Y-%m-%dT%H:%M:%SZ").to_string());
    let (_server, address) = start(data);
    fined(data);
    let (health, _) = page(address, "ana", PAGE);
    assert!(health.contains("which it chose"), "{health}");
    assert!(!health.contains(WARNING), "{health}");
}
