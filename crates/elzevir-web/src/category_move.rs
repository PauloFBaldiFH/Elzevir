// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving a patron to another category on the edit form: what the library takes from the
//! new category, and what it asks (docs/specs/circulation/patrons.md, items 58 to 62), and what
//! becomes of the fields its form leaves out (docs/specs/circulation/patron-form.md, item 29).

use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::patrons::{Patron, PatronDesk, PatronDeskError, PatronFields, erase, holds};
use elzevir_domain::category_move::{Decision, Taken};
use elzevir_domain::patron::{PatronCategoryId, PatronFieldId};
use elzevir_domain::patron_form::FormField;
use elzevir_web_templates::{CategoryMoveView, I18n};

use crate::AppState;
use crate::patrons::{failed, shown, today};

/// What the form answered: the category it was asked about, and the boxes ticked.
#[derive(Default, Clone, Copy)]
pub(crate) struct Answer {
    /// Zero when nothing was asked yet.
    pub(crate) category: i64,
    pub(crate) taken: Taken,
    /// Whether what is in the fields the new form leaves out is erased; none when the form
    /// did not ask.
    pub(crate) erase_left: Option<bool>,
}

/// What saving the form does.
pub(crate) enum Settled {
    /// Saves.
    Save {
        /// Whether the patron takes the notices of the category too.
        notices: bool,
        /// The additional fields whose value goes (patron-form.md, item 29).
        erase: Vec<PatronFieldId>,
    },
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
    let as_it_is = Settled::Save {
        notices: false,
        erase: Vec::new(),
    };
    if fields.category == stored.fields.category {
        return Ok(as_it_is);
    }
    let left = left_out(state, desk, stored.fields.category, fields).await?;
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
        return Ok(as_it_is);
    };
    // Koha counts the period from the day of the change, not from the enrolment.
    let ends = category.enrolment.expiry(today(state));
    let own_expiry = fields.expires != stored.fields.expires || ends.is_none();
    let answered = (answer.category == fields.category.0).then_some(answer);
    let erase_left = answered.and_then(|answer| answer.erase_left);
    let t = &state.inner.i18n;
    let asked = left.names(t).map(|names| (names, erase_left == Some(true)));
    Ok(
        match choices.decide(own_expiry, answered.map(|answer| answer.taken)) {
            Decision::Save(_) if asked.is_some() && erase_left.is_none() => {
                Settled::Ask(CategoryMoveView {
                    category: category.id.0,
                    name: category.name,
                    expiry: None,
                    notices: None,
                    left: asked,
                })
            }
            Decision::Save(taken) => {
                let gone = if erase_left == Some(true) {
                    left.erase_from(fields)
                } else {
                    Vec::new()
                };
                if taken.expiry {
                    fields.expires = ends;
                }
                Settled::Save {
                    notices: taken.notices,
                    erase: gone,
                }
            }
            Decision::Ask(questions) => Settled::Ask(CategoryMoveView {
                category: category.id.0,
                name: category.name,
                expiry: questions.expiry.zip(ends).map(|(proposed, day)| {
                    let text = t.get_with("patron-move-expiry", "date", &shown(t, day));
                    (proposed, text)
                }),
                notices: questions.notices,
                left: asked,
            }),
        },
    )
}

/// The fields that hold something, that the form of the category before has and that of the
/// new one does not (patron-form.md, item 29).
struct LeftOut {
    own: Vec<FormField>,
    extra: Vec<(PatronFieldId, String)>,
}

impl LeftOut {
    /// Their names; none when there is none.
    fn names(&self, t: &I18n) -> Option<String> {
        let own = self
            .own
            .iter()
            .map(|field| t.get(crate::patron_template::own_label(*field)));
        let extra = self.extra.iter().map(|(_, name)| name.clone());
        let names: Vec<_> = own.chain(extra).collect();
        (!names.is_empty()).then(|| names.join(", "))
    }

    /// Empties them, and gives the additional ones.
    fn erase_from(self, fields: &mut PatronFields) -> Vec<PatronFieldId> {
        for field in self.own {
            erase(fields, field);
        }
        let gone: Vec<_> = self.extra.into_iter().map(|(id, _)| id).collect();
        fields.extra.retain(|extra| !gone.contains(&extra.field));
        gone
    }
}

async fn left_out(
    state: &AppState,
    desk: &Arc<dyn PatronDesk>,
    before: PatronCategoryId,
    fields: &PatronFields,
) -> Result<LeftOut, Response> {
    let (reader, now) = (Arc::clone(desk), fields.category);
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, PatronDeskError>((
            reader.form_template(Some(before))?,
            reader.form_template(Some(now))?,
            reader.fields()?,
        ))
    });
    let (from, to, registry) = match read.await {
        Ok(Ok(read)) => read,
        Ok(Err(error)) => return Err(failed(&error)),
        Err(_) => return Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    let standard = crate::patron_form_rules::in_force(state).await;
    // The Standard form has every additional field, whatever the category.
    let limited = from.own || to.own;
    let extra = registry
        .into_iter()
        .filter(|line| limited && line.spec.applies_to(before) && !line.spec.applies_to(now))
        .filter(|line| fields.extra.iter().any(|extra| extra.field == line.id))
        .map(|line| (line.id, line.spec.name))
        .collect();
    let (from, to) = (from.template.asked(standard), to.template.asked(standard));
    let own = FormField::ALL
        .into_iter()
        .filter(|field| from.shows(*field) && !to.shows(*field) && holds(fields, *field))
        .collect();
    Ok(LeftOut { own, extra })
}
