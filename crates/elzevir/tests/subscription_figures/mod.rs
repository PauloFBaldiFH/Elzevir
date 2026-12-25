// SPDX-License-Identifier: GPL-3.0-or-later
//! The numbers of a subscription's page are those of the reports they open
//! (docs/specs/serials/subscriptions.md, item 24.10).

use std::net::SocketAddr;
use std::path::Path;

use super::{assert_status, body, csrf, get, library, post, sign_in, start, subscriptions};

/// Every state twice, but the expected one, which a subscription has once; four order lines, of
/// two years, one of them cancelled and one with an estimate that is not of whole cents.
fn filled(data: &Path, subscription: i64, other: i64) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO serial_issues (subscription_id, status, planned, published, value_x,
                    value_y, value_z)
                 SELECT s.value, state.value, day.value, day.value, 1, 0, 0
                 FROM json_each('[{subscription}, {other}]') s,
                    json_each('[\"arrived\", \"circulating\", \"out_for_binding\", \"bound\",
                        \"late\", \"missing\", \"missing_never_received\", \"missing_sold_out\",
                        \"missing_damaged\", \"missing_lost\", \"claimed\", \"not_issued\",
                        \"stopped\"]') state,
                    json_each('[\"2026-01-10\", \"2999-01-10\"]') day;
             INSERT INTO order_lines (id, basket_id, instance_id, fund_id, quantity, received,
                    rate, list_includes_tax, list_price, discount, tax_rate, retail, replacement,
                    estimated, unit, retail_tax_included, retail_tax_excluded,
                    estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                    unit_tax_excluded, tax_value, status, created_on)
                 SELECT value ->> 0, 1, (SELECT min(id) FROM instances), 1, value ->> 1,
                    value ->> 2, 100000, 1, value ->> 3, 0, 0, value ->> 3, value ->> 3,
                    value ->> 3, value ->> 4, value ->> 3, value ->> 3, value ->> 3,
                    value ->> 3, value ->> 4, value ->> 4, 0, value ->> 5, value ->> 6
                 FROM json_each('[
                    [501, 3, 0, 10005000, 0, \"ordered\", \"2026-01-01\"],
                    [502, 1, 1, 40000000, 38500000, \"complete\", \"2026-12-31\"],
                    [503, 1, 0, 99000000, 0, \"cancelled\", \"2026-05-05\"],
                    [504, 2, 0, 7000000, 0, \"new\", \"2027-01-01\"],
                    [505, 1, 0, 1000000, 0, \"new\", \"2026-05-05\"]]');
             INSERT INTO order_line_subscriptions (line_id, subscription_id)
                 SELECT value, iif(value = 505, {other}, {subscription})
                 FROM json_each('[501, 502, 503, 504, 505]');
             INSERT INTO staff_permissions SELECT staff_accounts.id, value FROM staff_accounts,
                    json_each('[\"orders\", \"report_studio\"]')
                 WHERE login = 'periodicos';
             INSERT OR IGNORE INTO report_branch_grants (staff_id, branch_id)
                 SELECT id, 1 FROM staff_accounts WHERE login = 'periodicos';"
        ))
        .unwrap();
}

fn unescaped(text: &str) -> String {
    text.replace("&#34;", "\"")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#60;", "<")
        .replace("&#62;", ">")
        .replace("&#38;", "&")
        .replace("&amp;", "&")
}

/// Each number that opens its rows, with the form it posts.
fn numbers(page: &str) -> Vec<(String, Vec<(String, String)>)> {
    page.split("class=\"figure-rows\">")
        .skip(1)
        .map(|form| {
            let form = form.split("</form>").next().unwrap();
            let fields = (form.split("<input type=\"hidden\" name=\"").skip(1))
                .map(|field| {
                    let (name, rest) = field.split_once("\" value=\"").unwrap();
                    let value = rest.split('"').next().unwrap();
                    (name.to_owned(), unescaped(value))
                })
                .collect();
            let shown = form.split("<button type=\"submit\">").nth(1).unwrap();
            (shown.split('<').next().unwrap().to_owned(), fields)
        })
        .collect()
}

fn opened(address: SocketAddr, session: &str, form: &[(String, String)]) -> String {
    let fields: Vec<_> = (form.iter())
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let answer = post(
        address,
        session,
        "/equipe/relatorios/estudio/lista",
        &fields,
    );
    assert_status(&answer, 200);
    body(&answer).to_owned()
}

#[test]
fn a_subscription_s_numbers_are_those_of_the_reports_they_open() {
    let data = tempfile::tempdir().unwrap();
    let (_, instance) = library(data.path());
    let [ours, theirs] = subscriptions(data.path(), instance);
    filled(data.path(), ours, theirs);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let expected = |planned: Option<&str>| {
        db.execute(
            "UPDATE serial_issues SET planned = ?1 WHERE status = 'expected'",
            [planned],
        )
        .unwrap();
    };
    expected(Some("2026-01-01"));
    let (_server, address) = start(data.path());
    let reader = sign_in(address, "periodicos");
    let place = format!("/equipe/periodicos/assinaturas/{ours}");

    // An expected issue counts as absent once its date came, and not before or without one.
    for (planned, absent) in [
        (Some("2026-01-01"), "15"),
        (Some("2999-01-01"), "14"),
        (None, "14"),
    ] {
        expected(planned);
        let page = get(address, &reader, &place);
        assert_status(&page, 200);
        let numbers = numbers(body(&page));
        let shown: Vec<_> = numbers.iter().map(|(shown, _)| shown.as_str()).collect();
        let [came, late, latest, before] = shown.as_slice() else {
            panic!("four numbers open their rows: {shown:?}")
        };
        assert_eq!([*came, *late], ["8", absent], "{planned:?}");
        for (number, form) in &numbers[..2] {
            let rows = opened(address, &reader, form);
            let count = rows
                .split("<p role=\"status\" tabindex=\"-1\" autofocus>")
                .nth(1)
                .unwrap();
            let count = count.split('<').next().unwrap();
            assert!(
                count.starts_with(&format!("{number} ")),
                "{number}: {count}"
            );
        }
        for (cost, form) in &numbers[2..] {
            let rows = opened(address, &reader, form);
            let totals = rows.split("<tfoot").nth(1).unwrap();
            assert!(totals.contains(cost), "{cost}: {totals}");
        }
        assert_ne!(latest, before);
    }

    // The other subscription's rows are in none of them, and the cancelled line neither.
    let page = get(address, &reader, &place);
    let (_, form) = &numbers(body(&page))[3];
    let rows = opened(address, &reader, form);
    assert!(
        rows.contains("<td>501</td>") && rows.contains("<td>502</td>"),
        "{rows}"
    );
    assert!(
        !rows.contains("<td>503</td>") && !rows.contains("<td>505</td>"),
        "{rows}"
    );
    assert!(rows.contains("Romance Fictício das Marés"), "{rows}");

    // Another session's token opens nothing.
    let mut stolen = form.clone();
    stolen[0].1 = "another".to_owned();
    let fields: Vec<_> = (stolen.iter())
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let refused = post(
        address,
        &reader,
        "/equipe/relatorios/estudio/lista",
        &fields,
    );
    assert_status(&refused, 403);
    assert_eq!(csrf(body(&page)), form[0].1);

    // Without the branch, the report would say less than the page: the numbers stay, and open
    // nothing. Without the orders, the cost does the same.
    db.execute("DELETE FROM report_branch_grants", []).unwrap();
    let page = get(address, &reader, &place);
    assert!(numbers(body(&page)).is_empty(), "{page}");
    assert!(body(&page).contains(">8</span>"), "{page}");
    db.execute_batch(
        "INSERT INTO report_branch_grants (staff_id, branch_id)
             SELECT id, 1 FROM staff_accounts WHERE login = 'periodicos';
         DELETE FROM staff_permissions WHERE permission = 'orders';",
    )
    .unwrap();
    let reader = sign_in(address, "periodicos");
    let page = get(address, &reader, &place);
    assert_eq!(numbers(body(&page)).len(), 2, "{page}");
}
