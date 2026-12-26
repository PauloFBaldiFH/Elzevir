// SPDX-License-Identifier: GPL-3.0-or-later
//! The end of a period on the staff pages (docs/specs/circulation/course-reserves.md, items
//! 26 to 26h): what ends soon, what is put back, the next period, and the copies.

use super::*;

const BACK: &str = "/equipe/circulacao/cursos/devolver";
const COPY: &str = "/equipe/circulacao/cursos/ofertas/1/copiar";
const COPIES: &str = "/equipe/circulacao/cursos/ofertas/1/vagas";
const LIST: &str = "/equipe/circulacao/cursos/ofertas/1/lista";
const HUB: &str = "/equipe/modulo/circulacao";

/// The last day of the period becomes the one `days` from now.
fn ends(data: &Path, days: i64) {
    let last = Zoned::now().date().checked_add(days.days()).unwrap();
    Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE course_offerings SET last_day = ?1 WHERE id = 1",
            [last.to_string()],
        )
        .unwrap();
}

#[test]
fn an_item_of_a_course_that_ended_is_listed_until_it_is_scanned_or_returned() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, desk, lends]) = served(data.path());
    assert_status(&all.get(BACK), 404);
    let token = with_a_period(&all);
    let aside = "acao=separar&politica=90&localizacao=90&colecao=&codigo=0001";
    all.done(PERIOD, &format!("csrf={token}&{aside}"));
    says(
        &all.get(BACK),
        &["0 Items to put back", "Nothing to put back here."],
    );
    never(&all.get(COURSES), &["Ending soon"]);
    never(&all.get(HUB), &["put back after a course", "ends soon"]);

    // Near its end, the lists say so.
    ends(data.path(), 5);
    says(
        &all.get(COURSES),
        &["Ending soon", "last day", "1 Item set aside"],
    );
    says(&all.get(HUB), &["1 period of a course ends soon"]);
    // A search is about the courses it finds.
    never(&all.get(&format!("{COURSES}?q=romance")), &["Ending soon"]);

    ends(data.path(), -1);
    let every = format!("{BACK}?biblioteca=todas");
    let page = all.get(&every);
    says(
        &page,
        &[
            "1 Item to put back",
            "Reserva",
            "Anexo",
            "Romance",
            "Ended on",
            "the general shelves",
        ],
    );
    // Who only sets Items aside sees where they are, and does not say that one was put back.
    let page = desk.get(&every);
    says(&page, &["0001", "1 Item to put back"]);
    never(&page, &["back-barcode", "name=\"exemplar\""]);
    let desk_token = csrf(&desk.get(PERIOD)).to_owned();
    assert_status(
        &desk.post(BACK, &format!("csrf={desk_token}&codigo=0001")),
        403,
    );
    assert_status(&lends.get(BACK), 403);
    assert_status(&all.post(BACK, "csrf=x&codigo=0001"), 403);

    let refused = |code: &str, says_so: &str| {
        let body = format!("csrf={token}&biblioteca=todas&codigo={code}");
        let answer = all.post(BACK, &body);
        assert_status(&answer, 422);
        says(&answer, &["role=\"alert\"", says_so]);
    };
    refused("9999", "No Item in the catalog has the barcode 9999.");
    let body = format!("csrf={token}&biblioteca=todas&codigo=0001");
    let page = all.done(BACK, &body);
    says(
        &page,
        &[
            "Put back. It goes to: the general shelves.",
            "0 Items to put back",
        ],
    );
    refused("0001", "0001 has nowhere to go back to");
    let trail = all.get("/equipe/circulacao/exemplar/1/historico");
    says(&trail, &["put back in its place after the course"]);
    drop(server);
}

#[test]
fn a_return_says_where_the_course_wants_the_item() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ..]) = served(data.path());
    let token = with_a_period(&all);
    let aside = "acao=separar&politica=90&localizacao=90&colecao=&codigo=0001";
    all.done(PERIOD, &format!("csrf={token}&{aside}"));
    let desk = {
        let database = Connection::open(data.path().join("elzevir.db")).unwrap();
        let sql = "SELECT id FROM branches WHERE name = 'Anexo'";
        let desk: i64 = database.query_row(sql, [], |row| row.get(0)).unwrap();
        desk
    };
    let back = || {
        let path = "/equipe/circulacao/devolucao";
        let answer = all.post(path, &format!("csrf={token}&barcode=0001&desk={desk}"));
        if answer.contains(" 303 ") {
            all.get(&location(&answer))
        } else {
            answer
        }
    };
    says(
        &back(),
        &["It is aside for", "until 2099-12-31. Its place: Reserva."],
    );
    ends(data.path(), -1);
    says(&back(), &["This Item goes back to: the general shelves."]);
    says(
        &all.get(&format!("{BACK}?biblioteca=todas")),
        &["0 Items to put back"],
    );
    drop(server);
}

#[test]
fn the_next_period_is_a_copy_and_the_copies_are_counted_against_the_students() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, desk, _]) = served(data.path());
    let token = with_a_period(&all);
    let sent = |path: &str, body: &str| all.done(path, &format!("csrf={token}&{body}"));
    // With nothing to take along, the form says so.
    says(
        &all.get(COPY),
        &[
            "The reading list is empty",
            "No Item is aside for this period",
        ],
    );
    sent(PERIOD, "acao=separar&politica=90&codigo=0001");
    sent(LIST, "acao=adicionar&codigo=0001&edicao=esta&tipo=basic");
    let list = sent(LIST, "acao=escrever&texto=Livro+que+falta&tipo=basic");
    says(
        &list,
        &[
            "Suggest its purchase",
            "/equipe/aquisicao/sugestoes/nova?titulo=Livro%20que%20falta",
        ],
    );

    let page = all.get(COPIES);
    says(
        &page,
        &[
            "Copies and students",
            "40 students.",
            "2 titles; 1 with no copy and not online",
            "No copy and not online",
            "Students for each copy",
        ],
    );
    assert_status(&desk.get(COPIES), 200);
    assert_status(&desk.get(COPY), 403);

    let form = all.get(COPY);
    says(
        &form,
        &[
            "The reading list, with 2 titles",
            "The 1 Item set aside",
            "Ana Fictícia",
            "name=\"periodo\" value=\"\"",
        ],
    );
    // Refused, what was unmarked stays so.
    let answer = all.post(
        COPY,
        &format!("csrf={token}&acao=salvar&professores=Ana&inicio=&leva_exemplares=sim"),
    );
    assert_status(&answer, 422);
    says(
        &answer,
        &[
            "The first day is empty",
            "name=\"leva_lista\" value=\"sim\"> ",
            "name=\"leva_exemplares\" value=\"sim\" checked",
        ],
    );
    let next = "acao=salvar&professores=Ana&periodo=2100&inicio=2100-01-01&fim=2100-06-01\
                &leva_lista=sim&leva_exemplares=sim";
    let page = sent(COPY, next);
    says(
        &page,
        &[
            "Period added.",
            "Titles of the reading list taken along: 2. Items: 1.",
            "2100",
            "1 Item set aside",
        ],
    );

    // Another course has the Item under another rule on those days.
    let database = Connection::open(data.path().join("elzevir.db")).unwrap();
    database
        .execute_batch(
            "INSERT INTO circulation_policies (id, name) VALUES (91, 'Uma noite');
             UPDATE course_item_rules SET policy_id = 91 WHERE offering_id = 2;",
        )
        .unwrap();
    let page = sent(COPY, next);
    says(&page, &["Items: 0.", "These Items stayed out", "0001"]);
    let trail = all.get(&format!("{COURSES}/1/historico"));
    says(&trail, &["Period added with what another one had: 2100"]);
    drop(server);
}
