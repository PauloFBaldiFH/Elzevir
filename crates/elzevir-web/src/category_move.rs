// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving a patron to another category on the edit form: what the library takes from the
//! new category, and what it asks (docs/specs/circulation/patrons.md, items 58 to 62).

use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::patrons::{Patron, PatronDesk, PatronFields};
use elzevir_domain::category_move::{Decision, Taken};
use elzevir_web_templates::CategoryMoveView;

use crate::AppState;
use crate::patrons::{failed, shown, today};

/// What the form answered: the category it was asked about, and the boxes ticked.
#[derive(Default, Clone, Copy)]
pub(crate) struct Answer {
    /// Zero when nothing was asked yet.
    pub(crate) category: i64,
    pub(crate) taken: Taken,
}

/// What saving the form does.
pub(crate) enum Settled {
    /// Saves; `true` when the patron takes the notices of the category too.
    Save { notices: bool },
    /// Shows the form again with these questions.
    Ask(CategoryMoveView),
}

/// Settles the change of category of `fields` against the `stored` record, and writes in
/// `fields` the end of the enrolment when the new category gives it.
pub(crate) async fn settle(
    state: &AppState,
    desk: &Arc<dyn PatronDesk>,
    stored: &Patron,
    fields: &mut PatronFields,
    answer: Answer,
) -> Result<Settled, Response> {
    if fields.category == stored.fields.category {
        return Ok(Settled::Save { notices: false });
    }
    let choices = crate::patron_form_rules::category_move(state).await;
    let reader = Arc::clone(desk);
    let categories = match tokio::task::spawn_blocking(move || reader.categories()).await {
        Ok(Ok(categories)) => categories,
        Ok(Err(error)) => return Err(failed(&error)),
        Err(_) => return Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    let Some(category) = categories
        .into_iter()
        .find(|category| category.id == fields.category)
    else {
        // The command refuses a category that does not exist.
        return Ok(Settled::Save { notices: false });
    };
    // Koha counts the period from the day of the change, not from the enrolment.
    let ends = category.enrolment.expiry(today(state));
    let own_expiry = fields.expires != stored.fields.expires || ends.is_none();
    let answered = (answer.category == fields.category.0).then_some(answer.taken);
    Ok(match choices.decide(own_expiry, answered) {
        Decision::Save(taken) => {
            if taken.expiry {
                fields.expires = ends;
            }
            Settled::Save {
                notices: taken.notices,
            }
        }
        Decision::Ask(questions) => {
            let t = &state.inner.i18n;
            Settled::Ask(CategoryMoveView {
                category: category.id.0,
                name: category.name,
                expiry: questions.expiry.zip(ends).map(|(proposed, day)| {
                    let text = t.get_with("patron-move-expiry", "date", &shown(t, day));
                    (proposed, text)
                }),
                notices: questions.notices,
            })
        }
    })
}
