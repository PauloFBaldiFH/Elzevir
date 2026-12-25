// SPDX-License-Identifier: GPL-3.0-or-later
//! The OPAC closed for maintenance, on a running server (docs/specs/opac/maintenance.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::contents::{
    BlockPlace, ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft,
    ContentLibrary, ContentText, ContentTitle,
};
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use running_server::{header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const PLAIN: &str = "is closed for maintenance and comes back soon";
const REMINDER: &str = "The OPAC is closed";

fn close(store: &ElzevirStore, closed: bool) {
    let choice = ChoiceKey::Maintenance;
    let row_version = store.rows().unwrap().version(choice);
    store
        .submit(WriteCommand::CirculationSettings(
            CirculationSettingsCommand::Save {
                choice: Choice(choice),
                value: ChoiceValue::Boolean(closed),
                row_version,
                reason: None,
            },
        ))
        .unwrap()
        .wait()
        .unwrap();
}

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: permissions.iter().copied().collect(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(id) = created else {
        panic!("no account");
    };
    id
}

fn write_text(store: &ElzevirStore, author: StaffId) {
    ContentLibrary::change(
        store,
        author,
        ContentCommand::Create {
            draft: ContentDraft {
                dates: ContentDates::Block(BlockPlace::OpacMaintenance),
                title: ContentTitle::new("While closed").unwrap(),
                body: ContentBody::Markdown(
                    ContentText::new("We open again on **Monday**.").unwrap(),
                ),
                audience: ContentAudience::Opac,
                branch: None,
                position: None,
            },
            slug: None,
            author,
            at: Timestamp::UNIX_EPOCH,
        },
    )
    .unwrap();
}

fn get(address: SocketAddr, path: &str, headers: &str) -> String {
    request(
        address,
        "GET",
        path,
        &format!("{headers}Accept: text/html\r\n"),
        "",
    )
}

#[test]
fn a_closed_opac_says_so_and_the_staff_goes_on() {
    let data = tempfile::tempdir().unwrap();
    std::fs::write(data.path().join("elzevir.toml"), "[covers]\nsources = []\n").unwrap();
    let open = || {
        ElzevirStore::open(
            &data.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap()
    };
    let store = open();
    let ana = account(
        &store,
        "ana",
        &[
            Permission::StaffInterface,
            Permission::System,
            Permission::NewsAndPages,
        ],
    );
    account(
        &store,
        "balcao",
        &[Permission::StaffInterface, Permission::OperateDesk],
    );
    close(&store, true);
    store.shutdown().unwrap();

    let (server, address) = start(data.path());
    for path in ["/", "/search?q=x", "/conta", "/record/1", "/listas"] {
        let page = get(address, path, "");
        assert!(page.starts_with("HTTP/1.0 503 "), "{path}: {page}");
        assert!(page.contains(PLAIN), "{path}");
        assert_eq!(header(&page, "retry-after"), Some("3600"));
        assert_eq!(header(&page, "cache-control"), Some("no-store"));
        // Nothing leads to a page that is closed too.
        for link in ["href=\"/\"", "action=\"/search\"", "href=\"/listas\""] {
            assert!(!page.contains(link), "{path}: {link}");
        }
    }
    // A form sent when the OPAC closes is not taken.
    assert!(request(address, "POST", "/conta/entrar", "", "").starts_with("HTTP/1.0 503 "));
    for path in ["/equipe/login", "/static/elzevir.css"] {
        assert!(
            get(address, path, "").starts_with("HTTP/1.0 200 "),
            "{path}"
        );
    }
    let (session, _) = sign_in(address, "ana", PASSWORD);
    let home = get(address, "/equipe", &session);
    assert!(home.contains(REMINDER), "{home}");
    assert!(home.contains("/equipe/admin/escolhas#opac-portal-maintenance"));
    let (desk, _) = sign_in(address, "balcao", PASSWORD);
    assert!(!get(address, "/equipe", &desk).contains(REMINDER));
    drop(server);

    // The library's own words take the place of the text.
    let store = open();
    write_text(&store, ana);
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let page = get(address, "/", "");
    assert!(page.contains("<strong>Monday</strong>"), "{page}");
    assert!(!page.contains(PLAIN));
    drop(server);

    let store = open();
    close(&store, false);
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    assert!(get(address, "/", "").starts_with("HTTP/1.0 200 "));
    let (session, _) = sign_in(address, "ana", PASSWORD);
    assert!(!get(address, "/equipe", &session).contains(REMINDER));
}
