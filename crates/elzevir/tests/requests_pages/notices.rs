// SPDX-License-Identifier: GPL-3.0-or-later
//! What is told of a request, on the pages of the staff and of the patron
//! (docs/specs/circulation/interlibrary-loan.md, section 7).

use elzevir_app::notices::{NoticeAbout, NoticeQueue as _, RequestAbout};

use super::portal::{OWN, form, opened, token};
use super::*;

const CHOICES: &str = "/equipe/admin/escolhas";
const TEXTS: &str = "/equipe/admin/avisos/textos/previa";

fn change(data: &Path, sql: &str) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(sql)
        .unwrap();
}

/// Sends the form of the choice that `what` names, to preview it or to save it.
pub(super) fn choose(all: &Person, what: &str, action: &str) -> String {
    let page = all.get(CHOICES);
    // Each form has the version of its own group.
    let one = what
        .split_once('&')
        .unwrap()
        .0
        .replacen("choice=", "value=\"", 1);
    let before = page.split_once(&format!("{one}\"")).unwrap().0;
    let form = before.rsplit_once("<form").unwrap().1;
    let (token, version) = (all.token(), value_of(form, "row_version").clone());
    let body = format!("csrf={token}&row_version={version}&action={action}&{what}");
    all.post(CHOICES, &body)
}

/// Each message about a request that waits, and where it goes.
fn told(data: &Path) -> Vec<(String, RequestAbout)> {
    let store = open(data);
    let waiting = store.pending_emails(50).unwrap();
    store.shutdown().unwrap();
    waiting
        .into_iter()
        .filter_map(|notice| match notice.about {
            NoticeAbout::Request(about) => Some((notice.to.unwrap_or_default(), about)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_step_tells_the_patron_and_the_staff_write_to_them() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, _, _]) = served(data.path());
    let (token, new) = (all.token(), format!("{REQUESTS}/nova"));
    let place = branch(&all.get(&new));
    for title in ["Rare+Book", "Other+Book"] {
        let form = format!(
            "csrf={token}&cartao=000123&tipo=livro&titulo={title}&autor=Fictional&unidade={place}"
        );
        all.done(&new, &form);
    }
    let (one, two) = (format!("{REQUESTS}/1"), format!("{REQUESTS}/2"));

    // Nobody to reach: said beforehand, with no box, and refused with what was typed.
    change(data.path(), "UPDATE patrons SET email = NULL");
    let page = all.get(&one);
    says(&page, &["no e-mail address or phone number"]);
    never(&page, &["name=\"avisar\"", "value=\"avisar\""]);
    let tell = format!("csrf={token}&acao=avisar&texto=Next+week");
    let answer = all.post(&one, &tell);
    assert_status(&answer, 422);
    says(
        &answer,
        &["Not sent: the patron has no", "Next week</textarea>"],
    );

    change(data.path(), "UPDATE patrons SET email = 'ana@example.org'");
    let page = all.get(&one);
    says(
        &page,
        &["name=\"avisar\" value=\"1\" checked", "Tell the patron"],
    );
    let page = all.done(&one, &tell);
    says(
        &page,
        &[
            "Sent to the patron, and kept",
            "Sent to the patron</p>",
            "Next week",
        ],
    );
    says(
        &all.get(&format!("{one}/historico")),
        &["A message was sent to the patron"],
    );
    step(&all, &one, "cancelar&motivo=Nobody+has+it&avisar=1");
    // Without the box, nobody is told.
    step(&all, &two, "cancelar&motivo=Given+by+hand");

    // Who does not want them is not written to.
    let page = all.get("/equipe/leitores/1/editar");
    says(&page, &["name=\"pedido\" value=\"1\" checked"]);
    let off = all.post(
        "/equipe/leitores/1/avisos",
        &format!("csrf={}&sugestao=1", all.token()),
    );
    assert_status(&off, 303);
    never(
        &all.get("/equipe/leitores/1/editar"),
        &["name=\"pedido\" value=\"1\" checked"],
    );
    step(&all, &two, "retomar");
    says(&all.get(&two), &["does not want messages about these"]);
    let center = all.get("/equipe/circulacao/central-de-avisos");
    says(
        &center,
        &[
            "News of a request to another library",
            "Request to another library not met",
        ],
    );
    drop(server);
    let said: Vec<_> = told(data.path())
        .into_iter()
        .map(|(to, about)| (to, about.number, about.said))
        .collect();
    let to = || "ana@example.org".to_owned();
    assert_eq!(
        said,
        [
            (to(), 1, "Next week".to_owned()),
            (to(), 1, "Nobody has it".to_owned())
        ]
    );
}

#[test]
fn the_library_chooses_to_be_told_and_where() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ana]) = opened(data.path(), &[]);
    // Off, neither the choice nor the preference is there.
    never(&all.get(CHOICES), &["request_mails"]);
    never(&ana.get("/conta"), &["name=\"pedido\""]);
    assert_status(&all.switch_module("interlibrary_loan", true), 303);
    says(&ana.get("/conta"), &["name=\"pedido\" value=\"1\" checked"]);
    let page = all.get(CHOICES);
    says(
        &page,
        &[
            "ILLSendStaffNotices",
            "ILLDefaultStaffEmail",
            "E-mail address",
        ],
    );

    let choose = |what: &str, action: &str| choose(&all, what, action);
    let mails = "choice=opac.interlibrary.request_mails\
                 &value=ILL_REQUEST_CANCEL&value=ILL_REQUEST_MODIFIED";
    says(
        &choose(mails, "preview"),
        &["2 of 2 branches have no e-mail address: nobody"],
    );
    assert_status(&choose(mails, "save"), 303);
    let address = "choice=opac.interlibrary.request_mail_address&value=text&amount=";
    assert_status(&choose(&format!("{address}nowhere"), "save"), 422);
    let one = choose(&format!("{address}requests@library.example"), "save");
    assert_status(&one, 303);

    let new = format!("{OWN}/nova");
    ana.done(&new, &form(&ana, "Rare+Book", ""));
    let csrf = token(&ana);
    ana.done(
        &format!("{OWN}/1/nota"),
        &format!("csrf={csrf}&nota=Any+edition"),
    );
    ana.done(&format!("{OWN}/1/desistir"), &format!("csrf={csrf}"));
    drop(server);
    let said: Vec<_> = told(data.path())
        .into_iter()
        .map(|(to, about)| (to, about.card, about.said))
        .collect();
    let row = |said: &str| {
        (
            "requests@library.example".to_owned(),
            "000123".to_owned(),
            said.to_owned(),
        )
    };
    assert_eq!(said, [row("Any edition"), row("")]);
}

#[test]
fn each_text_is_changed_and_previewed() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, _, _]) = served(data.path());
    let token = all.token();
    for (kind, body, shown) in [
        ("ILL_PICKUP_READY", "Come+for+%7Btitle%7D", "Come for "),
        ("ILL_REQUEST_UNAVAIL", "No%3A+%7Breason%7D", "No: "),
        (
            "ILL_REQUEST_UPDATE",
            "News%3A+%7Bmessage%7D",
            "News: The partner library says",
        ),
        ("ILL_REQUEST_CANCEL", "Card+%7Bcard%7D", "Card "),
        (
            "ILL_REQUEST_MODIFIED",
            "Now%3A+%7Bnote%7D",
            "Now: Any edition will do.",
        ),
    ] {
        let preview = |body: &str| {
            let form = format!("csrf={token}&kind={kind}&subject=Request+%7Bnumber%7D&body={body}");
            all.post(TEXTS, &form)
        };
        let page = preview(body);
        assert_status(&page, 200);
        let shows = page.split_once("id=\"notice-preview\"").unwrap().1;
        says(shows.split_once("</section>").unwrap().0, &[shown]);
        assert_status(&preview("%7Bissue%7D"), 422);
    }
    // The library knows the patron by the card.
    let named = format!("csrf={token}&kind=ILL_REQUEST_CANCEL&subject=S&body=%7Bname%7D");
    assert_status(&all.post(TEXTS, &named), 422);
    drop(server);
}
