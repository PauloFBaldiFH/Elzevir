// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields of the patron form as the library's template puts them: on the desk form, and
//! their names and helps on the portal
//! (docs/specs/circulation/patron-form.md, items 15 to 30).

use std::sync::Arc;

use elzevir_app::patron_fields::PatronFieldLine;
use elzevir_app::patron_template::{KeptPatronTemplate, extras, starting_text};
use elzevir_app::patrons::{PatronDesk, PatronDeskError};
use elzevir_domain::guarantor::GuaranteeRule;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::patron_form::{FormField, PatronForm};
use elzevir_domain::patron_template::{PatronTemplate, TemplateEntry, TemplateRow};
use elzevir_web_templates::{
    Cover, DeskField, DeskHint, DeskSection, ExtraInput, I18n, PatronFieldText, PatronFieldTexts,
    PatronFormValues,
};
use jiff::civil::Date;

use crate::AppState;

/// Message key of the official name of a field of the program; none for an additional one.
pub(super) const fn label_key(entry: TemplateEntry) -> Option<&'static str> {
    Some(match entry {
        TemplateEntry::CardNumber => "patron-cardnumber",
        TemplateEntry::Surname => "patron-surname",
        TemplateEntry::Branch => "patron-branch",
        TemplateEntry::Category => "patron-category",
        TemplateEntry::Expires => "patron-expires",
        TemplateEntry::Own(field) => own_label(field),
        TemplateEntry::Extra(_) => return None,
    })
}

/// Message key of the official name of a field the library may leave out.
pub(crate) const fn own_label(field: FormField) -> &'static str {
    match field {
        FormField::FirstName => "patron-first-name",
        FormField::PreferredName => "patron-preferred-name",
        FormField::Cpf => "patron-cpf",
        FormField::ExternalId => "patron-external-id",
        FormField::DateOfBirth => "patron-date-of-birth",
        FormField::Email => "patron-email",
        FormField::SecondEmail => "patron-second-email",
        FormField::Phone => "patron-phone",
        FormField::Address => "patron-address",
        FormField::StaffNote => "patron-staff-note",
    }
}

/// Message key of the official hint of a field.
const fn hint_key(entry: TemplateEntry) -> Option<&'static str> {
    match entry {
        TemplateEntry::Own(FormField::PreferredName) => Some("patron-preferred-name-hint"),
        TemplateEntry::Own(FormField::ExternalId) => Some("patron-external-id-hint"),
        TemplateEntry::Expires => Some("patron-expires-hint"),
        _ => None,
    }
}

/// The name a field of the program posts.
const fn posted(entry: TemplateEntry) -> &'static str {
    match entry {
        TemplateEntry::CardNumber => "cardnumber",
        TemplateEntry::Surname => "surname",
        TemplateEntry::Own(field) => field.name(),
        TemplateEntry::Branch => "branch",
        TemplateEntry::Category => "category",
        TemplateEntry::Expires => "expires",
        TemplateEntry::Extra(_) => "extra",
    }
}

/// The library's names and helps of the program's fields.
fn texts_of(template: &PatronTemplate) -> PatronFieldTexts {
    let own = template.rows().filter(|row| {
        label_key(row.entry).is_some() && (row.label.is_some() || row.help.is_some())
    });
    PatronFieldTexts(
        own.map(|row| {
            let text = PatronFieldText {
                label: row.label.clone(),
                help: row.help.clone(),
            };
            (row.entry.name(), text)
        })
        .collect(),
    )
}

/// The form the portal asks of the patrons of `category`, and the library's names and helps;
/// the Standard one and the official names when they cannot be read (edge case 6).
pub(crate) async fn of_category(
    state: &AppState,
    category: PatronCategoryId,
) -> (PatronForm, PatronFieldTexts) {
    let form = crate::patron_form_rules::in_force(state).await;
    let Some(desk) = state.patrons.clone() else {
        return (form, PatronFieldTexts::default());
    };
    let read = tokio::task::spawn_blocking(move || desk.form_template(Some(category))).await;
    match read {
        Ok(Ok(kept)) => (kept.template.asked(form), texts_of(&kept.template)),
        _ => (form, PatronFieldTexts::default()),
    }
}

/// The template in force for `category`, or the original form when it cannot be read (edge
/// case 6).
pub(crate) fn in_force(
    desk: &dyn PatronDesk,
    fields: &[PatronFieldLine],
    category: PatronCategoryId,
) -> KeptPatronTemplate {
    desk.form_template(Some(category))
        .unwrap_or_else(|_| KeptPatronTemplate {
            template: PatronTemplate::original(&extras(fields, None)),
            row_version: 0,
            own: false,
        })
}

/// Where the form has the category (item 27).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum CategoryPlace {
    /// Where the template puts it.
    #[default]
    InPlace,
    /// Before everything, because it says which form this is.
    First,
    /// The same, just after it was chosen: the page opens in the field after it.
    Chosen,
}

/// What the desk form is drawn with.
pub(crate) struct Layout<'a> {
    pub(crate) t: &'a I18n,
    pub(crate) template: &'a PatronTemplate,
    /// What the library requires, folds and leaves out.
    pub(crate) form: PatronForm,
    pub(crate) extras: Vec<ExtraInput>,
    /// The length of a card number, said beside it.
    pub(crate) card_length: Option<String>,
    /// The greatest age, said beside the date of birth.
    pub(crate) age_limit: Option<String>,
    /// Whether the library has a channel to the phone, which shows the mobile number.
    pub(crate) mobile: bool,
    /// Whether the page opens with the focus in the first field.
    pub(crate) focus: bool,
    pub(crate) category: CategoryPlace,
}

/// The fields of the desk form: the sections, and the ones under "More fields".
#[derive(Default)]
pub(crate) struct Drawn {
    pub(crate) sections: Vec<DeskSection>,
    pub(crate) folded: Vec<DeskField>,
}

impl Layout<'_> {
    /// Puts each field where the template has it. A section left with none draws nothing.
    pub(crate) fn drawn(mut self) -> Drawn {
        let mut drawn = Drawn::default();
        let mut leads_extras = true;
        // What was just shown is where the page opens (patron-attributes.md, item 28).
        let now = |extra: &ExtraInput| extra.cover == Cover::Shown { now: true };
        let mut focused = self.focus && !self.extras.iter().any(now);
        let first = self.category != CategoryPlace::InPlace;
        if first && let Some(mut field) = self.field(TemplateEntry::Category) {
            if let Some(row) = self.template.row(TemplateEntry::Category) {
                named(&mut field, row);
            }
            field.focused = self.category == CategoryPlace::First && std::mem::take(&mut focused);
            drawn.sections.push(DeskSection {
                name: String::new(),
                fields: vec![field],
            });
        }
        for part in &self.template.sections {
            let mut fields = Vec::new();
            for row in &part.rows {
                if first && row.entry == TemplateEntry::Category {
                    continue;
                }
                let folds =
                    matches!(row.entry, TemplateEntry::Own(field) if self.form.folds(field));
                let Some(mut field) = self.field(row.entry) else {
                    fields.extend(self.mobile_after(row.entry));
                    continue;
                };
                named(&mut field, row);
                field.leads_extras = field.extra.is_some() && std::mem::take(&mut leads_extras);
                let into = if folds {
                    &mut drawn.folded
                } else {
                    let cover = field.extra.as_ref().map(|extra| extra.cover);
                    field.focused = match cover {
                        Some(Cover::Shown { now: true }) => true,
                        Some(Cover::Covered { may_show: false }) => false,
                        _ => std::mem::take(&mut focused),
                    };
                    &mut fields
                };
                into.push(field);
                into.extend(self.mobile_after(row.entry));
            }
            if !fields.is_empty() {
                drawn.sections.push(DeskSection {
                    name: part.name.clone(),
                    fields,
                });
            }
        }
        drawn
    }

    /// The field with its official texts; none when the library leaves it out.
    fn field(&mut self, entry: TemplateEntry) -> Option<DeskField> {
        let (label, required, extra) = match entry {
            TemplateEntry::Extra(id) => {
                let at = self.extras.iter().position(|extra| extra.id == id.0)?;
                (String::new(), false, Some(self.extras.swap_remove(at)))
            }
            TemplateEntry::Own(field) if !self.form.shows(field) => return None,
            TemplateEntry::Own(field) => (
                self.t.get(label_key(entry)?),
                self.form.requires(field),
                None,
            ),
            _ => (
                self.t.get(label_key(entry)?),
                entry != TemplateEntry::Expires,
                None,
            ),
        };
        let limit = match entry {
            TemplateEntry::CardNumber => self.card_length.take().map(|text| ("card-length", text)),
            TemplateEntry::Own(FormField::DateOfBirth) => {
                self.age_limit.take().map(|text| ("age-limit", text))
            }
            _ => None,
        };
        Some(DeskField {
            name: posted(entry),
            label,
            hint: hint_key(entry).map_or(DeskHint::None, |key| DeskHint::Official(self.t.get(key))),
            limit,
            required,
            extra,
            ..DeskField::default()
        })
    }

    /// The mobile number, which goes with the phone and shows even where the phone is left
    /// out (docs/specs/circulation/message-preferences.md, item 22).
    fn mobile_after(&self, entry: TemplateEntry) -> Option<DeskField> {
        let phone = entry == TemplateEntry::Own(FormField::Phone);
        (self.mobile && phone).then(|| DeskField {
            name: "mobile_number",
            label: self.t.get("patron-mobile-number"),
            hint: DeskHint::Official(self.t.get("patron-mobile-number-hint")),
            ..DeskField::default()
        })
    }
}

/// Puts the library's name and help of `row` in `field` (item 20).
fn named(field: &mut DeskField, row: &TemplateRow) {
    if let Some(label) = &row.label {
        field.label.clone_from(label);
    }
    if let Some(help) = &row.help {
        field.hint = DeskHint::Library(help.clone());
    }
}

/// What the form holds in `field`.
pub(crate) const fn value_of(values: &mut PatronFormValues, field: FormField) -> &mut String {
    match field {
        FormField::FirstName => &mut values.first_name,
        FormField::PreferredName => &mut values.preferred_name,
        FormField::Cpf => &mut values.cpf,
        FormField::ExternalId => &mut values.external_id,
        FormField::DateOfBirth => &mut values.date_of_birth,
        FormField::Email => &mut values.email,
        FormField::SecondEmail => &mut values.second_email,
        FormField::Phone => &mut values.phone,
        FormField::Address => &mut values.address,
        FormField::StaffNote => &mut values.staff_note,
    }
}

/// How many of the folded fields hold something (item 12).
pub(crate) fn folded_filled(form: PatronForm, values: &mut PatronFormValues) -> u64 {
    FormField::ALL
        .into_iter()
        .filter(|field| form.folds(*field))
        .map(|field| u64::from(!value_of(values, field).trim().is_empty()))
        .sum()
}

/// What was typed in the fields that this form leaves out, among those `typed`, and in the
/// additional ones it does not show. It goes along unseen, for the form of another category
/// (item 28).
pub(crate) fn carried(
    form: PatronForm,
    shown: &[ExtraInput],
    typed: impl Fn(FormField) -> bool,
    values: &mut PatronFormValues,
) -> Vec<(String, String)> {
    let own: Vec<_> = FormField::ALL
        .into_iter()
        .filter(|field| !form.shows(*field) && typed(*field))
        .map(|field| (field.name().to_owned(), value_of(values, field).clone()))
        .collect();
    let extra = values
        .extra
        .iter()
        .filter(|(id, _)| shown.iter().all(|extra| extra.id != *id))
        .zip(0_u32..)
        .map(|((id, value), at)| (format!("extra.{id}.{at}"), value.clone()));
    own.into_iter()
        .chain(extra)
        .filter(|(_, value)| !value.trim().is_empty())
        .collect()
}

/// The starting values of `template` that a patron of the category in `values` may have, of
/// the fields that `form` shows (item 21).
fn starts<'a>(
    template: &'a PatronTemplate,
    form: PatronForm,
    fields: &'a [PatronFieldLine],
    (category, today): (PatronCategoryId, Date),
) -> impl Iterator<Item = (TemplateEntry, String)> + 'a {
    let applies = move |entry: TemplateEntry| match entry {
        TemplateEntry::Own(field) => form.shows(field),
        // While no category is chosen the form has them all.
        TemplateEntry::Extra(id) if category.0 != 0 => fields
            .iter()
            .any(|line| line.id == id && line.spec.applies_to(category)),
        _ => true,
    };
    template
        .rows()
        .filter(move |row| applies(row.entry))
        .filter_map(move |row| Some((row.entry, starting_text(row, fields, today)?)))
}

/// Fills the form of a new patron with the library's starting values, where `values` has
/// nothing yet.
fn start(values: &mut PatronFormValues, starts: impl Iterator<Item = (TemplateEntry, String)>) {
    for (entry, text) in starts {
        match entry {
            TemplateEntry::Extra(id) => {
                let filled = |(field, value): &(i64, String)| *field == id.0 && !value.is_empty();
                if !values.extra.iter().any(filled) {
                    values.extra.push((id.0, text));
                }
            }
            TemplateEntry::Own(field) => {
                let value = value_of(values, field);
                if value.is_empty() {
                    *value = text;
                }
            }
            _ => {}
        }
    }
}

/// Takes out of `values` the starting values that nobody changed (item 28).
fn take_out(values: &mut PatronFormValues, starts: impl Iterator<Item = (TemplateEntry, String)>) {
    for (entry, text) in starts {
        match entry {
            TemplateEntry::Extra(id) => {
                values
                    .extra
                    .retain(|(field, value)| *field != id.0 || *value != text);
            }
            TemplateEntry::Own(field) => {
                let value = value_of(values, field);
                // A browser posts the lines of a text with a carriage return.
                if value.replace("\r\n", "\n") == text {
                    value.clear();
                }
            }
            _ => {}
        }
    }
}

/// `values` of a form that opens for a new patron, a `dependent` of another or not, with the
/// library's starting values; as they are when the template cannot be read. Once a category
/// has its own template, the form opens with the first category chosen (item 27).
pub(crate) async fn started(
    state: &AppState,
    desk: &Arc<dyn PatronDesk>,
    mut values: PatronFormValues,
    dependent: bool,
) -> PatronFormValues {
    let desk = Arc::clone(desk);
    let chosen = PatronCategoryId(values.category);
    let read = tokio::task::spawn_blocking(move || {
        let category = if chosen.0 == 0 && !desk.categories_with_template()?.is_empty() {
            let first = desk
                .categories()?
                .into_iter()
                .find(|category| !dependent || category.guarantee != GuaranteeRule::Never);
            first.map_or(chosen, |first| first.id)
        } else {
            chosen
        };
        let kept = desk.form_template(Some(category))?;
        Ok::<_, PatronDeskError>((category, kept.template, desk.fields()?))
    });
    if let Ok(Ok((category, template, fields))) = read.await {
        values.category = category.0;
        let form = template.asked(crate::patron_form_rules::in_force(state).await);
        let of = (category, crate::patrons::today(state));
        start(&mut values, starts(&template, form, &fields, of));
    }
    values
}

/// `values` typed in the form of the category `before`, for the form of the one chosen now:
/// its starting values in place of those of the other that nobody changed (item 28).
pub(crate) async fn chosen_again(
    state: &AppState,
    desk: &Arc<dyn PatronDesk>,
    mut values: PatronFormValues,
    before: PatronCategoryId,
) -> PatronFormValues {
    let desk = Arc::clone(desk);
    let now = PatronCategoryId(values.category);
    let read = tokio::task::spawn_blocking(move || {
        let (from, to) = (
            desk.form_template(Some(before))?,
            desk.form_template(Some(now))?,
        );
        Ok::<_, PatronDeskError>((from.template, to.template, desk.fields()?))
    });
    if let Ok(Ok((from, to, fields))) = read.await {
        let standard = crate::patron_form_rules::in_force(state).await;
        let today = crate::patrons::today(state);
        let left = starts(&from, from.asked(standard), &fields, (before, today));
        take_out(&mut values, left);
        let new = starts(&to, to.asked(standard), &fields, (now, today));
        start(&mut values, new);
    }
    values
}
