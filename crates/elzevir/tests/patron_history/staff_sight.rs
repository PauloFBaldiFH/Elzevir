// SPDX-License-Identifier: GPL-3.0-or-later
//! What of a patron the library lets the staff see (docs/specs/circulation/patrons.md, item
//! 8a; docs/specs/circulation/lgpd.md, item 55; evolution roadmap item W4-18): the contacts
//! behind a logged button, and the reading history of who keeps one.

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::commands::WriteCommand;
use elzevir_app::staff::Permission;

use super::super::{
    StaffCommand, assert_status, csrf, hash_password, late_return, library, open, request, sign_in,
    start, stock, submit, with_split_out,
};
use super::reading_history::{consents, more_returns, no_store};

const CHOICES: &str = "/equipe/admin/escolhas";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

/// `pri` works at the desk, sees what is private of patrons and sets the privacy policy.
fn with_privacy(data: &Path) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "pri".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(
                [
                    Permission::StaffInterface,
                    Permission::OperateDesk,
                    Permission::PatronPrivacy,
                    Permission::PrivacyPolicy,
                ]
                .into(),
            ),
        }),
    );
    store.shutdown().unwrap();
}

/// Saves `value` as the library's answer to `choice`, over the row at `version`.
fn choose(address: SocketAddr, who: &str, (choice, value): (&str, &str), version: u32) {
    let page = request(address, "GET", CHOICES, who, "");
    let token = csrf(&page);
    let body =
        format!("csrf={token}&row_version={version}&choice={choice}&action=save&value={value}");
    let saved = request(address, "POST", CHOICES, &format!("{who}{FORM}"), &body);
    assert_status(&saved, 303);
}

/// How many lines of `kind` the log has.
fn logged(data: &Path, kind: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = ?1",
            [kind],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn hidden_contacts_show_by_a_button_that_is_logged() {
    const EMAIL: &str = "ana@example.org";
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    with_privacy(data.path());
    let (_server, address) = start(data.path());
    let (pri, cat) = (sign_in(address, "pri"), sign_in(address, "cat"));
    let record = format!("/equipe/leitores/{ana}");
    let show = format!("formaction=\"{record}/contatos\" formnovalidate>Show contacts<");

    // As it was until the library chooses.
    let page = request(address, "GET", &record, &pri, "");
    assert!(page.contains(EMAIL) && !page.contains(&show), "{page}");

    choose(
        address,
        &pri,
        ("staff.privacy.hide_patron_contacts", "yes"),
        1,
    );
    let page = request(address, "GET", &record, &pri, "");
    assert_status(&page, 200);
    assert!(!page.contains(EMAIL) && page.contains(&show), "{page}");
    assert_eq!(logged(data.path(), "patrons.reveal_contacts"), 0);

    let press = |who: &str, token: &str| {
        let body = format!("csrf={token}&barcode=&desk=1");
        let path = format!("{record}/contatos");
        request(address, "POST", &path, &format!("{who}{FORM}"), &body)
    };
    assert_status(&press(&pri, "forged"), 403);
    assert_status(&press(&cat, "forged"), 403);
    assert_eq!(logged(data.path(), "patrons.reveal_contacts"), 0);
    let shown = press(&pri, csrf(&page));
    assert_status(&shown, 200);
    assert!(shown.contains(EMAIL) && !shown.contains(&show), "{shown}");
    // The ID number stays masked: each is asked for by itself.
    assert!(shown.contains("***.982.247-**"), "{shown}");
    assert!(no_store(&shown), "{shown}");
    assert_eq!(logged(data.path(), "patrons.reveal_contacts"), 1);
    let history = request(address, "GET", &format!("{record}/historico"), &pri, "");
    assert!(history.contains("Contacts shown"), "{history}");
}

#[test]
fn the_staff_read_a_consented_history_only_where_the_library_lets_them() {
    const OPENED: &str = "patrons.view_reading_history";
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    with_privacy(data.path());
    consents(data.path(), ana);
    late_return(data.path(), ana);
    more_returns(data.path());
    let (_server, address) = start(data.path());
    let (pri, cir) = (sign_in(address, "pri"), sign_in(address, "cir"));
    let record = format!("/equipe/leitores/{ana}");
    let readings = format!("{record}/leituras");
    let link = format!("href=\"{readings}\"");

    // A new library starts with it closed, as it was: Koha's default would open it.
    let page = request(address, "GET", &record, &pri, "");
    assert!(!page.contains(&link), "{page}");
    let closed = request(address, "GET", &readings, &pri, "");
    assert_status(&closed, 403);
    assert!(
        closed.contains("does not show the reading history") && !closed.contains("Dom Casmurro"),
        "{closed}"
    );
    assert_eq!(logged(data.path(), OPENED), 0);

    choose(address, &pri, ("staff.privacy.staff_see_history", "yes"), 1);
    let page = request(address, "GET", &record, &pri, "");
    assert!(page.contains(&link), "{page}");
    let first = request(address, "GET", &readings, &pri, "");
    assert_status(&first, 200);
    assert!(
        first.contains("25 returned loans · Page 1 of 2") && first.contains("Dom Casmurro"),
        "{first}"
    );
    assert!(no_store(&first), "{first}");
    let next = format!("href=\"{readings}?ordem=data&#38;pagina=2\" rel=\"next\"");
    assert!(first.contains(&next), "{first}");
    let none = request(address, "GET", &format!("{readings}?busca=zzz"), &pri, "");
    assert!(
        none.contains("No returned loan holds these words."),
        "{none}"
    );
    assert_eq!(logged(data.path(), OPENED), 2);

    // The desk alone does not open it: it takes the permission of patron privacy.
    let page = request(address, "GET", &record, &cir, "");
    assert!(!page.contains(&link), "{page}");
    assert_status(&request(address, "GET", &readings, &cir, ""), 403);

    // Who keeps no history has none to show, whatever the library chose.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE patrons SET reading_history = 0 WHERE id = ?1",
            [ana],
        )
        .unwrap();
    let page = request(address, "GET", &record, &pri, "");
    assert!(!page.contains(&link), "{page}");
    let kept_none = request(address, "GET", &readings, &pri, "");
    assert_status(&kept_none, 200);
    assert!(
        kept_none.contains("does not keep a reading history")
            && !kept_none.contains("Dom Casmurro"),
        "{kept_none}"
    );
    assert_eq!(logged(data.path(), OPENED), 2);
}
