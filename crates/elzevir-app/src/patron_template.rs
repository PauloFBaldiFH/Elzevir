// SPDX-License-Identifier: GPL-3.0-or-later
//! The Standard template of the desk form of a patron, as the library keeps it
//! (docs/specs/circulation/patron-form.md, items 15 to 24).

use elzevir_domain::patron::PatronFieldId;
use elzevir_domain::patron_form::FormField;
use elzevir_domain::patron_template::{
    PatronStart, PatronTemplate, PatronTemplateProblem, TemplateEntry, TemplateRow,
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patron_fields::{FieldKind, MAX_TEXT_VALUE, PatronFieldLine};
use crate::patrons::{MAX_ADDRESS, MAX_NOTE, MAX_PHONE};

/// The template in force, with every field of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptPatronTemplate {
    /// The template.
    pub template: PatronTemplate,
    /// The version saved, 0 while the form is the original one.
    pub row_version: i64,
}

/// A change to the template, over the version the person read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatronTemplateChange {
    /// Saves it.
    Save {
        /// What it says from now on.
        template: PatronTemplate,
        /// The version read, 0 for the original form.
        row_version: i64,
    },
    /// Goes back to the original form.
    Reset {
        /// The version read.
        row_version: i64,
    },
}

/// The additional fields in the order the original form has them.
#[must_use]
pub fn extras(fields: &[PatronFieldLine]) -> Vec<PatronFieldId> {
    fields.iter().map(|line| line.id).collect()
}

/// Whether `entry` may start with a value: no field of a single person does, nor one whose
/// value only one patron may hold (item 21).
#[must_use]
pub fn may_start(entry: TemplateEntry, fields: &[PatronFieldLine]) -> bool {
    match entry {
        TemplateEntry::Extra(id) => fields.iter().any(|line| line.id == id && !line.spec.unique),
        _ => entry.may_start(),
    }
}

/// What the form of a new patron holds in the field of `row` when it opens; none when it
/// starts empty, or when the field no longer takes the value (item 21).
#[must_use]
pub fn starting_text(row: &TemplateRow, fields: &[PatronFieldLine], today: Date) -> Option<String> {
    let starting = row.starting.as_ref()?;
    if !may_start(row.entry, fields) {
        return None;
    }
    let most = match row.entry {
        TemplateEntry::Own(FormField::Phone) => MAX_PHONE,
        TemplateEntry::Own(FormField::Address) => MAX_ADDRESS,
        TemplateEntry::Own(_) => MAX_NOTE,
        _ => MAX_TEXT_VALUE,
    };
    let kind = match row.entry {
        TemplateEntry::Extra(id) => &fields.iter().find(|line| line.id == id)?.spec.kind,
        _ => &FieldKind::Text,
    };
    match (kind, starting) {
        (FieldKind::Text, PatronStart::Text(text)) => {
            (text.chars().count() <= most).then(|| text.clone())
        }
        (FieldKind::Date, PatronStart::Today) => Some(today.to_string()),
        (FieldKind::Date, PatronStart::Text(day)) => {
            day.parse::<Date>().ok().map(|day| day.to_string())
        }
        (FieldKind::List(options), PatronStart::Text(number)) => options
            .iter()
            .filter_map(|option| option.id)
            .any(|id| id.0.to_string() == *number)
            .then(|| number.clone()),
        (FieldKind::Text | FieldKind::List(_), PatronStart::Today) => None,
    }
}

/// The template as it is kept: every field of the form, and no starting value that its
/// field does not take.
///
/// # Errors
///
/// [`PatronTemplateProblem`] for the first thing that cannot be kept.
pub fn checked_template(
    template: PatronTemplate,
    fields: &[PatronFieldLine],
) -> Result<PatronTemplate, PatronTemplateProblem> {
    let template = template.checked()?.completed(&extras(fields));
    let wrong = template.rows().find(|row| {
        row.starting.is_some() && starting_text(row, fields, Date::constant(2000, 1, 1)).is_none()
    });
    match wrong {
        Some(row) => Err(PatronTemplateProblem::Starting(row.entry)),
        None => Ok(template),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patron_fields::{FieldOption, PatronFieldSpec};
    use elzevir_domain::patron::PatronFieldOptionId;

    const TODAY: Date = Date::constant(2027, 1, 1);

    fn line(id: i64, kind: FieldKind, unique: bool) -> PatronFieldLine {
        PatronFieldLine {
            id: PatronFieldId(id),
            spec: PatronFieldSpec {
                name: format!("Field {id}"),
                kind,
                repeatable: false,
                unique,
                required: false,
                categories: Vec::new(),
                opac_shown: false,
                searchable: false,
                printed_on_cards: false,
            },
            patrons: 0,
        }
    }

    fn registry() -> Vec<PatronFieldLine> {
        let option = FieldOption {
            id: Some(PatronFieldOptionId(4)),
            label: "Morning".to_owned(),
        };
        vec![
            line(1, FieldKind::Text, false),
            line(2, FieldKind::Date, false),
            line(3, FieldKind::List(vec![option]), false),
            line(5, FieldKind::Text, true),
        ]
    }

    fn starts(entry: TemplateEntry, starting: PatronStart) -> Option<String> {
        let row = TemplateRow {
            starting: Some(starting),
            ..TemplateRow::new(entry)
        };
        starting_text(&row, &registry(), TODAY)
    }

    #[test]
    fn each_field_starts_with_what_it_can_hold() {
        let extra = |id| TemplateEntry::Extra(PatronFieldId(id));
        let text = |text: &str| PatronStart::Text(text.to_owned());
        let own = TemplateEntry::Own;
        assert_eq!(starts(extra(1), text("A")).as_deref(), Some("A"));
        assert_eq!(starts(extra(1), PatronStart::Today), None);
        assert_eq!(
            starts(extra(2), PatronStart::Today).as_deref(),
            Some("2027-01-01")
        );
        assert_eq!(starts(extra(2), text("soon")), None);
        assert_eq!(starts(extra(3), text("4")).as_deref(), Some("4"));
        assert_eq!(starts(extra(3), text("9")), None);
        // Only one patron may hold it, or the field is gone.
        assert_eq!(starts(extra(5), text("A")), None);
        assert_eq!(starts(extra(8), text("A")), None);
        assert_eq!(
            starts(own(FormField::Phone), text("(77) ")).as_deref(),
            Some("(77) ")
        );
        assert_eq!(starts(own(FormField::Phone), text(&"1".repeat(51))), None);
        assert_eq!(starts(own(FormField::Cpf), text("1")), None);
        assert_eq!(starts(TemplateEntry::Surname, text("Silva")), None);
    }

    #[test]
    fn a_value_the_field_does_not_take_is_refused() {
        let fields = registry();
        let mut template = PatronTemplate::original(&extras(&fields));
        assert_eq!(
            checked_template(template.clone(), &fields),
            Ok(template.clone())
        );
        let email = TemplateEntry::Own(FormField::Email);
        for row in &mut template.sections[0].rows {
            if row.entry == email {
                row.starting = Some(PatronStart::Text("a@example.org".to_owned()));
            }
        }
        assert_eq!(
            checked_template(template, &fields),
            Err(PatronTemplateProblem::Starting(email))
        );
    }
}
