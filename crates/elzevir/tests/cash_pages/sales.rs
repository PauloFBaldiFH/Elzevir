// SPDX-License-Identifier: GPL-3.0-or-later
//! Selling at the desk on its staff pages (docs/specs/circulation/sales.md; evolution roadmap
//! item W7-03). The articles, the patron and the amounts are fictional.

use super::*;

const SELL: &str = "/equipe/circulacao/vendas";
const ARTICLES: &str = "/equipe/admin/artigos";

/// An article of the form that sells: its number, the price it was shown with, the price
/// typed and how many.
type Line<'a> = (i64, i64, &'a str, &'a str);

/// Switches the point of sale on, with its register open, a bag of 12.50 and a book whose
/// price is asked.
fn with_articles(all: &Person) {
    with_a_register(all);
    let token = all.token();
    assert_status(
        &all.post(
            &format!("{DESK}/1"),
            &format!("csrf={token}&acao=abrir&troco=20"),
        ),
        303,
    );
    assert_status(&all.switch_module("sales", true), 303);
    for fields in ["nome=Sacola&preco=12.50", "nome=Livro+usado&preco="] {
        let page = all.done(
            &format!("{ARTICLES}/novo"),
            &format!("csrf={token}&acao=salvar&{fields}"),
        );
        says(&page, &["Article saved."]);
    }
}

/// The form of the page that sells, with `lines` and the fields `more`.
fn form(page: &str, lines: &[Line<'_>], more: &str) -> String {
    let sold: Vec<_> = (lines.iter())
        .map(|(article, shown, price, quantity)| {
            format!("&artigo={article}&visto={shown}&preco={price}&quantos={quantity}")
        })
        .collect();
    format!(
        "csrf={}&send={}&biblioteca={}{}&metodo=1&caixa=1{more}",
        csrf(page),
        value_of(page, "send"),
        value_of(page, "biblioteca"),
        sold.concat()
    )
}

#[test]
fn the_point_of_sale_is_there_only_while_it_is_on_and_for_who_may() {
    let data = tempfile::tempdir().unwrap();
    let (_server, [all, desk, lends], _) = served(data.path());
    with_a_register(&all);
    for path in [SELL, ARTICLES, "/equipe/circulacao/vendas/lista"] {
        assert_status(&all.get(path), 404);
    }
    never(&all.get("/equipe/modulo/circulacao"), &[SELL]);
    never(&all.get("/equipe/admin"), &[ARTICLES]);
    never(
        &all.get("/equipe/admin/perfis"),
        &["sale_articles", "refund_sales"],
    );

    assert_status(&all.switch_module("sales", true), 303);
    says(&all.get("/equipe/modulo/circulacao"), &[SELL]);
    says(&all.get("/equipe/admin"), &[ARTICLES]);
    says(
        &all.get("/equipe/admin/perfis"),
        &["sale_articles", "refund_sales"],
    );
    says(&all.get(SELL), &["This branch has no article to sell yet."]);
    for (person, sells, keeps) in [(&all, 200, 200), (&desk, 200, 403), (&lends, 403, 403)] {
        assert_status(&person.get(SELL), sells);
        assert_status(&person.get(&format!("{SELL}/lista")), sells);
        assert_status(&person.get(ARTICLES), keeps);
        assert_status(&person.get(&format!("{ARTICLES}/novo")), keeps);
    }
    // The registers are what it is paid at.
    says(&all.switch(false), &["Nothing changed.", "point of sale"]);
}

#[test]
fn two_articles_are_sold_to_nobody_and_one_is_given_back() {
    let data = tempfile::tempdir().unwrap();
    let (_server, [all, desk, _], _) = served(data.path());
    with_articles(&all);
    let page = desk.get(SELL);
    // By name: the book is the second article and comes first.
    says(&page, &["Livro usado", "Sacola", "value=\"12.50\""]);
    never(&page, &[ARTICLES]);
    let lines = [(2, 0, "4", "1"), (1, 1250, "12.50", "2")];

    // The sum and the change are worked out, and nothing is sold yet.
    let sum = desk.post(SELL, &form(&page, &lines, "&entregue=30&acao=somar"));
    assert_status(&sum, 200);
    says(&sum, &["Total: 29.00.", "Change to give back: 1.00."]);
    says(&desk.get(&format!("{SELL}/lista")), &["No sales."]);

    let sold = form(&page, &lines, "&entregue=30&acao=vender");
    let receipt = desk.done(SELL, &sold);
    says(
        &receipt,
        &[
            "Sold. Change to give back: 1.00.",
            "Sale 1",
            "This is not a fiscal document.",
            "25.00",
            "29.00",
            "Dinheiro",
        ],
    );
    // Who only sells gives nothing back.
    never(&receipt, &["name=\"linha\"", "Account of the buyer"]);
    let refused = desk.post(
        &format!("{SELL}/1"),
        &format!("csrf={}&send={}&linha=1", csrf(&page), "0".repeat(32)),
    );
    assert_status(&refused, 403);
    // The form sent twice is one sale.
    assert!(location(&desk.post(SELL, &sold)).starts_with("/equipe/circulacao/vendas/1?"));
    let list = desk.get(&format!("{SELL}/lista"));
    says(&list, &["One sale", "29.00"]);
    // What the drawer should have is told after the count, as with any register.
    never(&desk.get(&format!("{DESK}/1")), &["29.00", "49.00"]);

    let page = all.get(&format!("{SELL}/1"));
    let line = value_of(&page, "linha");
    let back = |amount: &str, reason: &str, send: &str| {
        format!(
            "csrf={}&send={send}&linha={line}&valor={amount}&motivo={reason}&metodo=1&caixa=1",
            csrf(&page)
        )
    };
    let send = &value_of(&page, "send");
    let none = all.post(&format!("{SELL}/1"), &back("1", "", send));
    assert_status(&none, 422);
    let much = all.post(&format!("{SELL}/1"), &back("500", "Rasgado", send));
    assert_status(&much, 422);
    says(&much, &["at most", "Rasgado"]);
    let given = all.done(&format!("{SELL}/1"), &back("1.50", "Rasgado", send));
    says(&given, &["1.50 given back."]);
    says(
        &all.get(&format!("{SELL}/1/historico")),
        &["Sold for 29.00", "1.50 given back: Rasgado"],
    );
    let count = format!("csrf={}&acao=contar&sessao=1&contado=47.50", all.token());
    let counted = all.done(&format!("{DESK}/1"), &count);
    says(&counted, &["The count agrees", "29.00", "1.50", "47.50"]);
}

#[test]
fn a_refused_sale_keeps_what_was_typed_and_says_why() {
    let data = tempfile::tempdir().unwrap();
    let (_server, [all, ..], ana) = served(data.path());
    with_articles(&all);
    let page = all.get(SELL);
    for (lines, more, why) in [
        (vec![], "", "Write how many of at least one article."),
        (vec![(2, 0, "", "1")], "", "Write the price of Livro usado."),
        (
            vec![(1, 1250, "12.50", "x")],
            "",
            "a whole number from 1 to 999",
        ),
        (vec![(1, 1250, "abc", "1")], "", "value=\"abc\""),
        (
            vec![(1, 1250, "12.50", "1")],
            "&cartao=nobody",
            "No patron has this card.",
        ),
    ] {
        let answer = all.post(SELL, &form(&page, &lines, &format!("{more}&acao=vender")));
        assert_status(&answer, 422);
        says(&answer, &[why]);
    }
    for odd in ["&outro=1", "&acao=dar", "&caixa=x"] {
        assert_status(&all.post(SELL, &form(&page, &[], odd)), 400);
    }
    let forged = form(&page, &[], "&acao=vender").replace(csrf(&page), "outro");
    assert_status(&all.post(SELL, &forged), 403);

    // The price changed while the page was open.
    let article = all.get(&format!("{ARTICLES}/1"));
    let changed = format!(
        "csrf={}&versao={}&acao=salvar&nome=Sacola&preco=13",
        csrf(&article),
        value_of(&article, "versao")
    );
    says(&all.done(&format!("{ARTICLES}/1"), &changed), &["13.00"]);
    let answer = all.post(
        SELL,
        &form(&page, &[(1, 1250, "12.50", "1")], "&acao=vender"),
    );
    assert_status(&answer, 422);
    says(&answer, &["The price of Sacola changed", "value=\"13.00\""]);
    // The same change again is over an older one.
    let stale = all.post(&format!("{ARTICLES}/1"), &changed);
    assert_status(&stale, 422);
    says(&stale, &["Somebody changed this article"]);

    // With a card the sale is in the account, which owes nothing for it.
    let record = all.get(&format!("/equipe/leitores/{ana}"));
    assert_status(&record, 200);
    let page = all.get(SELL);
    let card = "&cartao=000123&acao=vender";
    let receipt = all.done(SELL, &form(&page, &[(1, 1300, "13", "1")], card));
    says(&receipt, &["Account of the buyer", "13.00"]);
    says(
        &all.get(&format!("/equipe/leitores/{ana}?secao=conta")),
        &["Sacola"],
    );
}

#[test]
fn an_article_is_archived_and_comes_back() {
    let data = tempfile::tempdir().unwrap();
    let (_server, [all, ..], _) = served(data.path());
    with_articles(&all);
    let press = |act: &str| {
        let page = all.get(&format!("{ARTICLES}/1"));
        let body = format!(
            "csrf={}&versao={}&acao={act}",
            csrf(&page),
            value_of(&page, "versao")
        );
        all.done(&format!("{ARTICLES}/1"), &body)
    };
    press("arquivar");
    never(&all.get(SELL), &["Sacola"]);
    press("restaurar");
    says(&all.get(SELL), &["Sacola"]);
    let taken = all.post(
        &format!("{ARTICLES}/novo"),
        &format!("csrf={}&acao=salvar&nome=sacola&preco=1", all.token()),
    );
    assert_status(&taken, 422);
    says(&taken, &["Another article in use has this name."]);
    let history = all.get(&format!("{ARTICLES}/1/historico"));
    assert_status(&history, 200);
    assert_status(&all.get(&format!("{ARTICLES}/99")), 404);
    assert_status(&all.get(&format!("{SELL}/99")), 404);
}
