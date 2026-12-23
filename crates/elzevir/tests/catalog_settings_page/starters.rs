// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-14 through the running server: a new profile starts from a kind of library, and
//! nothing is saved before the person saves it.
use super::*;

#[test]
fn a_new_profile_starts_from_the_kind_of_library_chosen() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let open = |start: &str| request(address, "GET", &format!("{PAGE}{start}"), &chief, "");
    let layout =
        |layout: &str| format!("maxlength=\"256\" spellcheck=\"false\" value=\"{layout}\"");
    let usual = layout("{class};{notation};{edition}. ed.;ex. {copy}");

    let plain = open("");
    assert!(plain.contains(&usual), "{plain}");
    assert!(plain.contains("005.1 SAM v. 3 ex. 2"), "{plain}");
    assert!(!plain.contains("aria-current=\"true\">School"), "{plain}");

    let school = open("?modelo=school");
    assert!(school.contains("aria-current=\"true\">School"), "{school}");
    assert!(school.contains(&layout("{class};{notation};v. {volume};ex. {copy}")));
    assert!(school.contains("value=\"letters\" selected"), "{school}");
    assert!(
        school.contains("<details id=\"call-new\" open>"),
        "{school}"
    );

    // An address with another name shows the usual form.
    let other = open("?modelo=castle");
    assert_status(&other, 200);
    assert!(other.contains(&usual), "{other}");

    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let saved: i64 = db
        .query_row("SELECT count(*) FROM call_number_profiles", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(saved, 0);
}
