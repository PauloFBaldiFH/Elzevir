// SPDX-License-Identifier: GPL-3.0-or-later
//! The basket of a quote and the receipt of an invoice, on the page of the message
//! (docs/specs/acquisitions/edifact.md, items 58 to 77). Every file is invented.

use super::*;

/// A title that is not in the catalog, with a code of a fund that is not there either, and a
/// line that says nothing.
const QUOTE: &str = "UNB+UNOC:3+LIV:91+BIB:92+260105:1849+Q1'\
    UNH+M1+QUOTES:D:96A:UN:EAN002'BGM+31C+Q<1>+9'\
    LIN+1++9780000000026:EN'IMD+L+050+:::A casa <b>nova</b>'QTY+1:2'GIR+001+ZZ:LFN'PRI+AAE:10'\
    LIN+2'QTY+1:1'\
    UNS+S'CNT+2:2'UNT+11+M1'UNZ+1+Q1'";

/// The invoice of the two copies of the basket, `kind` of document.
fn invoice(kind: &str, number: &str) -> String {
    format!(
        "UNB+UNOC:3+LIV:91+BIB:92+260110:1849+{number}'\
         UNH+M1+INVOIC:D:96A:UN:EAN008'BGM+{kind}+{number}+9'DTM+137:20260110:102'\
         LIN+1'QTY+47:2'MOA+203:20'RFF+LI:1'\
         UNS+S'CNT+2:1'UNT+10+M1'UNZ+1+{number}'"
    )
}

/// A library with the basket, whose vendor sends quotes and invoices.
fn trading(data: &std::path::Path) -> (Server, Person, rusqlite::Connection, String) {
    let (server, all, _) = buying(data, true);
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(BASKET).unwrap();
    let typed = "acao=salvar&descricao=Ficticia&fornecedor=1&codigo=LIV&dado_por=91&ligada=1\
                 &vem=quote&vem=invoice&respondem=1&frete=1";
    let page = all.done(&format!("{CONNECTIONS}/nova"), typed);
    says(
        &page,
        &[
            "name=\"respondem\" value=\"1\" checked",
            "<option value=\"1\" selected>F1 – Fundo</option>",
        ],
    );
    let policy: i64 = db
        .query_row("SELECT min(id) FROM circulation_policies", [], |row| {
            row.get(0)
        })
        .unwrap();
    (server, all, db, format!("unidade=1&politica={policy}"))
}

#[test]
fn a_quote_is_looked_over_and_becomes_a_basket() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, db, place) = trading(data.path());
    all.follow(&all.sends("cotacao.edi", QUOTE));
    let one = format!("{MESSAGES}/mensagens/1");
    let page = all.get(&one);
    says(
        &page,
        &[
            "The library of a copy is missing. Choose one above.",
            "Codes the library does not have: ZZ",
            "it has neither a number in the catalog nor a title",
            "name=\"linha\" value=\"0\" checked",
            "name=\"fundo\"",
            "name=\"unidade\"",
            "name=\"politica\"",
            "Make the basket",
        ],
    );
    assert!(!page.contains("name=\"linha\" value=\"1\""));
    let make = |fields: &str| format!("acao=cesta&versao={}&{fields}", version(&page));
    let refused = all.post(&one, &make(&format!("linha=0&fundo=&{place}")));
    assert_status(&refused, 422);
    says(
        &refused,
        &[
            "Nothing was done. Line 1: The fund is missing.",
            "<option value=\"1\" selected>",
            "name=\"linha\" value=\"0\" checked",
        ],
    );
    let refused = all.post(&one, &make(&format!("fundo=1&{place}")));
    assert_status(&refused, 422);
    says(&refused, &["Pick at least one"]);
    assert_status(&all.post(&one, &make("linha=x")), 400);

    let done = all.done(&one, &make(&format!("linha=0&fundo=1&{place}")));
    says(
        &done,
        &[
            "The basket was made, with one line. One record was made.",
            "is not made again",
            "href=\"/equipe/aquisicao/cestas/2\"",
        ],
    );
    assert!(!done.contains("value=\"cesta\""));
    says(
        &all.get("/equipe/aquisicao/cestas/2"),
        &["Q&#60;1&#62;", "A casa &#60;b&#62;nova&#60;/b&#62;"],
    );
    let items: i64 = db
        .query_row("SELECT count(*) FROM order_line_items", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(items, 2);
    says(
        &all.get(&format!("{one}/historico")),
        &["Basket made of the quote"],
    );
}

#[test]
fn an_invoice_is_looked_over_and_received() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, db, place) = trading(data.path());
    all.follow(&all.sends("nota.edi", &invoice("380", "N-7")));
    let one = format!("{MESSAGES}/mensagens/1");
    says(
        &all.get(&one),
        &["the basket of the order line is still open"],
    );
    db.execute_batch(
        "UPDATE baskets SET closed_on = '2026-01-06'; UPDATE order_lines SET status = 'ordered';",
    )
    .unwrap();
    let page = all.get(&one);
    says(
        &page,
        &[
            "Copies still to come: 2.",
            "name=\"dia\" value=\"2026-01-10\"",
            "value=\"receber\"",
        ],
    );
    let receive = |fields: &str| format!("acao=receber&versao={}&{fields}", version(&page));
    for (day, why) in [
        ("", "Type the day received as a date."),
        ("2025-12-01", "the day is before"),
    ] {
        let refused = all.post(&one, &receive(&format!("linha=0&dia={day}&{place}")));
        assert_status(&refused, 422);
        says(&refused, &[why, &format!("name=\"dia\" value=\"{day}\"")]);
    }
    let done = all.done(&one, &receive(&format!("linha=0&dia=2026-01-12&{place}")));
    says(
        &done,
        &[
            "The invoice was made, and 2 copies were received.",
            "href=\"/equipe/aquisicao/notas-fiscais/1\"",
        ],
    );
    let (status, items): (String, i64) = db
        .query_row(
            "SELECT status, (SELECT count(*) FROM order_line_items) FROM order_lines",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((status.as_str(), items), ("complete", 2));
    says(
        &all.get(&format!("{one}/historico")),
        &["Received by the invoice"],
    );

    // A credit note is told, and has no button.
    all.follow(&all.sends("credito.edi", &invoice("381", "C-7")));
    let credit = all.get(&format!("{MESSAGES}/mensagens/2"));
    says(&credit, &["it is a credit note"]);
    assert!(!credit.contains("value=\"receber\""));
}

#[test]
fn who_reads_the_messages_and_buys_nothing_only_looks() {
    let data = tempfile::tempdir().unwrap();
    let (_server, all, db, _) = trading(data.path());
    all.follow(&all.sends("cotacao.edi", QUOTE));
    let taken = db.execute(
        "DELETE FROM staff_permissions WHERE permission IN ('orders', 'receive')
         AND staff_id = (SELECT id FROM staff_accounts WHERE login = 'all')",
        [],
    );
    assert_eq!(taken.unwrap(), 2);
    let all = Person {
        address: all.address,
        cookie: sign_in(all.address, "all"),
    };
    let one = format!("{MESSAGES}/mensagens/1");
    let page = all.get(&one);
    says(&page, &["Who places orders makes the basket"]);
    assert!(!page.contains("value=\"cesta\""));
    assert_status(&all.post(&one, "acao=cesta&versao=1&linha=0"), 403);
}
