// SPDX-License-Identifier: GPL-3.0-or-later
//! The requests between libraries on the staff pages
//! (docs/specs/circulation/interlibrary-loan.md, items 16 to 30; evolution roadmap item
//! W6-03). Every library and person is fictional.

use std::path::Path;

use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::circulation_rules::RuleScopeKey;

use super::cash_pages::{Person, never, says};
use super::{Server, assert_status, library, selected_desk, sign_in, start, value_of};
use crate::store_access::{open, submit};

mod batches;
mod copies;
mod costs;
mod labels;
mod notices;
mod partner_mail;
mod portal;
mod sendings;

const REQUESTS: &str = "/equipe/circulacao/emprestimo-entre-bibliotecas";
const PARTNERS: &str = "/equipe/circulacao/parceiras";

/// `all` may do everything, `sees` only sees the requests, and `lends` only lends. The
/// module is on, with a partner that lends books and one that only asks.
fn served(data: &Path) -> (Server, [Person; 3]) {
    library(data);
    let store = open(data);
    for (login, permissions) in [
        ("all", Permission::ALL.to_vec()),
        (
            "sees",
            vec![Permission::StaffInterface, Permission::InterlibraryView],
        ),
        (
            "lends",
            vec![Permission::StaffInterface, Permission::OperateDesk],
        ),
    ] {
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
    let (server, address) = start(data);
    let people = ["all", "sees", "lends"].map(|login| Person {
        address,
        // The page that explains a refusal is for who reads pages.
        session: format!("{}Accept: text/html\r\n", sign_in(address, login)),
    });
    let all = &people[0];
    assert_status(&all.switch_module("interlibrary_loan", true), 303);
    let token = all.token();
    for form in [
        "nome=Lends+Library&empresta=sim&em_uso=sim",
        "nome=Asks+Library&em_uso=sim",
    ] {
        let form = format!("csrf={token}&acao=salvar&{form}");
        assert_status(&all.post(&format!("{PARTNERS}/nova"), &form), 303);
    }
    (server, people)
}

/// The number of the branch the form offers.
fn branch(page: &str) -> String {
    let select = page.split_once("name=\"unidade\"").unwrap().1;
    let value = select.split_once("value=\"").unwrap().1;
    value.split_once('"').unwrap().0.to_owned()
}

/// Sends a step of the request at `address`, over the version its page shows.
fn step(person: &Person, address: &str, what: &str) -> String {
    let version = value_of(&person.get(address), "versao").clone();
    let token = person.token();
    person.done(
        address,
        &format!("csrf={token}&versao={version}&acao={what}"),
    )
}

#[test]
fn a_book_is_asked_for_a_patron_refused_by_one_partner_and_promised_when_asked_again() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, _]) = served(data.path());
    says(&all.get(REQUESTS), &["There is no request here."]);
    let (token, new) = (all.token(), format!("{REQUESTS}/nova"));
    let place = branch(&all.get(&new));

    // What is refused comes back as it was typed, and nothing is written.
    let form = |card: &str, title: &str, day: &str| {
        format!(
            "csrf={token}&cartao={card}&tipo=livro&titulo={title}&autor=Fictional+Author\
             &unidade={place}&ate={day}&nota=By+the+window"
        )
    };
    for (card, title, day, why) in [
        (
            "999",
            "Rare+Book",
            "",
            "no patron you can see has this card",
        ),
        ("000123", "", "", "is empty"),
        ("000123", "Rare+Book", "2001-01-31", "has already passed"),
        (
            "000123",
            "Rare+Book",
            "nunca",
            "is not a day of the calendar",
        ),
    ] {
        let answer = all.post(&new, &form(card, title, day));
        assert_status(&answer, 422);
        let typed = ["value=\"Fictional Author\"", "data-warn-unsaved=\"typed\""];
        says(&answer, &[why, typed[0], typed[1]]);
    }

    let page = all.done(&new, &form("000123", "Rare+Book", "2999-12-31"));
    says(
        &page,
        &[
            "Request saved.",
            "Request number 1 · Loan of a book",
            "Approved, still to be asked of a partner",
            "Silva",
            "By the window",
            "Lends Library",
        ],
    );
    // The one that lends nothing is not offered.
    never(&page, &["Asks Library", "The partner cannot"]);

    let one = format!("{REQUESTS}/1");
    let page = step(&all, &one, "pedir&parceira=1&referencia=L-7");
    says(&page, &["waiting for the answer of the partner", "L-7"]);
    let page = step(&all, &one, "nao-pode&motivo=On+loan+there");
    says(
        &page,
        &["still to be asked of a partner", ": On loan there"],
    );
    step(&all, &one, "pedir&parceira=1");
    let page = step(&all, &one, "vai-enviar&referencia=L-9");
    says(&page, &["Now: The partner will send it.", "L-9"]);
    // A book is not delivered as a copy is.
    let answer = all.post(&one, &format!("csrf={token}&versao=1&acao=entregue"));
    assert_status(&answer, 422);

    // The queue has it where it waits, and names the patron only to who may read one.
    let arrival = format!("{REQUESTS}?passo=chegada");
    says(&all.get(&arrival), &["1 request", "Rare Book", "Silva"]);
    let page = sees.get(&arrival);
    says(&page, &["Rare Book", "A patron"]);
    never(&page, &["000123", "/nova\""]);
    let page = sees.get(&one);
    says(&page, &["Rare Book", "A patron"]);
    never(&page, &["000123", "What to do now", "New comment"]);
    says(&all.get(&format!("{REQUESTS}?q=000123")), &["Rare Book"]);
    says(
        &all.get(&format!("{REQUESTS}?q=nothing+like+it")),
        &["No request here has these words."],
    );

    let trail = sees.get(&format!("{one}/historico"));
    says(
        &trail,
        &[
            "Asked for by the staff for a patron: Rare Book",
            "Asked of a partner library: Lends Library",
            "The partner library cannot: On loan there",
        ],
    );
    never(&trail, &["000123"]);
    drop(server);
}

/// One rule of loan, with the name of a policy to choose.
fn lending_rules(data: &Path) {
    let store = open(data);
    let policy = elzevir_app::codes::NamedCode {
        table: elzevir_app::codes::CodeTable::ItemType,
        code: "P1".to_owned(),
        name: "Two weeks".to_owned(),
    };
    let command = elzevir_app::catalog::CatalogCommand::NameCodes(vec![policy]);
    submit(&store, WriteCommand::Catalog(command));
    let rules = [("maxissueqty", "5"), ("issuelength", "14")]
        .map(|(rule, value)| (rule.to_owned(), Some(value.to_owned())));
    let command = CirculationCommand::SetRules(RuleChange {
        scope: RuleScopeKey::default(),
        values: rules.into(),
    });
    submit(&store, WriteCommand::Circulation(command));
    store.shutdown().unwrap();
}

fn its_record_says_whose_it_is(all: &Person) {
    // Whoever opens the record reads whose it is, and the public finds none.
    let record = all.get("/equipe/acervo/instancia/1/campos?level=instance");
    says(
        &record,
        &["Of Lends Library, lent to us for request number 1"],
    );
    let listed = all.get("/equipe/acervo?q=ILL-1");
    says(&listed, &["Rare Book"]);
    public_finds_none(all.address);
}

/// No address of the public shows the book of the partner. That a hidden record shows at no
/// public address at all is in `opac_rules.rs`.
fn public_finds_none(address: std::net::SocketAddr) {
    for path in [
        "/",
        "/search?q=rare",
        "/search/sugestoes?q=rare",
        "/record/1",
        "/record/1/export?format=marcxml",
        "/api/v1/search?q=rare",
        "/api/v1/instances/1",
        "/sru?version=1.1&operation=searchRetrieve&query=rare&recordSchema=marcxml",
        "/oai?verb=ListRecords&metadataPrefix=marcxml",
        "/oai?verb=ListRecords&metadataPrefix=oai_dc",
    ] {
        let answer = super::request(address, "GET", path, "", "");
        never(&answer, &["Rare Book", "ILL-1", "Lends Library"]);
    }
}

#[test]
fn a_book_that_arrives_is_lent_to_who_asked_and_sent_back() {
    let data = tempfile::tempdir().unwrap();
    lending_rules(data.path());
    let (server, [all, sees, _]) = served(data.path());
    let (token, new, one) = (
        all.token(),
        format!("{REQUESTS}/nova"),
        format!("{REQUESTS}/1"),
    );
    let place = branch(&all.get(&new));
    let form = format!(
        "csrf={token}&cartao=000123&tipo=livro&titulo=Rare+Book&autor=Fictional&unidade={place}"
    );
    all.done(&new, &form);
    let page = step(&all, &one, "pedir&parceira=1");
    says(
        &page,
        &["The book arrived", "value=\"ILL-1\"", ">Two weeks</option>"],
    );

    // What is refused comes back as it was typed.
    let version = value_of(&page, "versao").clone();
    let arrive = |code: &str, day: &str| {
        format!("csrf={token}&versao={version}&acao=chegou&codigo={code}&politica=1&devolver={day}")
    };
    let answer = all.post(&one, &arrive("A+B", "2999-12-31"));
    assert_status(&answer, 422);
    says(
        &answer,
        &["has a space", "value=\"A B\"", "value=\"2999-12-31\""],
    );
    assert_status(&all.post(&one, &arrive("ILL-1", "never")), 400);
    let page = all.done(&one, &arrive("ILL-1", "2999-12-31"));
    says(
        &page,
        &[
            "Now: The book arrived, waiting for the patron.",
            "/equipe/acervo?q=ILL-1",
            "The date to give the book back",
            "The book was sent back to the partner",
        ],
    );
    never(
        &sees.get(&one),
        &["The date to give the book back", "sent back to the partner"],
    );

    its_record_says_whose_it_is(&all);

    let desk = "/equipe/circulacao/devolucao";
    let read = format!("csrf={token}&barcode=ILL-1&desk={place}");
    says(
        &all.done(desk, &read),
        &["came for the patron of request number 1"],
    );
    let card = "/equipe/leitores/1/circulacao";
    let lend = format!("csrf={token}&op=lend&barcode=ILL-1&desk={place}&confirmed=1");
    let answer = all.done(card, &lend);
    says(
        &all.get(&one),
        &[
            "The book is with the patron",
            "The patron has the book until",
        ],
    );
    says(&answer, &["Lent until"]);
    never(
        &all.get(&one),
        &["value=\"devolver\"", "value=\"cancelar\""],
    );
    let version = value_of(&all.get(&one), "versao").clone();
    let page = all.done(
        &one,
        &format!("csrf={token}&versao={version}&acao=prazo&devolver=2999-11-30"),
    );
    says(&page, &["Date changed.", "value=\"2999-11-30\""]);

    says(
        &all.done(desk, &read),
        &[
            "This book is of Lends Library",
            "Send it back.",
            "Keep it with the books of the partner libraries.",
        ],
    );
    says(
        &all.get(&format!("{REQUESTS}?passo=devolver")),
        &["1 request", "Rare Book"],
    );
    let page = step(&all, &one, "devolver");
    says(&page, &["Now: Sent back to the partner.", "ILL-1"]);
    never(&page, &["/equipe/acervo?q=ILL-1", "What to do now"]);
    let trail = all.get(&format!("{one}/historico"));
    says(
        &trail,
        &[
            "The book arrived, with barcode ILL-1",
            "The partner wants the book back by",
            "The book was sent back to the partner",
        ],
    );
    drop(server);
}

#[test]
fn what_a_partner_asks_for_is_decided_changed_commented_and_cancelled() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ..]) = served(data.path());
    let new = format!("{REQUESTS}/nova");
    let (token, theirs) = (all.token(), format!("{new}?de=parceira"));
    let page = all.get(&theirs);
    says(&page, &["Library that asks", "Asks Library"]);
    never(&page, &["Card of the patron"]);
    let place = branch(&page);
    let form = format!("csrf={token}&de=parceira&tipo=copia&titulo=An+Article&unidade={place}");
    let answer = all.post(&new, &form);
    assert_status(&answer, 422);
    says(&answer, &["this partner library does not exist"]);
    let page = all.done(&new, &format!("{form}&parceira=2&em=A+Journal&paginas=1-9"));
    says(
        &page,
        &["Waiting for the library to decide", "A Journal", "1-9"],
    );

    // A change over an older version is refused, and what was typed stays.
    let one = format!("{REQUESTS}/1");
    let edit = format!("{one}/alterar");
    let read = value_of(&all.get(&edit), "versao").clone();
    let change = format!("csrf={token}&versao={read}&titulo=The+Article&unidade={place}");
    says(
        &all.done(&edit, &change),
        &["Changes saved.", "The Article"],
    );
    let answer = all.post(&edit, &change.replace("The+", "Other+"));
    assert_status(&answer, 422);
    says(
        &answer,
        &["somebody changed this request", "value=\"Other Article\""],
    );

    says(
        &step(&all, &one, "aprovar"),
        &["still to be sent to the partner"],
    );
    let comment = format!("csrf={token}&acao=comentar&texto=Scanned+on+the+first+floor");
    let page = all.done(&one, &comment);
    says(
        &page,
        &["Comment added.", "Scanned on the first floor", "all"],
    );

    // While it is open the module stays on, and its partner is not deleted.
    says(
        &all.get("/equipe/admin/modulos?modulo=interlibrary_loan"),
        &["1 request between libraries is open", "See the requests"],
    );
    let partner = format!("{PARTNERS}/2");
    let version = value_of(&all.get(&partner), "versao").clone();
    let answer = all.post(
        &partner,
        &format!("csrf={token}&acao=apagar&versao={version}"),
    );
    assert_status(&answer, 422);
    says(&answer, &["1 request between libraries names this partner"]);

    // No reason, no cancelling.
    let version = value_of(&all.get(&one), "versao").clone();
    let act = format!("csrf={token}&versao={version}&acao=cancelar");
    let answer = all.post(&one, &act);
    assert_status(&answer, 422);
    says(&answer, &["is empty. Fill it in."]);
    let page = all.done(&one, &format!("{act}&motivo=No+longer+needed"));
    says(
        &page,
        &["Cancelled", "No longer needed", "Take it up again"],
    );
    let finished = format!("{REQUESTS}?passo=encerrados");
    says(&all.get(&finished), &["The Article"]);
    assert_status(&all.switch_module("interlibrary_loan", false), 303);
    assert_status(&all.get(REQUESTS), 404);
    drop(server);
}

#[test]
fn who_may_not_is_told_which_permission_it_takes() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, lends]) = served(data.path());
    let new = format!("{REQUESTS}/nova");
    let page = lends.get(REQUESTS);
    assert_status(&page, 403);
    says(&page, &["see the requests"]);
    let page = sees.get(&new);
    assert_status(&page, 403);
    says(&page, &["handle the requests"]);
    let answer = sees.post(&new, "csrf=x&titulo=Book");
    assert_status(&answer, 403);
    assert_status(&all.post(&new, "csrf=x&titulo=Book"), 403);
    assert_status(&all.get(&format!("{REQUESTS}/99")), 404);
    assert_status(&all.get(&format!("{REQUESTS}/99/historico")), 404);
    let hub = "/equipe/modulo/circulacao";
    never(&lends.get(hub), &[REQUESTS]);
    says(&sees.get(hub), &[REQUESTS]);
    drop(server);
}
