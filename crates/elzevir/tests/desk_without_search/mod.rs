// SPDX-License-Identifier: GPL-3.0-or-later
//! The desk works by barcode with the search index gone
//! (docs/specs/operations/system-health.md, item 17).

use super::*;

/// Every index the server keeps is under this folder.
fn delete_the_index(data: &Path) {
    let index = data.join("index");
    assert!(index.join("meta.json").exists(), "the index is elsewhere");
    std::fs::remove_dir_all(index).unwrap();
}

/// Lends, renews and returns the Item "0001" at Ana's branch.
fn lend_renew_and_return(address: SocketAddr, ana: i64) {
    let session = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &session, "");
    assert_status(&page, 200);
    let token = csrf(&page).to_owned();
    let form = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    let action = format!("{record}/circulacao");
    let post = |path: &str, body: &str| {
        let body = format!("csrf={token}&desk=1&{body}");
        request(address, "POST", path, &form, &body)
    };
    let lent = post(&action, "op=lend&barcode=0001");
    assert_status(&lent, 200);
    assert!(lent.contains("Lent until"), "{lent}");
    let renewed = post(&action, "op=renew%3A0001&barcode=");
    assert_status(&renewed, 200);
    let back = post("/equipe/circulacao/devolucao", "barcode=0001");
    assert_status(&back, 200);
    assert!(back.contains("Returned: 0001."), "{back}");
}

/// The loans out, and the loans returned with their renewals.
fn loans(data: &Path) -> (i64, i64, i64) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT (SELECT count(*) FROM loans), count(*), coalesce(sum(renewals), 0)
             FROM returned_loans",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
}

#[test]
fn the_desk_lends_renews_and_returns_with_the_index_deleted() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("renewalsallowed".to_owned(), Some("3".to_owned())),
                ("renewalperiod".to_owned(), Some("7".to_owned())),
            ],
        })),
    );
    store.shutdown().unwrap();

    // Deleted under a server that is on.
    let (server, address) = start(data.path());
    delete_the_index(data.path());
    lend_renew_and_return(address, ana);
    assert_eq!(loans(data.path()), (0, 1, 1));
    drop(server);

    // And before it starts: it is filled again while the desk works.
    drop(std::fs::remove_dir_all(data.path().join("index")));
    let (_server, address) = start(data.path());
    lend_renew_and_return(address, ana);
    assert_eq!(loans(data.path()), (0, 2, 2));
}
