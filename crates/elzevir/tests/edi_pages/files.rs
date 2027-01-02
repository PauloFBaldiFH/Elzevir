// SPDX-License-Identifier: GPL-3.0-or-later
//! Files that come and go by a folder, and messages applied with nobody at the page
//! (docs/specs/acquisitions/edifact.md, items 78 to 90). Every file is invented.

use std::path::Path;
use std::time::{Duration, SystemTime};

use super::*;

pub(super) const TASKS: &str = "/equipe/admin/tarefas";

/// Puts a file in the folder of the vendor, as one that came a while ago.
pub(super) fn puts(folder: &Path, name: &str, text: &str) {
    let path = folder.join("in").join(name);
    std::fs::write(&path, text).unwrap();
    let ago = SystemTime::now() - Duration::from_mins(5);
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(ago)
        .unwrap();
}

pub(super) fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A quote of one title, where everything is said.
pub(super) fn quote(policy: &str) -> String {
    format!(
        "UNB+UNOC:3+LIV:91+BIB:92+260105:1849+Q1'\
         UNH+M1+QUOTES:D:96A:UN:EAN002'BGM+31C+Q1+9'\
         LIN+1++9780000000026:EN'IMD+L+050+:::A casa nova'QTY+1:2'\
         GIR+001+F1:LFN+Central:LLO+{policy}:LST'GIR+002+F1:LFN+Central:LLO+{policy}:LST'\
         PRI+AAE:10'UNS+S'CNT+2:1'UNT+11+M1'UNZ+1+Q1'"
    )
}

#[test]
fn a_quote_in_the_folder_becomes_an_order_in_the_folder() {
    let data = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        data.path().join("elzevir.toml"),
        format!("[acquisitions]\nedi_folder = '{}'\n", root.path().display()),
    )
    .unwrap();
    let (_server, all, _) = buying(data.path(), true);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(BASKET).unwrap();
    says(&all.get(TASKS), &["no connection has a folder or a server"]);
    all.done(CODES, &codes(&all.get(CODES), "BIB"));
    let typed = "descricao=Ficticia&fornecedor=1&codigo=LIV&dado_por=91&ligada=1&vem=quote\
                 &pedidos=real&numero=basket&sequencia=&sublocal=&aplica=quote&encomenda=1";
    let refused = all.post(
        &format!("{CONNECTIONS}/nova"),
        &format!("acao=salvar&{typed}&pasta=..%2Fetc"),
    );
    assert_status(&refused, 422);
    says(
        &refused,
        &["Take the other characters out", "value=\"../etc\""],
    );
    let page = all.done(
        &format!("{CONNECTIONS}/nova"),
        &format!("acao=salvar&{typed}&pasta=livraria"),
    );
    says(
        &page,
        &[
            "name=\"pasta\" value=\"livraria\"",
            "name=\"aplica\" value=\"quote\" checked",
            "name=\"encomenda\" value=\"1\" checked",
            "It is done in the name of all",
        ],
    );
    assert!(!page.contains("no place for folders"));

    let run = || all.post(TASKS, "tarefa=30");
    says(&run(), &["Files of vendors by EDIFACT"]);
    let folder = root.path().join("livraria");
    assert_eq!(names(&folder), ["done", "in", "out"]);
    let policy: String = db
        .query_row(
            "SELECT name FROM circulation_policies ORDER BY id LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    puts(&folder, "Q1.CEQ", &quote(&policy));
    puts(&folder, "corte.CEQ", quote(&policy).get(..90).unwrap());
    run();
    assert_eq!(names(&folder.join("in")), ["corte.CEQ"]);
    assert_eq!(names(&folder.join("done")), ["Q1.CEQ"]);
    assert_eq!(names(&folder.join("out")), ["ordr2-1.CEP"]);
    let order = std::fs::read_to_string(folder.join("out/ordr2-1.CEP")).unwrap();
    assert!(order.contains("9780000000026"), "{order}");
    says(
        &all.get("/equipe/aquisicao/cestas/2"),
        &["It went to the vendor on"],
    );
    let connection = all.get(&format!("{CONNECTIONS}/1"));
    says(&connection, &["corte.CEQ: the file is not whole"]);
    says(
        &all.get(&format!("{MESSAGES}/mensagens/1/historico")),
        &["Basket made of the quote, by Elzevir itself"],
    );

    // What was cut comes whole, and had come before; nothing is made twice.
    puts(&folder, "corte.CEQ", &quote(&policy));
    run();
    assert!(names(&folder.join("in")).is_empty());
    assert_eq!(names(&folder.join("done")), ["Q1.CEQ", "corte.CEQ"]);
    assert_eq!(names(&folder.join("out")), ["ordr2-1.CEP"]);
    assert!(!all.get(&format!("{CONNECTIONS}/1")).contains("corte.CEQ"));
    let baskets: i64 = db
        .query_row("SELECT count(*) FROM baskets", [], |row| row.get(0))
        .unwrap();
    assert_eq!(baskets, 2);
}
