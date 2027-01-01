// SPDX-License-Identifier: GPL-3.0-or-later
//! What another system reads by the staff API, through the running server
//! (docs/specs/operations/staff-api.md, items 12, 17 to 20, 23 and 27): the test is the other
//! system, with an account that reaches one branch. Everybody is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration helpers fail the test on error, and a missing JSON key reads as null"
)]

mod common;
#[path = "../../elzevir-web/tests/contract/mod.rs"]
#[expect(dead_code, reason = "only the check against a schema is used here")]
mod contract;
#[expect(dead_code, reason = "nothing starts again in these tests")]
mod other_system;
mod running_server;

use elzevir_app::staff::Permission;
use other_system::{CPF, Library, read};
use serde_json::json;

const PATRONS: &str = "/api/v1/staff/patrons";
const PATRON: &str = "/api/v1/staff/patrons/{id}";
const PATRON_LOOKUP: &str = "/api/v1/staff/patrons/lookup";
const ITEM: &str = "/api/v1/staff/items/{id}";
const ITEM_LOOKUP: &str = "/api/v1/staff/items/lookup";
const ITEMS: &str = "/api/v1/staff/instances/{id}/items";

#[test]
fn a_system_reads_the_patrons_it_sees_and_each_reading_is_on_their_record() {
    let library = Library::new(&[Permission::SeePatrons]);
    let near = format!("{PATRONS}/{}", library.near.0);
    let record = library.asks("GET", (PATRON, &near), "", 200);
    let expected = json!({
        "patron": library.near.0, "card": "Z1", "external_id": "ACAD-Z1",
        "surname": "Quintanilha", "first_name": "Zebedeu", "preferred_name": null,
        "branch_id": library.branch.0, "category_id": library.category.0,
        "category": "Estudante", "expires": "2027-01-31", "contacts_hidden": false,
        "restricted": true, "owed": 1847, "fields": [],
    });
    for (name, value) in expected.as_object().unwrap() {
        assert_eq!(&record[name], value, "{name}");
    }
    assert_eq!(record["contacts"]["email"], "zebedeu@example.org");
    // What it never gives (item 20).
    let whole = record.to_string();
    for hidden in ["52998224725", CPF, "note of the staff", "1999-04-03"] {
        assert!(!whole.contains(hidden), "{hidden}: {whole}");
    }
    assert!(record["id_number"].is_string());
    let answer = library.answers(&library.bearer, "GET", &near, "");
    assert!(
        running_server::header(&answer, "etag").is_some(),
        "{answer}"
    );
    assert_eq!(library.opened(library.near), 2);

    // The three numbers, compared whole, each find the same person.
    for sent in [
        json!({"card": "Z1"}),
        json!({"external_id": "ACAD-Z1"}),
        json!({"id_number": CPF}),
        json!({"id_number": "52998224725"}),
    ] {
        assert_eq!(library.finds(&sent, 200), record, "{sent}");
    }
    library.finds(&json!({"card": "Z"}), 404);
    library.finds(&json!({"card": "Z1", "external_id": "ACAD-Z1"}), 400);
    library.finds(&json!({"surname": "Quintanilha"}), 400);
    assert_eq!(library.opened(library.near), 6);

    // The one of another branch is as absent as the one that does not exist.
    let far = format!("{PATRONS}/{}", library.far.0);
    let absent = json!({"error": "not_found"});
    for path in [far, format!("{PATRONS}/999"), format!("{PATRONS}/none")] {
        assert_eq!(library.asks("GET", (PATRON, &path), "", 404), absent);
    }
    assert_eq!(library.finds(&json!({"card": "Z2"}), 404), absent);
    assert_eq!(library.opened(library.far), 0);

    // The call on record names the patron it opened, and never what was asked.
    let kept: (String, i64) = library
        .database()
        .query_row(
            "SELECT path, (SELECT count(*) FROM system_calls WHERE path LIKE '%Z1%')
             FROM system_calls WHERE path LIKE '%lookup' LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(kept, (PATRON_LOOKUP.to_owned(), 0));

    // Without the permission, it is told which one is missing.
    for (method, path) in [("GET", PATRONS), ("GET", &near), ("POST", PATRON_LOOKUP)] {
        let answer = library.answers(&library.without_patrons, method, path, "{}");
        assert!(answer.starts_with("HTTP/1.0 403 "), "{answer}");
        assert_eq!(read(&answer)["permission"], "see_patrons");
    }
}

#[test]
fn the_list_has_only_numbers_and_only_the_patrons_in_sight() {
    let library = Library::new(&[Permission::SeePatrons]);
    let page = |asked: &str, status| {
        let path = format!("{PATRONS}{asked}");
        library.asks("GET", (PATRONS, &path), "", status)
    };
    let all = page("", 200);
    assert_eq!(
        (&all["total"], &all["has_next"]),
        (&json!(1), &json!(false))
    );
    assert_eq!(all["patrons"][0]["card"], "Z1");
    assert!(!all.to_string().contains("Quintanilha"), "{all}");
    assert_eq!(library.opened(library.near), 1);
    // Asking for the other branch does not show it.
    for nobody in [
        format!("?branch_id={}", library.branch.0 + 1),
        "?ends_until=2027-01-30".to_owned(),
        "?ends_from=2027-02-01".to_owned(),
        "?category_id=999".to_owned(),
        "?page=2".to_owned(),
    ] {
        assert_eq!(page(&nobody, 200)["patrons"], json!([]), "{nobody}");
    }
    let day = "?ends_from=2027-01-31&ends_until=2027-01-31&per_page=1";
    assert_eq!(page(day, 200)["patrons"], all["patrons"]);
    for wrong in ["?per_page=101", "?page=0", "?ends_from=soon", "?name=Silva"] {
        page(wrong, 400);
    }
    assert_eq!(library.opened(library.near), 2);
    assert_eq!(library.opened(library.far), 0);
}

#[test]
fn a_system_knows_where_each_item_is_and_not_who_has_it() {
    let library = Library::new(&[Permission::SeePatrons]);
    let item = |id: i64, status| {
        let path = format!("/api/v1/staff/items/{id}");
        library.asks("GET", (ITEM, &path), "", status)
    };
    let lent = item(1, 200);
    assert_eq!(lent["status"], "on_loan");
    assert_eq!(
        (&lent["due"], &lent["available"]),
        (&json!("2099-12-15"), &json!(false))
    );
    let sent = json!({"barcode": "A/1 ç"}).to_string();
    let held = library.asks("POST", (ITEM_LOOKUP, ITEM_LOOKUP), &sent, 200);
    assert_eq!(held, item(2, 200));
    assert_eq!((&held["item"], &held["holds"]), (&json!(2), &json!(1)));
    assert_eq!(held["public"], true);
    assert!(held["branch_id"].is_i64());

    let path = format!("/api/v1/staff/instances/{}/items", held["instance"]);
    let of_record = library.asks("GET", (ITEMS, &path), "", 200);
    let items = of_record["items"].as_array().unwrap();
    assert!(items.contains(&held));
    // An Item the public does not see is there for the system, which is told so.
    library
        .database()
        .execute(
            "UPDATE instances SET opac_hidden = 1 WHERE id = ?1",
            [held["instance"].as_i64()],
        )
        .unwrap();
    assert_eq!(item(2, 200)["public"], false);

    item(999_999, 404);
    for (method, as_written, path, sent, status) in [
        (
            "POST",
            ITEM_LOOKUP,
            ITEM_LOOKUP,
            r#"{"barcode": "none"}"#,
            404,
        ),
        ("POST", ITEM_LOOKUP, ITEM_LOOKUP, "{}", 400),
        (
            "GET",
            ITEMS,
            "/api/v1/staff/instances/999999/items",
            "",
            404,
        ),
    ] {
        library.asks(method, (as_written, path), sent, status);
    }
    // Any account reads it, also one with no permission at all.
    let answer = library.answers(&library.without_patrons, "GET", "/api/v1/staff/items/1", "");
    assert_eq!(read(&answer), lent);
}
