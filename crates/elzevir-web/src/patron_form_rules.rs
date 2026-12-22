// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's patron form on the pages that ask it: the desk, the portal registration
//! and the portal details (docs/specs/circulation/patron-form.md).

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

async fn policy(state: &AppState) -> Option<CirculationPolicy> {
    let settings = state.circulation_settings.clone()?;
    tokio::task::spawn_blocking(move || settings.policy_in_force())
        .await
        .ok()
        .and_then(Result::ok)
}

/// The form as the templates draw it.
pub(crate) const fn drawn(form: PatronForm) -> PatronFormRules {
    PatronFormRules {
        first_name: rule(form, FormField::FirstName),
        cpf: rule(form, FormField::Cpf),
        external_id: rule(form, FormField::ExternalId),
        date_of_birth: rule(form, FormField::DateOfBirth),
        email: rule(form, FormField::Email),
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
    } else if form.shows(field) {
        FieldRule::Optional
    } else {
        FieldRule::Hidden
    }
}
