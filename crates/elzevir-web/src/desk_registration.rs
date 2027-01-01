// SPDX-License-Identifier: GPL-3.0-or-later
//! Registering a patron at the desk: the first category created in place, the warning of a
//! possible duplicate, and the record after saving (docs/specs/circulation/patrons.md,
//! items 18a to 18d; task W1-22).

use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronDeskError, PatronFields, PatronOutput,
    PossibleDuplicates, TypedPerson,
};
use elzevir_app::staff::Permission;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_web_templates::{
    CategoryMoveView, DuplicateRow, DuplicatesView, FirstCategoryView, I18n,
};

use crate::AppState;
use crate::patrons::{failed, full_name, shown};
use crate::session::ActiveSession;

/// What the new patron's form shows besides the patron's fields.
#[derive(Default)]
pub(crate) struct DeskExtras {
    /// Message key of what the last action did.
    pub(crate) notice: Option<&'static str>,
    /// The first category as typed (item 18b).
    pub(crate) first_category: FirstCategoryView,
    /// The possible duplicates (item 18c).
    pub(crate) duplicates: Option<DuplicatesView>,
    /// The guarantor the new patron comes with (guarantors.md, item 16).
    pub(crate) dependent: Option<crate::dependents::Link>,
    /// What a change of category asks (patrons.md, item 59).
    pub(crate) category_move: Option<CategoryMoveView>,
    /// Whether the form of another category was just asked for (patron-form.md, item 27).
    pub(crate) category_chosen: bool,
}

/// What the form's buttons ask (items 18b and 18c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Save, after looking for a possible duplicate.
    Save,
    /// Save without looking again: the staff said it is another person.
    SaveAnyway,
    /// Create the first category and show the form again.
    CreateCategory,
    /// Show the form of the category chosen (patron-form.md, item 27).
    ChooseCategory,
}

impl Asked {
    /// The button pressed; `save` without one, as Enter in a field sends no button
    /// when the form has none before it.
    pub(crate) fn of(op: &str) -> Self {
        match op {
            "save-anyway" => Self::SaveAnyway,
            "category" => Self::CreateCategory,
            "choose-category" => Self::ChooseCategory,
            _ => Self::Save,
        }
    }
}

/// The category the form asks to create; `None` for months that are not a number, which
/// the store's range check could not name.
pub(crate) fn category_change(name: &str, months: &str) -> Option<CategoryChange> {
    let months = months.trim().parse().ok()?;
    Some(CategoryChange::Create {
        name: name.trim().to_owned(),
        enrolment: Enrolment::Months(months),
    })
}

/// Creates the first category; its id, or the refusal's message key.
pub(crate) async fn create_category(
    desk: &Arc<dyn PatronDesk>,
    actor: elzevir_app::staff::StaffId,
    change: Option<CategoryChange>,
) -> Result<Result<i64, &'static str>, Response> {
    let Some(change) = change else {
        return Ok(Err(
            elzevir_app::patrons::PatronRefusal::BadCategory.message_key()
        ));
    };
    let writer = Arc::clone(desk);
    let outcome = tokio::task::spawn_blocking(move || {
        writer.apply(actor, PatronCommand::ChangeCategory(change))
    })
    .await;
    match outcome {
        Ok(Ok(PatronOutput::CategoryChanged(Some(id)))) => Ok(Ok(id.0)),
        Ok(Ok(_)) => Err(StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Ok(Err(PatronDeskError::Refused(refusal))) => Ok(Err(refusal.message_key())),
        Ok(Err(error)) => Err(failed(&error)),
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The patrons on file who may be the person of `fields`, as the form lists them; `None`
/// when there is none.
pub(crate) async fn duplicates(
    state: &AppState,
    session: &ActiveSession,
    desk: &Arc<dyn PatronDesk>,
    fields: &PatronFields,
) -> Result<Option<DuplicatesView>, Response> {
    let typed = TypedPerson {
        surname: fields.surname.clone(),
        first_name: fields.first_name.clone(),
        date_of_birth: fields.date_of_birth,
    };
    let reader = Arc::clone(desk);
    let actor = session.identity.id;
    let found =
        tokio::task::spawn_blocking(move || reader.possible_duplicates(actor, &typed)).await;
    let found = match found {
        Ok(Ok(found)) => found,
        Ok(Err(error)) => return Err(failed(&error)),
        Err(_) => return Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    let opens_record = opens_record(state, session);
    Ok((found.total > 0).then(|| view(&state.inner.i18n, found, opens_record)))
}

fn view(t: &I18n, found: PossibleDuplicates, opens_record: bool) -> DuplicatesView {
    let total = u64::try_from(found.total).unwrap_or(u64::MAX);
    let listed = u64::try_from(found.patrons.len()).unwrap_or(u64::MAX);
    let mut summary = t.get_numbers("patron-duplicates-summary", &[("total", total)]);
    if listed < total {
        summary.push(' ');
        summary.push_str(&t.get_numbers("patron-duplicates-shown", &[("shown", listed)]));
    }
    DuplicatesView {
        summary,
        rows: found
            .patrons
            .into_iter()
            .map(|patron| DuplicateRow {
                name: full_name(&patron.surname, patron.first_name.as_deref()),
                cardnumber: patron.cardnumber,
                born: patron
                    .date_of_birth
                    .map(|day| shown(t, day))
                    .unwrap_or_default(),
                url: patron_url(patron.id, opens_record),
            })
            .collect(),
    }
}

/// Whether the operator opens a patron's record: it needs circulation (item 12).
pub(crate) fn opens_record(state: &AppState, session: &ActiveSession) -> bool {
    state.loans.is_some() && session.identity.can(Permission::OperateDesk)
}

/// The record when the operator opens it, else the edit form.
pub(crate) fn patron_url(id: PatronId, opens_record: bool) -> String {
    if opens_record {
        format!("/equipe/leitores/{}", id.0)
    } else {
        format!("/equipe/leitores/{}/editar", id.0)
    }
}

/// Where a new patron goes once saved (item 18a): the record, with the focus in checkout,
/// or the edit form for an account that does not open records.
pub(crate) fn after_saving(state: &AppState, session: &ActiveSession, id: PatronId) -> Response {
    let to = if opens_record(state, session) {
        format!("/equipe/leitores/{}?novo=1", id.0)
    } else {
        format!("/equipe/leitores/{}/editar?saved=1", id.0)
    };
    Redirect::to(&to).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_pressed_says_what_to_do() {
        assert_eq!(Asked::of(""), Asked::Save);
        assert_eq!(Asked::of("save"), Asked::Save);
        assert_eq!(Asked::of("save-anyway"), Asked::SaveAnyway);
        assert_eq!(Asked::of("category"), Asked::CreateCategory);
    }

    #[test]
    fn months_that_are_not_a_number_ask_for_no_category() {
        assert_eq!(category_change("Estudante", "x"), None);
        assert_eq!(
            category_change(" Estudante ", " 12 "),
            Some(CategoryChange::Create {
                name: "Estudante".to_owned(),
                enrolment: Enrolment::Months(12),
            })
        );
    }

    #[test]
    fn a_duplicate_opens_where_the_operator_may_go() {
        assert_eq!(patron_url(PatronId(4), true), "/equipe/leitores/4");
        assert_eq!(patron_url(PatronId(4), false), "/equipe/leitores/4/editar");
    }
}
