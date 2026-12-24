// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the system's health, of a running server
//! (docs/specs/operations/system-health.md).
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

fn library(data: &Path) {
    std::fs::write(data.join("elzevir.toml"), "[covers]\nsources = []\n").unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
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
}

fn page(address: SocketAddr, login: &str) -> String {
    let (session, _) = sign_in(address, login, PASSWORD);
    let headers = format!("{session}Accept: text/html\r\n");
    request(address, "GET", PAGE, &headers, "")
}

/// The row of a part, from its name to its end.
fn row<'a>(page: &'a str, name: &str) -> &'a str {
    let (_, rest) = page
        .split_once(&format!("<th scope=\"row\">{name}<br>"))
        .unwrap();
    rest.split_once("</tr>").unwrap().0
}

/// The page once `said` is in the row `name`: the search follows in its own time.
fn until(address: SocketAddr, name: &str, said: &str) -> String {
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let page = page(address, "ana");
        if row(&page, name).contains(said) {
            return page;
        }
        assert!(Instant::now() < deadline, "{said}: {page}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

const HOLDS: &str = "What the search holds";

#[test]
fn a_new_library_reads_its_health_and_an_index_that_lost_a_record_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (_server, address) = start(data);
    let page_now = until(address, HOLDS, "Records: 0, all of them.");
    let backup = row(&page_now, "Backup");
    for said in ["No backup was ever made", "No copy leaves this computer"] {
        assert!(backup.contains(said), "{backup}");
    }
    let notices = row(&page_now, "Notices to patrons");
    assert!(
        notices.contains("E-mail: this library did not set it up"),
        "{notices}"
    );
    // Ana may not open the notice center.
    assert!(!notices.contains("<a "), "{notices}");
    assert!(row(&page_now, "Disk").contains("Free: "));
    assert!(!page_now.contains(data.to_str().unwrap()), "{page_now}");

    // Records written without the change that tells the index: nothing is on its way.
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch("INSERT INTO agents (kind, heading) VALUES (1, 'Autoria inventada');")
        .unwrap();
    let differs = until(
        address,
        HOLDS,
        "Authorities: 0 in the search and 1 in the database.",
    );
    assert!(row(&differs, HOLDS).contains("makes the search index again"));

    let desk = page(address, "balcao");
    assert!(
        desk.contains("403") && desk.contains("Automatic tasks"),
        "{desk}"
    );
    let nobody = request(address, "GET", PAGE, "", "");
    assert!(nobody.contains("/equipe/login"), "{nobody}");
}
