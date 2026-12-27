// SPDX-License-Identifier: GPL-3.0-or-later
//! Going back to where the work was (evolution roadmap item W2-10): the last patrons a
//! session opened (docs/specs/circulation/lgpd.md, items 66 to 69) and the buttons for the
//! previous and the next result (docs/specs/catalog/listing.md, items 51 to 55). Every name
//! is fictional.

use super::super::csrf;
use super::preferences::choose;
use super::{request, sign_in, start, status, with_accounts};

const LAST: &str = "/equipe/leitores/ultimos";
const FORGET: &str = "/equipe/leitores/ultimos/esquecer";
const MARK: &str = r#"hx-get="/equipe/leitores/ultimos""#;

/// Two fictional patrons beside the one of the accounts, by number.
fn patrons(data: &std::path::Path) -> [i64; 2] {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
             SELECT 'V-901', 'Volta', 'Íris', branch_id, category_id, enrolled, expires
               FROM patrons WHERE surname = 'Silva' LIMIT 1;
         INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
             SELECT 'V-902', 'Vinda', 'Caio', branch_id, category_id, enrolled, expires
               FROM patrons WHERE surname = 'Silva' LIMIT 1;",
    )
    .unwrap();
    ["V-901", "V-902"].map(|card| {
        db.query_row(
            "SELECT id FROM patrons WHERE cardnumber = ?1",
            [card],
            |r| r.get(0),
        )
        .unwrap()
    })
}

#[test]
fn a_session_goes_back_to_the_last_patrons_it_opened_and_no_other_does() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let [volta, vinda] = patrons(data.path());
    let (server, address) = start(data.path());
    let (adm, other) = (sign_in(address, "adm"), sign_in(address, "adm"));
    let get = |account: &str, path: &str| request(address, "GET", path, account, "");
    let open = |account: &str, patron: i64| {
        let page = get(account, &format!("/equipe/leitores/{patron}"));
        assert_eq!(status(&page), "200", "{page}");
    };

    // Off as in Koha: no menu, and nothing is kept for when it is turned on.
    open(&adm, volta);
    assert!(!get(&adm, "/equipe").contains(MARK));
    choose(
        address,
        &adm,
        "staff.interface.last_patrons",
        "number&amount=2",
    );
    let page = get(&adm, "/equipe/acervo");
    assert!(page.contains(MARK), "{page}");
    assert!(!page.contains("Volta, Íris"), "{page}");
    let none = get(&adm, LAST);
    assert_eq!(status(&none), "200", "{none}");
    assert!(none.contains("No patron record was opened"), "{none}");

    open(&adm, volta);
    open(&adm, vinda);
    let menu = get(&adm, LAST);
    let at = |text: &str| menu.find(text).unwrap_or_else(|| panic!("{text}: {menu}"));
    assert!(at("Vinda, Caio") < at("Volta, Íris"), "{menu}");
    assert!(menu.contains("V-901"), "{menu}");
    assert!(
        menu.contains(&format!(r#"href="/equipe/leitores/{volta}""#)),
        "{menu}"
    );
    // Another session of the same account opened nobody.
    assert!(!get(&other, LAST).contains("Volta"));
    // Who may not see patrons has neither the menu nor the list.
    let new = sign_in(address, "new");
    assert!(!get(&new, "/equipe").contains(MARK));
    assert_eq!(status(&get(&new, LAST)), "403");
    assert_eq!(status(&get("", LAST)), "401");

    // A patron deleted or anonymized since is no longer there.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute("DELETE FROM patrons WHERE id = ?1", [vinda])
        .unwrap();
    let menu = get(&adm, LAST);
    assert!(menu.contains("Volta") && !menu.contains("Vinda"), "{menu}");

    let headers = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let forged = request(address, "POST", FORGET, &headers, "csrf=forged");
    assert_eq!(status(&forged), "403", "{forged}");
    assert!(get(&adm, LAST).contains("Volta"));
    let body = format!("csrf={}", csrf(&menu));
    let cleared = request(address, "POST", FORGET, &headers, &body);
    assert!(cleared.contains("No patron record was opened"), "{cleared}");
    assert!(!get(&adm, LAST).contains("Volta"));
    drop(server);
}

/// An account limited to some branches goes back only to the patrons it sees now.
#[test]
fn a_patron_whose_branch_is_no_longer_seen_leaves_the_menu() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let [volta, _] = patrons(data.path());
    let (server, address) = start(data.path());
    let (adm, desk) = (sign_in(address, "adm"), sign_in(address, "cir"));
    choose(
        address,
        &adm,
        "staff.interface.last_patrons",
        "number&amount=5",
    );
    let path = format!("/equipe/leitores/{volta}");
    assert_eq!(status(&request(address, "GET", &path, &desk, "")), "200");
    assert!(request(address, "GET", LAST, &desk, "").contains("Volta"));
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (9001, 'Unidade Fictícia');
             INSERT INTO staff_reach (staff_id)
                 SELECT id FROM staff_accounts WHERE login = 'cir';
             INSERT INTO staff_reach_branches (staff_id, branch_id)
                 SELECT id, 9001 FROM staff_accounts WHERE login = 'cir';
             DELETE FROM staff_permissions
                 WHERE permission = 'see_other_branch_patrons'
                   AND staff_id = (SELECT id FROM staff_accounts WHERE login = 'cir');",
        )
        .unwrap();
    let menu = request(address, "GET", LAST, &desk, "");
    assert_eq!(status(&menu), "200", "{menu}");
    assert!(!menu.contains("Volta"), "{menu}");
    drop(server);
}

#[test]
fn an_open_record_has_the_next_result_when_the_library_wants_it() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let catalog = || request(address, "GET", "/equipe/acervo", &adm, "");
    let page = catalog();
    assert!(page.contains("record-toolbar"), "{page}");
    for part in ["data-walk-step", "selection-walk", "elzevir-walk.js"] {
        assert!(!page.contains(part), "{part}: {page}");
    }
    choose(address, &adm, "staff.interface.browse_results", "yes");
    let page = catalog();
    for part in [
        r#"data-walk-step="-1""#,
        r#"data-walk-step="1""#,
        "selection-walk",
        "elzevir-walk.js",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    let script = request(address, "GET", "/static/elzevir-walk.js", "", "");
    assert_eq!(status(&script), "200");
    drop(server);
}
