// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff profiles and patron categories a kind of library starts from
//! (docs/specs/operations/library-profiles.md, items 22 to 27).

use super::*;

const PEOPLE: &str = "/equipe/admin/perfil-da-biblioteca/cadastros";

/// Posts the marked names as `session`.
fn create(address: SocketAddr, session: &str, page: &str, names: &[&str]) -> String {
    let token = csrf(page);
    let mut fields = vec![("csrf", token.as_str()), ("perfil", "public")];
    fields.extend(names.iter().map(|name| ("criar", *name)));
    post(address, session, PEOPLE, &fields)
}

/// What is marked becomes ordinary records of the library, with their History; nothing else
/// is created, and a name in use is not offered again.
#[test]
fn a_library_creates_the_profiles_and_categories_it_marks() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let people = sign_in(address, "people");
    let get = |path: &str| request(address, "GET", path, &people, "");
    let page = get(&format!("{PEOPLE}?perfil=public"));
    assert_status(&page, 200);
    assert_says(
        &page,
        &[
            "Volunteer",
            "Network coordination",
            "Enrolled for 24 months.",
            "A guarantor may answer for the patron.",
            "Give it with care",
        ],
    );
    let form = page.split_once("<h1>").unwrap().1;
    assert!(!form.contains(" checked>"), "nothing comes marked");

    let none = create(address, &people, &page, &[]);
    assert_status(&none, 422);
    assert_says(&none, &["Nothing was marked"]);

    let marked = ["staff:desk", "category:child"];
    assert_status(&create(address, &people, &page, &marked), 303);
    let after = get(&format!("{PEOPLE}?perfil=public&feito=criados"));
    assert_says(&after, &["Created.", "already has one with this name"]);
    assert!(!after.contains("value=\"staff:desk\""), "{after}");
    assert!(after.contains("value=\"staff:volunteer\""), "{after}");
    let profiles = get("/equipe/admin/perfis");
    assert_says(&profiles, &["Desk"]);
    assert!(!profiles.contains("Volunteer"), "{profiles}");
    let categories = get("/equipe/leitores/categorias");
    assert_says(&categories, &["Child"]);
    assert!(!categories.contains("Adult"), "{categories}");

    // The same form again: the first name is in use, and what came after it is not created.
    let again = ["staff:desk", "category:adult"];
    let refused = create(address, &people, &page, &again);
    assert_status(&refused, 409);
    assert_says(&refused, &["was not created", "is already called"]);
    assert!(!get("/equipe/leitores/categorias").contains("Adult"));
    drop(server);
}

/// Each one needs the permission of its own page.
#[test]
fn an_account_creates_only_what_its_own_pages_let_it() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let policy = sign_in(address, "policy");
    assert_status(&request(address, "GET", PEOPLE, &policy, ""), 403);
    let registrar = sign_in(address, "registrar");
    let page = request(address, "GET", PEOPLE, &registrar, "");
    assert_status(&page, 200);
    assert_says(&page, &["Needs the permission Staff profiles and accounts"]);
    assert!(!page.contains("value=\"staff:desk\""), "{page}");
    let forged = create(
        address,
        &registrar,
        &page,
        &["category:adult", "staff:desk"],
    );
    assert_status(&forged, 403);
    let page = request(address, "GET", PEOPLE, &registrar, "");
    assert!(page.contains("value=\"category:adult\""), "{page}");
    assert_status(
        &create(address, &registrar, &page, &["category:adult"]),
        303,
    );
    let foreign = [("csrf", "other"), ("perfil", "public")];
    assert_status(&post(address, &registrar, PEOPLE, &foreign), 403);
    drop(server);
}
