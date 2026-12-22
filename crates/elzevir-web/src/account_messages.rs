// SPDX-License-Identifier: GPL-3.0-or-later
//! Tells a patron by e-mail what happened to their account, and writes the lines of a
//! payment's receipt (docs/specs/circulation/account-messages.md).

use elzevir_app::account_messages::{AccountMessage, PaymentAbout};
use elzevir_app::accounts::LineKind;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::I18n;

use crate::AppState;
use crate::circulation::{money, now};
use crate::patron_account::label_key;

/// Queues `message` for `patron`, once the change it tells of is stored.
pub(crate) async fn tell(state: &AppState, patron: PatronId, message: AccountMessage) {
    let Some(messages) = state.account_messages.clone() else {
        return;
    };
    let at = now(state);
    // The change is stored and shown; an e-mail that could not be queued does not turn it
    // into a failure for whoever made it.
    drop(tokio::task::spawn_blocking(move || messages.queue(patron, message, &at)).await);
}

/// The debits of a receipt, one a line: what each is, how much was paid and what is left
/// (item 5).
pub(crate) fn payment_lines(t: &I18n, about: &PaymentAbout) -> String {
    about
        .lines
        .iter()
        .map(|line| {
            let kind = t.get(&label_key(LineKind::Debit(line.debit)));
            let what = match &line.title {
                Some(title) => format!("{kind} · {title}"),
                None => kind,
            };
            t.get_texts(
                "notice-payment-line",
                &[
                    ("what", &what),
                    ("paid", &money(t, line.paid)),
                    ("remaining", &money(t, line.remaining)),
                ],
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
