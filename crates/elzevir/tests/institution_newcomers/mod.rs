// SPDX-License-Identifier: GPL-3.0-or-later
//! A person of the institution who has no record at the library, through the running server
//! (docs/specs/operations/institutional-login.md, section 7).

use super::*;

const WAY: &str = "/conta/entrar/1/ir?daqui=1";
const DOOR: &str = "/conta/entrar/1";

#[test]
fn who_has_no_record_is_registered_and_kept_up_to_date_as_the_library_chose() {
    let data = tempfile::tempdir().unwrap();
    let provider = Provider::start(data.path());
    let (_server, address) = library(data.path());
    let ana = Person::of(address, "ana");
    offered(&ana, &provider);
    let offer = |version: u8, more: &str| {
        let whole = "leitores=sim&achar=external_id&campo=matricula";
        let fields = format!("row_version={version}&{whole}{more}");
        ana.post(&format!("{LIST}/1/leitores"), &fields)
    };

    // Neither choice is kept without the place where the records are made.
    let nowhere = offer(2, "&sem_cadastro=register&unidade=1&categoria=");
    status(&nowhere, 422);
    assert!(
        nowhere.contains("choose the branch of the new records"),
        "{nowhere}"
    );
    let checked = "name=\"sem_cadastro\" value=\"register\" checked";
    assert!(nowhere.contains(checked), "{nowhere}");
    let waits = offer(2, "&sem_cadastro=ask&unidade=1");
    status(&waits, 422);
    assert!(
        waits.contains("no patron category is marked for new patrons to wait in"),
        "{waits}"
    );
    status(&offer(2, "&sem_cadastro=other&unidade=1"), 400);
    let chosen = "&sem_cadastro=register&unidade=1&categoria=1&traz_email=sim";
    status(&offer(2, chosen), 303);
    let page = ana.get(&format!("{LIST}/1"));
    assert!(
        page.contains(checked) && page.contains("name=\"traz_email\" value=\"sim\" checked"),
        "{page}"
    );
    let history = ana.get(&format!("{LIST}/1/historico"));
    assert!(
        history.contains("Who has no record: registered at once.")
            && history.contains("Each sign-in brings the e-mail."),
        "{history}"
    );

    let dora = |email: &str| {
        [
            ("sub", json!("d4")),
            ("matricula", json!("2026777")),
            ("given_name", json!("Dora")),
            ("family_name", json!("Inventada")),
            ("email", json!(email)),
        ]
    };
    let mut browser = Browser::new(address);
    let came = browser.comes_by(&provider, WAY, DOOR, &dora("dora@ficticia.example"));
    status(&came, 303);
    let account = browser.get("/conta");
    assert!(
        account.contains("Dora") && account.contains("Linked since"),
        "{account}"
    );
    // The next time the e-mail that changed there comes along, and it is the same record.
    let mut later = Browser::new(address);
    let came = later.comes_by(&provider, WAY, DOOR, &dora("inventada@ficticia.example"));
    status(&came, 303);
    let desk = Person::of(address, "desk");
    let record = desk.get("/equipe/leitores/3/editar");
    for kept in ["Inventada", "2026777", "inventada@ficticia.example"] {
        assert!(record.contains(kept), "{kept}: {record}");
    }
    status(&desk.get("/equipe/leitores/4/editar"), 404);
    let history = desk.get("/equipe/leitores/3/historico");
    assert!(
        history.contains("Registered by the login University, and linked to it")
            && history.contains("E-mail changed by the login University")
            && !history.contains("dora@ficticia.example"),
        "{history}"
    );

    // Whoever may already be on file is sent to the desk, and nothing is made.
    let same_names = [
        ("sub", json!("c9")),
        ("matricula", json!("2026888")),
        ("given_name", json!("Caio")),
        ("family_name", json!("Fictícia")),
    ];
    let known = Browser::new(address).comes_by(&provider, WAY, DOOR, &same_names);
    status(&known, 401);
    assert!(known.contains("did not find your record"), "{known}");
    status(&desk.get("/equipe/leitores/4/editar"), 404);
}
