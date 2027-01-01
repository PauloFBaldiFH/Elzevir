// SPDX-License-Identifier: GPL-3.0-or-later
//! Posting a manual charge and a manual credit from the patron's record, and using the
//! credits waiting (docs/specs/circulation/account.md, items 38 to 43; evolution roadmap
//! item W2-12).

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::{
    assert_status, csrf, library, patron_sign_in, request, selected_desk, sign_in, start,
    start_with_password, stock, value_of,
};
use crate::store_access::{open, submit};

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one account crosses the charge, the credit, their use and the missing permission"
)]
fn a_charge_and_a_credit_are_posted_with_a_reason_and_settled() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &cir, "");
    let post =
        |path: &str, body: &str| request(address, "POST", path, &format!("{cir}{FORM}"), body);
    let record = format!("/equipe/leitores/{ana}");
    let (charge, credit) = (
        format!("{record}/conta/debito"),
        format!("{record}/conta/credito"),
    );

    // The account is there with no entry, and leads to both forms (item 43).
    let before = get(&format!("{record}?secao=conta"));
    assert!(
        before.contains("No entry yet.")
            && before.contains(&format!("href=\"{charge}\""))
            && before.contains(&format!("href=\"{credit}\"")),
        "{before}"
    );
    let page = get(&charge);
    assert_status(&page, 200);
    assert!(
        page.contains("New manual charge")
            && page.contains("Silva")
            && page.contains("data-warn-unsaved>")
            && page.contains(
                "name=\"amount\" inputmode=\"decimal\" maxlength=\"12\" required autofocus"
            )
            && page.contains("The patron reads it in their own account."),
        "{page}"
    );
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let fixed = format!("csrf={token}&desk={desk}");

    // Each refusal keeps what was typed, and nothing is posted.
    let send = value_of(&page, "send");
    for (typed, message) in [
        ("amount=0&reason=Capa", "The amount must be more than zero."),
        (
            "amount=1,234&reason=Capa",
            "Type the amount with up to two decimals",
        ),
        ("amount=5&reason=+", "Type the reason"),
        (
            "amount=5&reason=Capa&barcode=9999",
            "No item has this barcode.",
        ),
    ] {
        let refused = post(&charge, &format!("{fixed}&send={send}&{typed}"));
        assert_status(&refused, 422);
        assert!(
            refused.contains(message)
                && refused.contains("data-warn-unsaved=\"typed\"")
                && refused.contains("New manual charge"),
            "{typed}: {refused}"
        );
    }
    let kept = post(
        &charge,
        &format!("{fixed}&send={send}&amount=x&reason=Capa+molhada"),
    );
    assert!(
        kept.contains("value=\"x\"") && kept.contains(">Capa molhada</textarea>"),
        "{kept}"
    );
    for odd in ["send=nada&amount=5&reason=Capa", "amount=5&reason=Capa"] {
        let answer = post(&charge, &format!("{fixed}&{odd}"));
        assert!(
            ["HTTP/1.0 400", "HTTP/1.0 422"]
                .iter()
                .any(|status| answer.starts_with(status)),
            "{answer}"
        );
    }
    assert_status(
        &post(
            &charge,
            &format!("csrf=x&desk={desk}&send={send}&amount=5&reason=Capa"),
        ),
        403,
    );
    assert!(get(&record).contains("No entry yet."));

    // Posted: the record opens at the account, which shows the entry and its reason.
    let form = format!("{fixed}&send={send}&amount=5&reason=Capa+%3Cmolhada%3E&barcode=0001");
    let posted = post(&charge, &form);
    assert_status(&posted, 200);
    assert!(
        posted.contains("Charged 5.00. The patron owes 5.00.")
            && posted.contains("Manual charge · 0001")
            && posted.contains("Capa &#60;molhada&#62;"),
        "{posted}"
    );
    // The page reloaded posts nothing again (item 41).
    let again = post(&charge, &form);
    assert_status(&again, 200);
    assert!(
        again.contains("Already recorded: 5.00") && again.contains("Owes 5.00."),
        "{again}"
    );

    // A credit larger than the debt waits, and pays it when asked (item 40).
    let page = get(&credit);
    assert!(page.contains("It pays nothing by itself"), "{page}");
    let credited = post(
        &credit,
        &format!(
            "{fixed}&send={}&amount=8&reason=Doa%C3%A7%C3%A3o",
            value_of(&page, "send")
        ),
    );
    assert!(
        credited
            .contains("Credited 8.00. The patron owes 5.00; the credit waits until it is used.")
            && credited.contains("account-receipt-offer")
            && credited.contains("value=\"credits\""),
        "{credited}"
    );
    let use_them = format!("{fixed}&op=credits");
    let used = post(&format!("{record}/conta"), &use_them);
    assert_status(&used, 200);
    assert!(
        used.contains("Credits paid 5.00. The patron owes 0.00.")
            && !used.contains("value=\"credits\""),
        "{used}"
    );
    let twice = post(&format!("{record}/conta"), &use_them);
    assert_status(&twice, 422);
    assert!(twice.contains("There is no credit left"), "{twice}");

    // The History of the patron tells the three (rule b).
    let history = get(&format!("{record}/historico"));
    for line in [
        "Manual charge posted (5.00). Reason: ",
        "Manual credit posted (8.00). Reason: ",
        "Credits used to pay debts",
    ] {
        assert!(history.contains(line), "{line}: {history}");
    }
}

#[test]
fn who_only_receives_does_not_post_not_even_with_a_form_made_by_hand() {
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
    let who = sign_in(address, "caixa");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &format!("{record}?secao=conta"), &who, "");
    assert!(
        page.contains("No entry yet.") && !page.contains("/conta/debito"),
        "{page}"
    );
    let token = csrf(&page).to_owned();
    for kind in ["debito", "credito"] {
        let path = format!("{record}/conta/{kind}");
        let browser = format!("{who}Accept: text/html\r\n");
        let refused = request(address, "GET", &path, &browser, "");
        assert_status(&refused, 403);
        assert!(refused.contains("Manual charges and credits"), "{refused}");
        let body = format!(
            "csrf={token}&desk={}&send={}&amount=5&reason=Capa",
            selected_desk(&page),
            "a".repeat(64)
        );
        let forged = request(address, "POST", &path, &format!("{who}{FORM}"), &body);
        assert_status(&forged, 403);
    }
    assert!(
        request(address, "GET", &record, &who, "").contains("No entry yet."),
        "nothing was posted"
    );
}

#[test]
fn the_patron_reads_the_reason_in_their_own_account() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let cir = sign_in(address, "cir");
    let path = format!("/equipe/leitores/{ana}/conta/debito");
    let page = request(address, "GET", &path, &cir, "");
    let body = format!(
        "csrf={}&desk={}&send={}&amount=5&reason=Chave+perdida",
        csrf(&page),
        selected_desk(&page),
        value_of(&page, "send")
    );
    assert_status(
        &request(address, "POST", &path, &format!("{cir}{FORM}"), &body),
        200,
    );
    let account = request(address, "GET", "/conta", &patron_sign_in(address), "");
    assert!(
        account.contains("Manual charge") && account.contains("Chave perdida"),
        "{account}"
    );
}
