// SPDX-License-Identifier: GPL-3.0-or-later
//! Discounting a charge and giving back what was paid of it, from the patron's record
//! (docs/specs/circulation/account.md, items 45 to 49; evolution roadmap item W2-12).

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::{assert_status, csrf, library, request, selected_desk, sign_in, start, value_of};
use crate::store_access::{open, submit};

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one charge crosses the discount, the payment, the refund and the missing permission"
)]
fn a_charge_is_discounted_paid_and_refunded_and_who_only_receives_does_neither() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    submit(
        &open(data.path()),
        WriteCommand::Staff(StaffCommand::Create {
            login: "caixa".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::OperateDesk,
                Permission::ReceivePayments,
            ]
            .into(),
        }),
    );
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &cir, "");
    let post =
        |path: &str, body: &str| request(address, "POST", path, &format!("{cir}{FORM}"), body);
    let account = format!("/equipe/leitores/{ana}/conta");
    let page = get(&format!("{account}/debito"));
    let fixed = format!("csrf={}&desk={}", csrf(&page), selected_desk(&page));
    let posted = post(
        &format!("{account}/debito"),
        &format!(
            "{fixed}&send={}&amount=10&reason=Capa",
            value_of(&page, "send")
        ),
    );
    let (discount, refund) = (
        format!("{account}/1/desconto"),
        format!("{account}/1/reembolso"),
    );
    // Only what the line takes is offered: nothing was paid of it yet.
    assert!(
        posted.contains(&format!("href=\"{discount}\"")) && !posted.contains(&refund),
        "{posted}"
    );
    let nothing = get(&refund);
    assert_status(&nothing, 200);
    assert!(
        nothing.contains("left to give back") && !nothing.contains("name=\"amount\""),
        "{nothing}"
    );

    // The form names the charge and how much it owes; a refusal keeps what was typed.
    let page = get(&discount);
    assert!(
        page.contains("Discount on a charge")
            && page.contains("Manual charge")
            && page.contains("The discount on this charge can go up to 10.00."),
        "{page}"
    );
    let send = value_of(&page, "send");
    let more = post(
        &discount,
        &format!("{fixed}&send={send}&amount=10,01&reason=Acordo"),
    );
    assert_status(&more, 422);
    assert!(
        more.contains("The discount on this charge can go up to 10.00, counting what was already")
            && more.contains("value=\"10,01\"")
            && more.contains(">Acordo</textarea>")
            && more.contains("data-warn-unsaved=\"typed\""),
        "{more}"
    );
    let done = post(
        &discount,
        &format!("{fixed}&send={send}&amount=2&reason=Acordo"),
    );
    assert_status(&done, 200);
    assert!(
        done.contains("Discounted 2.00. The patron owes 8.00.") && done.contains("Acordo"),
        "{done}"
    );

    let paid = post(
        &account,
        &format!("{fixed}&op=pay&amount=8&send={}", value_of(&done, "send")),
    );
    assert!(paid.contains(&format!("href=\"{refund}\"")), "{paid}");
    let page = get(&refund);
    assert!(
        page.contains("Up to 8.00 may be given back")
            && page.contains("value=\"8.00\"")
            && page.contains("value=\"patron\" checked"),
        "{page}"
    );
    let send = value_of(&page, "send");
    for odd in ["", "&to=outro"] {
        let answer = post(
            &refund,
            &format!("{fixed}&send={send}&amount=8&reason=Engano{odd}"),
        );
        assert_status(&answer, 400);
    }
    let form = format!("{fixed}&send={send}&amount=8&reason=Engano&to=patron");
    let done = post(&refund, &form);
    assert!(
        done.contains("Refunded 8.00, handed to the patron. The patron owes 0.00.")
            && done.contains("Payout to the patron")
            && done.contains("account-receipt-offer"),
        "{done}"
    );
    // The payment says what was already given back of it, and is voided only by who insists
    // (item 32a).
    assert!(
        done.contains("Void it all the same") && done.contains("8.00 of what this credit paid"),
        "{done}"
    );
    // Voiding it asks first whether the patron got the money (item 48a).
    let (_, unpaid) = done.split_once("name=\"void-unpaid\" value=\"").unwrap();
    let (unpaid, _) = unpaid.split_once('"').unwrap();
    assert!(
        done.contains("Did the patron get this money?")
            && done.contains(&format!("name=\"void\" value=\"{unpaid}\"")),
        "{done}"
    );
    let again = post(&refund, &form);
    assert_status(&again, 200);
    assert!(again.contains("Already recorded: 8.00"), "{again}");
    let history = get(&format!("/equipe/leitores/{ana}/historico"));
    assert!(
        history.contains("Discount on a charge (2.00). Reason: ")
            && history.contains("Refund of a charge (8.00). Reason: "),
        "{history}"
    );
    let voided = post(&account, &format!("{fixed}&void-unpaid={unpaid}"));
    assert_status(&voided, 200);
    assert!(
        voided.contains("Voided the refund of 8.00 and its payout")
            && voided.contains("The patron owes 0.00.")
            && voided.contains("Payout to the patron (void)")
            && voided.contains("Refund (void)")
            && !voided.contains("Did the patron get this money?"),
        "{voided}"
    );
    let history = get(&format!("/equipe/leitores/{ana}/historico"));
    assert!(
        history.contains("Refund voided with its payout: no money had left"),
        "{history}"
    );

    // Who only receives is refused, with the form made by hand too (the card's proof).
    let who = sign_in(address, "caixa");
    let record = request(address, "GET", &format!("/equipe/leitores/{ana}"), &who, "");
    assert!(
        !record.contains("/desconto") && !record.contains("/reembolso"),
        "{record}"
    );
    let forged = format!(
        "csrf={}&desk={}&send={}&amount=1&reason=Capa",
        csrf(&record),
        selected_desk(&record),
        "a".repeat(64)
    );
    for (path, to, name) in [
        (&discount, "", "Discount"),
        (&refund, "&to=patron", "Refund"),
    ] {
        let browser = format!("{who}Accept: text/html\r\n");
        let refused = request(address, "GET", path, &browser, "");
        assert_status(&refused, 403);
        assert!(refused.contains(name), "{refused}");
        assert_status(
            &request(
                address,
                "POST",
                path,
                &format!("{who}{FORM}"),
                &format!("{forged}{to}"),
            ),
            403,
        );
    }
}
