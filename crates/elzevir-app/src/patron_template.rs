// SPDX-License-Identifier: GPL-3.0-or-later
//! The templates of the desk form of a patron, as the library keeps them: the Standard one,
//! and those of the categories that have their own
//! (docs/specs/circulation/patron-form.md, items 15 to 30).

use elzevir_domain::patron::{PatronCategoryId, PatronFieldId};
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
    /// The version saved, 0 before the first.
    pub row_version: i64,
    /// Whether it is the library's: saved as the Standard one, or for the category asked
    /// about, which otherwise has the Standard one (item 25).
    pub own: bool,
}

/// A change to the template, over the version the person read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatronTemplateChange {
    /// Saves it.
    Save {
        /// The category it is for, none for the Standard one.
        category: Option<PatronCategoryId>,
        /// What it says from now on.
        template: PatronTemplate,
        /// The version read, 0 before the first.
        row_version: i64,
    },
    /// Goes back to the original form, or the category to the Standard one.
    Reset {
        /// The category, none for the Standard one.
        category: Option<PatronCategoryId>,
        /// The version read.
        row_version: i64,
    },
}

impl PatronTemplateChange {
    /// The category whose template it changes, none for the Standard one.
    #[must_use]
    pub const fn category(&self) -> Option<PatronCategoryId> {
        match self {
            Self::Save { category, .. } | Self::Reset { category, .. } => *category,
        }
    }

    /// The version the person read.
    #[must_use]
    pub const fn row_version(&self) -> i64 {
        match self {
            Self::Save { row_version, .. } | Self::Reset { row_version, .. } => *row_version,
        }
    }
}

/// The additional fields in the order the original form has them: every one in the Standard
/// template, and in the one of a `category` those that apply to it (item 26).
#[must_use]
pub fn extras(
    fields: &[PatronFieldLine],
    category: Option<PatronCategoryId>,
) -> Vec<PatronFieldId> {
    fields
        .iter()
        .filter(|line| category.is_none_or(|category| line.spec.applies_to(category)))
        .map(|line| line.id)
        .collect()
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
        _ => &FieldKind::TEXT,
    };
    match (kind, starting) {
        (FieldKind::Text(format), PatronStart::Text(text)) => {
            let fits =
                !matches!(row.entry, TemplateEntry::Extra(_)) || format.written(text).is_some();
            (fits && text.chars().count() <= most).then(|| text.clone())
        }
        (FieldKind::Date(range), starting) => {
            let day = match starting {
                PatronStart::Today => today,
                PatronStart::Text(day) => day.parse().ok()?,
            };
            range.takes(day).then(|| day.to_string())
        }
        (FieldKind::List(options), PatronStart::Text(number)) => options
            .iter()
            .filter_map(|option| option.id)
            .any(|id| id.0.to_string() == *number)
            .then(|| number.clone()),
        (FieldKind::Text(_) | FieldKind::List(_), PatronStart::Today) => None,
    }
}

/// The template of `category` as it is kept: every field of its form, and no starting value
/// that its field does not take. Only a category says how much a field is asked for; for the
/// Standard one the library's choices do.
///
/// # Errors
///
/// [`PatronTemplateProblem`] for the first thing that cannot be kept.
pub fn checked_template(
    template: PatronTemplate,
    category: Option<PatronCategoryId>,
    fields: &[PatronFieldLine],
) -> Result<PatronTemplate, PatronTemplateProblem> {
    let template = template.checked()?.completed(&extras(fields, category));
    if category.is_none()
        && let Some(row) = template.rows().find(|row| row.demand.is_some())
    {
        return Err(PatronTemplateProblem::Demand(row.entry));
    }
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
    use elzevir_domain::patron_form::FieldDemand;

    const TODAY: Date = Date::constant(2027, 1, 1);

    fn line(id: i64, kind: FieldKind, unique: bool) -> PatronFieldLine {
        PatronFieldLine {
            id: PatronFieldId(id),
            spec: PatronFieldSpec {
                purpose: None,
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
            line(1, FieldKind::TEXT, false),
            line(2, FieldKind::DATE, false),
            line(3, FieldKind::List(vec![option]), false),
            line(5, FieldKind::TEXT, true),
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
        let mut template = PatronTemplate::original(&extras(&fields, None));
        assert_eq!(
            checked_template(template.clone(), None, &fields),
            Ok(template.clone())
        );
        let email = TemplateEntry::Own(FormField::Email);
        for row in &mut template.sections[0].rows {
            if row.entry == email {
                row.starting = Some(PatronStart::Text("a@example.org".to_owned()));
            }
        }
        assert_eq!(
            checked_template(template, None, &fields),
            Err(PatronTemplateProblem::Starting(email))
        );
    }

    #[test]
    fn a_category_has_only_its_fields_and_alone_says_how_much_is_asked() {
        let school = PatronCategoryId(7);
        let mut fields = registry();
        fields[0].spec.categories = vec![PatronCategoryId(8)];
        fields[1].spec.categories = vec![school];
        let ids = |extras: Vec<PatronFieldId>| extras.iter().map(|id| id.0).collect::<Vec<_>>();
        assert_eq!(ids(extras(&fields, None)), [1, 2, 3, 5]);
        assert_eq!(ids(extras(&fields, Some(school))), [2, 3, 5]);

        let mut template = PatronTemplate::original(&extras(&fields, None));
        let birth = TemplateEntry::Own(FormField::DateOfBirth);
        for row in &mut template.sections[0].rows {
            if row.entry == birth {
                row.demand = Some(FieldDemand::Required);
            }
        }
        let kept = checked_template(template.clone(), Some(school), &fields).unwrap();
        assert!(kept.row(TemplateEntry::Extra(PatronFieldId(1))).is_none());
        assert_eq!(kept.row(birth).unwrap().demand, Some(FieldDemand::Required));
        assert_eq!(
            checked_template(template, None, &fields),
            Err(PatronTemplateProblem::Demand(birth))
        );
    }
}
