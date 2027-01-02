// SPDX-License-Identifier: GPL-3.0-or-later
//! Items taken to another place for some days, on the staff pages
//! (docs/specs/catalog/temporary-places.md). Every person and Item is fictional.

use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use jiff::{ToSpan as _, Zoned};
use rusqlite::Connection;

use super::cash_pages::{Person, location, never, says};
use super::{Server, assert_status, library, sign_in, start, stock};
use crate::store_access::{open, submit};

const TAKE: &str = "/equipe/acervo/exemplares/levar";
const CHANGE: &str = "/equipe/acervo/exemplares/levar/mudar";
const BACK: &str = "/equipe/acervo/exemplares/guardar";
const GRID: &str = "/equipe/acervo/instancia/1/exemplares";
const CHECK_IN: &str = "/equipe/circulacao/devolucao";

/// `all` may do everything and `lends` only lends. The Anexo, where the Item 0001 is, has the
/// locations "Estante", the Item's own, and "Mostra"; the Central one has "Cofre".
fn served(data: &Path) -> (Server, [Person; 2]) {
    library(data);
    stock(data);
    let store = open(data);
    for (login, mut permissions) in [
        ("all", Permission::ALL.to_vec()),
        ("lends", vec![Permission::OperateDesk]),
    ] {
        permissions.push(Permission::StaffInterface);
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: permissions.into_iter().collect(),
            }),
        );
    }
    store.shutdown().unwrap();
    database(data)
        .execute_batch(
            "INSERT INTO sublocations (id, branch_id, name)
                 SELECT 90, id, 'Mostra' FROM branches WHERE name = 'Anexo';
             INSERT INTO sublocations (id, branch_id, name)
                 SELECT 92, id, 'Estante' FROM branches WHERE name = 'Anexo';
             INSERT INTO sublocations (id, branch_id, name)
                 SELECT 91, id, 'Cofre' FROM branches WHERE name = 'Biblioteca Central';
             UPDATE items SET sublocation_id = 92 WHERE id = 1;",
        )
        .unwrap();
    let (server, address) = start(data);
    let people = ["all", "lends"].map(|login| Person {
        address,
        session: sign_in(address, login),
    });
    (server, people)
}

fn database(data: &Path) -> Connection {
    Connection::open(data.join("elzevir.db")).unwrap()
}

fn day(days: i64) -> String {
    let day = Zoned::now().date().checked_add(days.days()).unwrap();
    day.to_string()
}

/// Every temporary place moved `days` days to the past.
fn days_pass(data: &Path, days: i64) {
    database(data)
        .execute(
            "UPDATE item_temporary_places SET first_day = date(first_day, ?1),
                    last_day = date(last_day, ?1)",
            [format!("-{days} days")],
        )
        .unwrap();
}

fn taking(token: &str, last: &str) -> String {
    format!(
        "csrf={token}&codigos=0001&localizacao=90&motivo=Mostra+de+outubro&primeiro={}&ultimo={last}",
        day(0)
    )
}

/// The place of Item 1, which lasts `until`, gets another last day.
fn the_days_change(all: &Person, token: &str, until: &str) {
    // The days change after the person says yes to the count.
    let change = format!(
        "csrf={token}&biblioteca=todas&lugar=1&acao=data&ultimo={}",
        day(20)
    );
    let asks = all.post(CHANGE, &change);
    assert_status(&asks, 200);
    says(&asks, &["Change the last day of 1 item to"]);
    says(&all.get(&format!("{TAKE}?biblioteca=todas")), &[until]);
    let page = all.done(CHANGE, &format!("{change}&confirmado=1"));
    says(&page, &["The last day of 1 item changed.", &day(20)]);
    let past = format!("csrf={token}&lugar=1&acao=data&ultimo={}", day(-1));
    let answer = all.post(CHANGE, &past);
    assert_status(&answer, 422);
    says(&answer, &["The last day must be today or later."]);
    let none = all.post(CHANGE, &format!("csrf={token}&acao=encerrar"));
    assert_status(&none, 422);
    says(&none, &["No item was chosen."]);
}

#[test]
fn an_item_is_taken_its_days_change_and_it_is_given_back() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, lends]) = served(data.path());
    assert_status(&lends.get(TAKE), 403);
    let token = all.token();
    assert_status(&all.post(TAKE, &taking("x", "")), 403);
    // From the record, the form starts with the barcodes of its Items.
    let grid = all.get(GRID);
    says(&grid, &[&format!("{TAKE}?instancia=1")]);
    let form = all.get(&format!("{TAKE}?instancia=1"));
    says(
        &form,
        &[">0001</textarea>", "No item of this branch is elsewhere."],
    );

    let page = all.done(TAKE, &taking(&token, &day(10)));
    says(&page, &["1 item taken."]);
    let every = format!("{TAKE}?biblioteca=todas");
    let page = all.get(&every);
    says(
        &page,
        &[
            "1 item",
            "Dom Casmurro",
            "Mostra",
            "Mostra de outubro",
            "Estante",
        ],
    );
    let until = format!("{} to {}", day(0), day(10));
    says(&page, &[&until]);
    // The grid says where it is, and the OPAC too, without the reason.
    let said = format!("0001: Mostra, Mostra de outubro ({until}). Own place: Estante");
    says(&all.get(GRID), &[&said]);
    let record = all.get("/record/1");
    says(&record, &["Mostra"]);
    never(&record, &["Mostra de outubro"]);
    let trail = all.get("/equipe/circulacao/exemplar/1/historico");
    says(&trail, &["Taken to another place: Mostra de outubro"]);

    // Another on the same days stays out, and stays in the form.
    let answer = all.post(TAKE, &taking(&token, ""));
    assert_status(&answer, 422);
    says(
        &answer,
        &[
            "No item was taken.",
            "It is, or will be, at Mostra",
            ">0001</textarea>",
        ],
    );

    the_days_change(&all, &token, &until);

    // One that began on an earlier day is to be put back once it is ended.
    days_pass(data.path(), 2);
    let end = format!("csrf={token}&biblioteca=todas&todos=1&acao=encerrar");
    says(
        &all.post(CHANGE, &end),
        &["End the temporary place of 1 item?"],
    );
    let page = all.done(CHANGE, &format!("{end}&confirmado=1"));
    says(
        &page,
        &[
            "The temporary place of 1 item ended.",
            "No item of this branch is elsewhere.",
        ],
    );
    // Somebody else ended it meanwhile.
    let late = format!("csrf={token}&lugar=999&acao=encerrar&confirmado=1");
    let answer = all.post(CHANGE, &late);
    assert_status(&answer, 422);
    says(
        &answer,
        &["Stayed as they were", "its temporary place ended already"],
    );

    let back = format!("{BACK}?biblioteca=todas");
    says(
        &all.get(&back),
        &["1 item to put back", "Mostra", "Estante"],
    );
    never(&all.get(GRID), &["0001: Mostra"]);
    let refused = all.post(BACK, &format!("csrf={token}&biblioteca=todas&codigo=9999"));
    assert_status(&refused, 422);
    says(&refused, &["No item has the barcode “9999”."]);
    let put = format!("csrf={token}&biblioteca=todas&codigo=0001");
    let page = all.done(BACK, &put);
    says(
        &page,
        &[
            "0001 is back in its own place.",
            "No item to put back here.",
        ],
    );
    let again = all.post(BACK, &put);
    assert_status(&again, 422);
    says(&again, &["0001 has nothing to put back"]);
    drop(server);
}

#[test]
fn what_cannot_be_says_why_and_keeps_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, _]) = served(data.path());
    let token = all.token();
    let refused = |fields: &str, texts: &[&str]| {
        let answer = all.post(TAKE, &format!("csrf={token}&{fields}"));
        assert_status(&answer, 422);
        says(&answer, &["role=\"alert\""]);
        says(&answer, texts);
    };
    let today = day(0);
    refused(
        &format!("codigos=0001&localizacao=91&motivo=Conserto&primeiro={today}&ultimo="),
        &["The place is of another branch.", "value=\"Conserto\""],
    );
    refused(
        &format!("codigos=9999&localizacao=90&motivo=Conserto&primeiro={today}"),
        &["No item has this barcode.", ">9999</textarea>"],
    );
    refused(
        &format!("codigos=0001&localizacao=90&motivo=+&primeiro={today}"),
        &["Write the reason"],
    );
    refused(
        &format!(
            "codigos=0001&localizacao=90&motivo=Conserto&primeiro={}",
            day(-1)
        ),
        &["The first day must be today or later"],
    );
    refused(
        &format!("codigos=0001&localizacao=&motivo=Conserto&primeiro={today}"),
        &["Choose where the items go."],
    );
    refused(
        &format!("codigos=&localizacao=90&motivo=Conserto&primeiro={today}"),
        &["value=\"Conserto\""],
    );
    says(
        &all.get(&format!("{TAKE}?biblioteca=todas")),
        &["No item of this branch is elsewhere."],
    );
    drop(server);
}

#[test]
fn a_check_in_says_where_it_goes_and_puts_it_back() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, _]) = served(data.path());
    let token = all.token();
    all.done(TAKE, &taking(&token, &day(1)));
    let desk: i64 = database(data.path())
        .query_row("SELECT home_branch FROM items WHERE id = 1", [], |row| {
            row.get(0)
        })
        .unwrap();
    let returned = || {
        let answer = all.post(CHECK_IN, &format!("csrf={token}&barcode=0001&desk={desk}"));
        if answer.contains(" 303 See Other") {
            all.get(&location(&answer))
        } else {
            answer
        }
    };
    says(
        &returned(),
        &[
            "It was taken elsewhere (Mostra de outubro) until",
            "It goes to: Mostra.",
        ],
    );
    days_pass(data.path(), 3);
    says(
        &returned(),
        &[
            "Its days elsewhere ended (Mostra de outubro).",
            "goes back to: Estante.",
        ],
    );
    says(
        &all.get(&format!("{BACK}?biblioteca=todas")),
        &["No item to put back here."],
    );
    never(&returned(), &["Mostra de outubro"]);
    drop(server);
}
