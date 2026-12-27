// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own names for where a request is, and the address of a branch for the
//! messages about requests, on the pages
//! (docs/specs/circulation/interlibrary-loan.md, section 12).

use super::notices::choose;
use super::portal::{OWN, form, opened};
use super::*;

const REGISTRIES: &str = "/equipe/admin/cadastros";

fn writes(all: &Person, list: &str) {
    let what = format!("choice=opac.interlibrary.status_names&value=text&amount={list}");
    assert_status(&choose(all, &what, "save"), 303);
}

#[test]
fn a_name_is_given_read_by_the_patron_and_taken_off_by_the_next_step() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ana]) = opened(data.path(), &[]);
    assert_status(&all.switch_module("interlibrary_loan", true), 303);
    ana.done(&format!("{OWN}/nova"), &form(&ana, "Rare+Book", ""));
    let one = format!("{REQUESTS}/1");
    // With no list there is nothing about names.
    never(&all.get(&one), &["What the library says of it"]);
    writes(
        &all,
        "At+the+binder+%7C+Being+prepared%0D%0AWaits+for+the+head",
    );

    let page = step(&all, &one, "nome&nome=At+the+binder");
    says(
        &page,
        &[
            "Name saved.",
            "<p>At the binder</p>",
            "<option value=\"At the binder\" selected>",
            "<option value=\"Waits for the head\">",
        ],
    );
    says(&all.get(REQUESTS), &["At the binder"]);
    says(
        &all.get(&format!("{REQUESTS}?q=at+the+binder")),
        &["Rare Book"],
    );
    let own = ana.get(OWN);
    says(
        &own,
        &["Being prepared", "Waiting for the library to decide"],
    );
    never(&own, &["At the binder"]);
    says(
        &all.get(&format!("{one}/historico")),
        &["Named by the library: At the binder"],
    );

    // The list changed meanwhile: the name it has stays, and one that left is refused.
    writes(&all, "Waits+for+the+head");
    let body = format!(
        "csrf={}&versao={}&acao=nome&nome=Lost",
        all.token(),
        value_of(&all.get(&one), "versao")
    );
    let answer = all.post(&one, &body);
    assert_status(&answer, 422);
    says(
        &answer,
        &[
            "“Lost” is not one of the names in the policy choices",
            "<option value=\"At the binder\" selected>",
        ],
    );
    let page = step(&all, &one, "aprovar");
    never(&page, &["At the binder"]);
    never(&ana.get(OWN), &["Being prepared"]);
    drop(server);
}

#[test]
fn a_branch_has_an_address_for_requests_while_the_module_is_on() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, _, _]) = served(data.path());
    let page = all.get(REGISTRIES);
    says(&page, &["E-mail for requests to other libraries"]);
    let id = page.split_once("requests-mail-hint-").unwrap().1;
    let id = id.split_once('"').unwrap().0;
    let save = |email: &str| {
        let body = format!(
            "csrf={}&action=requests-mail&list=branches&id={id}&name=&requests_email={email}",
            all.token()
        );
        all.post(REGISTRIES, &body)
    };
    assert_status(&save("requests%40library.example"), 303);
    says(
        &all.get(REGISTRIES),
        &["name=\"requests_email\" value=\"requests@library.example\""],
    );
    let answer = save("not+an+address");
    assert_status(&answer, 422);
    says(&answer, &["is not one e-mail address"]);
    assert_status(&all.switch_module("interlibrary_loan", false), 303);
    never(
        &all.get(REGISTRIES),
        &["E-mail for requests to other libraries"],
    );
    drop(server);
}
