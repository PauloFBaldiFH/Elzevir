// SPDX-License-Identifier: GPL-3.0-or-later
//! Why the library refuses what another system asked to write, in codes that do not change
//! with the language nor with the words of a screen (docs/specs/operations/staff-api.md, item
//! 13).

use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Json, Response};
use elzevir_app::patron_fields::ExtraProblem;
use elzevir_app::patrons::{PatronField, PatronRefusal};
use serde::Serialize;

use super::fields::Lists;

#[derive(Serialize)]
struct Body<'a> {
    error: &'static str,
    reason: &'static str,
    /// The field of the body it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<&'a str>,
    /// The key of the choice that decided.
    #[serde(skip_serializing_if = "Option::is_none")]
    rule: Option<&'static str>,
}

fn answer(reason: &'static str, field: Option<&str>) -> Response {
    let body = Body {
        error: "refused",
        reason,
        field,
        rule: decided_by(reason),
    };
    (StatusCode::CONFLICT, Json(body)).into_response()
}

/// The choice of the library that decided a refusal of a patron. The length of a card has two
/// choices, so `length` names none.
fn decided_by(reason: &str) -> Option<&'static str> {
    match reason {
        "required" => Some("circulation.enrolment.patron_required_fields"),
        "age_limit" => Some("circulation.enrolment.patron_age_restriction"),
        _ => None,
    }
}

/// `409` for `reason` alone.
pub(super) fn refused_as(reason: &'static str) -> Response {
    answer(reason, None)
}

/// `409` for an additional field the library does not have.
pub(super) fn unknown_field(name: &str) -> Response {
    answer("unknown_field", Some(name))
}

/// `409` for `refusal`; one of an additional field says its name.
pub(super) fn refused(refusal: PatronRefusal, lists: &Lists) -> Response {
    if let PatronRefusal::BadExtra(id, problem) = refusal {
        let name = lists.field_name(id).unwrap_or_default();
        let reason = match problem {
            ExtraProblem::Missing => "required",
            ExtraProblem::Invalid => "invalid",
            ExtraProblem::Format => "format",
            ExtraProblem::Repeated => "one_value_only",
            ExtraProblem::Taken => "taken",
        };
        return of_additional(reason, name);
    }
    let (reason, field) = coded(refusal);
    answer(reason, field)
}

/// `409` for the additional field `name`. What it requires is its own definition, not a
/// choice.
pub(super) fn of_additional(reason: &'static str, name: &str) -> Response {
    let body = Body {
        error: "refused",
        reason,
        field: Some(name),
        rule: None,
    };
    (StatusCode::CONFLICT, Json(body)).into_response()
}

/// The reason and the field of `refusal`.
const fn coded(refusal: PatronRefusal) -> (&'static str, Option<&'static str>) {
    match refusal {
        PatronRefusal::BadField(field) => ("invalid", Some(name(field))),
        PatronRefusal::RequiredField(field) => ("required", Some(name(field))),
        PatronRefusal::CardnumberTaken => ("taken", Some("card")),
        PatronRefusal::CardnumberLength => ("length", Some("card")),
        PatronRefusal::CpfTaken => ("taken", Some("id_number")),
        PatronRefusal::ExternalIdTaken => ("taken", Some("external_id")),
        PatronRefusal::UnknownBranch => ("unknown", Some("branch")),
        PatronRefusal::OtherBranch(_) => ("out_of_reach", Some("branch")),
        PatronRefusal::UnknownCategory => ("unknown", Some("category")),
        PatronRefusal::AboveAgeLimit => ("age_limit", Some("date_of_birth")),
        PatronRefusal::OutsideCategoryAges(_) => ("category_ages", Some("date_of_birth")),
        PatronRefusal::Guarantors(_) => ("guarantors", None),
        _ => ("not_accepted", None),
    }
}

/// The name of `field` in the body.
const fn name(field: PatronField) -> &'static str {
    match field {
        PatronField::Cardnumber => "card",
        PatronField::Surname => "surname",
        PatronField::FirstName => "first_name",
        PatronField::PreferredName => "preferred_name",
        PatronField::Cpf => "id_number",
        PatronField::ExternalId => "external_id",
        PatronField::DateOfBirth => "date_of_birth",
        PatronField::Email => "contacts.email",
        PatronField::SecondEmail => "contacts.second_email",
        PatronField::Phone => "contacts.phone",
        PatronField::MobileNumber => "contacts.mobile_number",
        PatronField::Address => "contacts.address",
        PatronField::Expires => "expires",
        // The API does not read it nor write it (item 20), and a library may require it.
        PatronField::StaffNote => "staff_note",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHOICES: &str = include_str!("../../../../data/elzevir/policy-choices.json");

    #[test]
    fn what_decided_is_a_choice_that_exists() {
        for refusal in [
            PatronRefusal::RequiredField(PatronField::Surname),
            PatronRefusal::AboveAgeLimit,
        ] {
            let key = decided_by(coded(refusal).0).unwrap();
            assert!(CHOICES.contains(&format!("\"key\": \"{key}\"")), "{key}");
        }
        assert_eq!(decided_by(coded(PatronRefusal::CardnumberLength).0), None);
    }
}
