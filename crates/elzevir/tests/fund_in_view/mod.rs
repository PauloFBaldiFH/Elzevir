// SPDX-License-Identifier: GPL-3.0-or-later
//! The fund's money on the line form and what waits in purchasing
//! (docs/specs/acquisitions/fund-in-view.md), through the program.

use super::*;

const FUND_GIVEN: &str = "1,000.00";

/// A library, the buyer signed in, and where their basket's new line is.
fn started() -> (tempfile::TempDir, Server, SocketAddr, String, String, i64) {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let (server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    (data, server, address, buyer, new_line, instance.0)
}

/// Changes the stored rows behind the server's back: no command makes a basket old.
fn change(data: &Path, sql: &str) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(sql)
        .unwrap();
}

#[test]
fn the_line_form_shows_what_is_left_before_anything_is_saved() {
    let (_data, _server, address, buyer, new_line, instance) = started();
    let form = get(address, &buyer, &format!("{new_line}?registro={instance}"));
    assert_status(&form, 200);
    assert!(form.contains(&format!("hx-post=\"{new_line}/verba\"")));
    assert!(!form.contains("order-line-fund-figures\" class"), "no fund");
    let token = csrf(&form);
    let record = instance.to_string();
    let ask = |session: &str, path: &str, fields: &[(&str, &str)]| {
        let fixed = [("csrf", token.as_str()), ("record", record.as_str())];
        post(address, session, path, &[&fixed, fields].concat())
    };
    let verba = format!("{new_line}/verba");
    // 2 copies at US$ 20 and a rate of 5, less 10%: R$ 180, and 5% of tax.
    let two = [
        ("fund", "1"),
        ("currency", "USD"),
        ("quantity", "2"),
        ("list_price", "20"),
        ("discount", "10"),
        ("tax_rate", "5"),
    ];
    let shown = ask(&buyer, &verba, &two);
    assert_status(&shown, 200);
    assert!(shown.contains(FUND_GIVEN), "{shown}");
    assert!(shown.contains("189.00"), "{shown}");
    assert!(shown.contains("Left after this line: 811.00"), "{shown}");
    // A price that cannot be read leaves the fund's figures; more than there is warns.
    let with = |name: &'static str, value: &'static str| {
        let mut fields = two;
        for field in &mut fields {
            if field.0 == name {
                field.1 = value;
            }
        }
        fields
    };
    let unread = ask(&buyer, &verba, &with("list_price", "abc"));
    assert!(unread.contains(FUND_GIVEN) && !unread.contains("Left after"));
    let over = ask(&buyer, &verba, &with("quantity", "20"));
    assert!(over.contains("Left after this line: -890.00"), "{over}");
    assert!(over.contains("order-line-fund-warning"), "{over}");
    // A fund of a locked budget says why; no fund says nothing.
    let closed = ask(&buyer, &verba, &with("fund", "3"));
    assert_status(&closed, 200);
    assert!(!closed.contains("<dl"), "{closed}");
    assert!(closed.contains("order-line-fund-figures"), "{closed}");
    assert_eq!(body(&ask(&buyer, &verba, &with("fund", ""))), "");
    // Nothing was written.
    let basket = new_line.trim_end_matches("/linhas/nova");
    assert!(get(address, &buyer, basket).contains("No lines yet."));

    // Saved, the line's own cost counts as free while it is changed.
    let saved = ask(&buyer, &new_line, &two);
    assert_status(&saved, 303);
    let line = location(&saved).replace("?salvo=1", "");
    let page = get(address, &buyer, &line);
    assert!(page.contains("Left after this line: 811.00"), "{page}");
    let version = page
        .split_once("name=\"row_version\" value=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .unwrap()
        .0
        .to_owned();
    let changed = |version: &str| {
        let mut fields = with("quantity", "1").to_vec();
        fields.push(("row_version", version));
        ask(&buyer, &format!("{line}/verba"), &fields)
    };
    let one = changed(&version);
    assert!(one.contains("Left after this line: 905.50"), "{one}");
    let stale = changed("99");
    assert!(!stale.contains("Left after"), "{stale}");
    // A new line now starts from what the saved one left.
    assert!(ask(&buyer, &verba, &two).contains("Left after this line: 622.00"));

    // Who may not manage the basket learns nothing of the fund.
    let colleague = sign_in(address, "colega");
    let refused = ask(&colleague, &verba, &two);
    assert!(!refused.contains(FUND_GIVEN), "{refused}");
    assert!(!ask("", &verba, &two).contains(FUND_GIVEN));
    let forged = post(address, &buyer, &verba, &[("csrf", "x"), ("fund", "1")]);
    assert_status(&forged, 403);
    assert_status(&get(address, &sign_in(address, "cat"), &verba), 405);
}

#[test]
fn the_hub_counts_what_waits_and_opens_the_same_list() {
    let (data, _server, address, buyer, new_line, instance) = started();
    let form = get(address, &buyer, &format!("{new_line}?registro={instance}"));
    let saved = post(
        address,
        &buyer,
        &new_line,
        &[
            ("csrf", &csrf(&form)),
            ("record", &instance.to_string()),
            ("fund", "1"),
            ("quantity", "2"),
            ("list_price", "20"),
            ("uncertain", "1"),
        ],
    );
    assert_status(&saved, 303);
    let hub = "/equipe/modulo/aquisicoes";
    let page = "/equipe/aquisicao/pendencias";
    let first = get(address, &buyer, hub);
    assert!(
        first.contains("1 order line with an uncertain price"),
        "{first}"
    );
    assert!(!first.contains("open for more than 30 days"), "{first}");
    let prices = get(address, &buyer, &format!("{page}?lista=precos"));
    assert!(prices.contains("Romance Fictício das Marés"), "{prices}");
    assert!(prices.contains("1 entry"), "{prices}");

    // A basket made long ago, a standing one, and a fund past its own warning.
    change(
        data.path(),
        "UPDATE baskets SET created_on = '2020-01-31';
         INSERT INTO baskets (vendor_id, name, standing, created_on)
             SELECT vendor_id, 'Permanente fictícia', 1, '2020-01-31' FROM baskets LIMIT 1;
         UPDATE funds SET warn_percent = 1000 WHERE id = 1;",
    );
    let later = get(address, &buyer, hub);
    assert!(
        later.contains("1 basket open for more than 30 days"),
        "{later}"
    );
    assert!(!later.contains("near its limit"), "budgets are not theirs");
    let baskets = get(address, &buyer, &format!("{page}?lista=cestas"));
    assert!(baskets.contains("Livros 2027"), "{baskets}");
    assert!(!baskets.contains("Permanente fictícia"), "{baskets}");
    // The list of funds is not the buyer's: the page opens on the first that is.
    let asked = get(address, &buyer, &format!("{page}?lista=verbas"));
    assert!(!asked.contains("lista=verbas"), "{asked}");
    let refused = get(address, &buyer, &format!("{page}?lista=cestas&dias=ten"));
    assert!(refused.contains("role=\"alert\""), "{refused}");
    let none = get(address, &buyer, &format!("{page}?lista=cestas&dias=3650"));
    assert!(none.contains("0 entries"), "{none}");

    let budgets = sign_in(address, "orcamento");
    let hub = get(address, &budgets, hub);
    assert!(hub.contains("1 fund near its limit"), "{hub}");
    assert!(!hub.contains("open for more than"), "{hub}");
    let funds = get(address, &budgets, page);
    assert!(funds.contains("LIV – Livros"), "{funds}");
    assert!(funds.contains("Past 10% of what it was given."), "{funds}");
    // Without a limit of its own, 90% is the limit: 18.9% is far from it.
    change(data.path(), "UPDATE funds SET warn_percent = NULL;");
    assert!(get(address, &budgets, page).contains("0 entries"));
    assert_status(&get(address, &sign_in(address, "cat"), page), 403);
}
