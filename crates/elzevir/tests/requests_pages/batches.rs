// SPDX-License-Identifier: GPL-3.0-or-later
//! Batches of requests on the staff pages
//! (docs/specs/circulation/interlibrary-loan.md, section 13).

use super::*;

const BATCHES: &str = "/equipe/circulacao/emprestimo-entre-bibliotecas/lotes";

/// The lines that are not accepted are told by their number, with what was typed.
fn refuses_the_lines(all: &Person, fill: &str, ask: &dyn Fn(&str) -> String) {
    let answer = all.post(fill, &ask("First+book%0D%0A%0D%0A+%7C+Author+B"));
    assert_status(&answer, 422);
    // The empty line counts, as whoever typed sees it.
    says(
        &answer,
        &[
            "Nothing was saved, because of line 3.",
            "is empty. Fill it in.",
            "First book",
        ],
    );
    let answer = all.post(fill, &ask("a%7Cb%7Cc%7Cd%7Ce%7Cf%7Cg"));
    assert_status(&answer, 422);
    says(&answer, &["Line 1 has more columns"]);
}

/// A request leaves the batch at `one` and comes back, and its History says so.
fn leaves_and_comes_back(all: &Person, one: &str) {
    let request = format!("{REQUESTS}/1");
    let page = step(all, &request, "lote&lote=");
    says(&page, &["Batch of the request saved."]);
    never(&page, &["Batch: History 101"]);
    let page = step(all, &request, "lote&lote=1");
    says(&page, &["Batch: History 101", &format!("href=\"{one}\"")]);
    says(
        &all.get(&format!("{request}/historico")),
        &[
            "Request number 1 was put in batch number 1",
            "Request number 1 was taken out of the batch",
            "2 requests made together, in the batch",
        ],
    );
}

#[test]
fn a_batch_is_made_filled_followed_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, _]) = served(data.path());
    says(&all.get(REQUESTS), &[BATCHES, "Batches of requests"]);
    says(&all.get(BATCHES), &["There is no batch yet.", "No batches"]);
    let new = format!("{BATCHES}/novo");
    let place = branch(&all.get(&new));
    let token = all.token();
    let make = |name: &str| {
        format!("csrf={token}&acao=salvar&nome={name}&unidade={place}&nota=For+the+course")
    };
    let page = all.done(&new, &make("History+101"));
    says(
        &page,
        &["Batch added.", "All open: 0", "For the course</textarea>"],
    );
    // The same name, and none, are refused with what was typed.
    let answer = all.post(&new, &make("HISTORY+101"));
    assert_status(&answer, 422);
    says(
        &answer,
        &[
            "the batch &#34;History 101&#34; already has this name",
            "value=\"HISTORY 101\"",
            "data-warn-unsaved=\"typed\"",
        ],
    );
    let answer = all.post(&new, &make("+"));
    assert_status(&answer, 422);
    says(&answer, &["the name of the batch is missing"]);

    let one = format!("{BATCHES}/1");
    let fill = format!("{one}/pedir");
    says(
        &all.get(&fill),
        &["title | author | publisher", "Card of the patron"],
    );
    let card = "000123";
    let ask = |works: &str| format!("csrf={token}&cartao={card}&tipo=livro&obras={works}");
    refuses_the_lines(&all, &fill, &ask);
    let page = all.done(
        &fill,
        &ask("First+book%09Author+A%0D%0ASecond+book+%7C+Author+B+%7C+%7C+1999"),
    );
    says(
        &page,
        &[
            "2 requests saved in the batch.",
            "All open: 2",
            "To ask a partner: 2",
        ],
    );

    // What was asked in the batch is in the History of each request.
    says(
        &all.get(&format!("{REQUESTS}/1/historico")),
        &[
            "class=\"history-who\"",
            "Asked for by the staff for a patron: First book",
        ],
    );

    // The queue of the batch alone, and the mark of each request.
    let queue = all.get(&format!("{REQUESTS}?lote=1"));
    says(
        &queue,
        &[
            "Only the requests of the batch",
            "First book",
            "Author B",
            "Batch: History 101",
            "name=\"lote\" value=\"1\"",
        ],
    );
    assert_status(&all.get(&format!("{REQUESTS}?lote=9")), 404);

    leaves_and_comes_back(&all, &one);

    // Who only sees the requests sees the batch, and changes nothing.
    let page = sees.get(&one);
    says(&page, &["History 101", "For the course", "All open: 2"]);
    never(&page, &["/pedir", "Delete the batch", "name=\"nota\""]);
    assert_status(&sees.get(&fill), 403);
    assert_status(&sees.get(&new), 403);
    assert_status(&sees.post(&one, "csrf=x&acao=apagar"), 403);

    let version = value_of(&all.get(&one), "versao").clone();
    let page = all.done(&one, &format!("csrf={token}&versao={version}&acao=apagar"));
    says(&page, &["Batch deleted. Its requests stay."]);
    assert_status(&all.get(&one), 404);
    says(
        &all.get(&format!("{one}/historico")),
        &[
            "Batch deleted; its requests stay",
            "Batch added as History 101",
        ],
    );
    says(&all.get(REQUESTS), &["First book", "Second book"]);
    // With the requests ended the module can be off, and the batches go with it.
    for request in [1, 2] {
        step(
            &all,
            &format!("{REQUESTS}/{request}"),
            "cancelar&motivo=Given+up",
        );
    }
    assert_status(&all.switch_module("interlibrary_loan", false), 303);
    assert_status(&all.get(BATCHES), 404);
    drop(server);
}

#[test]
fn a_partner_asks_for_several_copies_at_once() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ..]) = served(data.path());
    let new = format!("{BATCHES}/novo");
    let (place, token) = (branch(&all.get(&new)), all.token());
    let make = format!("csrf={token}&acao=salvar&nome=A+letter&unidade={place}");
    all.done(&new, &make);
    let fill = format!("{BATCHES}/1/pedir");
    let page = all.get(&format!("{fill}?de=parceira"));
    says(&page, &["Library that asks", "Asks Library"]);
    let page = all.done(
        &fill,
        &format!(
            "csrf={token}&de=parceira&parceira=2&tipo=copia&ate=2099-01-31\
             &obras=An+article%7CAuthor%7CA+journal%7C2001%7C3%7C4%7C10-12%7C1234-5678"
        ),
    );
    says(&page, &["1 request saved in the batch.", "To decide: 1"]);
    says(
        &all.get(&format!("{REQUESTS}/1")),
        &[
            "Asks Library",
            "A journal",
            "10-12",
            "1234-5678",
            "A letter",
        ],
    );
    let late = format!("csrf={token}&de=parceira&parceira=2&obras=Book&ate=2001-01-31");
    let answer = all.post(&fill, &late);
    assert_status(&answer, 422);
    says(&answer, &["has already passed", "Asks Library"]);
    drop(server);
}
