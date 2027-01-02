// SPDX-License-Identifier: GPL-3.0-or-later
//! MARC files of orders and their rules, on the pages and by the folder
//! (docs/specs/acquisitions/order-files.md). Every file is invented.

use super::files::{TASKS, names, puts};
use super::*;

const RULES: &str = "/equipe/aquisicao/edi/conexoes/1/regras";

/// A file of one title with the copies of a policy, and what the first record says for the
/// rule and for the name of the basket.
fn file(policy: &str, takes: &str, basket: &str) -> String {
    let field = |tag: &str, subfields: &[(&str, &str)]| {
        let inside = subfields
            .iter()
            .map(|(code, value)| format!("<subfield code=\"{code}\">{value}</subfield>"))
            .collect::<Vec<_>>()
            .concat();
        format!("<datafield tag=\"{tag}\" ind1=\" \" ind2=\" \">{inside}</datafield>")
    };
    [
        "<collection xmlns=\"http://www.loc.gov/MARC21/slim\"><record>\
         <leader>00000nam a2200000 a 4500</leader>",
        &field("020", &[("a", "9780000000026"), ("c", "10.00")]),
        &field("245", &[("a", "A casa nova")]),
        &field("975", &[("a", "Central"), ("y", policy), ("p", "10.00")]),
        &field("990", &[("a", takes), ("b", basket)]),
        "</record></collection>",
    ]
    .concat()
}

/// A library that says where a file has the Items, with a connection whose quotes are applied
/// and ordered by themselves, and the name of its policy.
fn trading(data: &std::path::Path, root: &std::path::Path) -> (Server, Person, String) {
    std::fs::write(
        data.join("elzevir.toml"),
        format!(
            "[acquisitions]\nedi_folder = '{}'\n[acquisitions.marc_order.items]\n\
             home_branch = '975$a'\npolicy = '975$y'\nprice = '975$p'\n",
            root.display()
        ),
    )
    .unwrap();
    let (server, all, _) = buying(data, true);
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(BASKET).unwrap();
    all.done(
        &format!("{CONNECTIONS}/nova"),
        "acao=salvar&descricao=Ficticia&fornecedor=1&codigo=LIV&dado_por=92&ligada=1&vem=quote\
         &pedidos=no&numero=basket&sequencia=&sublocal=&aplica=quote&pasta=livraria",
    );
    let policy = db
        .query_row(
            "SELECT name FROM circulation_policies ORDER BY id LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    (server, all, policy)
}

fn saves(all: &Person, fields: &str) -> String {
    let page = all.get(RULES);
    all.post(
        RULES,
        &format!("acao=salvar&versao={}&{fields}", version(&page)),
    )
}

#[test]
fn the_rules_of_a_connection_are_kept_on_their_page() {
    let data = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let (_server, all, _) = trading(data.path(), root.path());
    says(
        &all.get(&format!("{CONNECTIONS}/1")),
        &[RULES, "Rules for MARC files"],
    );
    let refused = saves(
        &all,
        "descricao=Um&campo=nada&valor=X&fundo=1&nome=&acha=isbn",
    );
    assert_status(&refused, 422);
    says(&refused, &["value=\"nada\"", "role=\"alert\""]);
    let page = all.follow(&saves(
        &all,
        "descricao=Um+%3Cb%3E&campo=990%24a&valor=X&fundo=1&nome=990%24b&acha=isbn",
    ));
    says(
        &page,
        &["Rule saved.", "Um &#60;b&#62;", "With X in 990$a", "990$b"],
    );
    let one = all.get(&format!("{RULES}?regra=1"));
    says(&one, &["Change the rule", "aria-current=\"true\""]);
    assert_status(&all.get(&format!("{RULES}?regra=9")), 404);
    let said = format!("acao=remover&versao={}&regra=1", version(&one));
    says(&all.done(RULES, &said), &["Rule removed.", "No rules"]);
    // The page of before is no longer what is there.
    assert_status(&all.post(RULES, &said), 422);
}

#[test]
fn a_marc_file_sent_by_hand_says_whose_it_is() {
    let data = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let (_server, all, policy) = trading(data.path(), root.path());
    let sent = file(&policy, "X", "Novidades");
    let refused = all.sends("escolha.marcxml", &sent);
    assert_status(&refused, 422);
    says(&refused, &["does not say which vendor it is from"]);
    says(
        &all.follow(&all.sends_of(Some("1"), "escolha.marcxml", &sent)),
        &["MARC file escolha.marcxml"],
    );
    let page = all.get(&format!("{MESSAGES}/mensagens/1"));
    says(&page, &["A casa nova", "Make the basket", "name=\"fundo\""]);
}

#[test]
fn a_marc_file_in_the_folder_becomes_a_basket_by_its_rule() {
    let data = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let (_server, all, policy) = trading(data.path(), root.path());
    all.follow(&saves(
        &all,
        "descricao=Um&campo=990%24a&valor=X&fundo=1&nome=990%24b&acha=isbn",
    ));
    let run = || assert_status(&all.post(TASKS, "tarefa=30"), 200);
    run();
    let folder = root.path().join("livraria");
    puts(&folder, "a.mrc", &file(&policy, "X", "Novidades"));
    puts(&folder, "b.mrc", &file(&policy, "Y", "Outras"));
    run();
    assert!(names(&folder.join("in")).is_empty());
    assert_eq!(names(&folder.join("done")), ["a.mrc", "b.mrc"]);
    says(
        &all.get("/equipe/aquisicao/cestas/2"),
        &["Novidades", "A casa nova"],
    );
    says(
        &all.get(&format!("{MESSAGES}/mensagens/2")),
        &["None of the rules of the connection takes this file."],
    );

    // The same file with another name comes, and nothing is made twice.
    puts(&folder, "c.mrc", &file(&policy, "X", "Novidades"));
    run();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let baskets: i64 = db
        .query_row("SELECT count(*) FROM baskets", [], |row| row.get(0))
        .unwrap();
    assert_eq!(baskets, 2);
}
