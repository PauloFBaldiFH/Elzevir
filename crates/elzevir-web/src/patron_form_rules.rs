// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's patron form on the pages that ask it: the desk, the portal registration
//! and the portal details (docs/specs/circulation/patron-form.md).

use elzevir_domain::category_move::{CategoryMove, OnCategoryChange};
use elzevir_domain::guarantor::SharedFields;
use elzevir_domain::patron::LONGEST_CARD_NUMBER;
use elzevir_domain::patron_form::{FormField, PatronForm};
use elzevir_domain::policy::CirculationPolicy;
use elzevir_web_templates::{FieldRule, PatronFormRules};

use crate::AppState;

/// The patron form in force. A policy that cannot be read shows every field as optional:
/// the writer still refuses a record without a required one.
pub(crate) async fn in_force(state: &AppState) -> PatronForm {
    policy(state)
        .await
        .map(|policy| policy.patron_form())
        .unwrap_or_default()
}

/// The form in force, and whether a password the staff set has to be changed at the first
/// sign-in (docs/specs/opac/patron-account.md, item 90).
pub(crate) async fn with_password_rule(state: &AppState) -> (PatronForm, bool) {
    policy(state).await.map_or_else(
        || (PatronForm::default(), false),
        |policy| (policy.patron_form(), policy.change_staff_password().value),
    )
}

/// The circulation policy in force; none when it cannot be read.
pub(crate) async fn policy(state: &AppState) -> Option<CirculationPolicy> {
    let settings = state.circulation_settings.clone()?;
    tokio::task::spawn_blocking(move || settings.policy_in_force())
        .await
        .ok()
        .and_then(Result::ok)
}

/// The patron form in force and the guarantor's fields a dependent's form copies
/// (docs/specs/circulation/guarantors.md, item 17); Koha's default when the policy cannot
/// be read.
pub(crate) async fn of_dependents(state: &AppState) -> (PatronForm, SharedFields) {
    let koha = (PatronForm::default(), SharedFields::KOHA_DEFAULT);
    let Some(settings) = state.circulation_settings.clone() else {
        return koha;
    };
    tokio::task::spawn_blocking(move || settings.policy_in_force())
        .await
        .ok()
        .and_then(Result::ok)
        .map_or(koha, |policy| {
            (
                policy.patron_form(),
                policy.dependent_prefill_fields().value,
            )
        })
}

/// What a change of category gives the patron (docs/specs/circulation/patrons.md, item 58);
/// a policy that cannot be read changes nothing without asking.
pub(crate) async fn category_move(state: &AppState) -> CategoryMove {
    let ask = CategoryMove {
        expiry: OnCategoryChange::AskNo,
        notices: OnCategoryChange::AskNo,
    };
    let Some(settings) = state.circulation_settings.clone() else {
        return ask;
    };
    tokio::task::spawn_blocking(move || settings.policy_in_force())
        .await
        .ok()
        .and_then(Result::ok)
        .map_or(ask, |policy| policy.category_move())
}

/// What the forms say beside a card number: the length the library chose, or nothing when it
/// chose none (docs/specs/circulation/patrons.md, item 54).
pub(crate) async fn card_length(state: &AppState) -> Option<String> {
    let settings = state.circulation_settings.clone()?;
    let policy = tokio::task::spawn_blocking(move || settings.policy_in_force())
        .await
        .ok()?
        .ok()?;
    let t = &state.inner.i18n;
    let said = |key: &str, shortest: u32, longest: u32| {
        t.get_numbers(
            key,
            &[("shortest", shortest.into()), ("longest", longest.into())],
        )
    };
    match policy.card_length().range() {
        (0 | 1, LONGEST_CARD_NUMBER) => None,
        (shortest, longest) if shortest == longest => {
            Some(said("patron-card-length-exact", shortest, longest))
        }
        (0 | 1, longest) => Some(said("patron-card-length-most", 1, longest)),
        (shortest, LONGEST_CARD_NUMBER) => Some(said(
            "patron-card-length-least",
            shortest,
            LONGEST_CARD_NUMBER,
        )),
        (shortest, longest) => Some(said("patron-card-length-range", shortest, longest)),
    }
}

/// What the forms say beside the date of birth: the greatest age the library registers at
/// the desk, or on the `portal`; nothing without a limit
/// (docs/specs/circulation/patrons.md, item 64).
pub(crate) async fn age_limit(state: &AppState, portal: bool) -> Option<String> {
    let settings = state.circulation_settings.clone()?;
    let policy = tokio::task::spawn_blocking(move || settings.policy_in_force())
        .await
        .ok()?
        .ok()?;
    let limit = if portal {
        policy.portal_age_limit()
    } else {
        policy.age_limit()
    };
    let years = limit.years()?;
    Some(
        state
            .inner
            .i18n
            .get_numbers("patron-age-limit", &[("years", years.into())]),
    )
}

/// Whether a patron search also shows the first name of who goes by another
/// (docs/specs/circulation/patrons.md, item 71); not when the policy cannot be read.
pub(crate) async fn shows_first_name(state: &AppState) -> bool {
    let Some(settings) = state.circulation_settings.clone() else {
        return false;
    };
    tokio::task::spawn_blocking(move || settings.policy_in_force())
        .await
        .ok()
        .and_then(Result::ok)
        .is_some_and(|policy| policy.show_patron_first_name().value)
}

/// The form as the templates draw it.
pub(crate) const fn drawn(form: PatronForm) -> PatronFormRules {
    PatronFormRules {
        first_name: rule(form, FormField::FirstName),
        preferred_name: rule(form, FormField::PreferredName),
        cpf: rule(form, FormField::Cpf),
        external_id: rule(form, FormField::ExternalId),
        date_of_birth: rule(form, FormField::DateOfBirth),
        email: rule(form, FormField::Email),
        second_email: rule(form, FormField::SecondEmail),
        phone: rule(form, FormField::Phone),
        address: rule(form, FormField::Address),
        staff_note: rule(form, FormField::StaffNote),
    }
}

/// The portal registration as drawn: it always asks the first name it shows (Koha's
/// `PatronSelfRegistrationBorrowerMandatoryField`), and an e-mail that has to be `verified`
/// whatever the library's form says of it.
pub(crate) const fn registration(form: PatronForm, verified: bool) -> PatronFormRules {
    let mut rules = drawn(form);
    if rules.first_name.shown() {
        rules.first_name = FieldRule::Required;
    }
    if verified {
        rules.email = FieldRule::Required;
    }
    rules
}

const fn rule(form: PatronForm, field: FormField) -> FieldRule {
    if form.requires(field) {
        FieldRule::Required
    } else if form.folds(field) {
        FieldRule::Folded
    } else if form.shows(field) {
        FieldRule::Optional
    } else {
        FieldRule::Hidden
    }
}
