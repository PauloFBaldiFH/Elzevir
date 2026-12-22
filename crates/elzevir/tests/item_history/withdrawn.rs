// SPDX-License-Identifier: GPL-3.0-or-later
//! What the public addresses of a deleted record answer, through the server
//! (docs/specs/catalog/record-bin.md, items 57 and 58).

use std::net::SocketAddr;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::WriteCommand;
use elzevir_app::record_bin::{PurgeDeletion, RestoreDeletion};

use super::bin_pages::{delete_record, stocked};
use crate::{assert_status, open, request, start, submit};

/// The addresses that show the record, each with what it says once it was withdrawn.
fn addresses(id: i64) -> [(String, &'static str); 4] {
    let page = "Record withdrawn from the catalog";
    [
        (format!("/record/{id}"), page),
        (format!("/record/{id}/export?format=ris"), page),
        (format!("/record/{id}/issues"), page),
        (format!("/api/v1/instances/{id}"), "{\"error\":\"gone\"}"),
    ]
}

fn withdrawn(address: SocketAddr, id: i64) {
    for (path, says) in addresses(id) {
        let answer = request(address, "GET", &path, "", "");
        assert_status(&answer, 410);
        assert!(answer.contains(says), "{path}: {answer}");
        // A cache asks again: the record may come back.
        assert!(
            answer
                .to_ascii_lowercase()
                .contains("cache-control: no-cache"),
            "{path}: {answer}"
        );
        for told in ["Casmurro", "tudo", "0001"] {
            assert!(!answer.contains(told), "{path} says {told}: {answer}");
        }
    }
}

fn deletion(data: &std::path::Path) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT audit_seq FROM deleted_instances", [], |row| {
            row.get(0)
        })
        .unwrap()
}

#[test]
fn a_withdrawn_record_says_so_until_it_comes_back() {
    let data = tempfile::tempdir().unwrap();
    stocked(data.path());
    let id = delete_record(data.path());
    let (server, address) = start(data.path());
    withdrawn(address, id);
    // A number nothing had stays unknown.
    for (path, _) in addresses(id + 1000) {
        assert_status(&request(address, "GET", &path, "", ""), 404);
    }
    drop(server);

    let store = open(data.path());
    let restore = RestoreDeletion {
        deletion: deletion(data.path()),
        records: true,
    };
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::RestoreDeletion(restore)),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let page = request(address, "GET", &format!("/record/{id}"), "", "");
    assert_status(&page, 200);
    assert!(page.contains("Dom Casmurro"));
    drop(server);

    // Deleted for good, it is withdrawn all the same.
    delete_record(data.path());
    let store = open(data.path());
    let purge = PurgeDeletion {
        deletion: deletion(data.path()),
    };
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::PurgeDeletion(purge)),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    withdrawn(address, id);
    drop(server);
}

/// The library hid it before: nothing tells that it ever was there.
#[test]
fn a_hidden_record_that_was_deleted_stays_unknown() {
    let data = tempfile::tempdir().unwrap();
    stocked(data.path());
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE instances SET opac_hidden = 1", [])
        .unwrap();
    let id = delete_record(data.path());
    let (server, address) = start(data.path());
    for (path, _) in addresses(id) {
        let answer = request(address, "GET", &path, "", "");
        assert_status(&answer, 404);
        assert!(!answer.contains("withdrawn"), "{path}: {answer}");
    }
    drop(server);
}
