// SPDX-License-Identifier: GPL-3.0-or-later
//! What a partner answers by its system, from the message to the page of the request
//! (docs/specs/circulation/interlibrary-loan.md, section 16).

use super::*;

const DOOR: &str = "/iso18626";
const QUEUE: &str = "/equipe/circulacao/emprestimo-entre-bibliotecas";

/// A message about the request `number`, with `status` and what else it says of it.
fn message(number: &str, status: &str, rest: &str) -> String {
    format!(
        "<ISO18626Message xmlns=\"http://illtransactions.org/2013/iso18626\">\
         <supplyingAgencyMessage><header><timestamp>2026-12-20 10:00:00</timestamp>\
         <requestingAgencyRequestId>{number}</requestingAgencyRequestId></header>{rest}\
         <statusInfo><status>{status}</status>\
         <dueDate>2999-01-20 23:59:00</dueDate></statusInfo>\
         <deliveryInfo><itemId>FICTIONAL-9</itemId></deliveryInfo>\
         </supplyingAgencyMessage></ISO18626Message>"
    )
}

impl Site {
    /// Asks partner 1 for request 2, and gives the number it goes by.
    pub(super) fn asked(&self) -> String {
        self.ask_of_a_patron();
        with_system(self);
        self.line.answers([answered(201, &confirmation("OK", ""))]);
        let answer = self.partners.ask_system(PARTNER, RequestId(2), &ask());
        let SystemAnswer::Confirmed { number } = answer else {
            panic!("not confirmed: {answer:?}")
        };
        let actor = self.store.by_login("fictional-admin").unwrap().unwrap().id;
        let read = self.store.request(actor, RequestId(2)).unwrap().unwrap();
        let act = RequestCommand::Act {
            request: RequestId(2),
            row_version: read.row_version,
            act: Act::Ask {
                partner: PARTNER,
                reference: String::new(),
                by_mail: false,
                system_number: number.clone(),
            },
            on: jiff::civil::date(2026, 12, 2),
            tell: None,
        };
        self.store.write_request(actor, act).unwrap();
        number
    }

    /// Nobody is signed in where a system answers.
    async fn hears(&self, message: &str) -> Answer {
        self.send("POST", DOOR, "", message).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_moves_the_request_and_waits_to_be_seen() {
    let site = site().await;
    assert_eq!(site.hears("").await.status, StatusCode::NOT_FOUND);
    let page = site.get(QUEUE).await.body;
    assert!(!page.contains("novidades"), "a filter of nothing");
    let number = tokio::task::block_in_place(|| site.asked());
    assert_eq!(site.get(DOOR).await.status, StatusCode::METHOD_NOT_ALLOWED);
    let page = site.get(SYSTEM_PAGE).await.body;
    says(&page, &["https://library.example.org/iso18626"]);

    let note = "<messageInfo><note>Mind &lt;the&gt; cover</note></messageInfo>";
    let lent = message(&number, "Loaned", note);
    let answer = site.hears(&lent).await;
    assert_eq!(answer.status, StatusCode::OK);
    says(&answer.body, &["<messageStatus>OK<", &number]);
    // Sent again, it is confirmed and not repeated.
    says(&site.hears(&lent).await.body, &["<messageStatus>OK<"]);

    let page = site.get(REQUEST).await.body;
    says(
        &page,
        &[
            "It lent the book",
            "Mind &#60;the&#62; cover",
            "Label of the book there: FICTIONAL-9",
            // The form of the arrival proposes what the partner said.
            "name=\"codigo\" value=\"FICTIONAL-9\"",
            "name=\"devolver\" value=\"2999-01-20\"",
        ],
    );
    assert_eq!(page.matches("It lent the book").count(), 1);
    let history = site.get(&format!("{REQUEST}/historico")).await.body;
    says(
        &history,
        &[
            "Fictional partner said by its system: It lent the book",
            "System of the partner",
        ],
    );

    let only = format!("{QUEUE}?novidades=1");
    says(
        &site.get(&only).await.body,
        &[
            "News of the partner, not seen yet",
            "novidades\" value=\"1\" checked",
        ],
    );
    let last = page.split_once("name=\"ate\" value=\"").unwrap().1;
    let last = last.split_once('"').unwrap().0;
    let seen = site.form(REQUEST, &format!("acao=visto&ate={last}")).await;
    let page = site.after(&seen).await;
    says(&page, &["Marked as seen", "It lent the book"]);
    assert!(!page.contains("name=\"ate\""));
    let page = site.get(&only).await.body;
    assert!(!page.contains("Fictional book"), "{page}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_cannot_says_why_and_another_is_asked() {
    let site = site().await;
    let number = tokio::task::block_in_place(|| site.asked());
    let why = "<messageInfo><reasonUnfilled>NotHeld</reasonUnfilled></messageInfo>";
    let answer = site.hears(&message(&number, "Unfilled", why)).await;
    says(&answer.body, &["<messageStatus>OK<"]);
    says(
        &site.get(REQUEST).await.body,
        &[
            "It cannot: it does not have the book",
            "Cannot, said on",
            "Approved, still to be asked of a partner",
        ],
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_wrong_is_refused_and_who_guesses_waits() {
    let site = site().await;
    let number = tokio::task::block_in_place(|| site.asked());
    let refused = "<messageStatus>ERROR<";
    says(&site.hears("<html>").await.body, &[refused, "BadlyFormed"]);
    let large = "x".repeat(65 * 1024);
    let answer = site.hears(&large).await;
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE);
    for guess in 0..30 {
        let guess = message(&format!("2-{guess:012x}"), "Loaned", "");
        let answer = site.hears(&guess).await;
        says(&answer.body, &[refused, "UnrecognisedDataValue"]);
    }
    let answer = site.hears(&message(&number, "Loaned", "")).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(!site.get(REQUEST).await.body.contains("It lent the book"));
}
