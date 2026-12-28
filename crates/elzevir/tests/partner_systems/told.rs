// SPDX-License-Identifier: GPL-3.0-or-later
//! What a partner is told by its system, from the page of the request to the message
//! (docs/specs/circulation/interlibrary-loan.md, section 17).

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};

use super::*;

const ARRIVES: &str = "acao=chegou&codigo=FICTIONAL-9&politica=1&devolver=2999-01-20";

/// A policy, which the book that arrives asks for.
fn lending(site: &Site) {
    let named = NamedCode {
        table: CodeTable::ItemType,
        code: "P1".to_owned(),
        name: "Books".to_owned(),
    };
    let command = WriteCommand::Catalog(CatalogCommand::NameCodes(vec![named]));
    site.store.submit(command).unwrap().wait().unwrap();
}

/// What Koha answers to something it is told, with `rest`.
fn heard(outcome: &str, rest: &str) -> String {
    confirmation(outcome, rest)
        .replace("requestConfirmation", "requestingAgencyMessageConfirmation")
}

/// The one message that went, which has no more than it should.
fn went(site: &Site, action: &str, number: &str) {
    let mut sent = site.line.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    let (address, _, message) = sent.remove(0);
    assert_eq!(address, ADDRESS);
    let action = format!("<action>{action}</action>");
    says(&message, &[&action, &format!(">{number}<"), CODE]);
    for hidden in ["000777", "Reader", "By the window", "Fictional book"] {
        assert!(!message.contains(hidden), "{hidden} in {message}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_told_goes_with_the_step_and_what_did_not_go_waits() {
    let site = site().await;
    let number = tokio::task::block_in_place(|| {
        lending(&site);
        site.asked()
    });
    site.line.sent();
    let ask = "acao=contar&vez=1&conta=told_where_is_it";
    let page = site.get(REQUEST).await.body;
    says(
        &page,
        &[
            "Ask Fictional partner where the request is",
            "name=\"contar\" value=\"1\" checked> Tell by the system: Fictional partner",
        ],
    );

    // Koha does not find a request to which it gave no number yet.
    let unknown = "<errorData><errorType>UnrecognizedDataValue</errorType>\
                   <errorValue>supplyingAgencyRequestId: </errorValue></errorData>";
    site.line.answers([answered(400, &heard("ERROR", unknown))]);
    let page = site.after(&site.form(REQUEST, ask).await).await;
    says(
        &page,
        &[
            "its system did not find the request",
            "supplyingAgencyRequestId",
        ],
    );
    assert!(!page.contains("We asked where"));
    went(&site, "StatusRequest", &number);
    site.line.answers([answered(201, &heard("OK", ""))]);
    let page = site.after(&site.form(REQUEST, ask).await).await;
    says(
        &page,
        &[
            "The system of Fictional partner confirmed",
            "to Fictional partner",
        ],
    );
    site.line.sent();

    // The book is here whatever the system of the partner does.
    let page = site
        .after(&site.form(REQUEST, &format!("{ARRIVES}&contar=1")).await)
        .await;
    says(
        &page,
        &[
            "was not told: its system was not found",
            "Tell Fictional partner that it arrived",
        ],
    );
    went(&site, "Received", &number);
    site.line.answers([answered(201, &heard("OK", ""))]);
    let page = site
        .after(
            &site
                .form(REQUEST, "acao=contar&vez=1&conta=told_arrived")
                .await,
        )
        .await;
    says(&page, &["We said that it arrived"]);
    assert!(!page.contains("Tell Fictional partner that it arrived"));
    site.line.sent();
    let page = site
        .after(
            &site
                .form(REQUEST, "acao=contar&vez=1&conta=told_arrived")
                .await,
        )
        .await;
    says(&page, &["Nothing was sent"]);
    assert!(site.line.sent().is_empty());

    // With the box empty nothing goes, and the button stays.
    let page = site.after(&site.form(REQUEST, "acao=devolver").await).await;
    says(&page, &["that the book is on its way back"]);
    assert!(site.line.sent().is_empty());
    let history = site.get(&format!("{REQUEST}/historico")).await.body;
    says(
        &history,
        &["To the partner library Fictional partner, by its system: We said that it arrived"],
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn one_given_up_is_told_unless_its_code_or_system_is_gone() {
    let site = site().await;
    let number = tokio::task::block_in_place(|| site.asked());
    site.line.sent();
    std::fs::remove_dir_all(site.dir.path().join("partner-codes")).unwrap();
    let page = site.get(REQUEST).await.body;
    says(&page, &["its security code has to be typed again"]);
    assert!(!page.contains("name=\"contar\"") && !page.contains("value=\"contar\""));

    tokio::task::block_in_place(|| with_system(&site));
    site.line.answers([answered(201, &heard("OK", ""))]);
    let cancel = "acao=cancelar&motivo=Bought&contar=1";
    let page = site.after(&site.form(REQUEST, cancel).await).await;
    says(
        &page,
        &["We said that it is no longer needed. The system of"],
    );
    assert!(!page.contains("value=\"contar\""));
    went(&site, "Cancel", &number);
}
