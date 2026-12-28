// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the statements of a class (docs/specs/circulation/discharge.md, items 24 to
//! 24d).

use super::{
    FORM, assert_status, between, contains, csrf, request, sign_in, start, with_a_hold, write,
};

const PAGE: &str = "/equipe/leitores/quitacoes/turma";

/// Three fictional graduates beside Ana, who has a hold; the last of them owes.
fn graduates(data: &std::path::Path) {
    let ana = with_a_hold(data);
    for (card, surname) in [("TURMA1", "Lima"), ("TURMA2", "Reis"), ("TURMA3", "Souza")] {
        write(
            data,
            &format!(
                "INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id,
                                      enrolled, expires)
                 SELECT '{card}', '{surname}', 'Bia', branch_id, category_id, enrolled, expires
                 FROM patrons WHERE id = {ana}"
            ),
        );
    }
    write(
        data,
        "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, created_at, updated_at)
         SELECT id, 'MANUAL', 350, 350, '2026-12-01T10:00:00-03:00[America/Sao_Paulo]',
                '2026-12-01T10:00:00-03:00[America/Sao_Paulo]'
         FROM patrons WHERE cardnumber = 'TURMA3'",
    );
    write(
        data,
        "UPDATE patrons SET cardnumber = 'TURMA0' WHERE cardnumber NOT LIKE 'TURMA%'",
    );
}

#[test]
fn a_class_is_previewed_issued_printed_and_reversed_as_a_whole() {
    let data = tempfile::tempdir().unwrap();
    graduates(data.path());
    let (_server, address) = start(data.path());
    let desk = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &desk, "");
    let send = |path: &str, body: &str| {
        let body = format!("csrf={}&{body}", csrf(&get(PAGE)));
        request(address, "POST", path, &format!("{desk}{FORM}"), &body)
    };

    contains(
        &get("/equipe/leitores/quitacoes"),
        &[&format!("href=\"{PAGE}\"")],
    );
    contains(&get(PAGE), &["Discharges for a class", "No class yet."]);
    let nobody = send(PAGE, "cards=&kind=on_date");
    assert_status(&nobody, 422);
    contains(&nobody, &["No patron was chosen."]);

    // The closing asks whether they are leaving, and keeps what was typed.
    let list = "cards=TURMA0%0ATURMA1%0ATURMA2%0ATURMA3%0ANINGUEM";
    let unconfirmed = send(PAGE, &format!("{list}&kind=closing"));
    assert_status(&unconfirmed, 422);
    contains(&unconfirmed, &["Nothing changed.", "TURMA3\nNINGUEM"]);

    let closing = format!("{list}&kind=closing&leaving=1");
    let preview = send(PAGE, &closing);
    assert_status(&preview, 200);
    contains(
        &preview,
        &[
            "3 patrons can have the statement",
            "1 hold of theirs is cancelled",
            "1 patron cannot have it",
            "<code>NINGUEM</code>",
            "Issue 3 discharges",
            "3.50",
        ],
    );
    // Lima borrows or owes at another desk meanwhile: nothing is issued.
    let moved = send(PAGE, &format!("{closing}&seen=4"));
    assert_status(&moved, 409);
    contains(
        &moved,
        &["The preview said 4 patrons, and now 3", "No class yet."],
    );

    let issued = send(PAGE, &format!("{closing}&seen=3"));
    assert_status(&issued, 303);
    let class = between(&issued, "location: ", "?").to_owned();
    let page = get(&format!("{class}?feito=1"));
    contains(
        &page,
        &[
            "Statements issued.",
            "3 statements</span>",
            "1 patron</span>",
            "by name, from A to Z",
            "3 of 4 patrons have the statement",
            "TURMA3",
            "Print the statement of ",
            "/declaracao",
        ],
    );
    contains(
        &get(PAGE),
        &[
            "3 of 4 patrons have the statement",
            "1 class</span>",
            "the newest first",
        ],
    );
    // A closed record is left out of the next class.
    contains(&send(PAGE, &closing), &["The record was already closed"]);

    // Who issues does not reverse, unless the profile says so.
    let back = format!("{class}/estorno");
    assert!(!page.contains("Reverse the whole class"));
    assert_status(&send(&back, "reason=Engano"), 403);
    write(
        data.path(),
        "INSERT INTO staff_permissions (staff_id, permission)
         SELECT id, 'reverse_discharges' FROM staff_accounts WHERE login = 'cir'",
    );
    let desk = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &desk, "");
    let send = |path: &str, body: &str| {
        let body = format!("csrf={}&{body}", csrf(&get(PAGE)));
        request(address, "POST", path, &format!("{desk}{FORM}"), &body)
    };
    contains(
        &get(&class),
        &["Reverse the whole class", "Reverse 3 statements"],
    );
    let blank = send(&back, "reason=+");
    assert_status(&blank, 409);
    assert_status(&send(&back, "reason=Turma+errada"), 303);
    let reversed = get(&format!("{class}?feito=2"));
    contains(
        &reversed,
        &["Reversed; 3 of 4 patrons had the statement", "Reversed on "],
    );
    assert!(!reversed.contains("/declaracao"));
    // The History of the classes, from the page of any of them (history.md, item 13).
    let history = "/equipe/historico/discharge-classes";
    contains(&reversed, &[&format!("href=\"{history}\"")]);
    contains(&get(history), &["Added", "Cancelled: “1”", "cir"]);
    assert_status(&get(&format!("{PAGE}/999")), 404);
}

#[test]
fn the_page_needs_the_permission_and_the_choice_of_the_library() {
    let data = tempfile::tempdir().unwrap();
    graduates(data.path());
    write(
        data.path(),
        "UPDATE circulation_settings SET use_discharge = 0",
    );
    let (_server, address) = start(data.path());
    let desk = sign_in(address, "cir");
    let page = request(address, "GET", PAGE, &desk, "");
    let body = format!("csrf={}&cards=TURMA1&kind=on_date", csrf(&page));
    let off = request(address, "POST", PAGE, &format!("{desk}{FORM}"), &body);
    assert_status(&off, 422);
    contains(&off, &["This library does not issue discharges."]);

    write(
        data.path(),
        "DELETE FROM staff_permissions WHERE permission = 'issue_discharges'",
    );
    let desk = format!("{}Accept: text/html\r\n", sign_in(address, "cir"));
    let refused = request(address, "GET", PAGE, &desk, "");
    assert_status(&refused, 403);
    contains(&refused, &["Issue the discharge of a patron"]);
}
