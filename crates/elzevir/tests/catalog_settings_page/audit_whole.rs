// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-16 part 2 through the running server: every Item of a search beside the numbers the
//! profiles give them, in parts of 1,000 and as one file. Nothing is written.
use super::audit::{Desk, shelf, written};
use super::*;

const WHOLE: &str = "/equipe/acervo/exemplares/conferencia";

/// 1,100 more copies of the first book; the last 50 have no number.
fn collection(data: &Path) {
    shelf(data);
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1100)
         INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, barcode,
             call_number)
         SELECT instances.id, 1, 1, 1, 'C' || i, CASE WHEN i <= 1050 THEN '340 ASS' END
         FROM n JOIN instances ON instances.title = 'Tratado' ORDER BY i;",
    )
    .unwrap();
}

/// How many Items of the page's part have the result `code`.
fn count(page: &str, code: &str) -> usize {
    let after = page
        .split_once(&format!("data-code=\"{code}\" data-count=\""))
        .unwrap()
        .1;
    after.split_once('"').unwrap().0.parse().unwrap()
}

/// The address of the next part.
fn next(page: &str) -> Option<String> {
    let after = page.split_once("class=\"call-audit-next\" href=\"")?.1;
    let address = after.split_once('"').unwrap().0;
    Some(address.replace("&#38;", "&").replace("&amp;", "&"))
}

#[test]
fn a_whole_collection_is_compared_in_parts_and_as_one_file() {
    let data = tempfile::tempdir().unwrap();
    collection(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::open(address);
    desk.create_profiles();
    let before = written(data.path());
    let get = |path: &str| {
        let page = request(address, "GET", path, &desk.chief, "");
        assert_status(&page, 200);
        page
    };

    // Reached from the list of Items, which has the same Items.
    let list = get("/equipe/acervo/exemplares");
    assert!(list.contains(&format!("href=\"{WHOLE}?q=")), "{list}");
    let first = get(WHOLE);
    assert!(first.contains("Items read: 1000. Still to read: 110."));
    assert_eq!((count(&first, ""), count(&first, "missing")), (1000, 2));
    assert!(!first.contains("These numbers are of this part only."));
    let second = get(&next(&first).unwrap());
    assert!(second.contains("Items read: 110. Still to read: 0."));
    assert_eq!((count(&second, ""), count(&second, "missing")), (110, 50));
    assert!(second.contains("These numbers are of this part only."));
    assert_eq!(next(&second), None);

    // The file has every part, of the result asked for.
    let file = get(&format!("{WHOLE}?resultado=missing&formato=csv"));
    assert!(file.contains("filename=\"call-numbers.csv\""), "{file}");
    let (_, rows) = file.split_once("\r\n\r\n").unwrap();
    assert_eq!(rows.lines().count(), 53);
    assert!(rows.starts_with("\u{feff}Barcode,"), "{rows}");
    assert!(rows.contains("\r\nB3,") && rows.contains("\r\nC1100,"));

    // A search, a scheme and a profile choose what is compared.
    let search = get(&format!("{WHOLE}?q=Duas"));
    assert!(search.contains("Items read: 1. Still to read: 0."));
    let unclassed = get(&format!("{WHOLE}?q=&esquema=none"));
    assert_eq!(count(&unclassed, ""), 2, "{unclassed}");
    assert_eq!(count(&get(&format!("{WHOLE}?esquema=udc")), ""), 0);
    let free = get(&format!("{WHOLE}?q=Duas&perfil=Free&resultado=same"));
    assert!(free.contains("<small>Free</small>"), "{free}");
    let none = get(&format!("{WHOLE}?q=nothing-has-this-word"));
    assert!(none.contains("Items read: 0. Still to read: 0."), "{none}");
    assert_eq!(written(data.path()), before);

    let editor = sign_in(address, "editor");
    assert_status(&request(address, "GET", WHOLE, &editor, ""), 403);
}
