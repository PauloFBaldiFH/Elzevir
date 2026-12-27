// SPDX-License-Identifier: GPL-3.0-or-later
//! Our book on its way to a partner library and back, on the staff pages
//! (docs/specs/circulation/interlibrary-loan.md, section 5).

use elzevir_app::circulation_settings::{
    Choice, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};
use elzevir_data::policy_choice::ChoiceKey;

use super::*;

const DESK: &str = "/equipe/circulacao/devolucao";

/// Three books of ours: the second is with a patron, the third is not for loan, which goes
/// only with an exception.
fn with_books(data: &Path) -> (Server, [Person; 3]) {
    lending_rules(data);
    let store = open(data);
    let command = CirculationSettingsCommand::Save {
        choice: Choice(ChoiceKey::AllowNotForLoanOverride),
        value: ChoiceValue::Boolean(true),
        row_version: store.circulation_row().unwrap().row_version,
        reason: Some("Fictional".to_owned()),
    };
    submit(&store, WriteCommand::CirculationSettings(command));
    store.shutdown().unwrap();
    let served = served(data);
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO works (id, title) VALUES (900, 'Our Book');
             INSERT INTO instances (id, work_id, title) VALUES (900, 900, 'Our Book');
             INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                                not_for_loan)
                 SELECT 900 + n, 900, 'OURS-' || n, b.id, b.id, p.id, n = 3
                 FROM (SELECT 1 AS n UNION SELECT 2 UNION SELECT 3),
                      (SELECT min(id) AS id FROM branches) b,
                      (SELECT min(id) AS id FROM circulation_policies) p;",
        )
        .unwrap();
    served
}

/// A loan the partner that only asks wants from us, approved.
fn asked(all: &Person, title: &str) -> String {
    let (new, token) = (format!("{REQUESTS}/nova"), all.token());
    let place = branch(&all.get(&new));
    let form =
        format!("csrf={token}&de=parceira&parceira=2&tipo=livro&titulo={title}&unidade={place}");
    let page = all.done(&new, &form);
    let number = page.split_once("Request number ").unwrap().1;
    let one = format!("{REQUESTS}/{}", number.split_once(' ').unwrap().0);
    step(all, &one, "aprovar");
    one
}

fn send(all: &Person, one: &str, rest: &str) -> String {
    let (token, version) = (all.token(), value_of(&all.get(one), "versao").clone());
    format!("csrf={token}&versao={version}&acao=mandar&{rest}")
}

#[test]
fn a_book_of_ours_goes_to_a_partner_and_comes_back_by_the_desk() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, _]) = with_books(data.path());
    let token = all.token();
    // The days we usually lend to it are proposed.
    let partner = format!("{PARTNERS}/2");
    let version = value_of(&all.get(&partner), "versao").clone();
    let form = format!("csrf={token}&versao={version}&acao=salvar&nome=Asks+Library&em_uso=sim");
    let answer = all.post(&partner, &format!("{form}&dias_nossos=0"));
    assert_status(&answer, 422);
    all.done(&partner, &format!("{form}&dias_nossos=30"));
    says(&all.get(&partner), &["name=\"dias_nossos\" value=\"30\""]);

    let one = asked(&all, "Our+Book");
    let page = all.get(&one);
    says(
        &page,
        &["Our book was sent to the partner", "We want it back by"],
    );
    let proposed = page.split_once("name=\"devolver\" value=\"").unwrap().1;
    assert!(!proposed.starts_with('"'), "a day is proposed");

    let refused = all.post(
        &one,
        &send(&all, &one, "codigo=NOTHING&devolver=2999-12-31"),
    );
    assert_status(&refused, 422);
    says(&refused, &["value=\"NOTHING\"", "value=\"2999-12-31\""]);
    let refused = all.post(&one, &send(&all, &one, "codigo=OURS-1&devolver=2001-01-01"));
    assert_status(&refused, 422);
    says(&refused, &["has already passed"]);

    let page = all.done(&one, &send(&all, &one, "codigo=OURS-1&devolver=2999-12-31"));
    says(
        &page,
        &[
            "Now: Our book is with the partner.",
            "OURS-1 · Our Book",
            "check it in as any other",
            "/equipe/circulacao/devolucao?codigo=OURS-1",
            "The partner will not give the book back",
        ],
    );
    never(&page, &["value=\"cancelar\"", "value=\"mandar\""]);
    let read_only = sees.get(&one);
    says(&read_only, &["OURS-1 · Our Book"]);
    never(&read_only, &["value=\"perdido\"", "value=\"prazo\""]);
    says(
        &all.get(&format!("{REQUESTS}?passo=com-parceira")),
        &["1 request", "Back by"],
    );
    // The public reads that it is out, and never where.
    let public = super::super::request(all.address, "GET", "/record/900", "", "");
    says(&public, &["2999"]);
    never(&public, &["Asks Library", "partner"]);

    let version = value_of(&page, "versao").clone();
    let day = format!("csrf={token}&versao={version}&acao=prazo&devolver=");
    let refused = all.post(&one, &day);
    assert_status(&refused, 422);
    says(&refused, &["the day we want the book back is missing"]);
    let page = all.done(&one, &format!("{day}2999-11-30"));
    says(&page, &["Date changed.", "value=\"2999-11-30\""]);

    let place = branch(&all.get(&format!("{REQUESTS}/nova")));
    let read = format!("csrf={token}&desk={place}&barcode=OURS-1");
    let answer = all.done(DESK, &read);
    says(
        &answer,
        &["Returned: OURS-1", "It came back from Asks Library"],
    );
    let page = all.get(&one);
    says(&page, &["Our book came back"]);
    never(&page, &["What to do now"]);
    let trail = all.get(&format!("{one}/historico"));
    says(&trail, &["Our book OURS-1 was sent to the partner"]);
    says(
        &all.get("/equipe/circulacao/exemplar/901/historico"),
        &["Our book OURS-1 was sent to the partner"],
    );
    drop(server);
}

#[test]
fn what_the_rules_ask_is_confirmed_for_the_barcode_read() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ..]) = with_books(data.path());
    let token = all.token();
    let place = branch(&all.get(&format!("{REQUESTS}/nova")));
    let lend = |code: &str| format!("csrf={token}&op=lend&barcode={code}&desk={place}");
    says(
        &all.done("/equipe/leitores/1/circulacao", &lend("OURS-2")),
        &["Lent until"],
    );

    let one = asked(&all, "With+a+Patron");
    let asks = all.post(&one, &send(&all, &one, "codigo=OURS-2&devolver=2999-12-31"));
    assert_status(&asks, 422);
    says(
        &asks,
        &[
            "Another patron has this item.",
            "Source:",
            "Next:",
            "name=\"confirmado\" value=\"OURS-2\"",
            "Confirm and send it anyway",
        ],
    );
    // Another barcode typed over it was not confirmed: it asks for its own reasons.
    let other = "codigo=OURS-3&devolver=2999-12-31&confirmado=OURS-2";
    let asks = all.post(&one, &send(&all, &one, other));
    assert_status(&asks, 422);
    says(&asks, &["name=\"excecao\"", "name=\"exception_note\""]);
    let bare = "codigo=OURS-3&devolver=2999-12-31&excecao=1&exception_note=";
    let asks = all.post(&one, &send(&all, &one, bare));
    assert_status(&asks, 422);
    says(&asks, &["name=\"exception_note\""]);
    let given = format!("{bare}The+director+agreed");
    let page = all.done(&one, &send(&all, &one, &given));
    says(&page, &["Now: Our book is with the partner.", "OURS-3"]);

    let two = asked(&all, "Confirmed");
    let sure = "codigo=OURS-2&devolver=2999-12-31&confirmado=OURS-2";
    let page = all.done(&two, &send(&all, &two, sure));
    says(&page, &["Now: Our book is with the partner."]);

    // A patron who comes for it is told where it is.
    let answer = all.post("/equipe/leitores/1/circulacao", &lend("OURS-2"));
    says(&answer, &["This item is with a partner library."]);

    // The partner says it is lost.
    let lost = "acao=perdido";
    let version = value_of(&all.get(&two), "versao").clone();
    let lost = format!("csrf={token}&versao={version}&{lost}&motivo=Lost+in+the+post");
    says(
        &all.done(&two, &lost),
        &["Now: Cancelled.", "Lost in the post"],
    );
    says(
        &all.get(&format!("{two}/historico")),
        &["The partner did not give our book back: Lost in the post"],
    );
    drop(server);
}
