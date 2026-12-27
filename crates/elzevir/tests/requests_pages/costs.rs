// SPDX-License-Identifier: GPL-3.0-or-later
//! The terms to accept, the cost of a request, and the charge to its patron, on the pages
//! (docs/specs/circulation/interlibrary-loan.md, section 9).

use super::notices::choose;
use super::portal::{OWN, form, opened};
use super::*;

/// The library writes `text` as `choice` of the requests.
fn written(all: &Person, choice: &str, text: &str) {
    let what = format!("choice=opac.interlibrary.{choice}&value=text&amount={text}");
    assert_status(&choose(all, &what, "save"), 303);
}

fn on(all: &Person) {
    assert_status(&all.switch_module("interlibrary_loan", true), 303);
}

#[test]
fn the_patron_accepts_the_terms_of_the_kind_and_reads_what_is_charged() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ana]) = opened(data.path(), &[("interlibrary_patron_open", "0")]);
    on(&all);
    written(&all, "loan_terms", "You+pay+the+postage.");
    let twice = "choice=opac.interlibrary.loan_terms_answers&value=text&amount=Yes%0D%0AYes";
    let answer = choose(&all, twice, "save");
    assert_status(&answer, 422);
    says(&answer, &["at most 20 answers"]);

    let new = format!("{OWN}/nova");
    never(&ana.get(&new), &["You pay the postage."]);
    // With both reasons to stop: the limit is confirmed first, and stays confirmed.
    let typed = form(&ana, "Rare+Book", "&confirmar=1");
    let answer = ana.post(&new, &typed);
    assert_status(&answer, 422);
    says(
        &answer,
        &[
            "Not sent yet: the library asks you to accept its terms first",
            "<p class=\"ill-text\" id=\"ill-terms-text\" tabindex=\"-1\" autofocus>You pay the postage.</p>",
            "I accept these terms",
            "type=\"checkbox\" name=\"resposta\" value=\"1\" required",
            "name=\"confirmar\"",
            "value=\"Rare Book\"",
        ],
    );
    // The library changed the text meanwhile: the new one is read.
    written(&all, "loan_terms", "You+pay+the+postage+both+ways.");
    let old = format!("{typed}&termos=You+pay+the+postage.&resposta=1");
    let answer = ana.post(&new, &old);
    assert_status(&answer, 422);
    says(&answer, &["You pay the postage both ways."]);
    written(&all, "loan_terms_answers", "Yes%0D%0AUp+to+20.00");
    let text = "&termos=You+pay+the+postage+both+ways.";
    let answer = ana.post(&new, &format!("{typed}{text}&resposta=1"));
    says(
        &answer,
        &["type=\"radio\" name=\"resposta\" value=\"Up to 20.00\""],
    );
    let page = ana.done(&new, &format!("{typed}{text}&resposta=Up+to+20.00"));
    says(&page, &["Request sent.", ": Up to 20.00"]);
    // A copy has no terms here.
    let copy = form(&ana, "An+Article", "&confirmar=1").replace("tipo=livro", "tipo=copia");
    ana.done(&new, &copy);

    let one = format!("{REQUESTS}/1");
    let page = all.get(&one);
    says(
        &page,
        &["Terms to accept", "What the terms said", "both ways."],
    );
    let charge = page
        .split_once("Charge the patron for this request")
        .unwrap()
        .0
        .rsplit_once("href=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned();
    let page = all.get(&charge);
    let body = format!(
        "csrf={}&desk={}&send={}&amount=12.50&reason=Postage&pedido=1",
        all.token(),
        selected_desk(&page),
        value_of(&page, "send")
    );
    let path = charge.split_once('?').unwrap().0;
    assert_status(&all.post(path, &body), 200);
    says(
        &ana.get(OWN),
        &["Charged on your account for this request: 12.50, still to pay: 12.50"],
    );
    never(&ana.get(OWN), &["What it costs"]);
    drop(server);
}

#[test]
fn the_staff_accept_for_the_patron_and_write_what_it_costs() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, _]) = served(data.path());
    written(&all, "loan_terms", "Postage+is+paid.");
    let new = format!("{REQUESTS}/nova");
    let typed = format!(
        "csrf={}&cartao=000123&tipo=livro&titulo=Rare+Book&unidade={}",
        all.token(),
        branch(&all.get(&new))
    );
    let answer = all.post(&new, &typed);
    assert_status(&answer, 422);
    says(
        &answer,
        &[
            "Not saved yet: the library asks for its terms",
            "as it chose under Administration",
            "The patron accepts these terms",
        ],
    );
    all.done(&new, &format!("{typed}&termos=Postage+is+paid.&resposta=1"));
    // A partner accepts none.
    let theirs = typed.replace("cartao=000123", "de=parceira&parceira=2");
    says(&all.done(&new, &theirs), &["Request saved."]);

    let one = format!("{REQUESTS}/1");
    never(&sees.get(&one), &["What it costs"]);
    let price = |cost: &str, paid: &str| {
        let version = value_of(&all.get(&one), "versao").clone();
        let body = format!(
            "csrf={}&versao={version}&acao=custo&custo={cost}&pago={paid}",
            all.token()
        );
        all.post(&one, &body)
    };
    let answer = price("12.50", "a+lot");
    assert_status(&answer, 422);
    says(
        &answer,
        &[
            "an amount is not a number",
            "value=\"12.50\"",
            "value=\"a lot\"",
        ],
    );
    assert_status(&price("12.50", "0"), 303);
    let page = sees.get(&one);
    says(
        &page,
        &[
            "What the partner charges us",
            "<dd>12.50</dd>",
            "<dd>0.00</dd>",
        ],
    );
    never(&page, &["name=\"custo\"", "Charge the patron"]);
    says(
        &all.get(&format!("{one}/historico")),
        &["Costs: 12.50. Paid: 0.00"],
    );
    says(
        &all.get(&format!("{REQUESTS}/2")),
        &["What we charge the partner"],
    );
    drop(server);
}

#[test]
fn the_charge_starts_with_the_cost_and_only_for_the_patron_of_the_request() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, _, lends]) = served(data.path());
    let new = format!("{REQUESTS}/nova");
    let form = format!(
        "csrf={}&cartao=000123&tipo=livro&titulo=Rare+Book&unidade={}",
        all.token(),
        branch(&all.get(&new))
    );
    all.done(&new, &form);
    all.done(
        &new,
        &form.replace("cartao=000123", "de=parceira&parceira=2"),
    );
    let one = format!("{REQUESTS}/1");
    let version = value_of(&all.get(&one), "versao").clone();
    let price = format!(
        "csrf={}&versao={version}&acao=custo&custo=8&pago=",
        all.token()
    );
    let page = all.done(&one, &price);
    says(&page, &["Amounts saved."]);
    let path = page.split_once("/conta/debito?pedido=1").unwrap().0;
    let path = path.rsplit_once("href=\"").unwrap().1;
    let path = format!("{path}/conta/debito");

    let page = all.get(&format!("{path}?pedido=1"));
    says(
        &page,
        &[
            "About the request to another library number 1.",
            "value=\"8.00\"",
            ">Request to another library</textarea>",
        ],
    );
    // That of a partner, one that is not there, and who may see no request.
    assert_status(&all.get(&format!("{path}?pedido=2")), 404);
    assert_status(&all.get(&format!("{path}?pedido=9")), 404);
    never(
        &lends.get(&format!("{path}?pedido=1")),
        &["About the request"],
    );

    let body = |request: &str| {
        let page = all.get(&path);
        format!(
            "csrf={}&desk={}&send={}&amount=8&reason=Postage&pedido={request}",
            all.token(),
            selected_desk(&page),
            value_of(&page, "send")
        )
    };
    let answer = all.post(&path, &body("2"));
    assert_status(&answer, 422);
    says(&answer, &["is not of this patron", ">Postage</textarea>"]);
    never(&answer, &["name=\"pedido\""]);
    assert_status(&all.post(&path, &body("1")), 200);
    says(
        &all.get(&format!("{path}?pedido=1")),
        &["This request was charged already: 8.00, still owed: 8.00."],
    );
    says(
        &all.get(&one),
        &["charged to the patron: 8.00, still owed: 8.00"],
    );
    says(
        &all.get(&format!("{one}/historico")),
        &["Costs: 8.00. Paid: not said"],
    );
    drop(server);
}
