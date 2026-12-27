// SPDX-License-Identifier: GPL-3.0-or-later
//! What a patron asks of other libraries on the OPAC, and what the staff see of it
//! (docs/specs/circulation/interlibrary-loan.md, section 6).

use super::super::{patron_sign_in, start_with_password, stock};
use super::*;

pub(super) const OWN: &str = "/conta/pedidos-a-outras-bibliotecas";
const PATH_OF_RECORD: &str = "/record/1";

/// The staff account that may do everything and Ana, who has a password, with the rules in
/// `values` for every scope; the module is off.
pub(super) fn opened(data: &Path, values: &[(&str, &str)]) -> (Server, [Person; 2]) {
    let ana = library(data);
    stock(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "all".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: Permission::ALL.iter().copied().collect(),
        }),
    );
    let values = values
        .iter()
        .map(|(kind, value)| ((*kind).to_owned(), Some((*value).to_owned())))
        .collect();
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values,
        })),
    );
    store.shutdown().unwrap();
    let (server, address) = start_with_password(data, ana);
    let people = [sign_in(address, "all"), patron_sign_in(address)];
    (server, people.map(|session| Person { address, session }))
}

pub(super) fn token(ana: &Person) -> String {
    super::super::csrf(&ana.get("/conta")).to_owned()
}

/// The form of a loan of `title`, with `more`.
pub(super) fn form(ana: &Person, title: &str, more: &str) -> String {
    let place = branch(&ana.get(&format!("{OWN}/nova")));
    let token = token(ana);
    format!(
        "csrf={token}&tipo=livro&titulo={title}&autor=Fictional+Author&unidade={place}\
         &nota=For+a+class{more}"
    )
}

#[test]
fn a_patron_asks_and_follows_until_the_library_refuses() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ana]) = opened(data.path(), &[("interlibrary_patron_open", "1")]);
    let new = format!("{OWN}/nova");
    // Off, nothing answers and nothing leads there.
    for path in [OWN, &new] {
        assert_status(&ana.get(path), 404);
    }
    never(&ana.get("/conta"), &[OWN]);
    assert_status(&all.switch_module("interlibrary_loan", true), 303);
    says(&ana.get("/conta"), &[OWN, "Requests to other libraries"]);

    // Who found nothing starts with the words.
    says(
        &ana.get("/search?q=nowhere+found"),
        &["nova?titulo=nowhere"],
    );
    says(
        &ana.get(&format!("{new}?titulo=nowhere+found")),
        &["value=\"nowhere found\"", "Ask another library"],
    );
    // A title is required, and what was typed stays.
    let answer = ana.post(&new, &form(&ana, "", ""));
    assert_status(&answer, 422);
    says(
        &answer,
        &["is empty", "value=\"Fictional Author\"", "For a class"],
    );

    let page = ana.done(&new, &form(&ana, "Rare+Book", ""));
    says(
        &page,
        &[
            "Request sent.",
            "Rare Book",
            "Waiting for the library to decide",
            "Your message: For a class",
            "I no longer want it",
        ],
    );
    // The same again, and over the limit: told first, then taken to be decided.
    let answer = ana.post(&new, &form(&ana, "rare+book", ""));
    assert_status(&answer, 200);
    says(
        &answer,
        &[
            "seems to be for the same",
            "name=\"confirmar\"",
            "Send anyway",
            "which is the limit of your category",
            "You may ask all the same",
        ],
    );
    let page = ana.done(&new, &form(&ana, "rare+book", "&confirmar=1"));
    says(&page, &["It is over the limit of requests"]);

    let queue = all.get(REQUESTS);
    says(
        &queue,
        &["Asked for by the patron", "The patron is over the limit"],
    );
    let two = format!("{REQUESTS}/2");
    says(
        &all.get(&two),
        &[
            "What the patron told the library",
            "For a class",
            "The patron reads this reason",
        ],
    );
    step(&all, &two, "recusar&motivo=Too+many+at+once");
    says(&ana.get(OWN), &["Refused", "Reason: Too many at once"]);
    says(
        &all.get(&format!("{two}/historico")),
        &["Asked for by the patron on the catalog: rare book"],
    );
    drop(server);
}

#[test]
fn a_patron_gives_up_and_changes_the_message() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ana]) = opened(data.path(), &[]);
    assert_status(&all.switch_module("interlibrary_loan", true), 303);
    let new = format!("{OWN}/nova");
    ana.done(&new, &form(&ana, "One", ""));
    ana.done(&new, &form(&ana, "Two", ""));
    let token = token(&ana);
    let page = ana.done(
        &format!("{OWN}/1/nota"),
        &format!("csrf={token}&nota=Any+edition"),
    );
    says(&page, &["Message saved.", "Your message: Any edition"]);
    let long = "a".repeat(1_001);
    let answer = ana.post(
        &format!("{OWN}/1/nota"),
        &format!("csrf={token}&nota={long}"),
    );
    assert_status(&answer, 422);
    says(&answer, &[&long, "at most 1000 characters"]);
    let page = ana.done(&format!("{OWN}/1/desistir"), &format!("csrf={token}"));
    says(&page, &["Noted: you no longer want", "Cancelled"]);
    // Twice, or one that is not theirs, or without the token.
    let again = ana.post(&format!("{OWN}/1/desistir"), &format!("csrf={token}"));
    assert_status(&again, 422);
    says(&again, &["this request has changed", "Cancelled"]);
    let gone = ana.post(&format!("{OWN}/99/desistir"), &format!("csrf={token}"));
    assert_status(&gone, 404);
    assert_status(&ana.post(&format!("{OWN}/2/desistir"), "csrf=x"), 403);

    // Once a partner was asked, the staff are told instead.
    let partner = format!(
        "csrf={}&acao=salvar&nome=Lends&empresta=sim&em_uso=sim",
        all.token()
    );
    assert_status(&all.post(&format!("{PARTNERS}/nova"), &partner), 303);
    let two = format!("{REQUESTS}/2");
    step(&all, &two, "aprovar");
    step(&all, &two, "pedir&parceira=1");
    let page = ana.done(&format!("{OWN}/2/desistir"), &format!("csrf={token}"));
    says(
        &page,
        &["The library will cancel it", "Asked of another library"],
    );
    says(&all.get(&two), &["The patron has not wanted it since"]);
    drop(server);
}

#[test]
fn who_may_not_ask_and_what_the_library_has() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ana]) = opened(data.path(), &[("interlibrary_requests", "0")]);
    assert_status(&all.switch_module("interlibrary_loan", true), 303);
    // Not offered on the account, and explained at its address.
    never(&ana.get("/conta"), &[OWN]);
    let page = ana.get(&format!("{OWN}/nova"));
    assert_status(&page, 403);
    says(
        &page,
        &[
            "does not make requests to other libraries here",
            "talk to the desk",
        ],
    );
    never(&page, &["name=\"titulo\""]);

    let nobody = Person {
        address: ana.address,
        session: String::new(),
    };
    let start = nobody.get(&format!("{OWN}/nova?titulo=Rare+Book"));
    assert_status(&start, 303);
    says(&start, &["/conta/entrar?voltar=%2Fconta%2Fpedidos"]);
    // The record has an Item, so it leads to a hold and not to another library.
    never(&nobody.get(PATH_OF_RECORD), &[OWN]);
    drop(server);
}

#[test]
fn the_desk_confirms_one_over_the_limit() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, _]) = opened(data.path(), &[("interlibrary_branch_year", "0")]);
    assert_status(&all.switch_module("interlibrary_loan", true), 303);
    let new = format!("{REQUESTS}/nova");
    let form = format!(
        "csrf={}&cartao=000123&tipo=livro&titulo=Rare+Book&unidade={}",
        all.token(),
        branch(&all.get(&new))
    );
    let answer = all.post(&new, &form);
    assert_status(&answer, 422);
    says(
        &answer,
        &[
            "Not saved yet: the pickup branch",
            "Source: the circulation rule of the branch",
            "name=\"confirmar\"",
            "Save anyway",
        ],
    );
    says(
        &all.done(&new, &format!("{form}&confirmar=1")),
        &["Request saved.", "Approved"],
    );
    drop(server);
}
