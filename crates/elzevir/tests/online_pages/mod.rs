// SPDX-License-Identifier: GPL-3.0-or-later
//! The agreements, platforms, and packages of electronic resources on the staff pages
//! (docs/specs/acquisitions/electronic-resources.md, sections 2 to 5; evolution roadmap
//! item W7-04). Every vendor and person is fictional.

use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::cash_pages::{Person, never, plain, says};
use super::{Server, assert_status, library, sign_in, start, value_of};
use crate::store_access::{open, submit};

mod access;

const HOME: &str = "/equipe/acervo-online";
const AGREEMENTS: &str = "/equipe/acervo-online/acordos";
const PLATFORMS: &str = "/equipe/acervo-online/plataformas";
const PACKAGES: &str = "/equipe/acervo-online/pacotes";

/// `all` may do everything, `sees` sees packages only, and `lends` only lends.
fn served(data: &Path) -> (Server, [Person; 3]) {
    library(data);
    let store = open(data);
    for (login, permissions) in [
        ("all", Permission::ALL.to_vec()),
        (
            "sees",
            vec![Permission::StaffInterface, Permission::OnlineCollectionView],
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
        session: sign_in(address, login),
    });
    (server, people)
}

#[test]
fn the_online_collection_is_kept_and_leaves_with_its_module() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, lends]) = served(data.path());
    for page in [HOME, AGREEMENTS, PLATFORMS, PACKAGES] {
        assert_status(&all.get(page), 404);
    }
    assert_status(&all.switch_module("electronic_resources", true), 303);
    says(
        &all.get(HOME),
        &["No agreement has a date close by.", "Agreements (0)"],
    );
    let token = all.token();

    // A period that ends before it starts is explained, and what was typed stays.
    let new = format!("{AGREEMENTS}/novo");
    let typed = |end: &str| {
        format!(
            "csrf={token}&acao=salvar&nome=Base+Fict%C3%ADcia&estado=active&intencao=unsaid\
             &periodo-1-inicio=2020-01-01&periodo-1-fim={end}"
        )
    };
    let refused = all.post(&new, &typed("2019-01-01"));
    says(
        &refused,
        &[
            "Period 1 ends before it starts.",
            "value=\"Base Fictícia\"",
            "value=\"2019-01-01\"",
        ],
    );
    // Without JavaScript another line comes from the server.
    let longer = all.post(
        &new,
        &format!("csrf={token}&acao=mais-periodo&nome=Base&periodo-1-inicio=2020-01-01"),
    );
    says(&longer, &["name=\"periodo-2-inicio\"", "value=\"Base\""]);

    let page = all.done(&new, &typed("2020-12-31"));
    says(
        &page,
        &["The agreement was created.", "value=\"2020-12-31\""],
    );
    says(
        &all.get(HOME),
        &["Base Fictícia", "is still active", "Agreements (1)"],
    );
    says(&all.get(AGREEMENTS), &["Base Fictícia", "Active"]);

    let page = all.done(
        &format!("{PLATFORMS}/nova"),
        &format!(
            "csrf={token}&acao=salvar&nome=Plataforma+Fict%C3%ADcia\
             &endereco=https%3A%2F%2Fplataforma.example&em_uso=1"
        ),
    );
    says(&page, &["The platform was created."]);
    let page = all.done(
        &format!("{PACKAGES}/novo"),
        &format!(
            "csrf={token}&acao=salvar&nome=Peri%C3%B3dicos&plataforma=1&conteudo=journals\
             &escolha=whole&publico=todos&acordo-1=1&em_uso=1"
        ),
    );
    says(&page, &["The package was created."]);
    says(
        &all.get(&format!("{AGREEMENTS}/1/historico")),
        &["Base Fictícia", "all"],
    );
    let agreement = all.get(&format!("{AGREEMENTS}/1"));
    let refused = all.post(
        &format!("{AGREEMENTS}/1"),
        &format!(
            "csrf={token}&acao=apagar&versao={}",
            value_of(&agreement, "versao")
        ),
    );
    says(&refused, &["package"]);

    // Who only sees packages is not told what they were agreed under.
    let package = sees.get(&format!("{PACKAGES}/1"));
    says(&package, &["Periódicos", "Plataforma Fictícia"]);
    never(&package, &["Base Fictícia", "value=\"salvar\""]);
    never(&sees.get(HOME), &["Base Fictícia"]);
    for page in [AGREEMENTS, &format!("{AGREEMENTS}/1")] {
        assert_status(&sees.get(page), 403);
    }
    assert_status(&sees.post(&format!("{PACKAGES}/novo"), "csrf=x"), 403);
    assert_status(&lends.get(HOME), 403);

    assert_status(&all.switch_module("electronic_resources", false), 303);
    assert_status(&all.get(&format!("{PACKAGES}/1")), 404);
    drop(server);
}

/// Sends a file of titles, and gives the first answer.
fn send_file(person: &Person, path: &str, token: &str, file: &str) -> String {
    const MARK: &str = "marca-do-teste";
    let body = format!(
        "--{MARK}\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{token}\r\n\
         --{MARK}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"janeiro.txt\"\r\n\
         Content-Type: text/plain\r\n\r\n{file}\r\n--{MARK}--\r\n"
    );
    let headers = format!(
        "{}Content-Type: multipart/form-data; boundary={MARK}\r\n",
        person.session
    );
    plain(&super::send(person.address, "POST", path, &headers, &body))
}

#[test]
fn a_list_of_titles_is_checked_used_and_tied_on_the_pages() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, _]) = served(data.path());
    assert_status(&all.switch_module("electronic_resources", true), 303);
    let token = all.token();
    let page = all.done(
        &format!("{PACKAGES}/novo"),
        &format!("csrf={token}&acao=salvar&nome=Pacote&conteudo=journals&escolha=whole&publico=todos&em_uso=1"),
    );
    says(&page, &["List of titles: 0 titles"]);
    let titles = format!("{PACKAGES}/1/titulos");
    let file = format!("{titles}/arquivo");
    says(&all.get(&titles), &["has no list yet", "Send a file"]);

    // What is no list is explained, and nothing is kept.
    let refused = send_file(&all, &file, &token, "titulo;issn\r\nA;1");
    assert_status(&refused, 422);
    says(&refused, &["publication_title"]);
    assert_status(&send_file(&all, &file, "outra", "x"), 403);
    assert_status(&send_file(&sees, &file, &token, "x"), 403);

    let head =
        "publication_title\tonline_identifier\tdate_first_issue_online\tembargo_info\ttitle_url";
    let rows = "Revista Alfa\t2345-6789\t1998\tP1Y\thttps://a.example/<b>\r\n\
                Revista Beta\t\t31/12/2000\t\t";
    let answer = send_file(&all, &file, &token, &format!("{head}\r\n{rows}"));
    assert_status(&answer, 303);
    let page = all.get(&file);
    says(
        &page,
        &[
            "The file was read.",
            "2 new titles",
            "Revista Alfa",
            "since 1998; except the last year",
            "Line 3: the date of the first issue",
            "Use this list",
        ],
    );
    says(&all.get(&titles), &["waits for you to check it"]);
    let page = all.done(&format!("{file}/1"), &format!("csrf={token}&acao=usar"));
    says(
        &page,
        &["The list is in use", "Revista Alfa", "Revista Beta"],
    );

    // One title less of two asks for the confirmation.
    let answer = send_file(
        &all,
        &file,
        &token,
        &format!("{head}\r\nRevista Alfa\t2345-6789\t1999\t\t"),
    );
    assert_status(&answer, 303);
    says(
        &all.get(&file),
        &["I confirm that 1 of the 2 titles", "it was since 1998"],
    );
    let refused = all.post(&format!("{file}/2"), &format!("csrf={token}&acao=usar"));
    assert_status(&refused, 422);
    says(&refused, &["1 of the 2 titles would leave"]);
    all.done(
        &format!("{file}/2"),
        &format!("csrf={token}&acao=usar&muitos=1"),
    );
    says(
        &all.get(&format!("{titles}?estado=left")),
        &["Revista Beta"],
    );

    let title = "/equipe/acervo-online/titulos/1";
    says(
        &sees.get(title),
        &["Revista Alfa", "No record with this number"],
    );
    never(&sees.get(title), &["value=\"ligar\""]);
    let refused = all.post(title, &format!("csrf={token}&acao=ligar&registro=77"));
    assert_status(&refused, 422);
    says(&refused, &["no record with that number", "value=\"77\""]);
    let page = all.done(title, &format!("csrf={token}&acao=sem-registro"));
    says(&page, &["The staff said it has no record"]);
    let page = all.done(&titles, &format!("csrf={token}"));
    says(&page, &["0 titles were linked"]);
    says(
        &all.get(&format!("{PACKAGES}/1/historico")),
        &["janeiro.txt", "marked as having no record"],
    );
    drop(server);
}

#[test]
fn an_agreement_keeps_its_documents() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, _]) = served(data.path());
    assert_status(&all.switch_module("electronic_resources", true), 303);
    let token = all.token();
    all.done(
        &format!("{AGREEMENTS}/novo"),
        &format!("csrf={token}&acao=salvar&nome=Base&estado=active&intencao=unsaid"),
    );
    let one = format!("{AGREEMENTS}/1");
    let list = format!("{one}/documentos");
    says(&all.get(&one), &[&list, "Documents"]);
    says(
        &all.get(&list),
        &["Documents of the agreement", "No document yet."],
    );
    // Who sees the packages alone reaches neither the list nor a document.
    assert_status(&sees.get(&list), 403);
    assert_status(&send_file(&sees, &list, &token, "x"), 403);
    assert_status(&all.get(&format!("{AGREEMENTS}/9/documentos")), 404);

    assert_status(&send_file(&all, &list, &token, "Licence, fictional"), 303);
    let file = format!("{list}/1");
    says(&all.get(&list), &["janeiro.txt", &file]);
    says(&all.get(&one), &["Documents (1)"]);
    let saved = all.get(&file);
    says(&saved, &["Licence, fictional", "attachment;", "no-store"]);
    assert_status(&sees.get(&file), 403);
    // A document of an agreement is not one of a basket.
    assert_status(&all.get("/equipe/aquisicao/cestas/1/documentos/1"), 404);

    let agreement = all.get(&one);
    let delete = format!(
        "csrf={token}&acao=apagar&versao={}",
        value_of(&agreement, "versao")
    );
    let refused = all.post(&one, &delete);
    assert_status(&refused, 422);
    says(&refused, &["The agreement has 1 document."]);
    let gone = all.post(&format!("{file}/apagar"), &format!("csrf={token}"));
    assert_status(&gone, 303);
    let history = all.get(&format!("{one}/historico"));
    never(&history, &["janeiro.txt"]);
    assert_status(&all.post(&one, &delete), 303);

    assert_status(&all.switch_module("electronic_resources", false), 303);
    assert_status(&all.get(&list), 404);
    drop(server);
}
