// SPDX-License-Identifier: GPL-3.0-or-later
//! Additional patron fields the library defines, and the values patrons hold
//! (docs/specs/circulation/patron-attributes.md).

use elzevir_domain::patron::{PatronCategoryId, PatronFieldId, PatronFieldOptionId};
use elzevir_domain::patron_field_format::{DateRange, TextFormat, TextLength};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patrons::{MAX_NAME, PatronRefusal};

/// Most options a list field has (spec, item 2).
pub const MAX_OPTIONS: usize = 200;
/// Longest text value (Koha: `borrower_attributes.attribute`, `varchar(255)`).
pub const MAX_TEXT_VALUE: usize = 255;
/// Longest answer to what the library needs a sensitive field for (spec, item 27).
pub const MAX_PURPOSE: usize = 500;
/// Most values a patron holds for one repeatable field (spec, item 8).
pub const MAX_VALUES_PER_FIELD: usize = 20;

/// What a field holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldKind {
    /// A text of the format.
    Text(TextFormat),
    /// A date in the range.
    Date(DateRange),
    /// One of the options, in the library's order.
    List(Vec<FieldOption>),
}

impl PatronFieldSpec {
    /// Whether the field applies to the patrons of `category` (spec, item 1).
    #[must_use]
    pub fn applies_to(&self, category: PatronCategoryId) -> bool {
        self.categories.is_empty() || self.categories.contains(&category)
    }

    /// Whether its values are sensitive data, which stay covered (spec, item 28).
    #[must_use]
    pub const fn sensitive(&self) -> bool {
        self.purpose.is_some()
    }
}

impl FieldKind {
    /// Any text.
    pub const TEXT: Self = Self::Text(TextFormat::Free(TextLength::ANY));
    /// Any date.
    pub const DATE: Self = Self::Date(DateRange::ANY);

    /// `value` as the field keeps it, `None` for an empty text. Whether an option is of the
    /// list is for who has the options to say.
    ///
    /// # Errors
    ///
    /// [`ExtraProblem::Invalid`] for a value that is not of the kind, and
    /// [`ExtraProblem::Format`] for one outside the format (spec, item 22).
    pub fn written(&self, value: ExtraValue) -> Result<Option<ExtraValue>, ExtraProblem> {
        match (self, checked_value(value)?) {
            (_, None) => Ok(None),
            (Self::Text(format), Some(ExtraValue::Text(text))) => match format.written(&text) {
                Some(text) => Ok(Some(ExtraValue::Text(text))),
                None => Err(ExtraProblem::Format),
            },
            (Self::Date(range), Some(ExtraValue::Date(day))) => {
                if range.takes(day) {
                    Ok(Some(ExtraValue::Date(day)))
                } else {
                    Err(ExtraProblem::Format)
                }
            }
            (Self::List(_), Some(option @ ExtraValue::Option(_))) => Ok(Some(option)),
            _ => Err(ExtraProblem::Invalid),
        }
    }

    /// Whether two kinds hold the same sort of value, whatever their options.
    #[must_use]
    pub const fn same_sort(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Text(_), Self::Text(_))
                | (Self::Date(_), Self::Date(_))
                | (Self::List(_), Self::List(_))
        )
    }
}

/// One option of a list field: an existing one keeps its id, so a new label renames it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldOption {
    /// The option, `None` for a new one.
    pub id: Option<PatronFieldOptionId>,
    /// Its label.
    pub label: String,
}

/// Everything the library sets on a field (spec, item 1).
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate setting of the field (Koha keeps them as separate columns too)"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatronFieldSpec {
    /// Its name, unique among the fields.
    pub name: String,
    /// What it holds.
    pub kind: FieldKind,
    /// Whether a patron can hold more than one value.
    pub repeatable: bool,
    /// Whether two patrons can share a value.
    pub unique: bool,
    /// Whether the staff form refuses a patron without a value.
    pub required: bool,
    /// The categories it applies to; none for every patron.
    #[serde(default)]
    pub categories: Vec<PatronCategoryId>,
    /// Whether the patron sees it on their OPAC account.
    pub opac_shown: bool,
    /// Whether the staff patron search finds patrons by it.
    pub searchable: bool,
    /// Whether card designs may print it (spec, item 1; patron-cards.md, item 15). Koha
    /// has no such setting, so it is off for every field the switch brings.
    #[serde(default)]
    pub printed_on_cards: bool,
    /// What the library needs the field for, when its values are sensitive data (spec,
    /// item 27); none for any other field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
}

/// One change to the additional fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldChange {
    /// A new field.
    Create(PatronFieldSpec),
    /// Replaces every setting of a field; options left out are removed.
    Update {
        /// The field.
        field: PatronFieldId,
        /// Its settings, as they should be.
        spec: PatronFieldSpec,
        /// Whether who changes it knows that a field that stops being sensitive shows its
        /// values to everybody who opens the record (spec, item 32).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        uncover: bool,
    },
    /// Deletes a field no patron holds a value for.
    Delete(PatronFieldId),
}

/// A field as the registry lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronFieldLine {
    /// The field.
    pub id: PatronFieldId,
    /// Its settings, with the options as stored.
    pub spec: PatronFieldSpec,
    /// How many patrons hold a value for it.
    pub patrons: u64,
}

/// One value a patron holds for an additional field (spec, items 8 to 11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatronExtra {
    /// The field.
    pub field: PatronFieldId,
    /// The value, of the field's kind.
    pub value: ExtraValue,
}

/// The sensitive fields in one save of the record (spec, item 29).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SensitiveFields {
    /// The ones whose values who saves had asked to see: only these are changed or erased.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shown: Vec<PatronFieldId>,
    /// Of the ones shown, those that this save changes, for the History.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<PatronFieldId>,
    /// The ones that stayed covered, for the History: their values are not in the command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covered: Vec<PatronFieldId>,
}

impl SensitiveFields {
    /// Whether the save says nothing about sensitive fields.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.shown.is_empty() && self.changed.is_empty() && self.covered.is_empty()
    }
}

/// A value of an additional field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtraValue {
    /// The value of a text field.
    Text(String),
    /// The value of a date field.
    Date(Date),
    /// The option of a list field.
    Option(PatronFieldOptionId),
}

/// What is wrong with the values of one field (spec, item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtraProblem {
    /// The field is required and has no value.
    Missing,
    /// The value is not of the field's kind, too long, or an option of another field.
    Invalid,
    /// The value is outside the format of the field (item 22).
    Format,
    /// More values than the field takes.
    Repeated,
    /// Another patron holds this value of a unique field.
    Taken,
}

impl ExtraProblem {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Missing => "patron-extra-error-missing",
            Self::Invalid => "patron-extra-error-invalid",
            Self::Format => "patron-extra-error-format",
            Self::Repeated => "patron-extra-error-repeated",
            Self::Taken => "patron-extra-error-taken",
        }
    }
}

/// A value as the patron record shows it: the field's name and the value, a list value
/// by its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtraLine {
    /// The field's name.
    pub name: String,
    /// The value, as shown; empty when it is covered.
    pub value: String,
    /// Whether the value is sensitive data: the record only says that there is one (spec,
    /// item 28).
    pub covered: bool,
    /// The categories the field is only for, when none is the patron's: the value is kept
    /// and does not count for them (docs/specs/circulation/patron-attributes.md, item 11).
    pub other_category: Option<String>,
}

/// The value as stored: a text trimmed; `None` for an empty text.
///
/// # Errors
///
/// [`ExtraProblem::Invalid`] for a text longer than [`MAX_TEXT_VALUE`].
pub fn checked_value(value: ExtraValue) -> Result<Option<ExtraValue>, ExtraProblem> {
    match value {
        ExtraValue::Text(text) => match text.trim() {
            "" => Ok(None),
            text if text.chars().count() > MAX_TEXT_VALUE => Err(ExtraProblem::Invalid),
            text => Ok(Some(ExtraValue::Text(text.to_owned()))),
        },
        other => Ok(Some(other)),
    }
}

/// The field as stored: name and labels trimmed.
///
/// # Errors
///
/// [`PatronRefusal::BadFieldName`] for an empty or long name;
/// [`PatronRefusal::BadFieldOptions`] for a list with no option, too many, or an empty,
/// long or repeated label; [`PatronRefusal::BadFieldPurpose`] for a sensitive field that says
/// nothing of why the library needs it, or too much.
pub fn checked_field(spec: PatronFieldSpec) -> Result<PatronFieldSpec, PatronRefusal> {
    let name = trimmed(&spec.name, MAX_NAME).ok_or(PatronRefusal::BadFieldName)?;
    let kind = match spec.kind {
        FieldKind::List(options) => {
            if options.is_empty() || options.len() > MAX_OPTIONS {
                return Err(PatronRefusal::BadFieldOptions);
            }
            let mut checked: Vec<FieldOption> = Vec::with_capacity(options.len());
            for option in options {
                let label =
                    trimmed(&option.label, MAX_NAME).ok_or(PatronRefusal::BadFieldOptions)?;
                if label.chars().any(char::is_control)
                    || checked.iter().any(|seen| seen.label == label)
                {
                    return Err(PatronRefusal::BadFieldOptions);
                }
                checked.push(FieldOption {
                    id: option.id,
                    label,
                });
            }
            FieldKind::List(checked)
        }
        other => other,
    };
    let mut categories = spec.categories;
    categories.sort_unstable();
    categories.dedup();
    let purpose = match spec.purpose {
        Some(purpose) => {
            Some(trimmed(&purpose, MAX_PURPOSE).ok_or(PatronRefusal::BadFieldPurpose)?)
        }
        None => None,
    };
    // What is sensitive is not searched, printed or shown on the portal (item 30).
    let open = purpose.is_none();
    Ok(PatronFieldSpec {
        name,
        kind,
        categories,
        opac_shown: open && spec.opac_shown,
        searchable: open && spec.searchable,
        printed_on_cards: open && spec.printed_on_cards,
        purpose,
        ..spec
    })
}

/// `text` trimmed, when it is not empty and fits in `max` characters.
fn trimmed(text: &str, max: usize) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= max).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(kind: FieldKind) -> PatronFieldSpec {
        PatronFieldSpec {
            name: " School ".into(),
            kind,
            repeatable: false,
            unique: false,
            required: false,
            categories: Vec::new(),
            opac_shown: false,
            searchable: true,
            printed_on_cards: false,
            purpose: None,
        }
    }

    fn option(label: &str) -> FieldOption {
        FieldOption {
            id: None,
            label: label.into(),
        }
    }

    #[test]
    fn names_and_labels_are_trimmed() {
        let checked = checked_field(spec(FieldKind::List(vec![option(" Morning ")]))).unwrap();
        assert_eq!(checked.name, "School");
        assert_eq!(checked.kind, FieldKind::List(vec![option("Morning")]));
    }

    #[test]
    fn a_sensitive_field_says_what_it_is_for_and_goes_out_nowhere() {
        let sensitive = |purpose: &str| PatronFieldSpec {
            opac_shown: true,
            printed_on_cards: true,
            purpose: Some(purpose.into()),
            ..spec(FieldKind::TEXT)
        };
        let checked = checked_field(sensitive(" To book a ramp ")).unwrap();
        assert_eq!(checked.purpose.as_deref(), Some("To book a ramp"));
        assert!(!checked.opac_shown && !checked.searchable && !checked.printed_on_cards);
        for wrong in ["  ".to_owned(), "x".repeat(MAX_PURPOSE + 1)] {
            let refused = Err(PatronRefusal::BadFieldPurpose);
            assert_eq!(checked_field(sensitive(&wrong)), refused);
        }
    }

    #[test]
    fn a_name_is_required_and_bounded() {
        let mut empty = spec(FieldKind::TEXT);
        empty.name = "  ".into();
        assert_eq!(checked_field(empty), Err(PatronRefusal::BadFieldName));
        let mut long = spec(FieldKind::TEXT);
        long.name = "x".repeat(MAX_NAME + 1);
        assert_eq!(checked_field(long), Err(PatronRefusal::BadFieldName));
    }

    #[test]
    fn a_list_needs_distinct_labels_within_the_limit() {
        let refused = Err(PatronRefusal::BadFieldOptions);
        assert_eq!(checked_field(spec(FieldKind::List(vec![]))), refused);
        assert_eq!(
            checked_field(spec(FieldKind::List(vec![option("A"), option(" A")]))),
            refused
        );
        assert_eq!(
            checked_field(spec(FieldKind::List(vec![option(" ")]))),
            refused
        );
        let many = (0..=MAX_OPTIONS).map(|n| option(&n.to_string())).collect();
        assert_eq!(checked_field(spec(FieldKind::List(many))), refused);
    }

    #[test]
    fn a_text_value_is_trimmed_bounded_and_empty_is_none() {
        assert_eq!(
            checked_value(ExtraValue::Text(" 12 ".into())),
            Ok(Some(ExtraValue::Text("12".into())))
        );
        assert_eq!(checked_value(ExtraValue::Text("  ".into())), Ok(None));
        assert_eq!(
            checked_value(ExtraValue::Text("x".repeat(MAX_TEXT_VALUE + 1))),
            Err(ExtraProblem::Invalid)
        );
    }

    #[test]
    fn kinds_compare_by_sort_not_options() {
        assert!(FieldKind::List(vec![]).same_sort(&FieldKind::List(vec![option("A")])));
        assert!(!FieldKind::TEXT.same_sort(&FieldKind::DATE));
    }

    #[test]
    fn a_value_is_written_in_the_format_of_its_field() {
        let text = |text: &str| ExtraValue::Text(text.to_owned());
        let code = FieldKind::Text(TextFormat::PostalCode);
        assert_eq!(
            code.written(text(" 45000000 ")),
            Ok(Some(text("45000-000")))
        );
        assert_eq!(code.written(text(" ")), Ok(None));
        assert_eq!(code.written(text("450")), Err(ExtraProblem::Format));
        let day = ExtraValue::Date(Date::constant(2027, 1, 1));
        assert_eq!(code.written(day.clone()), Err(ExtraProblem::Invalid));
        let past = DateRange::new(None, Some(Date::constant(2026, 12, 31))).unwrap();
        assert_eq!(
            FieldKind::Date(past).written(day.clone()),
            Err(ExtraProblem::Format)
        );
        assert_eq!(FieldKind::DATE.written(day.clone()), Ok(Some(day)));
    }
}
