// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-17 part 3 through the running server: the review of the Items picked, the batch a person
//! confirms, its page and its undoing (docs/specs/catalog/call-number.md, section 45).
use super::audit::{Desk, pick, row, shelf, written};
use super::*;

const REVIEW: &str = "/equipe/acervo/exemplares/numeros/revisao";
const BATCHES: &str = "/equipe/acervo/exemplares/numeros";

/// The fields of the review of `picked`.
pub(super) fn review(desk: &Desk, picked: &[String], more: &[(&str, &str)]) -> String {
    let mut fields = vec![
        ("csrf", desk.token.as_str()),
        ("kind", "barcodes"),
        ("list", "B1"),
    ];
    fields.extend(picked.iter().map(|item| ("item", item.as_str())));
    fields.extend(more);
    post(desk.address, &desk.chief, REVIEW, &fields)
}

pub(super) fn seen(page: &str) -> String {
    let after = page.split_once("name=\"seen\" value=\"").unwrap().1;
    after.split_once('"').unwrap().0.to_owned()
}

pub(super) fn get(desk: &Desk, path: &str) -> String {
    request(desk.address, "GET", path, &desk.chief, "")
}

/// `barcode=number` of every Item.
fn numbers(data: &Path) -> Vec<String> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut query = db
        .prepare("SELECT barcode || '=' || coalesce(call_number, '-') FROM items ORDER BY id")
        .unwrap();
    let rows = query.query_map([], |row| row.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn change(data: &Path, sql: &str) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(sql).unwrap();
}

#[test]
fn a_change_is_reviewed_confirmed_shown_and_undone() {
    let data = tempfile::tempdir().unwrap();
    shelf(data.path());
    // Nobody else has the number of the first book.
    change(
        data.path(),
        "UPDATE items SET call_number = 'Z 1' WHERE barcode = 'B10'",
    );
    let (_server, address) = start(data.path());
    let desk = Desk::open(address);
    desk.create_profiles();
    let before = written(data.path());
    let old = numbers(data.path());

    let page = desk.ask(&[]);
    let picked = ["B1", "B4", "B5", "B7", "B9", "B10"].map(|barcode| pick(&page, barcode));
    desk.ask(&[("mark", "keep"), ("item", &picked[3])]);
    let shown = review(&desk, &picked, &[]);
    assert_status(&shown, 200);
    assert!(shown.contains("3 items change"), "{shown}");
    assert!(row(&shown, "B5").ends_with("340.1 ASS 340 ASS"), "{shown}");
    assert!(row(&shown, "B9").ends_with("Centro 340 ASS"));
    assert!(shown.contains("3 items stay as they are"));
    assert!(row(&shown, "B4").ends_with("It already has this number."));
    assert!(row(&shown, "B7").ends_with("Kept by the library"));
    assert!(row(&shown, "B10").contains("lacks the selected classification"));
    assert!(shown.contains("Change 3 numbers"));
    assert_eq!(numbers(data.path()), old, "a review writes nothing");
    assert!(get(&desk, BATCHES).contains("No change of many call numbers yet"));

    let done = review(&desk, &picked, &[("seen", &seen(&shown))]);
    assert_status(&done, 303);
    let to = done.split_once("location: ").unwrap().1;
    let to = to.split_once("\r\n").unwrap().0;
    let page = get(&desk, to);
    assert_status(&page, 200);
    assert!(
        page.contains("Done. The labels of the changed items"),
        "{page}"
    );
    assert!(page.contains("3 of 3 items changed"), "{page}");
    assert!(
        row(&page, "B1").ends_with("340 OLD 340 ASS Changed"),
        "{page}"
    );
    assert!(page.contains("3 items get back the number they had"));
    let now = numbers(data.path());
    for changed in ["B1=340 ASS", "B5=340 ASS", "B9=340 ASS", "B7=340 ASS 1998"] {
        assert!(now.iter().any(|item| item == changed), "{changed}: {now:?}");
    }

    // Somebody gives one of them another number: it keeps that one.
    change(
        data.path(),
        "UPDATE items SET call_number = 'mine' WHERE barcode = 'B9'",
    );
    let (path, _) = to.split_once('?').unwrap();
    let page = get(&desk, path);
    assert!(
        row(&page, "B9").ends_with("Has another number now: mine"),
        "{page}"
    );
    assert!(page.contains("1 changed item does not get the old number back"));
    let undo = |token: &str| {
        let fields = [("csrf", token)];
        post(address, &desk.chief, &format!("{path}/desfazer"), &fields)
    };
    assert_status(&undo("wrong"), 403);
    assert_status(&undo(&desk.token), 303);
    let expected: Vec<String> = old
        .iter()
        .map(|item| {
            if item.starts_with("B9=") {
                "B9=mine".to_owned()
            } else {
                item.clone()
            }
        })
        .collect();
    assert_eq!(numbers(data.path()), expected);
    let again = undo(&desk.token);
    assert_status(&again, 409);
    assert!(
        again.contains("Somebody had already undone this batch."),
        "{again}"
    );
    assert!(!again.contains("/desfazer"), "nothing is left to undo");
    let list = get(&desk, BATCHES);
    assert!(list.contains("1 batch"), "{list}");
    assert!(list.contains("Undone; 3 of 3 items had changed"), "{list}");
    assert!(written(data.path()).0 > before.0, "every step is audited");
}

#[test]
fn a_review_that_no_longer_holds_is_shown_again_and_writes_nothing() {
    let data = tempfile::tempdir().unwrap();
    shelf(data.path());
    change(
        data.path(),
        "UPDATE items SET call_number = 'Z 1' WHERE barcode = 'B10'",
    );
    let (_server, address) = start(data.path());
    let desk = Desk::open(address);
    desk.create_profiles();
    let picked = [pick(&desk.ask(&[]), "B1"), pick(&desk.ask(&[]), "B5")];
    let mark = seen(&review(&desk, &picked, &[]));

    // The number of an Item, seen as another one.
    change(
        data.path(),
        "UPDATE items SET call_number = '340 NEW' WHERE barcode = 'B5'",
    );
    let old = numbers(data.path());
    let moved = review(&desk, &picked, &[("seen", &mark)]);
    assert_status(&moved, 409);
    assert!(moved.contains("Nothing was changed."), "{moved}");
    assert!(row(&moved, "B5").contains("340 NEW 340 ASS"), "{moved}");
    // Another profile is another review.
    let other = review(
        &desk,
        &picked,
        &[("seen", &seen(&moved)), ("profile", "Free")],
    );
    assert_status(&other, 409);
    assert_eq!(numbers(data.path()), old);
    assert!(get(&desk, BATCHES).contains("No change of many call numbers yet"));
}

#[test]
fn a_number_of_another_book_is_not_given_and_who_does_not_catalog_is_refused() {
    let data = tempfile::tempdir().unwrap();
    shelf(data.path());
    // The book without a class gets the one of the first, and so its number.
    change(
        data.path(),
        "UPDATE items SET call_number = NULL WHERE barcode IN ('B4', 'B10');
         UPDATE works SET (classification, classification_scheme) =
             (SELECT classification, classification_scheme FROM works WHERE classification = '340')
             WHERE id IN
             (SELECT work_id FROM instances WHERE title = 'Sem classe');",
    );
    let (_server, address) = start(data.path());
    let desk = Desk::open(address);
    desk.create_profiles();
    let page = desk.ask(&[]);
    let picked = [pick(&page, "B1"), pick(&page, "B3")];
    let both = review(&desk, &picked, &[]);
    assert!(both.contains("No item would change"), "{both}");
    assert!(row(&both, "B1").contains("Another book of this list would get the same number"));
    assert!(!both.contains("name=\"seen\""), "nothing to confirm");
    let one = review(&desk, &picked[..1], &[]);
    let done = review(&desk, &picked[..1], &[("seen", &seen(&one))]);
    assert_status(&done, 303);
    let second = review(&desk, &picked[1..], &[]);
    assert!(
        row(&second, "B3").contains("Another book already has this number: “Tratado”."),
        "{second}"
    );

    let none = review(&desk, &[], &[]);
    assert_status(&none, 422);
    assert!(none.contains("Pick at least one item."), "{none}");
    let editor = sign_in(address, "editor");
    let token = csrf(&request(address, "GET", "/equipe", &editor, ""));
    let fields = [("csrf", token.as_str()), ("item", picked[0].as_str())];
    assert_status(&post(address, &editor, REVIEW, &fields), 403);
    for path in [BATCHES, "/equipe/acervo/exemplares/numeros/1"] {
        assert_status(&request(address, "GET", path, &editor, ""), 403);
    }
    let fields = [("csrf", token.as_str())];
    let undo = format!("{BATCHES}/1/desfazer");
    assert_status(&post(address, &editor, &undo, &fields), 403);
    assert_status(&get(&desk, &format!("{BATCHES}/99")), 404);
    let unknown = post(
        address,
        &desk.chief,
        &format!("{BATCHES}/99/desfazer"),
        &[("csrf", desk.token.as_str())],
    );
    assert_status(&unknown, 404);
}
