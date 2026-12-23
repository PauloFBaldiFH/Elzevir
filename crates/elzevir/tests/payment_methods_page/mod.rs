// SPDX-License-Identifier: GPL-3.0-or-later
//! The register of payment methods and the method on the payment form
//! (docs/specs/circulation/account.md, items 50 to 52; evolution roadmap item W2-13).

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::{assert_status, csrf, library, request, selected_desk, sign_in, start, value_of};
use crate::store_access::{open, submit};

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const METHODS: &str = "/equipe/circulacao/formas-de-pagamento";

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one register crosses the payment form, the account and the missing permission"
)]
fn a_payment_is_received_in_a_method_of_the_register() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    submit(
        &open(data.path()),
        WriteCommand::Staff(StaffCommand::Create {
            login: "chefe".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::OperateDesk,
                Permission::ReceivePayments,
                Permission::WriteOff,
                Permission::ManualCharges,
                Permission::MoneyPolicy,
            ]
            .into(),
        }),
    );
    let (_server, address) = start(data.path());
    let who = sign_in(address, "chefe");
    let get = |path: &str| request(address, "GET", path, &who, "");
    let post =
        |path: &str, body: &str| request(address, "POST", path, &format!("{who}{FORM}"), body);
    let record = format!("/equipe/leitores/{ana}");
    let account = format!("{record}/conta");

    // Ana owes 10.00; with no method in the register the form asks for none.
    let page = get(&format!("{account}/debito"));
    let owing = post(
        &format!("{account}/debito"),
        &format!(
            "csrf={}&desk={}&send={}&amount=10&reason=Capa",
            csrf(&page),
            selected_desk(&page),
            value_of(&page, "send")
        ),
    );
    assert_status(&owing, 200);
    assert!(!owing.contains("name=\"method\""), "{owing}");

    // The register starts empty, says what it did, and keeps each name once.
    let empty = get(METHODS);
    assert_status(&empty, 200);
    assert!(empty.contains("There are no methods yet"), "{empty}");
    let token = csrf(&empty).to_owned();
    let saved = post(METHODS, &format!("csrf={token}&name=Pix"));
    assert!(
        saved.contains("Payment methods saved.") && saved.contains("1 method<"),
        "{saved}"
    );
    let twice = post(METHODS, &format!("csrf={token}&name=PIX"));
    assert_status(&twice, 422);
    assert!(
        twice.contains("Another payment method has this name."),
        "{twice}"
    );
    assert_status(&post(METHODS, "csrf=forged&name=Cheque"), 403);
    let method = value_of(&saved, "id");

    // The form offers it, starting at "Not stated".
    let page = get(&record);
    assert!(
        page.contains("<option value=\"\">Not stated</option>")
            && page.contains(&format!("<option value=\"{method}\">Pix</option>")),
        "{page}"
    );
    let form = |page: &str| {
        format!(
            "csrf={}&desk={}&send={}",
            csrf(page),
            selected_desk(page),
            value_of(page, "send")
        )
    };
    let paid = post(
        &account,
        &format!("{}&op=pay&amount=2&method={method}", form(&page)),
    );
    assert_status(&paid, 200);
    assert!(paid.contains("<td>Payment · Pix</td>"), "{paid}");
    // Not stating one is allowed, and a write-off leaves aside what was chosen.
    let plain = post(
        &account,
        &format!("{}&op=pay&amount=1&method=", form(&paid)),
    );
    assert!(plain.contains("<td>Payment</td>"), "{plain}");
    let forgiven = post(
        &account,
        &format!("{}&op=writeoff&amount=1&method={method}", form(&plain)),
    );
    assert_status(&forgiven, 200);
    assert!(!forgiven.contains("Write-off · Pix"), "{forgiven}");

    // The library requires the method: the payment without one is refused, and says why.
    let choices = "/equipe/admin/escolhas";
    let page = get(choices);
    assert!(page.contains("Must the desk state the method"), "{page}");
    let saved = post(
        choices,
        &format!(
            "csrf={}&row_version={}&choice=circulation.debt.require_payment_method\
             &action=save&value=yes&reason=Contas",
            csrf(&page),
            value_of(&page, "row_version")
        ),
    );
    assert_status(&saved, 303);
    let unsaid = post(&account, &format!("{}&op=pay&amount=1", form(&forgiven)));
    assert_status(&unsaid, 422);
    assert!(
        unsaid.contains("state the method this payment is received in")
            && unsaid.contains("Must the desk state the method when it receives a payment?"),
        "{unsaid}"
    );
    // What was received, by method (reports.md, items 9a to 9d).
    let report = get("/equipe/relatorios?relatorio=recebido&de=2020-01-01&ate=2099-12-31");
    assert_status(&report, 200);
    assert!(
        report.contains("<td>Biblioteca Central</td><td>Pix</td><td>1</td><td>2.00</td><td></td>")
            && report.contains("<td>Not stated</td><td>1</td><td>1.00</td><td></td>")
            && report.contains("<td>Total</td><td></td><td>2</td><td>3.00</td><td>0.00</td>"),
        "{report}"
    );

    // A method removed while the form was open is refused, and nothing is recorded.
    let removed = post(METHODS, &format!("csrf={token}&id={method}&remove=1"));
    assert!(removed.contains("There are no methods yet"), "{removed}");
    let late = post(
        &account,
        &format!("{}&op=pay&amount=3&method={method}", form(&forgiven)),
    );
    assert_status(&late, 422);
    assert!(
        late.contains("no longer in the register")
            && late.contains("<td>Payment · Pix</td>")
            && !late.contains("name=\"method\""),
        "{late}"
    );

    // Who does not receive payments neither sees the report nor keeps the register.
    let desk = sign_in(address, "lei");
    let path = "/equipe/relatorios?relatorio=recebido&de=2020-01-01&ate=2099-12-31";
    let report = request(address, "GET", path, &desk, "");
    assert_status(&report, 403);
    assert!(
        report.contains("Only an account that receives payments")
            && !report.contains("value=\"recebido\""),
        "{report}"
    );
    let refused = request(address, "GET", METHODS, &desk, "");
    assert_status(&refused, 403);
    let forged = format!("csrf={token}&name=Cheque");
    assert_status(
        &request(address, "POST", METHODS, &format!("{desk}{FORM}"), &forged),
        403,
    );
}
