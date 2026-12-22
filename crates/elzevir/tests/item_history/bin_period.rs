// SPDX-License-Identifier: GPL-3.0-or-later
//! How long the bin keeps what was deleted, through the server
//! (docs/specs/catalog/record-bin.md, section 8): the choice, its preview and its undo, and
//! what past the period shows in the bin and on the Catalog page.

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password, with_split_out};

use super::bin_pages::{BIN, delete_record, stocked};
use crate::{assert_status, csrf, open, request, sign_in, start, submit};

pub(super) const PAGE: &str = "/equipe/admin/lixeira";
const CATALOG: &str = "/equipe/modulo/catalogo";

/// A library whose only record was deleted 40 days ago, and who administers it and may
/// delete records (`adm`).
fn aged(data: &Path) {
    stocked(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "adm".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(
                [
                    Permission::StaffInterface,
                    Permission::CatalogPolicy,
                    Permission::DeleteRecords,
                ]
                .into(),
            ),
        }),
    );
    store.shutdown().unwrap();
    delete_record(data);
    age(data);
}

/// Dates everything in the bin 40 days ago.
pub(super) fn age(data: &Path) {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    for table in ["deleted_works", "deleted_instances", "deleted_items"] {
        connection
            .execute(
                &format!(
                    "UPDATE {table} SET deleted_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-40 days')"
                ),
                [],
            )
            .unwrap();
    }
}

/// The version of the settings the page shows.
fn version(page: &str) -> String {
    let (_, after) = page.split_once("name=\"row_version\" value=\"").unwrap();
    after.split_once('"').unwrap().0.to_owned()
}

/// Posts the form, over the version the page shows now.
pub(super) fn choose(address: SocketAddr, session: &str, fields: &str) -> String {
    let shown = request(address, "GET", PAGE, session, "");
    send(address, session, csrf(&shown), &version(&shown), fields)
}

fn send(address: SocketAddr, session: &str, token: &str, version: &str, fields: &str) -> String {
    request(
        address,
        "POST",
        PAGE,
        &format!("{session}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&row_version={version}&{fields}"),
    )
}

pub(super) fn says(page: &str, texts: &[&str]) {
    for said in texts {
        assert!(page.contains(said), "{said}: {page}");
    }
}

#[test]
fn what_is_past_the_period_is_listed_and_nothing_goes() {
    let data = tempfile::tempdir().unwrap();
    aged(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");

    // Until the library chooses, the bin keeps for ever and nothing waits for review.
    says(
        &request(address, "GET", PAGE, &adm, ""),
        &[
            "In force: for ever, as in a new Koha. The library saved no period.",
            "Nothing is ever past it.",
            "value=\"sempre\" checked",
        ],
    );
    let bin = request(address, "GET", BIN, &adm, "");
    says(&bin, &["Kept in the bin before review: for ever.", PAGE]);
    assert!(!bin.contains("past the period"), "{bin}");
    assert!(!request(address, "GET", CATALOG, &adm, "").contains("past its period"));

    // The preview counts and saves nothing; what was typed stays.
    let preview = choose(address, &adm, "guarda=dias&dias=30&acao=previa");
    assert_status(&preview, 200);
    says(
        &preview,
        &[
            "With this period, 1 deletion would be listed for review today.",
            "value=\"30\"",
            "The library saved no period.",
        ],
    );
    let none = choose(address, &adm, "guarda=dias&dias=60&acao=previa");
    says(&none, &["no deletion would be listed for review today"]);

    let saved = choose(address, &adm, "guarda=dias&dias=30&acao=salvar");
    assert_status(&saved, 303);
    says(&saved, &["/equipe/admin/lixeira?feito=salvo"]);
    says(
        &request(address, "GET", PAGE, &adm, ""),
        &[
            "In force: 30 days, saved by the library.",
            "1 deletion is past it now.",
            "from nothing saved (for ever, as in Koha) to 30 days.",
        ],
    );

    // The Catalog page counts it and opens the bin with only it; who may not change the
    // period does not see where.
    let hub = request(address, "GET", CATALOG, &adm, "");
    says(&hub, &["Bin: 1 deletion past its period"]);
    let (_, after) = hub.split_once(&format!("href=\"{BIN}?ate=")).unwrap();
    let filtered = format!("{BIN}?ate={}", after.split_once('"').unwrap().0);
    says(
        &request(address, "GET", &filtered, &adm, ""),
        &["Dom Casmurro", "1 deletion, the newest first"],
    );
    let ite = sign_in(address, "ite");
    let bin = request(address, "GET", BIN, &ite, "");
    says(
        &bin,
        &["1 deletion is past the period.", "before review: 30 days."],
    );
    assert!(!bin.contains(PAGE), "{bin}");
    drop(server);

    // Nothing went by being past the period.
    let left: i64 = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM deleted_instances WHERE image IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, 1);
}

#[test]
fn the_period_is_refused_undone_and_told_in_the_history() {
    let data = tempfile::tempdir().unwrap();
    aged(data.path());
    let (server, address) = start(data.path());
    let html = format!("{}Accept: text/html\r\n", sign_in(address, "tudo"));
    assert_status(&request(address, "GET", PAGE, &html, ""), 403);

    let adm = sign_in(address, "adm");
    for days in ["", "0", "-1", "9.5", "36501", "trinta"] {
        let refused = choose(
            address,
            &adm,
            &format!("guarda=dias&dias={days}&acao=salvar"),
        );
        assert_status(&refused, 422);
        says(&refused, &["Type a whole number of days from 1 to 36500"]);
    }
    assert_status(&choose(address, &adm, "guarda=dias&dias=90"), 400);
    let shown = request(address, "GET", PAGE, &adm, "");
    let (token, old) = (csrf(&shown), version(&shown));
    assert_status(
        &send(address, &adm, "wrong", &old, "guarda=sempre&acao=salvar"),
        403,
    );
    // There is no change to undo yet.
    assert_status(&choose(address, &adm, "acao=desfazer"), 400);

    assert_status(
        &choose(address, &adm, "guarda=dias&dias=90&acao=salvar"),
        303,
    );
    // Someone else read the page before that.
    let stale = send(
        address,
        &adm,
        token,
        &old,
        "guarda=dias&dias=10&acao=salvar",
    );
    assert_status(&stale, 422);
    says(
        &stale,
        &[
            "Someone saved the catalog settings after you opened this page",
            "value=\"90\"",
        ],
    );
    assert_status(&choose(address, &adm, "guarda=sempre&acao=salvar"), 303);
    says(
        &request(address, "GET", PAGE, &adm, ""),
        &[
            "In force: for ever, saved by the library.",
            "from 90 days to for ever",
        ],
    );
    assert_status(&choose(address, &adm, "acao=desfazer"), 303);
    says(
        &request(address, "GET", PAGE, &adm, ""),
        &["In force: 90 days", "from for ever to 90 days"],
    );
    let reset = choose(address, &adm, "acao=padrao");
    says(&reset, &["feito=padrao"]);
    let shown = request(address, "GET", PAGE, &adm, "");
    says(&shown, &["The library saved no period."]);
    assert!(!shown.contains("value=\"padrao\""), "{shown}");

    let history = request(address, "GET", "/equipe/admin/catalogo/historico", &adm, "");
    says(
        &history,
        &[
            "4 entries, page 1 of 1, newest first.",
            "before listing it for review? 90 days",
            "before listing it for review? nothing saved (for ever, as in Koha)",
        ],
    );
    drop(server);
}

#[test]
fn deleting_for_good_by_itself_is_a_choice_that_can_be_undone() {
    let data = tempfile::tempdir().unwrap();
    aged(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let shown = request(address, "GET", PAGE, &adm, "");
    says(
        &shown,
        &[
            "name=\"sozinha\" value=\"nao\" checked",
            "It starts one day after the last change on this page",
        ],
    );
    assert!(!shown.contains("desfazer-sozinha"), "{shown}");
    for wrong in ["acao=salvar-sozinha", "acao=desfazer-sozinha"] {
        assert_status(&choose(address, &adm, wrong), 400);
    }
    choose(address, &adm, "guarda=dias&dias=30&acao=salvar");
    let on = choose(address, &adm, "sozinha=sim&acao=salvar-sozinha");
    assert_status(&on, 303);
    says(&on, &["feito=sozinha"]);
    says(
        &request(address, "GET", &format!("{PAGE}?feito=sozinha"), &adm, ""),
        &[
            "From tomorrow on, what is past the period is deleted for good once a day.",
            "name=\"sozinha\" value=\"sim\" checked",
            "from No to Yes.",
            // The period and its own last change are as they were.
            "In force: 30 days, saved by the library.",
            "(for ever, as in Koha) to 30 days.",
        ],
    );
    says(
        &request(address, "GET", BIN, &adm, ""),
        &["Kept in the bin, then deleted for good by itself: 30 days."],
    );
    let off = choose(address, &adm, "acao=desfazer-sozinha");
    says(&off, &["feito=revisao"]);
    let bin = request(address, "GET", BIN, &adm, "");
    says(&bin, &["Kept in the bin before review: 30 days."]);
    says(
        &request(address, "GET", "/equipe/admin/catalogo/historico", &adm, ""),
        &[
            "3 entries",
            "by itself, what is past the period? Yes",
            "by itself, what is past the period? No",
        ],
    );
    drop(server);
}
