// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting for good, together, what is past the period of the bin, through the server
//! (docs/specs/catalog/record-bin.md, items 52 to 54).

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_domain::catalog::ItemId;

use super::bin_pages::{BIN, delete_record, stocked};
use super::bin_period::{age, choose, says};
use super::first_item;
use crate::{assert_status, csrf, open, request, sign_in, start, submit};

const PAST: &str = "/equipe/acervo/lixeira/fora-do-prazo";

/// A library with two deletions 40 days old, an Item of a record and then the record with
/// its other Items, and who chooses the period and may delete for good (`fim`).
fn two_deletions(data: &Path) {
    stocked(data);
    let item = first_item(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "fim".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(
                [
                    Permission::StaffInterface,
                    Permission::CatalogPolicy,
                    Permission::PurgeBin,
                ]
                .into(),
            ),
        }),
    );
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::DeleteItems(ItemDeletion {
            items: vec![ItemId(item)],
            delete_empty: false,
        })),
    );
    store.shutdown().unwrap();
    delete_record(data);
    age(data);
}

fn left(data: &Path) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT (SELECT count(*) FROM deleted_items WHERE image IS NOT NULL)
                  + (SELECT count(*) FROM deleted_instances WHERE image IS NOT NULL)
                  + (SELECT count(*) FROM deleted_works WHERE image IS NOT NULL)",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

/// Posts the confirmation of `shown`, a page read before.
fn confirm(address: SocketAddr, session: &str, shown: &str) -> String {
    let (_, after) = shown.split_once("name=\"ate\" value=\"").unwrap();
    let until = after.split_once('"').unwrap().0;
    request(
        address,
        "POST",
        PAST,
        &format!("{session}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={}&ate={until}", csrf(shown)),
    )
}

#[test]
fn what_is_past_goes_together_and_only_with_the_period_in_force() {
    let data = tempfile::tempdir().unwrap();
    two_deletions(data.path());
    let before = left(data.path());
    let (server, address) = start(data.path());
    let html = format!("{}Accept: text/html\r\n", sign_in(address, "tudo"));
    assert_status(&request(address, "GET", PAST, &html, ""), 403);

    // For ever, nothing is past and nothing is offered.
    let fim = sign_in(address, "fim");
    let nothing = request(address, "GET", PAST, &fim, "");
    says(&nothing, &["No deletion past the period can be deleted"]);
    assert!(!nothing.contains("name=\"ate\""), "{nothing}");
    assert!(!request(address, "GET", BIN, &fim, "").contains(PAST));

    choose(address, &fim, "guarda=dias&dias=30&acao=salvar");
    says(&request(address, "GET", BIN, &fim, ""), &[PAST]);
    assert!(!request(address, "GET", BIN, &html, "").contains(PAST));
    let shown = request(address, "GET", PAST, &fim, "");
    says(
        &shown,
        &[
            "2 deletions past the period can be deleted for good.",
            "Nobody will be able to bring this back",
            "Look at the list first",
        ],
    );
    let form = "Content-Type: application/x-www-form-urlencoded\r\n";
    let post = |session: &str, body: &str| {
        request(address, "POST", PAST, &format!("{session}{form}"), body)
    };
    assert_status(&post(&fim, "csrf=wrong&ate=2030-01-01"), 403);
    assert_status(&post(&fim, &format!("csrf={}&ate=x", csrf(&shown))), 400);

    // Someone made the period longer after the page was read: nothing goes.
    choose(address, &fim, "guarda=dias&dias=60&acao=salvar");
    says(
        &confirm(address, &fim, &shown),
        &["No deletion past the period can be deleted"],
    );
    assert_eq!(left(data.path()), before);

    choose(address, &fim, "guarda=dias&dias=30&acao=salvar");
    let shown = request(address, "GET", PAST, &fim, "");
    let done = confirm(address, &fim, &shown);
    assert_status(&done, 200);
    says(
        &done,
        &[
            "Gone from the bin: 1 ",
            "No deletion past the period can be",
        ],
    );
    assert!(!done.contains("name=\"ate\""), "{done}");
    assert_eq!(left(data.path()), 0);
    // Each went as if deleted for good by hand.
    let commands: i64 = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit_log a JOIN staff_accounts s ON s.id = a.actor
             WHERE a.kind = 'catalog.purge_deletion' AND s.login = 'fim'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(commands, 2);
    drop(server);
}

#[test]
fn what_another_one_needs_stays_and_is_counted() {
    let data = tempfile::tempdir().unwrap();
    two_deletions(data.path());
    // The Item went before the bin kept images, and its record can still take it back.
    let item: i64 = {
        let connection = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        connection
            .execute(
                "UPDATE deleted_items SET image = NULL
                 WHERE audit_seq = (SELECT min(audit_seq) FROM deleted_items)",
                [],
            )
            .unwrap()
            .try_into()
            .unwrap()
    };
    assert_eq!(item, 1);
    let before = left(data.path());
    let (server, address) = start(data.path());
    let fim = sign_in(address, "fim");
    choose(address, &fim, "guarda=dias&dias=30&acao=salvar");
    let shown = request(address, "GET", PAST, &fim, "");
    says(
        &shown,
        &[
            "1 deletion past the period can be deleted for good.",
            "1 other line was deleted before the bin existed",
        ],
    );
    let done = confirm(address, &fim, &shown);
    says(&done, &["1 deletion stayed, because another one"]);
    assert!(!done.contains("Gone from the bin"), "{done}");
    assert!(!done.contains("name=\"ate\""), "{done}");
    assert_eq!(left(data.path()), before);
    drop(server);
}
