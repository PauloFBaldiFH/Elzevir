// SPDX-License-Identifier: GPL-3.0-or-later
//! An account that changes only some fields of Items, on the item batches page
//! (docs/specs/catalog/item-batches.md, items 40 to 42).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    OptionSet,
};

use super::*;

const PAGE: &str = "/equipe/acervo/exemplares/lote";
const CHANGE: &str = "/equipe/acervo/exemplares/lote/alteracao";
const LIMITED: &str = "Your account changes only these fields of the Items";

/// A library with one Item, and the account "est", which changes some fields of Items.
fn with_a_limited_account(data: &Path) {
    library(data);
    stock(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "est".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface, Permission::ChangeItemFields].into(),
        }),
    );
    store.shutdown().unwrap();
}

fn choose(data: &Path, names: &str) {
    let store = open(data);
    let choice = ChoiceKey::LimitedItemFields;
    let row_version = store.rows().unwrap().version(choice);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::OptionSet(OptionSet::from_text(names).unwrap()),
            row_version,
            reason: None,
        }),
    );
    store.shutdown().unwrap();
}

#[test]
fn a_limited_account_sees_and_changes_the_chosen_fields_only() {
    let data = tempfile::tempdir().unwrap();
    with_a_limited_account(data.path());
    choose(data.path(), "copy_number,staff_note");
    let (_server, address) = start(data.path());
    let [limited, cataloguer] = ["est", "cat"].map(|login| sign_in(address, login));
    let selected = format!("{PAGE}?head=w1");

    let form = request(address, "GET", &selected, &limited, "");
    assert_status(&form, 200);
    assert!(
        form.contains(LIMITED)
            && form.contains("name=\"copy_number\"")
            && form.contains("name=\"staff_note-mode\""),
        "{form}"
    );
    for hidden in ["home_branch", "call_number", "public_note-mode", "lost"] {
        assert!(!form.contains(&format!("name=\"{hidden}\"")), "{hidden}");
    }
    assert!(!form.contains("item-batch-delete-form"), "{form}");
    let whole = request(address, "GET", &selected, &cataloguer, "");
    assert!(
        !whole.contains(LIMITED) && whole.contains("name=\"home_branch\""),
        "{whole}"
    );
    // The rest of the catalog stays closed.
    for closed in [
        "/equipe/acervo/nova",
        "/equipe/acervo/instancia/1/exemplares",
    ] {
        assert_status(&request(address, "GET", closed, &limited, ""), 403);
    }

    let token = csrf(&form);
    let headers = format!("{limited}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |fields: &str| {
        let body = format!("csrf={token}&kind=numbers&list=1&item=1&missing=0{fields}");
        request(address, "POST", CHANGE, &headers, &body)
    };
    let refused = post("&copy_number=7&call_number=A+1");
    assert_status(&refused, 422);
    assert!(
        refused.contains("&#34;Call number&#34; is not one of them")
            || refused.contains("\"Call number\" is not one of them"),
        "{refused}"
    );
    let changed = post("&copy_number=7");
    assert_status(&changed, 200);
    assert!(changed.contains("1 changed"), "{changed}");
    let kept: (Option<String>, Option<String>) =
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .query_row(
                "SELECT copy_number, call_number FROM items WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
    assert_eq!(kept.0.as_deref(), Some("7"));
    assert_ne!(kept.1.as_deref(), Some("A 1"));
}

#[test]
fn a_limited_account_left_with_no_field_is_told_so() {
    let data = tempfile::tempdir().unwrap();
    with_a_limited_account(data.path());
    choose(data.path(), "lost");
    let (_server, address) = start(data.path());
    let limited = sign_in(address, "est");
    let page = request(address, "GET", &format!("{PAGE}?head=w1"), &limited, "");
    assert_status(&page, 200);
    assert!(
        page.contains("The library left no field for your account in this form.")
            && !page.contains(CHANGE),
        "{page}"
    );
}
