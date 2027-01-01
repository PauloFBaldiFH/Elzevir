// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields of the patron form as the library's template puts them: on the desk form, and
//! their names and helps on the portal
//! (docs/specs/circulation/patron-form.md, items 15 to 21).

use std::sync::Arc;

use elzevir_app::patron_fields::PatronFieldLine;
use elzevir_app::patron_template::starting_text;
use elzevir_app::patrons::PatronDesk;
use elzevir_domain::patron_form::{FormField, PatronForm};
use elzevir_domain::patron_template::{PatronTemplate, TemplateEntry};
use elzevir_web_templates::{
    DeskField, DeskHint, DeskSection, ExtraInput, I18n, PatronFieldText, PatronFieldTexts,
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
        TemplateEntry::Own(field) => match field {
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
        },
        TemplateEntry::Extra(_) => return None,
    })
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

/// The library's names and helps, for the portal; the official ones when they cannot be
/// read (edge case 6).
pub(crate) async fn texts(state: &AppState) -> PatronFieldTexts {
    let Some(desk) = state.patrons.clone() else {
        return PatronFieldTexts::default();
    };
    let read = tokio::task::spawn_blocking(move || desk.form_template()).await;
    match read {
        Ok(Ok(kept)) => texts_of(&kept.template),
        _ => PatronFieldTexts::default(),
    }
}

/// The template in force, or the original form when it cannot be read (edge case 6).
pub(crate) fn in_force(desk: &dyn PatronDesk, fields: &[PatronFieldLine]) -> PatronTemplate {
    desk.form_template().map_or_else(
        |_| PatronTemplate::original(&elzevir_app::patron_template::extras(fields)),
        |kept| kept.template,
    )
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
        let mut focused = self.focus;
        for part in &self.template.sections {
            let mut fields = Vec::new();
            for row in &part.rows {
                let folds =
                    matches!(row.entry, TemplateEntry::Own(field) if self.form.folds(field));
                let Some(mut field) = self.field(row.entry) else {
                    fields.extend(self.mobile_after(row.entry));
                    continue;
                };
                if let Some(label) = &row.label {
                    field.label.clone_from(label);
                }
                if let Some(help) = &row.help {
                    field.hint = DeskHint::Library(help.clone());
                }
                field.leads_extras = field.extra.is_some() && std::mem::take(&mut leads_extras);
                let into = if folds {
                    &mut drawn.folded
                } else {
                    field.focused = std::mem::take(&mut focused);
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

/// How many of the folded fields hold something (item 12).
pub(crate) fn folded_filled(form: PatronForm, values: &PatronFormValues) -> u64 {
    let filled = |field: &FormField| {
        let value = match field {
            FormField::FirstName => &values.first_name,
            FormField::PreferredName => &values.preferred_name,
            FormField::Cpf => &values.cpf,
            FormField::ExternalId => &values.external_id,
            FormField::DateOfBirth => &values.date_of_birth,
            FormField::Email => &values.email,
            FormField::SecondEmail => &values.second_email,
            FormField::Phone => &values.phone,
            FormField::Address => &values.address,
            FormField::StaffNote => &values.staff_note,
        };
        form.folds(*field) && !value.trim().is_empty()
    };
    FormField::ALL
        .iter()
        .map(|field| u64::from(filled(field)))
        .sum()
}

/// Fills the form of a new patron with the library's starting values, where `values` has
/// nothing yet and the form shows the field (item 21).
fn start(
    values: &mut PatronFormValues,
    template: &PatronTemplate,
    form: PatronForm,
    fields: &[PatronFieldLine],
    today: Date,
) {
    for row in template.rows() {
        let Some(text) = starting_text(row, fields, today) else {
            continue;
        };
        let value = match row.entry {
            TemplateEntry::Extra(id) => {
                values.extra.push((id.0, text));
                continue;
            }
            TemplateEntry::Own(field) if !form.shows(field) => continue,
            TemplateEntry::Own(FormField::Phone) => &mut values.phone,
            TemplateEntry::Own(FormField::Address) => &mut values.address,
            TemplateEntry::Own(FormField::StaffNote) => &mut values.staff_note,
            _ => continue,
        };
        if value.is_empty() {
            *value = text;
        }
    }
}

/// `values` of a form that opens for a new patron, with the library's starting values; as
/// they are when the template cannot be read.
pub(crate) async fn started(
    state: &AppState,
    desk: &Arc<dyn PatronDesk>,
    mut values: PatronFormValues,
) -> PatronFormValues {
    let form = crate::patron_form_rules::in_force(state).await;
    let desk = Arc::clone(desk);
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, elzevir_app::patrons::PatronDeskError>((desk.form_template()?, desk.fields()?))
    });
    if let Ok(Ok((kept, fields))) = read.await {
        let today = crate::patrons::today(state);
        start(&mut values, &kept.template, form, &fields, today);
    }
    values
}
