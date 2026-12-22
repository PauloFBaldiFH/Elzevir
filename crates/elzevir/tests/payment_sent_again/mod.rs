// SPDX-License-Identifier: GPL-3.0-or-later
//! The payment form of the patron's record sent twice, as when the page is reloaded or the
//! button is pressed two times (docs/specs/circulation/account.md, item 37; evolution
//! roadmap item W2-07).

use super::{
    assert_status, csrf, late_return, library, request, selected_desk, sign_in, start, stock,
    value_of,
};

#[test]
fn a_payment_sent_again_is_answered_with_the_first_one() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    late_return(data.path(), ana);
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert!(page.contains("Owes 5.00."), "{page}");
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let send = value_of(&page, "send");
    let post = |body: &str| {
        request(
            address,
            "POST",
            &format!("{record}/conta"),
            &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&desk={desk}&{body}"),
        )
    };
    let form = format!("op=pay&amount=2&send={send}");
    let paid = post(&form);
    assert_status(&paid, 200);
    assert!(paid.contains("Paid 2.00. The patron owes 3.00."), "{paid}");
    let receipt = |page: &str| {
        page.split_once("class=\"account-receipt-offer\"><a href=\"")
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0
            .to_owned()
    };
    let first = receipt(&paid);
    // Each page has a form of its own.
    assert_ne!(value_of(&paid, "send"), send);

    // Sent again: the answer says so, offers the receipt of the first, and charges nothing.
    let again = post(&form);
    assert_status(&again, 200);
    assert!(
        again.contains("Already recorded: 2.00, on ")
            && again.contains("Nothing was recorded again.")
            && again.contains("Owes 3.00.")
            && again.contains("role=\"status\""),
        "{again}"
    );
    assert_eq!(receipt(&again), first);
    assert_eq!(again.matches("<td>Payment</td>").count(), 1, "{again}");

    // The page of before, with another amount typed: nothing is recorded, and it says why.
    let changed = post(&format!("op=pay&amount=1&send={send}"));
    assert_status(&changed, 422);
    assert!(
        changed.contains("This form had already recorded 2.00") && changed.contains("Owes 3.00."),
        "{changed}"
    );
    // A payment with no form, or with a name no page wrote, is refused.
    for wrong in ["op=pay&amount=1", "op=pay&amount=1&send=again"] {
        assert_status(&post(wrong), 400);
    }
    // The same amount from a fresh page is another payment.
    let fresh = post(&format!(
        "op=pay&amount=2&send={}",
        value_of(&changed, "send")
    ));
    assert!(
        fresh.contains("Paid 2.00. The patron owes 1.00."),
        "{fresh}"
    );
}
