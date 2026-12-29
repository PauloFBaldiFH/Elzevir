// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the library's profile (docs/specs/operations/library-profiles.md, items 9 to
//! 20).

use super::*;

mod file;
mod people;
mod without_fines;

const PROFILE: &str = "/equipe/admin/perfil-da-biblioteca";

/// The hidden mark of what a preview read.
fn read(page: &str) -> String {
    let (_, rest) = page.split_once("name=\"lido\" value=\"").unwrap();
    rest.split_once('"').unwrap().0.to_owned()
}

/// Every marked box of a preview.
fn marked(page: &str) -> Vec<String> {
    page.split("name=\"marcar\" value=\"")
        .skip(1)
        .filter(|rest| rest.split_once('>').unwrap().0.contains(" checked"))
        .map(|rest| rest.split_once('"').unwrap().0.to_owned())
        .collect()
}

/// Applies the marked answers of the preview `page` with a reason.
fn apply(address: SocketAddr, session: &str, page: &str, reason: &str) -> String {
    let (token, read, marked) = (csrf(page), read(page), marked(page));
    let mut fields = vec![
        ("csrf", token.as_str()),
        ("perfil", "school"),
        ("lido", read.as_str()),
        ("reason", reason),
    ];
    fields.extend(marked.iter().map(|name| ("marcar", name.as_str())));
    post(address, session, PROFILE, &fields)
}

/// The profile shows each change before it happens, leaves what the library decided, is in
/// both Histories, and undoing it gives back what was there.
#[test]
fn a_profile_is_previewed_applied_and_undone() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    let first = get(PROFILE);
    assert_status(&first, 200);
    assert_says(
        &first,
        &["Public library", "School library", "Specialized library"],
    );
    let t = elzevir_web_templates::I18n::english().unwrap();
    assert_says(&first, &[&t.get("profiles-unchecked")]);
    // The library decides one of the questions by itself.
    let token = csrf(&get(PAGE));
    let saved = decide(address, &admin, &token, [KEY, "1", "save", "no", ""]);
    assert_status(&saved, 303);

    let school = format!("{PROFILE}?perfil=school");
    let preview = get(&school);
    assert_status(&preview, 200);
    assert_says(
        &preview,
        &[
            "Your library already decided 1 of them",
            "This profile changes",
            "Current checkouts allowed",
            "no general rule",
            "no librarian of this kind of library has checked them yet",
        ],
    );
    let boxes = marked(&preview);
    assert!(boxes.contains(&"maxissueqty".to_owned()), "{boxes:?}");
    assert!(!boxes.contains(&KEY.to_owned()), "{boxes:?}");

    // Without a reason nothing changes, and what was marked stays marked.
    let silent = apply(address, &admin, &preview, " ");
    assert_status(&silent, 422);
    assert_says(&silent, &["write the reason"]);
    assert_eq!(marked(&silent), boxes);

    let applied = apply(address, &admin, &preview, "New school");
    assert_status(&applied, 303);
    // The same form again is over an older reading.
    assert_status(&apply(address, &admin, &preview, "New school"), 409);
    let page = get(&format!("{PROFILE}?feito=aplicado"));
    assert_says(
        &page,
        &["Profile applied.", "Last profile applied: School library"],
    );
    assert_says(
        &get("/equipe/admin/escolhas/historico"),
        &[
            "Library profile applied: School library",
            "Reason: New school",
            "Current checkouts allowed",
        ],
    );
    assert_says(
        &get("/equipe/admin/regras/historico"),
        &["Library profile applied: School library"],
    );
    // What is left is what the library decided.
    assert_eq!(marked(&get(&school)), Vec::<String>::new());

    let id = page.split_once("?desfazer=").unwrap().1;
    let id = id.split_once('"').unwrap().0;
    let undo = get(&format!("{PROFILE}?desfazer={id}"));
    assert_says(&undo, &["Undo the profile School library", "Goes back to"]);
    let token = csrf(&undo);
    let fields = [
        ("csrf", token.as_str()),
        ("desfazer", id),
        ("reason", "Wrong one"),
    ];
    assert_status(&post(address, &admin, PROFILE, &fields), 303);
    assert_status(&post(address, &admin, PROFILE, &fields), 409);
    assert_eq!(marked(&get(&school)), boxes);
    drop(server);
}

/// Each answer needs the permission of its own page, and the page that of the circulation
/// policy.
#[test]
fn a_profile_changes_only_what_the_account_may_change() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let money = sign_in(address, "money");
    assert_status(&request(address, "GET", PROFILE, &money, ""), 403);
    let policy = sign_in(address, "policy");
    let page = request(
        address,
        "GET",
        &format!("{PROFILE}?perfil=school"),
        &policy,
        "",
    );
    assert_says(&page, &["Needs the permission Money and patron blocks"]);
    let boxes = marked(&page);
    assert!(!boxes.contains(&"finedays".to_owned()), "{boxes:?}");
    // A form made by hand does not pass either.
    let (token, read) = (csrf(&page), read(&page));
    let forged = [
        ("csrf", token.as_str()),
        ("perfil", "school"),
        ("lido", read.as_str()),
        ("reason", "By hand"),
        ("marcar", "finedays"),
    ];
    assert_status(&post(address, &policy, PROFILE, &forged), 403);
    let foreign = [("csrf", "other"), ("perfil", "school")];
    assert_status(&post(address, &policy, PROFILE, &foreign), 403);
    assert_status(&apply(address, &policy, &page, "Only the rules"), 303);
    drop(server);
}
