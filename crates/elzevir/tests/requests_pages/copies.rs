// SPDX-License-Identifier: GPL-3.0-or-later
//! Copies of articles on the OPAC and at the desk
//! (docs/specs/circulation/article-copies.md; evolution roadmap item W7-11). Every person and
//! title is fictional.

use super::portal::{opened, token};
use super::*;

const COPIES: &str = "/equipe/circulacao/copias";
const OWN: &str = "/conta/copias";

/// The rules that let anybody ask, for a fee.
const RULES: [(&str, &str); 2] = [("article_requests", "yes"), ("article_request_fee", "2.50")];

/// What a patron sends, for what the page says it costs.
fn form(ana: &Person, title: &str, fee: &str) -> String {
    let place = branch(&ana.get(&format!("{OWN}/nova?registro=1")));
    format!(
        "csrf={}&registro=1&formato=paper&titulo={title}&autor=Fictional+Author&paginas=10-12\
         &unidade={place}&nota=For+a+class&taxa={fee}",
        token(ana)
    )
}

#[test]
fn a_patron_asks_for_a_copy_and_the_desk_makes_it() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ana]) = opened(data.path(), &RULES);
    let new = format!("{OWN}/nova");
    // Off, nothing answers and nothing leads there.
    for path in [OWN, &new] {
        assert_status(&ana.get(path), 404);
    }
    assert_status(&all.get(COPIES), 404);
    never(&ana.get("/record/1"), &[OWN]);
    assert_status(&all.switch_module("article_copies", true), 303);
    says(&ana.get("/record/1"), &["/conta/copias/nova?registro=1"]);
    // The account leads there once there is something to see.
    never(&ana.get("/conta"), &[OWN]);

    says(
        &ana.get(&format!("{new}?registro=1")),
        &["It costs 2.50, charged when you ask."],
    );
    // A fee that is not the one of now charges nothing, and what was typed stays.
    let answer = ana.post(&new, &form(&ana, "On+wool", "100"));
    assert_status(&answer, 422);
    says(
        &answer,
        &["changed after this page opened", "value=\"On wool\""],
    );
    let page = ana.done(&new, &form(&ana, "On+wool", "250"));
    says(&page, &["On wool", "Waiting for the library to decide"]);
    says(&ana.get("/conta"), &[OWN]);
    // The same again asks first.
    let answer = ana.post(&new, &form(&ana, "On+wool", "250"));
    assert_status(&answer, 422);
    says(&answer, &["seems to be for the same article, number 1"]);

    let queue = all.get(COPIES);
    says(&queue, &["On wool", "Silva", "1 copy"]);
    let one = format!("{COPIES}/1");
    says(&all.get(&one), &["10-12", "For a class", "2.50"]);
    says(&step(&all, &one, "aprovar"), &["Approved."]);
    says(&step(&all, &one, "fazer"), &["Being made."]);
    says(
        &all.get(&format!("{one}/comprovante")),
        &["On wool", "000123"],
    );
    // Only who handles the copies opens them, and giving up needs the reason.
    let version = value_of(&all.get(&one), "versao").clone();
    let answer = all.post(
        &one,
        &format!(
            "csrf={}&versao={version}&acao=cancelar&motivo=",
            all.token()
        ),
    );
    assert_status(&answer, 422);
    says(&step(&all, &one, "entregar"), &["Delivered, and finished."]);
    // Who gives it up after that is told so, and still reads the reason they typed.
    let late = format!(
        "csrf={}&versao={version}&acao=cancelar&motivo=The+volume+is+missing",
        all.token()
    );
    let answer = all.post(&one, &late);
    assert_status(&answer, 422);
    says(
        &answer,
        &[
            "What you typed was not recorded",
            "readonly>The volume is missing</textarea>",
        ],
    );
    says(&ana.get(OWN), &["On wool", "Delivered"]);
    says(
        &all.get(&format!("{one}/historico")),
        &["On wool", "Started making the copy"],
    );
    drop(server);
}

#[test]
fn the_desk_asks_for_who_has_the_card_and_corrects_it() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ana]) = opened(data.path(), &RULES);
    assert_status(&all.switch_module("article_copies", true), 303);
    let new = format!("{COPIES}/nova");
    says(&all.get(&new), &["is asked for from the record"]);
    says(
        &all.get(&format!("{new}?registro=1&cartao=999")),
        &["no patron you can see has this card"],
    );
    let page = all.get(&format!("{new}?registro=1&cartao=000123"));
    says(&page, &["It costs 2.50", "name=\"titulo\""]);
    let place = branch(&page);
    let sent = format!(
        "csrf={}&registro=1&cartao=000123&formato=paper&titulo=On+wool&unidade={place}&taxa=250",
        all.token()
    );
    says(&all.done(&new, &sent), &["Copy asked for.", "On wool"]);
    let change = format!("{COPIES}/1/alterar");
    let page = all.get(&change);
    says(&page, &["value=\"On wool\""]);
    let version = value_of(&page, "versao").clone();
    let corrected = format!(
        "csrf={}&versao={version}&titulo=On+silk&capitulos=4&unidade={place}",
        all.token()
    );
    says(&all.done(&change, &corrected), &["On silk", "4"]);
    // The patron gives it up, and owes nothing.
    let page = ana.get(OWN);
    says(&page, &["On silk"]);
    let given = ana.done(OWN, &format!("csrf={}&pedido=1&acao=desistir", token(&ana)));
    says(&given, &["Cancelled"]);
    says(&all.get(&format!("{COPIES}/1")), &["Cancelled"]);
    drop(server);
}
