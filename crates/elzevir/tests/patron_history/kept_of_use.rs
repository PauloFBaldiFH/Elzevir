// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library keeps of the use of its patrons beyond the reading history
//! (docs/specs/circulation/lgpd.md, items 56 to 64; evolution roadmap item W4-18): who
//! returned an Item last, and the last day each patron was active.

use std::path::Path;

use elzevir_app::commands::WriteCommand;
use elzevir_app::staff::Permission;

use super::super::{
    StaffCommand, assert_status, hash_password, late_return, library, open, patron_sign_in,
    request, sign_in, start, start_with_password, stock, submit,
};

/// The library's answer, before the server starts.
fn answers(data: &Path, column: &str, value: &str) {
    let changed = rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            &format!("UPDATE circulation_settings SET {column} = ?1"),
            [value],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

/// `bal` works behind the desk and does not see patrons.
fn with_back_office(data: &Path) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "bal".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::CirculationBackOffice,
            ]
            .into(),
        }),
    );
    store.shutdown().unwrap();
}

#[test]
fn the_item_names_who_returned_it_last_and_the_patron_is_told() {
    const ITEM: &str = "/equipe/circulacao/exemplar?codigo=0001";
    const TOLD: &str = "Whoever returned an item last is noted on it";
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    with_back_office(data.path());
    answers(data.path(), "last_borrowers", "1");
    late_return(data.path(), ana);
    let (_server, address) = start_with_password(data.path(), ana);
    let (cir, bal) = (sign_in(address, "cir"), sign_in(address, "bal"));

    let page = request(address, "GET", ITEM, &cir, "");
    assert_status(&page, 200);
    let link = format!("<dt>Last returned by</dt><dd><a href=\"/equipe/leitores/{ana}\">");
    assert!(page.contains(&link), "{page}");
    let page = request(address, "GET", ITEM, &bal, "");
    assert_status(&page, 200);
    assert!(
        page.contains("0001") && !page.contains("Last returned by"),
        "{page}"
    );

    // Ana keeps no reading history, and her account says that this is kept all the same.
    let patron = patron_sign_in(address);
    let page = request(address, "GET", "/conta/privacidade", &patron, "");
    assert_status(&page, 200);
    assert!(
        page.contains(TOLD)
            && page.contains("Items on which you are noted as one of the last to return them"),
        "{page}"
    );
}

#[test]
fn signing_in_keeps_the_day_where_the_library_counts_it_and_the_patron_is_told() {
    const TOLD: &str = "The library keeps the last day you used it";
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let record = format!("/equipe/leitores/{ana}");
    {
        let (_server, address) = start_with_password(data.path(), ana);
        let (patron, cir) = (patron_sign_in(address), sign_in(address, "cir"));
        let page = request(address, "GET", "/conta/privacidade", &patron, "");
        assert!(!page.contains(TOLD), "{page}");
        let page = request(address, "GET", &record, &cir, "");
        assert!(!page.contains("Last active on"), "{page}");
    }
    answers(data.path(), "patron_activity", "login");
    let (_server, address) = start(data.path());
    let (patron, cir) = (patron_sign_in(address), sign_in(address, "cir"));
    let page = request(address, "GET", "/conta/privacidade", &patron, "");
    assert!(page.contains(TOLD), "{page}");
    // The day is written behind the sign-in: the first page after it may come before.
    let shown = (0..50).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        request(address, "GET", &record, &cir, "").contains("Last active on")
    });
    assert!(shown);
}
