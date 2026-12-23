// SPDX-License-Identifier: GPL-3.0-or-later
//! What the public addresses of a record that was merged into another answer, through the
//! server (docs/specs/catalog/record-merge.md, section 10).

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::block_deletion::EmptiedAbove;
use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::record_merge::{InstanceMerge, ReadInstance, UndoMerge};
use elzevir_domain::catalog::{BatchId, InstanceId, MatchRule};

use super::bin_pages::{delete_record, number};
use super::merge_pages::repeated;
use crate::{assert_status, library, open, request, start, stock, submit};

/// The addresses that show a record.
fn addresses(id: i64) -> [String; 4] {
    [
        format!("/record/{id}"),
        format!("/record/{id}/export?format=ris"),
        format!("/record/{id}/issues"),
        format!("/api/v1/instances/{id}"),
    ]
}

fn write(data: &Path, sql: &str) {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection.execute_batch(sql).unwrap();
}

/// Merges `absorbed` into `kept`, and answers with the batch.
fn merge(data: &Path, absorbed: i64, kept: i64) -> BatchId {
    let read = |id: i64| ReadInstance {
        id: InstanceId(id),
        version: number(
            data,
            &format!("SELECT row_version FROM instances WHERE id = {id}"),
        ),
    };
    let command = InstanceMerge {
        kept: read(kept),
        absorbed: read(absorbed),
        decisions: Vec::new(),
        emptied: Some(EmptiedAbove::Work),
    };
    let store = open(data);
    let done = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::MergeInstances(command)),
    );
    store.shutdown().unwrap();
    let WriteOutput::Catalog(CatalogOutput::Merged(merged)) = done else {
        panic!("expected the merge, got {done:?}");
    };
    merged.batch
}

/// Every address of `from` leads to the same one of `to`, which nothing stores.
fn leads(address: SocketAddr, from: i64, to: i64) {
    for (old, new) in addresses(from).into_iter().zip(addresses(to)) {
        let answer = request(address, "GET", &old, "", "");
        assert_status(&answer, 301);
        let headers = answer.to_ascii_lowercase();
        assert!(
            headers.contains(&format!("location: {new}\r\n")),
            "{answer}"
        );
        assert!(headers.contains("cache-control: no-store"), "{answer}");
    }
}

fn answers(address: SocketAddr, id: i64, status: u16) {
    for path in addresses(id) {
        assert_status(&request(address, "GET", &path, "", ""), status);
    }
}

#[test]
fn the_addresses_of_a_merged_record_lead_to_what_became_of_the_one_that_stayed() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();
    library(data);
    stock(data);
    let first = number(data, "SELECT id FROM instances");
    let second = repeated(data, "0002").0;
    let last = repeated(data, "0003").0;
    // The number it had in Koha is on printed labels and in bookmarks.
    let rule = MatchRule::KohaBiblionumber.code();
    write(
        data,
        &format!("INSERT INTO match_keys (rule, key, instance_id) VALUES ({rule}, '77', {first})"),
    );
    merge(data, first, second);
    let again = merge(data, second, last);

    // Merged into one that was itself merged later: straight to the last one.
    let (server, address) = start(data);
    leads(address, first, last);
    leads(address, second, last);
    let koha = "/cgi-bin/koha/opac-detail.pl?biblionumber=77";
    let koha = request(address, "GET", koha, "", "");
    assert!(
        koha.to_ascii_lowercase()
            .contains(&format!("location: /record/{last}\r\n")),
        "{koha}"
    );
    drop(server);

    // Hidden from the OPAC, the one that stayed is not named.
    write(data, "UPDATE instances SET opac_hidden = 1");
    let (server, address) = start(data);
    answers(address, first, 404);
    drop(server);
    write(data, "UPDATE instances SET opac_hidden = 0");
    // Nor when a rule hides it, for all its copies.
    write(
        data,
        "INSERT INTO opac_item_rules (criterion, value) VALUES ('damaged', 1);
         UPDATE items SET damaged = 1;",
    );
    assert_eq!(number(data, "SELECT id FROM opac_hidden_instances"), last);
    let (server, address) = start(data);
    answers(address, first, 404);
    drop(server);
    write(
        data,
        "DELETE FROM opac_item_rules; UPDATE items SET damaged = 0;",
    );

    // Undone, each number is what it was before that merge.
    let store = open(data);
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::UndoMerge(UndoMerge { batch: again })),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data);
    let page = request(address, "GET", &format!("/record/{second}"), "", "");
    assert_status(&page, 200);
    leads(address, first, second);
    drop(server);

    // The one that stayed was withdrawn: so was what went into it.
    merge(data, last, second);
    assert_eq!(delete_record(data), second);
    let (server, address) = start(data);
    for id in [first, second, last] {
        answers(address, id, 410);
    }
    drop(server);
}
