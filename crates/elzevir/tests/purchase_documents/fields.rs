// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own fields on a basket and on an invoice, through the running server
//! (docs/specs/acquisitions/purchase-fields.md; evolution roadmap item W4-14).

use super::*;

const PAGE: &str = "/equipe/aquisicao/campos";

/// Creates a field and answers with its page.
fn field(address: SocketAddr, session: &str, fields: &[(&str, &str)]) -> String {
    let form = get(address, session, &format!("{PAGE}/novo"));
    let token = csrf(body(&form));
    let mut all = vec![("csrf", token.as_str()), ("row_version", "0")];
    all.extend(fields);
    let made = post(address, session, PAGE, &all);
    assert_eq!(location(&made), format!("{PAGE}?salvo=1"), "{made}");
    let name = fields.iter().find(|(key, _)| *key == "name").unwrap().1;
    let list = get(address, session, PAGE);
    let (before, _) = list.split_once(&format!("\">{name}</a>")).unwrap();
    before.rsplit_once("href=\"").unwrap().1.to_owned()
}

/// The value of the first input or option named after `mark`.
fn value_after<'a>(page: &'a str, mark: &str) -> &'a str {
    let (_, rest) = page.split_once(mark).unwrap();
    let (_, rest) = rest.split_once("value=\"").unwrap();
    rest.split_once('"').unwrap().0
}

/// The number at the end of a field's address.
fn number(href: &str) -> &str {
    href.rsplit_once('/').unwrap().1
}

fn version(page: &str) -> String {
    value_after(page, "name=\"row_version\"").to_owned()
}

/// Searches the order lines for `own` until the index has what `expected` says.
fn search_until(address: SocketAddr, session: &str, own: &str, expected: &str) {
    let path = format!("/equipe/aquisicao/linhas?campos={own}");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let page = get(address, session, &path);
        if page.contains(expected) {
            return;
        }
        assert!(Instant::now() < deadline, "{expected} in {page}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_basket_is_filled_and_found_by_the_number_of_its_process() {
    let data = tempfile::tempdir().unwrap();
    let (basket, record) = library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let page = format!("/equipe/aquisicao/cestas/{}", basket.0);
    let filling = format!("{page}/campos");
    line_is_added(address, &buyer, &format!("{page}/linhas/nova"), record);
    // Nothing on the basket or on the search until the library has a field.
    assert!(!get(address, &buyer, &page).contains(&filling));
    assert!(!get(address, &buyer, "/equipe/aquisicao/linhas").contains("name=\"campos\""));
    let made = |name: &str, kind: &str, more: &[(&str, &str)]| {
        let mut fields = vec![("place", "basket"), ("name", name), ("kind", kind)];
        fields.extend(more);
        field(address, &buyer, &fields)
    };
    let process = made("Process", "text", &[("searchable", "1")]);
    let day = made("Commitment day", "date", &[]);
    let list = made(
        "Procedure",
        "list",
        &[
            ("new_options", "Auction\r\nDirect\r\n"),
            ("repeatable", "1"),
        ],
    );
    assert!(get(address, &buyer, &page).contains(&format!(
        "<a href=\"{filling}\">Fill the fields of the library</a>"
    )));

    let form = get(address, &buyer, &filling);
    let token = csrf(body(&form));
    let boxed = |href: &str| format!("campo.{}", number(href));
    let (process_box, day_box, list_box) = (boxed(&process), boxed(&day), boxed(&list));
    let auction = {
        let (before, _) = form.split_once(">Auction</option>").unwrap();
        let (_, value) = before.rsplit_once("value=\"").unwrap();
        value.trim_end_matches('"').to_owned()
    };
    let send = |version: &str, process: &str, day: &str| {
        let fields = [
            ("csrf", token.as_str()),
            ("row_version", version),
            (process_box.as_str(), process),
            (day_box.as_str(), day),
            (list_box.as_str(), auction.as_str()),
            (list_box.as_str(), ""),
        ];
        post(address, &buyer, &filling, &fields)
    };
    let read = version(&form);
    let wrong = send(&read, "23000.012345/2026-11", "soon");
    assert_status(&wrong, 422);
    assert!(wrong.contains("The marked field does not take"), "{wrong}");
    assert!(
        wrong.contains("value=\"23000.012345/2026-11\""),
        "what was typed stays: {wrong}"
    );
    let filled = send(&read, " 23000.012345/2026-11 ", "2026-11-03");
    assert_eq!(location(&filled), page, "{filled}");
    let shown = get(address, &buyer, &page);
    for said in [
        "<dt>Process</dt><dd>23000.012345/2026-11</dd>",
        "<dt>Procedure</dt><dd>Auction</dd>",
        "Fields of the library (3 of 3 filled)",
    ] {
        assert!(shown.contains(said), "{said} in {shown}");
    }
    let history = get(address, &buyer, &format!("{page}/historico"));
    assert!(
        history.contains("Fields of the library filled"),
        "{history}"
    );

    // Whoever read the basket before is told, and undoes nothing.
    let stale = send(&read, "other", "");
    assert_status(&stale, 409);
    assert!(stale.contains("Someone changed this"), "{stale}");
    assert!(get(address, &buyer, &page).contains("23000.012345/2026-11"));

    // Found by a part of the number, and by the number without its punctuation.
    let found = "Romance Fictício das Marés";
    search_until(address, &buyer, "012345%2F2026", found);
    search_until(address, &buyer, "23000012345202611", found);
    let other = get(address, &buyer, "/equipe/aquisicao/linhas?campos=99999");
    assert!(!other.contains(found), "{other}");

    kept_while_used(address, &buyer, &process, &list);
    others_do_not_fill(address, &filling, &process);
}

/// A field that a basket fills keeps its kind and its options, and is not deleted.
fn kept_while_used(address: SocketAddr, buyer: &str, process: &str, list: &str) {
    let form = get(address, buyer, process);
    let token = csrf(body(&form));
    let read = version(&form);
    let refused = |href: &str, fields: &[(&str, &str)], said: &str| {
        let mut all = vec![("csrf", token.as_str()), ("place", "basket")];
        all.extend(fields);
        let page = post(address, buyer, href, &all);
        assert_status(&page, 409);
        assert!(page.contains(said), "{said} in {page}");
    };
    refused(
        process,
        &[
            ("row_version", &read),
            ("name", "Process"),
            ("kind", "date"),
        ],
        "what it holds does not change",
    );
    refused(
        process,
        &[("row_version", "9"), ("name", "Process"), ("kind", "text")],
        "Someone changed this",
    );
    refused(
        process,
        &[
            ("row_version", &read),
            ("name", "Procedure"),
            ("kind", "text"),
        ],
        "already has this name",
    );
    let options = get(address, buyer, list);
    let (before, _) = options.split_once("\" value=\"Direct\"").unwrap();
    let direct = before.rsplit_once("name=\"").unwrap().1.to_owned();
    refused(
        list,
        &[
            ("row_version", &version(&options)),
            ("name", "Procedure"),
            ("kind", "list"),
            ("repeatable", "1"),
            (&direct, "Direct"),
        ],
        "has the option you deleted",
    );
    let gone = post(
        address,
        buyer,
        &format!("{process}/apagar"),
        &[("csrf", &token), ("row_version", &read)],
    );
    assert_status(&gone, 409);
    assert!(gone.contains("One purchase fills this field"), "{gone}");
}

/// Who manages the budgets, a colleague and a visitor do not fill the buyer's basket.
fn others_do_not_fill(address: SocketAddr, filling: &str, process: &str) {
    let budget = sign_in(address, "orcamento");
    for path in [PAGE, process, filling] {
        assert_status(&get(address, &budget, path), 403);
        assert_eq!(location(&get(address, "", path)), "/equipe/login");
    }
    let colleague = sign_in(address, "colega");
    assert_status(&get(address, &colleague, filling), 403);
}

#[test]
fn an_invoice_is_found_by_the_number_of_its_commitment() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (first, second) = invoices(data.path());
    let (_server, address) = start(data.path());
    let clerk = sign_in(address, "notas");
    let commitment = field(
        address,
        &clerk,
        &[
            ("place", "invoice"),
            ("name", "Commitment"),
            ("kind", "text"),
            ("searchable", "1"),
        ],
    );
    // The clerk of the invoices sees and makes no field of baskets.
    assert!(!get(address, &clerk, PAGE).contains("Fields of baskets"));
    let of = |invoice: InvoiceId| format!("/equipe/aquisicao/notas-fiscais/{}", invoice.0);
    let fill = |invoice: InvoiceId, value: &str| {
        let filling = format!("{}/campos", of(invoice));
        let form = get(address, &clerk, &filling);
        let sent = post(
            address,
            &clerk,
            &filling,
            &[
                ("csrf", &csrf(body(&form))),
                ("row_version", &version(&form)),
                (&format!("campo.{}", number(&commitment)), value),
            ],
        );
        assert_eq!(location(&sent), of(invoice), "{sent}");
    };
    fill(first, "2026 NE 000123");
    fill(second, "2026 NE 000999");
    let search = "/equipe/aquisicao/notas-fiscais?busca=2026NE000123";
    let deadline = Instant::now() + Duration::from_secs(30);
    let found = loop {
        let page = get(address, &clerk, search);
        if page.contains("NF-1") {
            break page;
        }
        assert!(Instant::now() < deadline, "{page}");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(!found.contains("NF-2"), "{found}");
}
