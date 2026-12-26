// SPDX-License-Identifier: GPL-3.0-or-later
//! The reading list of a period, for the staff, in the OPAC and in the API
//! (docs/specs/circulation/course-reserves.md, items 25 to 26e).

use std::net::SocketAddr;

use rusqlite::Connection;

use super::super::{contract, request};
use super::*;

const LIST: &str = "/equipe/circulacao/cursos/ofertas/1/lista";
const POLICY: &str = "/equipe/admin/escolhas";
const BROWSER: &str = "Accept: text/html\r\n";

/// The answer of the API on `path`, which fits its document.
fn api(address: SocketAddr, path: &str, operation: &str, status: u16) -> serde_json::Value {
    let answer = request(address, "GET", path, "", "");
    assert_status(&answer, status);
    let body = answer.split_once("\r\n\r\n").unwrap().1;
    let body = serde_json::from_str(body).unwrap();
    contract::check(operation, "get", status, &body);
    body
}

#[test]
fn a_list_is_built_by_the_staff_and_read_in_the_portal_and_in_the_api() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, desk, _]) = served(data.path());
    let public = |path: &str| request(all.address, "GET", path, BROWSER, "");
    // Off, nothing says that there are reading lists.
    for path in ["/bibliografias", "/bibliografias/1", LIST] {
        assert_status(&all.get(path), 404);
    }
    api(
        all.address,
        "/api/v1/reading-lists",
        "/api/v1/reading-lists",
        404,
    );
    never(&public("/"), &["/bibliografias"]);

    let token = with_a_period(&all);
    never(&public("/"), &["/bibliografias"]);
    says(
        &public("/bibliografias"),
        &["No course has a reading list now."],
    );
    let sent = |body: &str| all.done(LIST, &format!("csrf={token}&{body}"));

    // By the barcode, with a note; then a title the library does not have.
    let page = sent("acao=adicionar&codigo=0001&edicao=esta&tipo=basic");
    says(
        &page,
        &[
            "Added to the reading list.",
            "Dom Casmurro",
            "This edition",
            "1 title",
        ],
    );
    let page = sent("acao=escrever&texto=Livro+que+falta&tipo=complementary");
    says(
        &page,
        &["Livro que falta", "Not in the catalog", "2 titles"],
    );
    let page = sent(
        "acao=mudar&titulo=1&codigo=&edicao=esta&tipo=basic&nota_publica=Cap%C3%ADtulo+2\
         &nota_equipe=Comprar+outro",
    );
    says(&page, &["Saved.", "Capítulo 2", "Comprar outro"]);

    refuses(&all, &desk, &token);

    // The portal: the bar, the lists, the list and the record.
    says(&public("/"), &["href=\"/bibliografias\""]);
    let lists = public("/bibliografias?q=romance+ficticia");
    says(
        &lists,
        &["1 reading list", "Romance", "Ana Fictícia", "2 titles"],
    );
    says(
        &public("/bibliografias?q=quimica"),
        &["No reading list has these words."],
    );
    let list = public("/bibliografias/1");
    says(
        &list,
        &[
            "Basic reading",
            "Dom Casmurro",
            "/record/1",
            "Capítulo 2",
            "Complementary reading",
            "Livro que falta",
            "Not in the catalog. Ask the library about it.",
        ],
    );
    never(&list, &["Comprar outro"]);
    assert_status(&public("/bibliografias/1?pagina=2"), 404);
    says(
        &public("/record/1"),
        &["In the reading list of", "/bibliografias/1"],
    );

    let found = api(
        all.address,
        "/api/v1/reading-lists?q=romance",
        "/api/v1/reading-lists",
        200,
    );
    assert_eq!(
        (&found["total"], &found["lists"][0]["id"]),
        (&1.into(), &1.into())
    );
    let one = "/api/v1/reading-lists/{id}";
    let body = api(all.address, "/api/v1/reading-lists/1", one, 200);
    assert_eq!(body["entries"][0]["editions"][0]["instance"], 1);
    assert_eq!(body["entries"][1]["editions"], serde_json::json!([]));
    api(all.address, "/api/v1/reading-lists/99", one, 404);
    api(all.address, "/api/v1/reading-lists/x", one, 404);

    // The History of the period says each change in words.
    says(
        &all.get("/equipe/circulacao/cursos/ofertas/1/historico"),
        &[
            "Added to the reading list of",
            "Livro que falta",
            "of the reading list of",
        ],
    );
    drop(server);
}

/// What the page of the list refuses, and to whom.
fn refuses(all: &Person, desk: &Person, token: &str) {
    // What is refused says why, on the page, with what was typed.
    for (body, why) in [
        (
            "acao=adicionar&codigo=0001&edicao=esta",
            "is already in this reading list",
        ),
        ("acao=adicionar&codigo=9999", "Nothing in the catalog has"),
        (
            "acao=escrever&texto=+",
            "A title has from 1 to 1,000 characters.",
        ),
    ] {
        let refused = all.post(LIST, &format!("csrf={token}&{body}"));
        assert_status(&refused, 422);
        says(&refused, &[why]);
    }
    assert_status(&all.post(LIST, "csrf=0&acao=remover&titulo=1"), 403);
    // Who only sets Items aside reads the list and does not change it.
    let page = desk.get(LIST);
    says(&page, &["Dom Casmurro"]);
    never(&page, &["value=\"remover\"", "name=\"codigo\""]);
    let desk_token = csrf(&desk.get(PERIOD)).to_owned();
    let refused = desk.post(LIST, &format!("csrf={desk_token}&acao=remover&titulo=1"));
    assert_status(&refused, 403);
}

#[test]
fn a_hidden_record_shows_as_a_title_and_an_ended_period_leaves_the_portal() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ..]) = served(data.path());
    let public = |path: &str| request(all.address, "GET", path, BROWSER, "");
    let token = with_a_period(&all);
    // From the catalog and from the Items aside.
    let page = all.get("/equipe/circulacao/cursos/registro/1");
    says(&page, &["Dom Casmurro", "Romance"]);
    let aside = "acao=separar&politica=90&localizacao=&colecao=&codigo=0001";
    let page = all.done(PERIOD, &format!("csrf={token}&{aside}"));
    says(&page, &["Add to the reading list: Dom Casmurro"]);
    let page = all.done(
        "/equipe/circulacao/cursos/registro/1",
        &format!("csrf={token}&periodo=1&edicao=&tipo=basic"),
    );
    says(
        &page,
        &["Added to the reading list.", "Any edition: 1 edition here"],
    );
    never(&all.get(PERIOD), &["Add to the reading list: Dom Casmurro"]);
    says(
        &public("/bibliografias/1"),
        &["Any edition serves", "/record/1"],
    );

    let database = Connection::open(data.path().join("elzevir.db")).unwrap();
    database
        .execute_batch("UPDATE instances SET opac_hidden = 1 WHERE id = 1;")
        .unwrap();
    says(&public("/bibliografias/1"), &["Dom Casmurro"]);

    // The bar follows the day the staff gives the period.
    let edit = "/equipe/circulacao/cursos/ofertas/1/editar";
    let version = value_of(&all.get(edit), "versao").clone();
    let ended = format!(
        "csrf={token}&versao={version}&acao=salvar&periodo=2026&turma=A&inicio=2026-01-01\
         &fim=2026-01-31&vagas=&professores=Ana&nota_publica="
    );
    all.done(edit, &ended);
    assert_status(&public("/bibliografias/1"), 404);
    never(&public("/"), &["/bibliografias"]);
    drop(server);
}

#[test]
fn the_library_chooses_who_sees_the_lists_and_whether_they_name_who_teaches() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ..]) = served(data.path());
    let public = |path: &str| request(all.address, "GET", path, BROWSER, "");
    let token = with_a_period(&all);
    all.done(LIST, &format!("csrf={token}&acao=adicionar&codigo=0001"));
    let choose = |choice: &str| {
        let page = all.get(POLICY);
        let key = format!("value=\"opac.reading_lists.{choice}\"");
        let form = page
            .split("<form")
            .find(|form| form.contains(&key))
            .unwrap();
        let version = value_of(form, "row_version");
        let body = format!(
            "csrf={token}&row_version={version}&choice=opac.reading_lists.{choice}&action=save\
             &value=no"
        );
        assert_status(&all.post(POLICY, &body), 303);
    };
    choose("reading_list_instructors");
    never(&public("/bibliografias"), &["Fictícia", "teacher"]);
    says(
        &public("/bibliografias?q=ficticia"),
        &["No reading list has these words."],
    );
    let one = "/api/v1/reading-lists/{id}";
    let body = api(all.address, "/api/v1/reading-lists/1", one, 200);
    assert_eq!(body["instructors"], serde_json::json!([]));

    choose("public_reading_lists");
    let sent = public("/bibliografias/1");
    assert_status(&sent, 303);
    says(&sent, &["/conta/entrar?voltar="]);
    api(
        all.address,
        "/api/v1/reading-lists",
        "/api/v1/reading-lists",
        401,
    );
    says(&public("/record/1"), &["Dom Casmurro"]);
    never(&public("/record/1"), &["In the reading list of"]);
    drop(server);
}
