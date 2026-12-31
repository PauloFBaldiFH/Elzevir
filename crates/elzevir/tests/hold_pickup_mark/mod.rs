// SPDX-License-Identifier: GPL-3.0-or-later
//! A branch that takes no holds for pickup is offered nowhere, and refuses the hold however
//! it is asked for: at the desk, on the OPAC and through the API
//! (docs/specs/circulation/holds.md, item 5b).

use elzevir_app::registries::RegistryChange;

use super::*;

const MARK: &str = "name=\"hold_pickup\" value=\"1\"";

/// "Depósito", a storage room, beside the two branches of the fixture.
const ROOM: BranchId = BranchId(3);

/// The library of the fixture with its storage room, and Ana's id.
fn with_a_storage_room(data: &Path) -> i64 {
    let ana = hold_last_day::taking_holds(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "DEP".to_owned(),
            name: "Depósito".to_owned(),
        }])),
    );
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::ChangeRegistry(RegistryChange::HoldPickup {
            branch: ROOM,
            taken: false,
        })),
    );
    store.shutdown().unwrap();
    ana
}

/// The options of the pickup field of a page.
fn offered(page: &str) -> &str {
    let (_, field) = page.split_once("name=\"pickup\"").unwrap();
    field.split_once("</select>").unwrap().0
}

#[test]
fn a_branch_without_the_mark_is_offered_nowhere_and_refuses_the_hold() {
    let data = tempfile::tempdir().unwrap();
    let ana = with_a_storage_room(data.path());
    let (_server, address) = start_with_password(data.path(), ana);

    // At the desk: the branch is still a desk, and no place to pick a hold up.
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert!(page.contains("Depósito"), "{page}");
    assert!(
        offered(&page).contains("value=\"1\"") && !offered(&page).contains("Depósito"),
        "{page}"
    );
    let token = csrf(&page).to_owned();
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let refused = request(
        address,
        "POST",
        &format!("{record}/reservas"),
        &form,
        &format!("csrf={token}&desk=1&barcode=0001&level=record&pickup=3&op=place"),
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("No hold is picked up at this branch. Source: the mark of the branch"),
        "{refused}"
    );

    // On the OPAC.
    let patron = patron_sign_in(address);
    let page = "/conta/reservar/1";
    let form = request(address, "GET", page, &patron, "");
    assert!(
        offered(&form).contains("value=\"1\"") && !offered(&form).contains("Depósito"),
        "{form}"
    );
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let refused = request(
        address,
        "POST",
        page,
        &headers,
        &format!("csrf={}&pickup=3", csrf(&form)),
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("No hold is picked up at that library; choose another."),
        "{refused}"
    );

    // Through the API.
    let token = api_token(address);
    let (status, _, refused) = api(
        address,
        "POST",
        "/api/v1/patron/holds",
        "/api/v1/patron/holds",
        Some(token.as_str()),
        r#"{"instance": 1, "pickup": 3}"#,
    );
    assert_eq!((status, &refused["reason"]), (409, &"pickup".into()));

    // The other branch takes the hold as before.
    let form = request(address, "GET", page, &patron, "");
    let placed = request(
        address,
        "POST",
        page,
        &headers,
        &format!("csrf={}&pickup=1", csrf(&form)),
    );
    assert_status(&placed, 303);
}

#[test]
fn the_mark_is_on_the_page_of_the_branches_and_gives_the_branch_back() {
    let data = tempfile::tempdir().unwrap();
    let ana = with_a_storage_room(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let cat = sign_in(address, "cat");
    let path = "/equipe/admin/cadastros";
    let page = request(address, "GET", path, &cat, "");
    let ticked = |page: &str| {
        page.split(MARK)
            .skip(1)
            .map(|after| after.starts_with(" checked"))
            .collect::<Vec<_>>()
    };
    assert_eq!(ticked(&page), [true, true, false], "{page}");
    let headers = format!("{cat}Content-Type: application/x-www-form-urlencoded\r\n");
    let save = |mark: &str| {
        let body = format!(
            "csrf={}&list=branches&id=3&action=hold-pickup{mark}",
            csrf(&page)
        );
        assert_status(&request(address, "POST", path, &headers, &body), 303);
        ticked(&request(address, "GET", path, &cat, ""))
    };
    assert_eq!(save("&hold_pickup=1"), [true, true, true]);
    let patron = patron_sign_in(address);
    let form = request(address, "GET", "/conta/reservar/1", &patron, "");
    assert!(offered(&form).contains("Depósito"), "{form}");
    assert_eq!(save(""), [true, true, false]);
}
