// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting a record made by mistake from the edit form (docs/specs/circulation/lgpd.md,
//! items 46 and 47; evolution roadmap item W2-27).

use super::{assert_status, csrf, library, request, sign_in, start};

const DELETE_BUTTON: &str = "Delete record</button>";

#[test]
fn a_record_made_by_mistake_is_deleted_from_the_edit_form() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (server, address) = start(data.path());
    let lei = sign_in(address, "lei");
    let cir = sign_in(address, "cir");
    let edit = format!("/equipe/leitores/{ana}/editar");
    let action = format!("/equipe/leitores/{ana}/apagar");
    let page = request(address, "GET", &edit, &lei, "");
    assert!(page.contains(&format!("action=\"{action}\"")), "{page}");
    assert!(page.contains("Delete a record made by mistake") && page.contains(DELETE_BUTTON));
    let token = csrf(&page).to_owned();
    let post = |who: &str, body: &str| {
        request(
            address,
            "POST",
            &action,
            &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}{body}"),
        )
    };
    // Without the permission, with another token and without the box, nothing happens.
    assert_status(&post(&cir, "&confirm=1"), 403);
    assert_status(&post(&lei, "x&confirm=1"), 403);
    let unconfirmed = post(&lei, "");
    assert_status(&unconfirmed, 422);
    assert!(unconfirmed.contains("Tick the box to confirm.") && unconfirmed.contains("Silva"));

    // Something happens with the record after the form was read: the button is gone, the
    // page names it and points to the other way.
    let database = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    database
        .execute(
            "INSERT INTO suggestions (patron_id, title, status, suggested_on)
             VALUES (?1, 'Um livro', 'pending', '2026-12-01')",
            [ana],
        )
        .unwrap();
    let refused = post(&lei, "&confirm=1");
    assert_status(&refused, 422);
    for told in [
        "The record was not deleted, because it has movement.",
        "no setting changes this data protection rule",
        "<li>requests by the patron:",
        "use Anonymize",
    ] {
        assert!(refused.contains(told), "{told}: {refused}");
    }
    let page = request(address, "GET", &edit, &lei, "");
    assert!(!page.contains(DELETE_BUTTON) && !page.contains(&action));
    assert!(page.contains("<li>requests by the patron:") && page.contains("Anonymize patron"));

    database.execute("DELETE FROM suggestions", []).unwrap();
    let done = post(&lei, "&confirm=1");
    assert_status(&done, 303);
    assert!(done.contains("location: /equipe/leitores?apagado=1"));
    assert!(
        request(address, "GET", "/equipe/leitores?apagado=1", &lei, "")
            .contains("The record was deleted.")
    );
    for path in [
        format!("/equipe/leitores/{ana}"),
        format!("/equipe/leitores/{ana}/historico"),
    ] {
        assert_status(&request(address, "GET", &path, &cir, ""), 404);
    }
    assert_status(&request(address, "GET", &edit, &lei, ""), 404);
    assert!(!request(address, "GET", "/equipe/leitores?q=silva", &cir, "").contains("Silva, Ana"));
    assert_status(&post(&lei, "&confirm=1"), 404);
    drop(server);
}
