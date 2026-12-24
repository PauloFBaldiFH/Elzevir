// SPDX-License-Identifier: GPL-3.0-or-later
//! What changed between two versions, on a running server
//! (docs/specs/operations/what-changed.md).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_app::what_changed::{Entry, EntryKind, Photograph, RecordPhotograph};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web_templates::I18n;
use jiff::Timestamp;
use running_server::{request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const PAGE: &str = "/equipe/admin/o-que-mudou";
const OLD: &str = "0.0.1";
const NOTICE: &str = "Elzevir was updated to version";

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn account(store: &ElzevirStore, login: &str, permission: Permission) {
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

/// What this version has, less one screen and one choice, plus a screen it took out.
fn earlier() -> Vec<Entry> {
    let mut entries =
        elzevir_web::release_inventory(&I18n::english().unwrap(), &I18n::portuguese().unwrap());
    entries.retain(|entry| {
        !["/equipe/admin/tarefas", "catalog.bin.bin_auto_purge"].contains(&entry.key.as_str())
    });
    entries.push(Entry {
        kind: EntryKind::Screen,
        key: "/equipe/admin/antiga".to_owned(),
        factory: None,
        english: "A screen of long ago".to_owned(),
        portuguese: "Uma tela de antes".to_owned(),
    });
    entries
}

fn get(address: SocketAddr, session: &str, path: &str) -> String {
    let headers = format!("{session}Accept: text/html\r\n");
    request(address, "GET", path, &headers, "")
}

fn post(address: SocketAddr, session: &str, body: &str) -> String {
    let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", &format!("{PAGE}/visto"), &headers, body)
}

/// The names under a heading of the page.
fn listed(page: &str, heading: &str) -> usize {
    let id = format!("<h2 id=\"{heading}\">");
    page.split_once(&id).map_or(0, |(_, rest)| {
        let section = rest.split_once("</section>").unwrap().0;
        section.matches("scope=\"row\"").count() + section.matches("<li>").count()
    })
}

#[test]
fn after_an_update_each_account_reads_once_what_differs() {
    let data = tempfile::tempdir().unwrap();
    std::fs::write(data.path().join("elzevir.toml"), "[covers]\nsources = []\n").unwrap();
    let store = open(data.path());
    account(&store, "ana", Permission::System);
    account(&store, "bia", Permission::CatalogPolicy);
    account(&store, "balcao", Permission::OperateDesk);
    store
        .submit(WriteCommand::Photograph(Box::new(RecordPhotograph {
            photograph: Photograph {
                version: OLD.to_owned(),
                entries: earlier(),
            },
            undone: BTreeSet::new(),
            at: Timestamp::UNIX_EPOCH,
        })))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();

    let (server, address) = start(data.path());
    let (ana, csrf) = sign_in(address, "ana", PASSWORD);
    let (bia, _) = sign_in(address, "bia", PASSWORD);
    let (desk, _) = sign_in(address, "balcao", PASSWORD);

    // Exactly what differs.
    let page = get(address, &ana, PAGE);
    assert_eq!(listed(&page, "changes-new-screens"), 1, "{page}");
    assert_eq!(listed(&page, "changes-new-choices"), 1);
    assert_eq!(listed(&page, "changes-gone-screens"), 1);
    assert_eq!(listed(&page, "changes-gone-choices"), 0);
    assert_eq!(listed(&page, "changes-other-factory"), 0);
    assert!(page.contains("A screen of long ago"));
    assert!(
        page.contains("<td>No</td>"),
        "the value the choice came with"
    );
    // The tasks open for this account, so they link; for who only sets the catalog, not.
    let link = "<a href=\"/equipe/admin/tarefas\">";
    let main = |page: &str| page.split_once("<h1>").unwrap().1.to_owned();
    assert!(
        !main(&page).contains(link),
        "system alone does not open the tasks"
    );

    // The notice, once per account, and never for who answers for no policy.
    assert!(get(address, &ana, "/equipe").contains(NOTICE));
    assert!(!get(address, &desk, "/equipe").contains(NOTICE));
    assert!(get(address, &desk, PAGE).starts_with("HTTP/1.0 403"));
    let version = env!("CARGO_PKG_VERSION");
    let forged = post(address, &ana, &format!("csrf=x&versao={version}"));
    assert!(forged.starts_with("HTTP/1.0 403"));
    let seen = post(
        address,
        &ana,
        &format!("csrf={csrf}&versao={version}&desde={OLD}"),
    );
    assert_eq!(
        running_server::header(&seen, "location"),
        Some("/equipe/admin/o-que-mudou?desde=0.0.1")
    );
    assert!(!get(address, &ana, "/equipe").contains(NOTICE));
    assert!(get(address, &bia, "/equipe").contains(NOTICE));
    drop(server);

    // An account created now has nothing older to see; the choice stays made.
    let store = open(data.path());
    account(&store, "nova", Permission::System);
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    for (login, told) in [("nova", false), ("ana", false), ("bia", true)] {
        let (session, _) = sign_in(address, login, PASSWORD);
        let home = get(address, &session, "/equipe");
        assert_eq!(home.contains(NOTICE), told, "{login}");
    }
}

#[test]
fn a_new_installation_has_nothing_to_compare() {
    let data = tempfile::tempdir().unwrap();
    std::fs::write(data.path().join("elzevir.toml"), "[covers]\nsources = []\n").unwrap();
    let store = open(data.path());
    account(&store, "ana", Permission::System);
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let (session, _) = sign_in(address, "ana", PASSWORD);
    let page = get(address, &session, PAGE);
    assert!(
        page.contains("There is no earlier version to compare with"),
        "{page}"
    );
    assert!(!get(address, &session, "/equipe").contains(NOTICE));
}
