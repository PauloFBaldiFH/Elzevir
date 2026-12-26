// SPDX-License-Identifier: GPL-3.0-or-later
//! The courses, their periods and the Items aside for them, on the staff pages
//! (docs/specs/circulation/course-reserves.md, items 11 to 24; evolution roadmap item W6-01).
//! Every course, person and Item is fictional.

mod end;
mod lists;

use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use jiff::{ToSpan as _, Zoned};
use rusqlite::Connection;

use super::cash_pages::{Person, location, never, says};
use super::{Server, assert_status, csrf, library, sign_in, start, stock, value_of};
use crate::store_access::{open, submit};

const COURSES: &str = "/equipe/circulacao/cursos";
const PERIOD: &str = "/equipe/circulacao/cursos/ofertas/1";
const MODULES: &str = "/equipe/admin/modulos";

/// `all` may do everything, `desk` only sets Items aside, and `lends` only lends. The Anexo
/// has the location "Reserva" and the library the policy "Duas horas".
fn served(data: &Path) -> (Server, [Person; 3]) {
    library(data);
    stock(data);
    let store = open(data);
    for (login, mut permissions) in [
        ("all", Permission::ALL.to_vec()),
        ("desk", vec![Permission::CourseItemsAdd]),
        ("lends", vec![Permission::OperateDesk]),
    ] {
        permissions.push(Permission::StaffInterface);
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
    let database = Connection::open(data.join("elzevir.db")).unwrap();
    database
        .execute_batch(
            "INSERT INTO circulation_policies (id, name) VALUES (90, 'Duas horas');
             INSERT INTO sublocations (id, branch_id, name)
                 SELECT 90, id, 'Reserva' FROM branches WHERE name = 'Anexo';
             INSERT INTO sublocations (id, branch_id, name)
                 SELECT 91, id, 'Cofre' FROM branches WHERE name = 'Biblioteca Central';",
        )
        .unwrap();
    drop(database);
    let (server, address) = start(data);
    let people = ["all", "desk", "lends"].map(|login| Person {
        address,
        session: sign_in(address, login),
    });
    (server, people)
}

/// A course with a period in force, and the token of the session.
fn with_a_period(all: &Person) -> String {
    assert_status(&all.switch_module("course_reserves", true), 303);
    let token = all.token();
    let page = all.done(
        &format!("{COURSES}/novo"),
        &format!("csrf={token}&acao=salvar&departamento=Letras&numero=LET1&nome=Romance"),
    );
    says(&page, &["Course added.", "Letras", "0 periods"]);
    let page = all.done(
        &format!("{COURSES}/1/ofertas/nova"),
        &format!(
            "csrf={token}&acao=salvar&periodo=2026&turma=A&inicio=2026-01-01&fim=2099-12-31\
             &vagas=40&professores=Ana+Fict%C3%ADcia%0D%0ABruno+Fict%C3%ADcio&nota_publica=Ler"
        ),
    );
    says(
        &page,
        &[
            "Period added.",
            "In force until 2099-12-31",
            "Ana Fictícia, Bruno Fictício",
            "0 Items set aside",
        ],
    );
    token
}

#[test]
fn an_item_is_set_aside_changed_and_taken_out_on_the_page_of_its_period() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, desk, _]) = served(data.path());
    let token = with_a_period(&all);

    // The next Item starts with what this one had, and the answer says which it was.
    let aside = "acao=separar&politica=90&localizacao=90&colecao=";
    let answer = all.post(PERIOD, &format!("csrf={token}&{aside}&codigo=0001"));
    assert_status(&answer, 303);
    let page = all.get(&location(&answer));
    says(
        &page,
        &[
            "0001 set aside for this period.",
            "1 Item set aside",
            "<option value=\"90\" selected>Duas horas</option>",
            "<strong>Reserva</strong>",
            "its own: none",
        ],
    );
    // What the library sees elsewhere: the grid and the Item's History.
    let grid = all.get("/equipe/acervo/instancia/1/exemplares");
    says(
        &grid,
        &[
            "Set aside for a course",
            "Circulation policy: Duas horas; Location: Reserva",
        ],
    );
    let trail = all.get("/equipe/circulacao/exemplar/1/historico");
    says(&trail, &["0001 set aside for", "Romance"]);

    // One line opens its form, and the rule changes there.
    let page = desk.get(&format!("{PERIOD}?pagina=1&exemplar=1"));
    says(&page, &["Change 0001 · Dom Casmurro", "name=\"exemplar\""]);
    never(&page, &["value=\"tirar\"", "/editar"]);
    let desk_token = csrf(&page).to_owned();
    let body = "acao=mudar&exemplar=1&pagina=1&politica=90&localizacao=&colecao=";
    let page = desk.done(PERIOD, &format!("csrf={desk_token}&{body}"));
    says(&page, &["Changed for this Item."]);
    never(&page, &["<strong>Reserva</strong>"]);
    let out = "acao=tirar&exemplar=1&pagina=1";
    assert_status(&desk.post(PERIOD, &format!("csrf={desk_token}&{out}")), 403);

    let page = all.done(PERIOD, &format!("csrf={token}&{out}"));
    says(&page, &["Item taken out.", "0 Items set aside"]);
    let trail = all.get("/equipe/circulacao/exemplar/1/historico");
    says(&trail, &["Another rule for Item number 1", "taken out of"]);
    drop(server);
}

#[test]
fn every_refusal_says_why_and_keeps_what_was_chosen() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ..]) = served(data.path());
    let token = with_a_period(&all);
    let refused = |path: &str, body: &str, says_so: &[&str]| {
        let answer = all.post(path, &format!("csrf={token}&{body}"));
        assert_status(&answer, 422);
        says(&answer, &["role=\"alert\""]);
        says(&answer, says_so);
    };
    refused(
        PERIOD,
        "acao=separar&politica=90&codigo=9999",
        &[
            "No Item in the catalog has the barcode 9999.",
            "<option value=\"90\" selected>",
        ],
    );
    refused(
        PERIOD,
        "acao=separar&politica=&codigo=0001",
        &["Nothing was chosen to change"],
    );
    refused(
        PERIOD,
        "acao=separar&localizacao=91&codigo=0001",
        &["0001 belongs to Anexo", "is of another branch"],
    );
    all.done(
        PERIOD,
        &format!("csrf={token}&acao=separar&politica=90&codigo=0001"),
    );
    refused(
        PERIOD,
        "acao=separar&politica=90&codigo=0001",
        &["0001 is already aside for this period"],
    );
    // Another course wants something else on the same days.
    let new = format!("{COURSES}/1/ofertas/nova");
    let period = "acao=salvar&professores=Ana&periodo=Ver%C3%A3o&inicio=2026-01-01&fim=2026-02-01";
    all.done(&new, &format!("csrf={token}&{period}"));
    let policy = {
        let database = Connection::open(data.path().join("elzevir.db")).unwrap();
        let own = "SELECT policy_id FROM items WHERE id = 1";
        let own: i64 = database.query_row(own, [], |row| row.get(0)).unwrap();
        own
    };
    refused(
        &format!("{COURSES}/ofertas/2"),
        &format!("acao=separar&politica={policy}&codigo=0001"),
        &["is already aside for", "Duas horas", "2099-12-31"],
    );

    // The forms come back with what was typed.
    refused(
        &new,
        "acao=salvar&professores=Ana&periodo=Outono&inicio=2026-05-01&fim=2026-04-01",
        &[
            "comes before the first one",
            "value=\"Outono\"",
            "2026-04-01",
        ],
    );
    refused(
        &new,
        "acao=salvar&periodo=Outono&inicio=ontem",
        &["The first day is empty or is not a date.", "Outono"],
    );
    let course = format!("{COURSES}/1");
    let version = value_of(&all.get(&course), "versao");
    refused(
        &course,
        &format!("acao=salvar&versao={version}&nome=+"),
        &["The name of the course is empty"],
    );
    refused(
        &course,
        &format!("acao=excluir&versao={version}"),
        &["This course still has 2 periods"],
    );
    refused(
        &course,
        "acao=salvar&versao=99&nome=Conto",
        &["Somebody changed this meanwhile", "value=\"Conto\""],
    );
    // With the version of now in the form, sending it again saves.
    let page = all.done(
        &course,
        &format!("csrf={token}&acao=salvar&versao={version}&nome=Conto"),
    );
    says(&page, &["Course saved.", "Conto"]);
    assert_status(&all.post(&course, "csrf=x&acao=salvar&nome=Conto"), 403);
    drop(server);
}

#[test]
fn a_period_ends_by_itself_and_is_switched_off_by_hand() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ..]) = served(data.path());
    let token = with_a_period(&all);
    let aside = format!("csrf={token}&acao=separar&politica=90&codigo=0001");
    all.done(PERIOD, &aside);
    // With an Item under a rule of today, the module is not switched off.
    let page = all.get(&format!("{MODULES}?modulo=course_reserves"));
    says(
        &page,
        &[
            "1 Item is under the rule of a course today",
            "See the courses",
        ],
    );
    let form = format!("{PERIOD}/editar");
    let save = |last: &str, off: &str| {
        let version = value_of(&all.get(&form), "versao");
        let body = format!(
            "versao={version}&professores=Ana&periodo=2026&inicio=2026-01-01&fim={last}{off}"
        );
        all.done(&form, &format!("csrf={token}&acao=salvar&{body}"))
    };
    says(
        &save("2099-12-31", "&desligada=sim"),
        &["Period saved.", "Switched off by hand", "1 Item set aside"],
    );
    let yesterday = Zoned::now().date().checked_sub(3.days()).unwrap();
    says(&save(&yesterday.to_string(), ""), &["Ended on"]);
    let list = all.get(COURSES);
    says(&list, &["2026: Ended on", "1 course", "LET1"]);
    // With nothing in force it goes off, and the addresses never existed.
    assert_status(&all.switch_module("course_reserves", false), 303);
    assert_status(&all.get(COURSES), 404);
    assert_status(&all.switch_module("course_reserves", true), 303);
    // The period goes with what it holds; then the course can go.
    let version = value_of(&all.get(&form), "versao");
    let page = all.done(
        &form,
        &format!("csrf={token}&acao=excluir&versao={version}"),
    );
    says(&page, &["Period deleted."]);
    let course = format!("{COURSES}/1");
    let version = value_of(&all.get(&course), "versao");
    let page = all.done(
        &course,
        &format!("csrf={token}&acao=excluir&versao={version}"),
    );
    says(&page, &["Course deleted.", "No course yet."]);
    assert_status(&all.get(&course), 404);
    let trail = all.get(&format!("{COURSES}/1/historico"));
    says(
        &trail,
        &["Course number 1, which no longer exists", "Deleted"],
    );
    drop(server);
}

#[test]
fn who_has_no_permission_is_told_which_one() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, desk, lends]) = served(data.path());
    with_a_period(&all);
    for path in [COURSES, "/equipe/circulacao/cursos/1", PERIOD] {
        assert_status(&desk.get(path), 200);
        let headers = format!("{}Accept: text/html\r\n", lends.session);
        let refused = super::send(lends.address, "GET", path, &headers, "");
        assert_status(&refused, 403);
        says(&refused, &["Course reserves: keep courses and periods"]);
    }
    for path in [
        "/equipe/circulacao/cursos/novo",
        "/equipe/circulacao/cursos/1/ofertas/nova",
        "/equipe/circulacao/cursos/ofertas/1/editar",
    ] {
        assert_status(&desk.get(path), 403);
        assert_status(&all.get(path), 200);
    }
    assert_status(&all.get("/equipe/circulacao/cursos/ofertas/99"), 404);
    never(&lends.get("/equipe/modulo/circulacao"), &[COURSES]);
    says(&desk.get("/equipe/modulo/circulacao"), &[COURSES]);
    drop(server);
}
