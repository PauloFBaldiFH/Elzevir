// SPDX-License-Identifier: GPL-3.0-or-later
//! Enrolling and editing a patron (docs/specs/circulation/patrons.md, items 15 to 18).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::account_messages::AccountMessage;
use elzevir_app::patron_enrolment::LinksLeft;
use elzevir_app::patron_fields::{
    ExtraProblem, ExtraValue, FieldKind, PatronExtra, PatronFieldLine, SensitiveFields,
};
use elzevir_app::patrons::{
    NewDependent, Patron, PatronCommand, PatronDesk, PatronDeskError, PatronField, PatronFields,
    PatronOutput, PatronRefusal, PatronUpdate, ReadingHistory,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::guarantor::GuaranteeRule;
use elzevir_domain::mobile_number::{MobileNumber, NumberDefaults};
use elzevir_domain::patron::{Cpf, PatronCategoryId, PatronFieldId, PatronFieldOptionId, PatronId};
use elzevir_domain::patron_form::FormField;
use elzevir_domain::patron_template::PatronTemplate;
use elzevir_web_templates::{
    AnonymizeSection, Cover, DueNoticesSection, Erasing, ExtraInput, FirstCategoryView, I18n,
    PasswordSection, PatronFormValues, StaffPatronForm,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::account_messages::tell;
use crate::category_move::Settled;
use crate::desk_registration::{Asked, DeskExtras};
use crate::patron_template::CategoryPlace;
use crate::patrons::{failed, open, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

pub(crate) fn manages(session: &ActiveSession) -> bool {
    session.identity.can(Permission::EditPatrons)
}

/// The posted form, every field as text.
#[derive(Default)]
pub(crate) struct PatronForm {
    csrf: String,
    /// The names of the library's own fields that the form sent (`patron-form.md`, item 5).
    sent: Vec<FormField>,
    row_version: i64,
    cardnumber: String,
    surname: String,
    first_name: String,
    preferred_name: String,
    cpf: String,
    external_id: String,
    date_of_birth: String,
    email: String,
    second_email: String,
    phone: String,
    mobile_number: String,
    address: String,
    branch: i64,
    category: i64,
    expires: String,
    staff_note: String,
    history_kept: Option<String>,
    /// The additional fields, as typed: field id and value (an option id for a list), from
    /// the inputs named `extra.FIELD.N` (docs/specs/circulation/patron-attributes.md, item 8).
    extra: Vec<(i64, String)>,
    /// The fields of another category whose value was marked to be erased (item 11a).
    erase: Vec<i64>,
    /// The button pressed (patrons.md, items 18b and 18c).
    op: String,
    /// The first category's name and months, typed on a new patron's form (item 18b).
    category_name: String,
    category_months: String,
    /// The guarantor of a dependent's form, zero for none, and the relationship
    /// (guarantors.md, item 18).
    guarantor: i64,
    relationship: String,
    /// What was answered about a change of category (patrons.md, item 59).
    moved: crate::category_move::Answer,
    /// The category whose form was filled in, zero when the form does not say (patron-form.md,
    /// item 27).
    drawn_for: i64,
    /// What was typed in fields that this form does not show (item 28): name and value.
    carried: Vec<(String, String)>,
    /// The sensitive field the button asks to see
    /// (docs/specs/circulation/patron-attributes.md, item 28).
    show: Option<PatronFieldId>,
    /// The sensitive fields that the form shows.
    shown: Vec<PatronFieldId>,
}

impl PatronForm {
    /// Reads the posted pairs; an additional field may come more than once.
    pub(crate) fn from_pairs(pairs: Vec<(String, String)>) -> Self {
        let mut form = Self::default();
        for (name, value) in pairs {
            match name.strip_prefix(CARRIED) {
                Some(field) => form.carried.push((field.to_owned(), value)),
                None => form.take(&name, value),
            }
        }
        form
    }

    /// Takes back what was typed in the fields that the form did not show.
    fn bring_back(&mut self) {
        for (name, value) in std::mem::take(&mut self.carried) {
            self.take(&name, value);
        }
    }

    /// Reads one pair.
    fn take(&mut self, name: &str, value: String) {
        let form = self;
        let number = || value.trim().parse().unwrap_or_default();
        if let Some(field) = FormField::ALL
            .into_iter()
            .find(|field| field.name() == name)
        {
            form.sent.push(field);
        }
        match name {
            "drawn_for" => form.drawn_for = number(),
            "left_out" => form.moved.erase_left = Some(value == "erase"),
            "csrf" => form.csrf = value,
            "row_version" => form.row_version = number(),
            "cardnumber" => form.cardnumber = value,
            "surname" => form.surname = value,
            "first_name" => form.first_name = value,
            "preferred_name" => form.preferred_name = value,
            "cpf" => form.cpf = value,
            "external_id" => form.external_id = value,
            "date_of_birth" => form.date_of_birth = value,
            "email" => form.email = value,
            "second_email" => form.second_email = value,
            "phone" => form.phone = value,
            "mobile_number" => form.mobile_number = value,
            "address" => form.address = value,
            "branch" => form.branch = number(),
            "category" => form.category = number(),
            "expires" => form.expires = value,
            "staff_note" => form.staff_note = value,
            "history_kept" => form.history_kept = Some(value),
            "op" => form.op = value,
            "category_name" => form.category_name = value,
            "category_months" => form.category_months = value,
            "guarantor" => form.guarantor = number(),
            "relationship" => form.relationship = value,
            "moved_to" => form.moved.category = number(),
            "take_expiry" => form.moved.taken.expiry = true,
            "take_notices" => form.moved.taken.notices = true,
            "erase_extra" => form.erase.push(number()),
            "show_field" => form.show = Some(PatronFieldId(number())),
            "shown_field" => form.shown.push(PatronFieldId(number())),
            other => {
                if let Some(field) = other
                    .strip_prefix("extra.")
                    .and_then(|rest| rest.split('.').next())
                    .and_then(|field| field.parse().ok())
                {
                    form.extra.push((field, value));
                }
            }
        }
    }
}

fn text(value: &str) -> Option<String> {
    (!value.trim().is_empty()).then(|| value.to_owned())
}

fn date(value: &str, field: PatronField) -> Result<Option<Date>, PatronRefusal> {
    match value.trim() {
        "" => Ok(None),
        typed => typed
            .parse()
            .map(Some)
            .map_err(|_| PatronRefusal::BadField(field)),
    }
}

impl PatronForm {
    /// The fields the form asks for, enrolled on `enrolled`; `kinds` reads the additional
    /// fields by the kind of each, and `numbers` the mobile number when the form shows it
    /// (docs/specs/circulation/message-preferences.md, item 22).
    fn fields(
        &self,
        enrolled: Date,
        kinds: &[PatronFieldLine],
        numbers: Option<&NumberDefaults>,
    ) -> Result<PatronFields, PatronRefusal> {
        let cpf = match self.cpf.trim() {
            "" => None,
            typed => {
                Some(Cpf::parse(typed).map_err(|_| PatronRefusal::BadField(PatronField::Cpf))?)
            }
        };
        Ok(PatronFields {
            cardnumber: self.cardnumber.clone(),
            surname: self.surname.clone(),
            first_name: text(&self.first_name),
            preferred_name: text(&self.preferred_name),
            external_id: text(&self.external_id),
            cpf,
            date_of_birth: date(&self.date_of_birth, PatronField::DateOfBirth)?,
            email: text(&self.email),
            second_email: text(&self.second_email),
            phone: text(&self.phone),
            mobile_number: match (numbers, self.mobile_number.trim()) {
                (Some(numbers), typed) if !typed.is_empty() => Some(
                    MobileNumber::read(typed, numbers)
                        .map_err(|_| PatronRefusal::BadField(PatronField::MobileNumber))?
                        .0,
                ),
                _ => None,
            },
            address: text(&self.address),
            branch: BranchId(self.branch),
            category: PatronCategoryId(self.category),
            enrolled,
            expires: date(&self.expires, PatronField::Expires)?,
            staff_note: text(&self.staff_note),
            reading_history: if self.history_kept.is_some() {
                ReadingHistory::Kept
            } else {
                ReadingHistory::NotKept
            },
            extra: extra_values(&self.extra, kinds)?,
        })
    }

    /// Puts back what is `stored` in each field the form did not send, because the library
    /// leaves it out: saving a form never empties a field nobody saw
    /// (docs/specs/circulation/patron-form.md, item 5).
    fn keep_unsent(&self, fields: &mut PatronFields, stored: &PatronFields) {
        for field in FormField::ALL {
            if self.sent.contains(&field) {
                continue;
            }
            match field {
                FormField::FirstName => fields.first_name.clone_from(&stored.first_name),
                FormField::PreferredName => {
                    fields.preferred_name.clone_from(&stored.preferred_name);
                }
                FormField::Cpf => fields.cpf.clone_from(&stored.cpf),
                FormField::ExternalId => fields.external_id.clone_from(&stored.external_id),
                FormField::DateOfBirth => fields.date_of_birth = stored.date_of_birth,
                FormField::Email => fields.email.clone_from(&stored.email),
                FormField::SecondEmail => fields.second_email.clone_from(&stored.second_email),
                FormField::Phone => fields.phone.clone_from(&stored.phone),
                FormField::Address => fields.address.clone_from(&stored.address),
                FormField::StaffNote => fields.staff_note.clone_from(&stored.staff_note),
            }
        }
    }

    /// Makes the additional fields of `fields` what the record will hold: a value of a field
    /// of another category stays as `stored` when the form left it empty, nobody who did not
    /// hold one gets it, and one marked to be erased goes
    /// (docs/specs/circulation/patron-attributes.md, items 11 and 11a).
    fn keep_of_other_category(
        &self,
        fields: &mut PatronFields,
        stored: &PatronFields,
        kinds: &[PatronFieldLine],
    ) {
        let applies = |field: PatronFieldId| {
            let limit = kinds.iter().find(|line| line.id == field);
            limit.is_none_or(|line| line.spec.applies_to(fields.category))
        };
        let erased = |field: PatronFieldId| self.erase.contains(&field.0);
        let held = |field: PatronFieldId| {
            stored.extra.iter().any(|extra| extra.field == field) || self.shown.contains(&field)
        };
        let mut extra = std::mem::take(&mut fields.extra);
        extra.retain(|value| !erased(value.field) && (applies(value.field) || held(value.field)));
        let kept: Vec<PatronExtra> = stored
            .extra
            .iter()
            .filter(|value| !applies(value.field) && !erased(value.field))
            .filter(|value| extra.iter().all(|typed| typed.field != value.field))
            .cloned()
            .collect();
        extra.extend(kept);
        fields.extra = extra;
    }

    /// The sensitive fields of `stored` with a value that the form does not show.
    fn covered(&self, stored: &Patron) -> Vec<PatronFieldId> {
        let covered = stored.covered.iter().copied();
        covered
            .filter(|field| !self.shown.contains(field))
            .collect()
    }

    /// Leaves out what only who may see sensitive data sends, and what came for a field that
    /// stays covered: its value is changed by who asked to see it (item 29).
    fn keep_covered(&mut self, stored: &Patron, may_show: bool) {
        self.shown
            .retain(|field| may_show && stored.covered.contains(field));
        let covered = self.covered(stored);
        let open = |field: i64| !covered.contains(&PatronFieldId(field));
        self.extra.retain(|(field, _)| open(*field));
        self.erase.retain(|field| open(*field));
    }

    /// What a save with the values of `fields` says of the sensitive ones; `held` are the
    /// values on record of the ones shown.
    fn sensitive(
        &self,
        stored: &Patron,
        fields: &PatronFields,
        held: &[PatronExtra],
    ) -> SensitiveFields {
        let of = |values: &[PatronExtra], field: PatronFieldId| {
            let values = values.iter().filter(|extra| extra.field == field);
            values.map(|extra| extra.value.clone()).collect::<Vec<_>>()
        };
        let shown = self.shown.iter().copied();
        let changed = shown.filter(|field| of(held, *field) != of(&fields.extra, *field));
        SensitiveFields {
            changed: changed.collect(),
            shown: self.shown.clone(),
            covered: self.covered(stored),
        }
    }

    /// The guarantor the form names, for a dependent.
    fn dependent(&self) -> Option<crate::dependents::Link> {
        (self.guarantor != 0).then(|| crate::dependents::Link {
            guarantor: PatronId(self.guarantor),
            relationship: self.relationship.clone(),
        })
    }

    /// What enrols the patron of `fields`: with the guarantor, for a dependent.
    fn command(&self, fields: PatronFields) -> PatronCommand {
        match self.dependent() {
            Some(link) => PatronCommand::AddDependent(Box::new(NewDependent {
                fields,
                guarantor: link.guarantor,
                relationship: link.relationship,
            })),
            None => PatronCommand::Add(Box::new(fields)),
        }
    }

    /// The form shown again as typed.
    fn values(&self) -> PatronFormValues {
        PatronFormValues {
            cardnumber: self.cardnumber.clone(),
            surname: self.surname.clone(),
            first_name: self.first_name.clone(),
            preferred_name: self.preferred_name.clone(),
            cpf: self.cpf.clone(),
            external_id: self.external_id.clone(),
            date_of_birth: self.date_of_birth.clone(),
            email: self.email.clone(),
            second_email: self.second_email.clone(),
            phone: self.phone.clone(),
            mobile_number: self.mobile_number.clone(),
            address: self.address.clone(),
            branch: self.branch,
            category: self.category,
            expires: self.expires.clone(),
            staff_note: self.staff_note.clone(),
            history_kept: self.history_kept.is_some(),
            extra: self.extra.clone(),
            erase: self.erase.clone(),
            refused_field: 0,
        }
    }
}

/// The typed additional values as the command takes them; a field that no longer exists
/// is left out, and a date that is not one is refused (spec, item 10).
fn extra_values(
    typed: &[(i64, String)],
    kinds: &[PatronFieldLine],
) -> Result<Vec<PatronExtra>, PatronRefusal> {
    let mut extra = Vec::new();
    for (field, text) in typed {
        let Some(line) = kinds.iter().find(|line| line.id.0 == *field) else {
            continue;
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let invalid = || PatronRefusal::BadExtra(line.id, ExtraProblem::Invalid);
        let value = match line.spec.kind {
            FieldKind::Text(_) => ExtraValue::Text(text.to_owned()),
            FieldKind::Date(_) => ExtraValue::Date(text.parse().map_err(|_| invalid())?),
            FieldKind::List(_) => {
                ExtraValue::Option(PatronFieldOptionId(text.parse().map_err(|_| invalid())?))
            }
        };
        extra.push(PatronExtra {
            field: line.id,
            value,
        });
    }
    Ok(extra)
}

/// The stored patron in the form; the CPF whole, only here (spec, item 8).
pub(crate) fn stored_values(patron: &Patron) -> PatronFormValues {
    let fields = &patron.fields;
    let day = |day: Option<Date>| day.map(|day| day.to_string()).unwrap_or_default();
    PatronFormValues {
        cardnumber: fields.cardnumber.clone(),
        surname: fields.surname.clone(),
        first_name: fields.first_name.clone().unwrap_or_default(),
        preferred_name: fields.preferred_name.clone().unwrap_or_default(),
        cpf: fields
            .cpf
            .as_ref()
            .map(|cpf| cpf.digits().to_owned())
            .unwrap_or_default(),
        external_id: fields.external_id.clone().unwrap_or_default(),
        date_of_birth: day(fields.date_of_birth),
        email: fields.email.clone().unwrap_or_default(),
        second_email: fields.second_email.clone().unwrap_or_default(),
        phone: fields.phone.clone().unwrap_or_default(),
        mobile_number: fields
            .mobile_number
            .as_ref()
            .map(|number| number.as_str().to_owned())
            .unwrap_or_default(),
        address: fields.address.clone().unwrap_or_default(),
        branch: fields.branch.0,
        category: fields.category.0,
        expires: day(fields.expires),
        staff_note: fields.staff_note.clone().unwrap_or_default(),
        history_kept: fields.reading_history == ReadingHistory::Kept,
        extra: fields.extra.iter().map(as_typed).collect(),
        erase: Vec::new(),
        refused_field: 0,
    }
}

/// The value of an additional field as the form has it.
fn as_typed(extra: &PatronExtra) -> (i64, String) {
    let value = match &extra.value {
        ExtraValue::Text(text) => text.clone(),
        ExtraValue::Date(day) => day.to_string(),
        ExtraValue::Option(option) => option.0.to_string(),
    };
    (extra.field.0, value)
}

/// What the name of a field begins with when its value only goes along (patron-form.md,
/// item 28).
const CARRIED: &str = "carried.";

/// The sensitive fields of the patron at the form (patron-attributes.md, item 28).
#[derive(Default)]
pub(crate) struct SensitiveOnForm {
    /// The ones with a value that the form does not show.
    covered: Vec<PatronFieldId>,
    /// The ones that somebody asked to see.
    shown: Vec<PatronFieldId>,
    /// The one asked just now.
    now: Option<PatronFieldId>,
}

impl From<Vec<PatronFieldId>> for SensitiveOnForm {
    fn from(covered: Vec<PatronFieldId>) -> Self {
        Self {
            covered,
            ..Self::default()
        }
    }
}

impl SensitiveOnForm {
    /// Whether the form covers `field`, for who may ask to see it or not.
    fn cover(&self, field: PatronFieldId, may_show: bool) -> Cover {
        if self.covered.contains(&field) {
            Cover::Covered { may_show }
        } else if self.shown.contains(&field) {
            Cover::Shown {
                now: self.now == Some(field),
            }
        } else {
            Cover::Open
        }
    }
}

/// What a form page shows besides the values.
pub(crate) struct FormPage {
    pub(crate) action: String,
    pub(crate) title: &'static str,
    pub(crate) row_version: i64,
    pub(crate) values: PatronFormValues,
    /// The fields typed in, which a form that leaves one out carries along.
    pub(crate) typed: Vec<FormField>,
    pub(crate) sensitive: SensitiveOnForm,
    pub(crate) saved: bool,
    pub(crate) refused: Option<&'static str>,
    pub(crate) status: StatusCode,
    pub(crate) password: Option<PasswordSection>,
    pub(crate) anonymize: Option<AnonymizeSection>,
    pub(crate) due_notices: Option<DueNoticesSection>,
}

pub(crate) async fn form_page(
    state: &AppState,
    session: &ActiveSession,
    desk: Arc<dyn PatronDesk>,
    page: FormPage,
) -> Response {
    form_page_with(state, session, desk, page, DeskExtras::default()).await
}

/// The categories the form offers, with their ages and their fees beside the name. Who is on
/// file pays only while the library charges a change of category, and a dependent needs one
/// that has guarantors.
async fn offered(
    state: &AppState,
    mut categories: Vec<elzevir_app::patrons::PatronCategory>,
    (on_file, dependent): (bool, bool),
) -> Vec<(i64, String)> {
    let t = &state.inner.i18n;
    if on_file {
        categories = crate::enrolment_fee::charged_on_change(state, categories).await;
    }
    categories
        .into_iter()
        .filter(|category| !dependent || category.guarantee != GuaranteeRule::Never)
        .map(|category| {
            let range = category.ages.range;
            let name = crate::category_ages::option_name(t, category.name, range);
            let name = crate::enrolment_fee::beside(t, name, category.fee);
            (category.id.0, name)
        })
        .collect()
}

/// The fields of the form where the library's template puts them (patron-form.md, items 15
/// to 20); `focus` opens the page in the first one.
async fn laid_out(
    state: &AppState,
    template: &PatronTemplate,
    form: elzevir_domain::patron_form::PatronForm,
    extras: Vec<ExtraInput>,
    (focus, category): (bool, CategoryPlace),
) -> crate::patron_template::Drawn {
    crate::patron_template::Layout {
        t: &state.inner.i18n,
        template,
        form,
        extras,
        card_length: crate::patron_form_rules::card_length(state).await,
        age_limit: crate::patron_form_rules::age_limit(state, false).await,
        mobile: state.phone.is_some(),
        focus,
        category,
    }
    .drawn()
}

/// What the form page reads before it is drawn.
struct FormLists {
    branches: Vec<elzevir_app::catalog::Named<BranchId>>,
    categories: Vec<elzevir_app::patrons::PatronCategory>,
    fields: Vec<PatronFieldLine>,
    kept: elzevir_app::patron_template::KeptPatronTemplate,
    /// Whether the form begins with the category.
    first: bool,
    /// What stops the deletion of a record made by mistake (lgpd.md, item 46).
    movement: Vec<&'static str>,
    guarantees: Option<LinksLeft>,
    /// The guarantor of a new dependent, `None` when there is none to see.
    known: Option<crate::dependents::Known>,
}

impl FormLists {
    fn read(
        desk: &dyn PatronDesk,
        catalog: &dyn elzevir_app::catalog::CatalogReader,
        actor: StaffId,
        (category, on_file): (PatronCategoryId, bool),
        (deletion, guarantor): (Option<PatronId>, Option<PatronId>),
    ) -> Result<Self, PatronDeskError> {
        let codes = catalog
            .codes()
            .map_err(|error| PatronDeskError::Unavailable(error.to_string()))?;
        let movement = deletion.map_or(Ok(Vec::new()), |id| desk.movement(id))?;
        let fields = desk.fields()?;
        Ok(Self {
            branches: codes.branches,
            categories: desk.categories()?,
            kept: crate::patron_template::in_force(desk, &fields, category),
            fields,
            // Once a category has its own form, a new patron's begins with the category.
            first: !on_file && !desk.categories_with_template()?.is_empty(),
            movement: movement
                .into_iter()
                .map(crate::patron_privacy::movement_key)
                .collect(),
            guarantees: deletion
                .map(|id| crate::patron_privacy::guarantees(desk, actor, id))
                .transpose()?,
            known: guarantor
                .map(|guarantor| crate::dependents::Known::read(desk, actor, guarantor))
                .transpose()?
                .flatten(),
        })
    }

    /// Says in `section` what stops the deletion and whose guarantor the patron is.
    fn fill(&mut self, t: &I18n, section: &mut AnonymizeSection) {
        section.guarantees = self
            .guarantees
            .take()
            .and_then(|links| crate::patron_privacy::guarantees_text(t, &links));
        if let Some(delete) = &mut section.delete {
            delete.movement = std::mem::take(&mut self.movement);
        }
    }
}

/// What the form page reads before it is drawn, or the answer when it cannot.
async fn form_lists(
    state: &AppState,
    session: &ActiveSession,
    desk: Arc<dyn PatronDesk>,
    of: (PatronCategoryId, bool),
    links: (Option<PatronId>, Option<PatronId>),
) -> Result<FormLists, Response> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        FormLists::read(desk.as_ref(), catalog.as_ref(), actor, of, links)
    });
    match read.await {
        Ok(Ok(lists)) => Ok(lists),
        Ok(Err(error)) => Err(failed(&error)),
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The form with what registration at the desk adds (patrons.md, items 18b and 18c).
pub(crate) async fn form_page_with(
    state: &AppState,
    session: &ActiveSession,
    desk: Arc<dyn PatronDesk>,
    mut page: FormPage,
    extras: DeskExtras,
) -> Response {
    let on_file = page.action.ends_with("/editar");
    let category = PatronCategoryId(page.values.category);
    let mut privacy = page.anonymize;
    let deletion = privacy
        .as_ref()
        .and_then(|section| section.delete.as_ref())
        .map(|delete| PatronId(delete.patron));
    let link = extras.dependent.as_ref().map(|link| link.guarantor);
    let of = (category, on_file);
    let mut lists = match form_lists(state, session, desk, of, (deletion, link)).await {
        Ok(lists) => lists,
        Err(response) => return response,
    };
    if let Some(section) = &mut privacy {
        lists.fill(&state.inner.i18n, section);
    }
    let FormLists {
        branches,
        categories,
        fields,
        kept,
        first,
        known,
        ..
    } = lists;
    let refused = match (page.refused, categories.is_empty()) {
        (None, true) => Some("patron-error-no-category"),
        (refused, _) => refused,
    };
    // A new patron's form creates the first category in place (item 18b).
    let first_category =
        (categories.is_empty() && page.action == NEW).then_some(extras.first_category);
    let applying = elzevir_app::patron_template::extras(&fields, Some(category));
    let may_show = session.identity.can(Permission::SensitivePatronData);
    let cover = |field| page.sensitive.cover(field, may_show);
    let values = (&page.values, on_file);
    let mut extra_fields = extra_inputs(&state.inner.i18n, fields, &categories, values, &cover);
    let mut template = kept.template;
    if kept.own || first {
        template = only_of_category(template, &mut extra_fields, &applying);
    }
    let dependent = match (extras.dependent, known) {
        (Some(link), Some(known)) => Some(known.view(state, session, link)),
        (Some(_), _) => return StatusCode::NOT_FOUND.into_response(),
        (None, _) => None,
    };
    let boxes = crate::due_notices::Boxes::of(state).await;
    let (form, first_only) = crate::patron_form_rules::with_password_rule(state).await;
    let password = crate::patron_password::with_ways(state, page.password, first_only).await;
    let form = template.asked(form);
    let carried = if first || on_file {
        let typed = |field| !on_file || page.typed.contains(&field);
        crate::patron_template::carried(form, &extra_fields, typed, &mut page.values)
    } else {
        Vec::new()
    };
    let place = match (first, extras.category_chosen) {
        (false, _) => CategoryPlace::InPlace,
        (true, false) => CategoryPlace::First,
        (true, true) => CategoryPlace::Chosen,
    };
    let focus = (extras.category_move.is_none(), place);
    let drawn = laid_out(state, &template, form, extra_fields, focus).await;
    let mut response = render(&StaffPatronForm {
        sections: drawn.sections,
        folded_fields: drawn.folded,
        folded_filled: crate::patron_template::folded_filled(form, &mut page.values),
        category_first: first,
        carried,
        t: &state.inner.i18n,
        csrf: &session.csrf,
        action: page.action,
        title: page.title,
        row_version: page.row_version,
        values: page.values,
        branches: branches
            .into_iter()
            .map(|branch| (branch.id.0, branch.name))
            .collect(),
        categories: offered(state, categories, (on_file, dependent.is_some())).await,
        saved: page.saved,
        refused,
        password,
        anonymize: privacy,
        notice: extras.notice,
        first_category,
        duplicates: extras.duplicates,
        dependent,
        category_move: extras.category_move,
        due_notices: page.due_notices.map(|section| boxes.on(section)),
    });
    *response.status_mut() = page.status;
    response
}

/// Leaves in `extras` only the fields of the category, `applying`, and the others that the
/// patron on file holds, and gives the template with those.
fn only_of_category(
    template: PatronTemplate,
    extras: &mut Vec<ExtraInput>,
    applying: &[PatronFieldId],
) -> PatronTemplate {
    extras.retain(|extra| {
        applying.contains(&PatronFieldId(extra.id))
            || extra.erasing != Erasing::NotOffered
            || extra.cover != Cover::Open
    });
    let ids: Vec<_> = extras.iter().map(|extra| PatronFieldId(extra.id)).collect();
    template.completed(&ids)
}

/// The additional fields as the form shows them, filled with `values`. A patron `on_file`
/// may hold one of another category, which the form says is kept (spec, item 11a).
fn extra_inputs(
    t: &I18n,
    fields: Vec<PatronFieldLine>,
    categories: &[elzevir_app::patrons::PatronCategory],
    (values, on_file): (&PatronFormValues, bool),
    cover: &impl Fn(PatronFieldId) -> Cover,
) -> Vec<ExtraInput> {
    fields
        .into_iter()
        .map(|line| {
            let id = line.id.0;
            let held: Vec<&str> = values
                .extra
                .iter()
                .filter(|(field, _)| *field == id)
                .map(|(_, value)| value.as_str())
                .collect();
            let format = crate::patron_fields::format_text(t, &line.spec.kind);
            let (kind, options) = match &line.spec.kind {
                FieldKind::Text(_) => ("text", Vec::new()),
                FieldKind::Date(_) => ("date", Vec::new()),
                FieldKind::List(options) => (
                    "list",
                    options
                        .iter()
                        .filter_map(|option| {
                            let option_id = option.id?.0;
                            let chosen = held.contains(&option_id.to_string().as_str());
                            Some((option_id, option.label.clone(), chosen))
                        })
                        .collect(),
                ),
            };
            let mut boxes: Vec<String> = held
                .iter()
                .filter(|value| !value.trim().is_empty())
                .map(|value| (*value).to_owned())
                .collect();
            let other_category = !line.spec.applies_to(PatronCategoryId(values.category));
            let erasing = if !on_file || !other_category || boxes.is_empty() {
                Erasing::NotOffered
            } else if values.erase.contains(&id) {
                Erasing::Marked
            } else {
                Erasing::Offered
            };
            if kind != "list" && (boxes.is_empty() || line.spec.repeatable) {
                boxes.push(String::new());
            }
            ExtraInput {
                id,
                name: line.spec.name,
                kind,
                format,
                required: line.spec.required,
                only_for: (!line.spec.categories.is_empty()).then(|| {
                    let names: Vec<_> = categories
                        .iter()
                        .filter(|known| line.spec.categories.contains(&known.id))
                        .map(|known| known.name.as_str())
                        .collect();
                    names.join(", ")
                }),
                options,
                several: line.spec.repeatable,
                boxes,
                erasing,
                cover: cover(line.id),
                purpose: line.spec.purpose,
                invalid: values.refused_field == id,
            }
        })
        .collect()
}

/// The field a refusal of the additional values names, `0` for none.
const fn refused_field(refusal: PatronRefusal) -> i64 {
    match refusal {
        PatronRefusal::BadExtra(field, _) => field.0,
        _ => 0,
    }
}

/// Every additional field, to read the typed values by their kind.
async fn field_kinds(desk: &Arc<dyn PatronDesk>) -> Result<Vec<PatronFieldLine>, Response> {
    let desk = Arc::clone(desk);
    match tokio::task::spawn_blocking(move || desk.fields()).await {
        Ok(Ok(kinds)) => Ok(kinds),
        Ok(Err(error)) => Err(failed(&error)),
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

const fn status_of(refusal: PatronRefusal) -> StatusCode {
    match refusal {
        PatronRefusal::CardnumberTaken
        | PatronRefusal::CpfTaken
        | PatronRefusal::ExternalIdTaken
        | PatronRefusal::Stale
        | PatronRefusal::BadExtra(_, ExtraProblem::Taken) => StatusCode::CONFLICT,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

const NEW: &str = "/equipe/leitores/novo";

/// Query string of the new patron's form.
#[derive(Deserialize)]
pub(crate) struct NewParams {
    /// The guarantor of a dependent (guarantors.md, item 16).
    fiador: Option<i64>,
}

/// `GET /equipe/leitores/novo`, with `?fiador=ID` for a dependent of a patron.
pub(crate) async fn new_patron(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<NewParams>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(guarantor) = params.fiador.map(PatronId) else {
        let mut page = new_page(&PatronForm::default(), None, StatusCode::OK, 0);
        page.values = crate::patron_template::started(&state, &desk, page.values, false).await;
        return form_page(&state, &session, desk, page).await;
    };
    let start = match crate::dependents::start(&state, &session, &desk, guarantor).await {
        Ok(start) => start,
        Err(response) => return response,
    };
    let page = FormPage {
        values: crate::patron_template::started(&state, &desk, start.values, true).await,
        refused: start.refused,
        title: "dependent-new",
        ..new_page(&PatronForm::default(), None, StatusCode::OK, 0)
    };
    let extras = DeskExtras {
        dependent: Some(start.link),
        ..DeskExtras::default()
    };
    form_page_with(&state, &session, desk, page, extras).await
}

/// `POST /equipe/leitores/novo`: enrolled today in the library's time zone, after looking
/// for a possible duplicate, or the first category created in place (patrons.md, items 18a
/// to 18d).
pub(crate) async fn add_patron(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let mut form = PatronForm::from_pairs(pairs);
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let asked = Asked::of(&form.op);
    let actor = session.identity.id;
    let mut extras = DeskExtras {
        first_category: FirstCategoryView {
            name: form.category_name.clone(),
            months: form.category_months.clone(),
        },
        dependent: form.dependent(),
        ..DeskExtras::default()
    };
    let other = form.drawn_for != 0 && form.drawn_for != form.category;
    if asked == Asked::ChooseCategory || (other && asked != Asked::CreateCategory) {
        // Saved over the form of another category: it shows before anything is kept.
        if asked != Asked::ChooseCategory {
            extras.notice = Some("patron-form-category-changed");
        }
        form.bring_back();
        extras.category_chosen = true;
        let before = PatronCategoryId(form.drawn_for);
        let mut page = new_page(&form, None, StatusCode::OK, 0);
        page.values =
            crate::patron_template::chosen_again(&state, &desk, page.values, before).await;
        return form_page_with(&state, &session, desk, page, extras).await;
    }
    if asked == Asked::CreateCategory {
        let change =
            crate::desk_registration::category_change(&form.category_name, &form.category_months);
        let refused = match crate::desk_registration::create_category(&desk, actor, change).await {
            Ok(Ok(category)) => {
                form.category = category;
                extras.notice = Some("patron-category-created");
                None
            }
            Ok(Err(key)) => Some(key),
            Err(response) => return response,
        };
        let status = if refused.is_some() {
            StatusCode::UNPROCESSABLE_ENTITY
        } else {
            StatusCode::OK
        };
        let page = new_page(&form, refused, status, 0);
        return form_page_with(&state, &session, desk, page, extras).await;
    }
    let kinds = match field_kinds(&desk).await {
        Ok(kinds) => kinds,
        Err(response) => return response,
    };
    let numbers = state.phone.is_some().then_some(&state.inner.config.numbers);
    let read = form.fields(today(&state), &kinds, numbers);
    // Not saved, only shown again if the form comes back (patron-form.md, item 28).
    form.bring_back();
    let fields = match read {
        Ok(fields) => fields,
        Err(refusal) => {
            let page = refused_page(&form, refusal);
            return form_page_with(&state, &session, desk, page, extras).await;
        }
    };
    if asked == Asked::Save {
        match crate::desk_registration::duplicates(&state, &session, &desk, &fields).await {
            Ok(None) => {}
            Ok(Some(found)) => {
                extras.duplicates = Some(found);
                let page = new_page(&form, None, StatusCode::CONFLICT, 0);
                return form_page_with(&state, &session, desk, page, extras).await;
            }
            Err(response) => return response,
        }
    }
    let command = form.command(fields);
    let writer = Arc::clone(&desk);
    let outcome = tokio::task::spawn_blocking(move || writer.apply(actor, command)).await;
    match outcome {
        Ok(Ok(PatronOutput::Added(id))) => {
            tell(&state, id, AccountMessage::Welcome).await;
            crate::desk_registration::after_saving(&state, &session, id)
        }
        Ok(Ok(_)) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        Ok(Err(PatronDeskError::Refused(refusal))) => {
            let page = refused_page(&form, refusal);
            form_page_with(&state, &session, desk, page, extras).await
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The new patron's form as typed, with `refused` and `status`; `refused_field` marks the
/// field a refusal names.
fn new_page(
    form: &PatronForm,
    refused: Option<&'static str>,
    status: StatusCode,
    refused_field: i64,
) -> FormPage {
    FormPage {
        action: NEW.to_owned(),
        title: if form.guarantor == 0 {
            "patron-new"
        } else {
            "dependent-new"
        },
        row_version: 0,
        values: PatronFormValues {
            refused_field,
            ..form.values()
        },
        typed: Vec::new(),
        sensitive: SensitiveOnForm::default(),
        saved: false,
        refused,
        status,
        password: None,
        anonymize: None,
        due_notices: None,
    }
}

/// The new patron's form as typed, with the reason it was refused (item 18d).
fn refused_page(form: &PatronForm, refusal: PatronRefusal) -> FormPage {
    new_page(
        form,
        Some(refusal.message_key()),
        status_of(refusal),
        refused_field(refusal),
    )
}

/// Query string of the edit form.
#[derive(Deserialize)]
pub(crate) struct EditParams {
    saved: Option<String>,
    /// `1` after a password was set, `0` after it was taken away.
    senha: Option<String>,
    /// `1` after the notices before and on the due date were saved.
    avisos: Option<String>,
}

/// Logs the opening, then reads the patron (the form shows the whole CPF).
pub(crate) async fn viewed(
    desk: &Arc<dyn PatronDesk>,
    session: &ActiveSession,
    id: PatronId,
) -> Result<Patron, Response> {
    let desk = Arc::clone(desk);
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        desk.apply(actor, PatronCommand::View(id))?;
        desk.patron(id)
    })
    .await;
    match read {
        Ok(Ok(Some(patron))) => Ok(patron),
        Ok(Ok(None)) => Err(StatusCode::NOT_FOUND.into_response()),
        Ok(Err(error)) => Err(failed(&error)),
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// `GET /equipe/leitores/{id}/editar`.
pub(crate) async fn edit_patron(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<EditParams>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let patron = match viewed(&desk, &session, PatronId(id)).await {
        Ok(patron) => patron,
        Err(response) => return response,
    };
    let page = FormPage {
        action: format!("/equipe/leitores/{id}/editar"),
        title: "patron-edit",
        row_version: patron.row_version,
        values: stored_values(&patron),
        typed: Vec::new(),
        sensitive: patron.covered.clone().into(),
        saved: params.saved.is_some(),
        refused: None,
        status: StatusCode::OK,
        password: Some(crate::patron_password::section(
            id,
            patron.has_password,
            crate::patron_password::notice(params.senha.as_deref()),
            None,
        )),
        anonymize: Some(crate::patron_privacy::section(&session, id, None)),
        due_notices: Some(crate::due_notices::section(
            &state,
            &patron,
            crate::due_notices::notice(params.avisos.as_deref()),
            None,
        )),
    };
    form_page(&state, &session, desk, page).await
}

/// The edit form of `stored` as typed, with the reason it was refused; without one, it
/// comes back to ask (patrons.md, item 59).
fn typed_page(
    state: &AppState,
    session: &ActiveSession,
    form: &PatronForm,
    stored: &Patron,
    refusal: Option<PatronRefusal>,
) -> FormPage {
    let id = stored.id.0;
    let mut values = form.values();
    // A field that was not on the form shows what is on the record, or saving what comes
    // back would empty it (patron-form.md, item 5).
    let mut on_record = stored_values(stored);
    for field in FormField::ALL {
        if !form.sent.contains(&field) {
            let kept = std::mem::take(crate::patron_template::value_of(&mut on_record, field));
            *crate::patron_template::value_of(&mut values, field) = kept;
        }
    }
    values.refused_field = refusal.map_or(0, refused_field);
    FormPage {
        action: format!("/equipe/leitores/{id}/editar"),
        title: "patron-edit",
        row_version: form.row_version,
        values,
        typed: form.sent.clone(),
        sensitive: SensitiveOnForm {
            covered: form.covered(stored),
            shown: form.shown.clone(),
            now: form.show,
        },
        saved: false,
        refused: refusal.map(PatronRefusal::message_key),
        status: refusal.map_or(StatusCode::CONFLICT, status_of),
        password: Some(crate::patron_password::section(
            id,
            stored.has_password,
            None,
            None,
        )),
        anonymize: Some(crate::patron_privacy::section(session, id, None)),
        due_notices: Some(crate::due_notices::section(state, stored, None, None)),
    }
}

/// What the patron has in the sensitive fields.
async fn sensitive_values(
    desk: &Arc<dyn PatronDesk>,
    patron: PatronId,
) -> Result<Vec<PatronExtra>, Response> {
    let desk = Arc::clone(desk);
    match tokio::task::spawn_blocking(move || desk.sensitive_values(patron)).await {
        Ok(Ok(values)) => Ok(values),
        Ok(Err(error)) => Err(failed(&error)),
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The form as typed, with what the patron has in the sensitive field that the button asks to
/// see. The command that records it comes first, and refuses who may not
/// (docs/specs/circulation/patron-attributes.md, item 28).
async fn show_field(
    state: &AppState,
    session: &ActiveSession,
    desk: Arc<dyn PatronDesk>,
    mut form: PatronForm,
    stored: &Patron,
) -> Response {
    let asked = form.show.filter(|field| stored.covered.contains(field));
    if !session.identity.can(Permission::SensitivePatronData) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some(field) = asked.filter(|field| !form.shown.contains(field)) {
        let (patron, actor) = (stored.id, session.identity.id);
        let writer = Arc::clone(&desk);
        let noted = tokio::task::spawn_blocking(move || {
            writer.apply(actor, PatronCommand::RevealSensitive { patron, field })
        });
        match noted.await {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => return failed(&error),
            Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
        let held = match sensitive_values(&desk, patron).await {
            Ok(held) => held,
            Err(response) => return response,
        };
        let held = held.iter().filter(|extra| extra.field == field);
        form.extra.extend(held.map(as_typed));
        form.shown.push(field);
    }
    let page = FormPage {
        status: StatusCode::OK,
        ..typed_page(state, session, &form, stored, None)
    };
    form_page(state, session, desk, page).await
}

/// `POST /equipe/leitores/{id}/editar`: the day of enrolment stays as stored.
pub(crate) async fn update_patron(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let mut form = PatronForm::from_pairs(pairs);
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // Typed before the category changed, in a field its form does not have: it is kept or
    // erased as the form answers (patron-form.md, item 29).
    form.bring_back();
    let reader = Arc::clone(&desk);
    let stored = match tokio::task::spawn_blocking(move || reader.patron(PatronId(id))).await {
        Ok(Ok(Some(patron))) => patron,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let may_show = session.identity.can(Permission::SensitivePatronData);
    form.keep_covered(&stored, may_show);
    if form.show.is_some() {
        return show_field(&state, &session, desk, form, &stored).await;
    }
    let action = format!("/equipe/leitores/{id}/editar");
    let refused =
        |refusal: PatronRefusal| typed_page(&state, &session, &form, &stored, Some(refusal));
    let kinds = match field_kinds(&desk).await {
        Ok(kinds) => kinds,
        Err(response) => return response,
    };
    let shown = state.phone.is_some();
    let numbers = shown.then_some(&state.inner.config.numbers);
    let mut fields = match form.fields(stored.fields.enrolled, &kinds, numbers) {
        Ok(fields) => fields,
        Err(refusal) => return form_page(&state, &session, desk, refused(refusal)).await,
    };
    // The form has no mobile number until a channel sends to it, so saving keeps the
    // stored one (docs/specs/circulation/message-preferences.md, item 14).
    if !shown {
        fields
            .mobile_number
            .clone_from(&stored.fields.mobile_number);
    }
    form.keep_unsent(&mut fields, &stored.fields);
    form.keep_of_other_category(&mut fields, &stored.fields, &kinds);
    let (category_notices, gone) =
        match crate::category_move::settle(&state, &desk, &stored, &mut fields, form.moved).await {
            Ok(Settled::Save { notices, erase }) => (notices, erase),
            Ok(Settled::Ask(questions)) => {
                let extras = DeskExtras {
                    category_move: Some(questions),
                    ..DeskExtras::default()
                };
                let page = typed_page(&state, &session, &form, &stored, None);
                return form_page_with(&state, &session, desk, page, extras).await;
            }
            Err(response) => return response,
        };
    let held = if form.shown.is_empty() {
        Vec::new()
    } else {
        match sensitive_values(&desk, stored.id).await {
            Ok(held) => held,
            Err(response) => return response,
        }
    };
    let update = PatronUpdate {
        sensitive: form.sensitive(&stored, &fields, &held),
        patron: PatronId(id),
        row_version: form.row_version,
        category_notices,
        checked_on: Some(today(&state)),
        erase: form
            .erase
            .iter()
            .copied()
            .map(PatronFieldId)
            .chain(gone)
            .collect(),
        fields,
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&desk);
    let outcome = tokio::task::spawn_blocking(move || {
        writer.apply(actor, PatronCommand::Update(Box::new(update)))
    })
    .await;
    match outcome {
        Ok(Ok(_)) => Redirect::to(&format!("{action}?saved=1")).into_response(),
        Ok(Err(PatronDeskError::Refused(refusal))) => {
            form_page(&state, &session, desk, refused(refusal)).await
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(mobile: &str) -> PatronForm {
        PatronForm::from_pairs(vec![
            ("cardnumber".to_owned(), "1".to_owned()),
            ("surname".to_owned(), "Silva".to_owned()),
            ("mobile_number".to_owned(), mobile.to_owned()),
        ])
    }

    #[test]
    fn the_mobile_number_is_read_only_when_the_form_shows_it() {
        // Edge case 20.
        let numbers = NumberDefaults {
            area: "44".to_owned(),
            ..NumberDefaults::default()
        };
        let enrolled = jiff::civil::date(2026, 12, 4);
        let read = |mobile: &str, numbers| {
            typed(mobile).fields(enrolled, &[], numbers).map(|fields| {
                fields
                    .mobile_number
                    .map(|number| number.as_str().to_owned())
            })
        };
        assert_eq!(
            read("(44) 9876-5432", Some(&numbers)),
            Ok(Some("+5544998765432".to_owned()))
        );
        assert_eq!(
            read("9876-5432", Some(&numbers)),
            Ok(Some("+5544998765432".to_owned()))
        );
        assert_eq!(
            read("12", Some(&numbers)),
            Err(PatronRefusal::BadField(PatronField::MobileNumber))
        );
        assert_eq!(read(" ", Some(&numbers)), Ok(None));
        assert_eq!(read("12", None), Ok(None));
    }
}
