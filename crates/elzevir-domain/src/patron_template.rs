// SPDX-License-Identifier: GPL-3.0-or-later
//! The template of the desk form of a patron: the order of its fields, in sections, and the
//! library's names, helps and starting values
//! (docs/specs/circulation/patron-form.md, items 15 to 24). What is required, folded or left
//! out is in [`crate::patron_form::PatronForm`].

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::patron::PatronFieldId;
use crate::patron_form::{FieldDemand, FormField, PatronForm};

/// The most sections a template has.
pub const MAX_SECTIONS: usize = 40;
/// The longest name of a section or of a field, in characters.
pub const MAX_NAME: usize = 80;
/// The longest help, in characters.
pub const MAX_HELP: usize = 500;

/// A field of the desk form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum TemplateEntry {
    /// The card number.
    CardNumber,
    /// The surname.
    Surname,
    /// A field the library may require, fold or leave out.
    Own(FormField),
    /// The branch.
    Branch,
    /// The category.
    Category,
    /// The end of the enrolment.
    Expires,
    /// An additional field of the library.
    Extra(PatronFieldId),
}

/// A name that is no field of the desk form.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the patron form has no field {0}")]
pub struct NoSuchEntry(pub String);

/// The prefix of an additional field's name, before its number.
const EXTRA: &str = "extra:";

impl TemplateEntry {
    /// The fields of the program in the order of the original form.
    pub const PROGRAM: [Self; 15] = [
        Self::CardNumber,
        Self::Surname,
        Self::Own(FormField::FirstName),
        Self::Own(FormField::PreferredName),
        Self::Own(FormField::Cpf),
        Self::Own(FormField::ExternalId),
        Self::Own(FormField::DateOfBirth),
        Self::Own(FormField::Email),
        Self::Own(FormField::SecondEmail),
        Self::Own(FormField::Phone),
        Self::Own(FormField::Address),
        Self::Branch,
        Self::Category,
        Self::Expires,
        Self::Own(FormField::StaffNote),
    ];

    /// The field's name, as the form posts it and the store keeps it.
    #[must_use]
    pub fn name(self) -> String {
        self.to_string()
    }

    /// The field called `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        if let Some(number) = name.strip_prefix(EXTRA) {
            return number.parse().ok().map(|id| Self::Extra(PatronFieldId(id)));
        }
        Self::PROGRAM
            .into_iter()
            .find(|entry| entry.to_string() == name)
    }

    /// Whether the program's field may start with a value: one of no single person
    /// (item 21). An additional field says it in its registry.
    #[must_use]
    pub const fn may_start(self) -> bool {
        matches!(
            self,
            Self::Own(FormField::Phone | FormField::Address | FormField::StaffNote)
        )
    }
}

impl fmt::Display for TemplateEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CardNumber => f.write_str("cardnumber"),
            Self::Surname => f.write_str("surname"),
            Self::Own(field) => f.write_str(field.name()),
            Self::Branch => f.write_str("branch"),
            Self::Category => f.write_str("category"),
            Self::Expires => f.write_str("expires"),
            Self::Extra(id) => write!(f, "{EXTRA}{}", id.0),
        }
    }
}

impl TryFrom<String> for TemplateEntry {
    type Error = NoSuchEntry;

    fn try_from(name: String) -> Result<Self, NoSuchEntry> {
        Self::from_name(&name).ok_or(NoSuchEntry(name))
    }
}

impl From<TemplateEntry> for String {
    fn from(entry: TemplateEntry) -> Self {
        entry.to_string()
    }
}

/// What a field starts with in the form of a new patron.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatronStart {
    /// What the form holds: a text, a date in ISO form, or the number of an option.
    Text(String),
    /// Today's date.
    Today,
}

/// A field in the template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateRow {
    /// Which one.
    pub entry: TemplateEntry,
    /// The library's own name.
    pub label: Option<String>,
    /// A short text under the field.
    pub help: Option<String>,
    /// What it starts with.
    pub starting: Option<PatronStart>,
    /// How much the category asks for it; none as in the Standard template, where the
    /// library's choices say it (items 17 and 26).
    pub demand: Option<FieldDemand>,
}

impl TemplateRow {
    /// The field as the original form has it.
    #[must_use]
    pub const fn new(entry: TemplateEntry) -> Self {
        Self {
            entry,
            label: None,
            help: None,
            starting: None,
            demand: None,
        }
    }
}

/// A part of the form, with a heading when it has a name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplatePart {
    /// Its name; empty for no heading.
    pub name: String,
    /// Its fields, in order.
    pub rows: Vec<TemplateRow>,
}

/// The template of the desk form.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatronTemplate {
    /// Its sections, in order.
    pub sections: Vec<TemplatePart>,
}

/// Why a template cannot be kept as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum PatronTemplateProblem {
    /// More sections than it may have, or none.
    #[error("a template has from 1 to {MAX_SECTIONS} sections")]
    Sections,
    /// The name of a section is too long or has a character that is no text.
    #[error("the name of a section is not valid")]
    SectionName,
    /// The library's name of this field.
    #[error("the name of {0} is not valid")]
    Label(TemplateEntry),
    /// The help of this field.
    #[error("the help of {0} is not valid")]
    Help(TemplateEntry),
    /// The starting value of this field.
    #[error("{0} cannot start with this value")]
    Starting(TemplateEntry),
    /// How much this field is asked for, which its template cannot say.
    #[error("the template cannot ask {0} this way")]
    Demand(TemplateEntry),
    /// The same field twice.
    #[error("{0} is in the template twice")]
    Twice(TemplateEntry),
}

impl PatronTemplate {
    /// The form as the program brings it, with the additional fields `extras` in the order
    /// given (items 5, 11 and 15).
    #[must_use]
    pub fn original(extras: &[PatronFieldId]) -> Self {
        Self::default().completed(extras)
    }

    /// What the template asks, over `standard`, the library's choices (item 26).
    #[must_use]
    pub fn asked(&self, standard: PatronForm) -> PatronForm {
        standard.with(|field| self.row(TemplateEntry::Own(field))?.demand)
    }

    /// Every field of the template, in order.
    pub fn rows(&self) -> impl Iterator<Item = &TemplateRow> {
        self.sections.iter().flat_map(|section| &section.rows)
    }

    /// What the template says of `entry`.
    #[must_use]
    pub fn row(&self, entry: TemplateEntry) -> Option<&TemplateRow> {
        self.rows().find(|row| row.entry == entry)
    }

    /// The template with every field of the form: one that it lacks goes to the end of the
    /// last section, and an additional field that is not in `extras` leaves (item 19).
    #[must_use]
    pub fn completed(mut self, extras: &[PatronFieldId]) -> Self {
        for section in &mut self.sections {
            section.rows.retain(|row| match row.entry {
                TemplateEntry::Extra(id) => extras.contains(&id),
                _ => true,
            });
        }
        let missing: Vec<_> = TemplateEntry::PROGRAM
            .into_iter()
            .chain(extras.iter().copied().map(TemplateEntry::Extra))
            .filter(|entry| self.row(*entry).is_none())
            .map(TemplateRow::new)
            .collect();
        match self.sections.last_mut() {
            Some(last) => last.rows.extend(missing),
            None => self.sections.push(TemplatePart {
                name: String::new(),
                rows: missing,
            }),
        }
        self
    }

    /// The template as it is kept: texts trimmed, and the empty ones gone. Whether a
    /// starting value fits an additional field is for who reads the registry to say.
    ///
    /// # Errors
    ///
    /// [`PatronTemplateProblem`] for the first thing that cannot be kept.
    pub fn checked(mut self) -> Result<Self, PatronTemplateProblem> {
        if self.sections.is_empty() || self.sections.len() > MAX_SECTIONS {
            return Err(PatronTemplateProblem::Sections);
        }
        let mut seen = BTreeSet::new();
        for section in &mut self.sections {
            let typed = &section.name;
            section.name =
                text(typed, MAX_NAME, PatronTemplateProblem::SectionName)?.unwrap_or_default();
            for row in &mut section.rows {
                let entry = row.entry;
                if !seen.insert(entry.name()) {
                    return Err(PatronTemplateProblem::Twice(entry));
                }
                let fits = match (row.demand, entry) {
                    (None, _) => true,
                    (Some(demand), TemplateEntry::Own(field)) => demand.fits(field),
                    (Some(_), _) => false,
                };
                if !fits {
                    return Err(PatronTemplateProblem::Demand(entry));
                }
                let typed = row.label.take().unwrap_or_default();
                row.label = text(&typed, MAX_NAME, PatronTemplateProblem::Label(entry))?;
                // An additional field has its own name.
                if row.label.is_some() && matches!(entry, TemplateEntry::Extra(_)) {
                    return Err(PatronTemplateProblem::Label(entry));
                }
                let typed = row.help.take().unwrap_or_default();
                row.help = text(&typed, MAX_HELP, PatronTemplateProblem::Help(entry))?;
                if let Some(PatronStart::Text(typed)) = &mut row.starting {
                    *typed = typed.trim().to_owned();
                }
                row.starting
                    .take_if(|starting| *starting == PatronStart::Text(String::new()));
            }
        }
        Ok(self)
    }
}

/// `typed` without the blanks around it, none when nothing is left; `problem` for one over
/// `most` characters or with a control character.
fn text(
    typed: &str,
    most: usize,
    problem: PatronTemplateProblem,
) -> Result<Option<String>, PatronTemplateProblem> {
    let text = typed.trim();
    if text.chars().count() > most || text.chars().any(char::is_control) {
        return Err(problem);
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIFT: PatronFieldId = PatronFieldId(7);
    const COURSE: PatronFieldId = PatronFieldId(3);

    fn names(template: &PatronTemplate) -> Vec<Vec<String>> {
        let sections = template.sections.iter();
        sections
            .map(|section| section.rows.iter().map(|row| row.entry.name()).collect())
            .collect()
    }

    fn of(sections: &[(&str, &[TemplateEntry])]) -> PatronTemplate {
        PatronTemplate {
            sections: sections
                .iter()
                .map(|(name, entries)| TemplatePart {
                    name: (*name).to_owned(),
                    rows: entries.iter().copied().map(TemplateRow::new).collect(),
                })
                .collect(),
        }
    }

    #[test]
    fn every_field_has_a_name_of_its_own() {
        let mut seen = BTreeSet::new();
        for entry in TemplateEntry::PROGRAM
            .into_iter()
            .chain([TemplateEntry::Extra(SHIFT)])
        {
            assert!(seen.insert(entry.name()));
            assert_eq!(TemplateEntry::from_name(&entry.name()), Some(entry));
        }
        for field in FormField::ALL {
            assert!(TemplateEntry::PROGRAM.contains(&TemplateEntry::Own(field)));
        }
        assert_eq!(TemplateEntry::from_name("extra:x"), None);
        assert_eq!(TemplateEntry::from_name("mobile_number"), None);
    }

    #[test]
    fn the_original_form_is_one_part_without_a_heading() {
        let original = PatronTemplate::original(&[SHIFT, COURSE]);
        assert_eq!(original.sections.len(), 1);
        assert_eq!(original.sections[0].name, "");
        let fields = &names(&original)[0];
        assert_eq!(fields[..3], ["cardnumber", "surname", "first_name"]);
        assert_eq!(fields[14..], ["staff_note", "extra:7", "extra:3"]);
    }

    #[test]
    fn no_field_falls_out_and_a_deleted_one_leaves() {
        let kept = of(&[
            (
                "School",
                &[TemplateEntry::Extra(COURSE), TemplateEntry::Category],
            ),
            ("Person", &[TemplateEntry::Surname]),
        ]);
        let whole = kept.completed(&[SHIFT]);
        let fields = names(&whole);
        assert_eq!(fields[0], ["category"]);
        assert_eq!(fields[1][..2], ["surname", "cardnumber"]);
        assert_eq!(fields[1].last().unwrap(), "extra:7");
        assert_eq!(whole.rows().count(), TemplateEntry::PROGRAM.len() + 1);
    }

    #[test]
    fn texts_are_trimmed_and_bounded() {
        let mut template = PatronTemplate::original(&[COURSE]);
        template.sections[0].name = " Person ".to_owned();
        template.sections[0].rows[0].label = Some(" Number ".to_owned());
        template.sections[0].rows[1].help = Some("  ".to_owned());
        template.sections[0].rows[9].starting = Some(PatronStart::Text(" ".to_owned()));
        let kept = template.clone().checked().unwrap();
        assert_eq!(kept.sections[0].name, "Person");
        assert_eq!(kept.sections[0].rows[0].label.as_deref(), Some("Number"));
        assert_eq!(kept.sections[0].rows[1].help, None);
        assert_eq!(kept.sections[0].rows[9].starting, None);

        let refused = |change: fn(&mut TemplatePart)| {
            let mut wrong = template.clone();
            change(&mut wrong.sections[0]);
            wrong.checked().unwrap_err()
        };
        assert_eq!(
            refused(|section| section.name = "x".repeat(MAX_NAME + 1)),
            PatronTemplateProblem::SectionName
        );
        assert_eq!(
            refused(|section| section.rows[1].help = Some("x".repeat(MAX_HELP + 1))),
            PatronTemplateProblem::Help(TemplateEntry::Surname)
        );
        assert_eq!(
            refused(|section| section.rows[15].label = Some("Other".to_owned())),
            PatronTemplateProblem::Label(TemplateEntry::Extra(COURSE))
        );
        assert_eq!(
            refused(|section| section.rows.push(TemplateRow::new(TemplateEntry::Branch))),
            PatronTemplateProblem::Twice(TemplateEntry::Branch)
        );
        assert_eq!(
            PatronTemplate::default().checked().unwrap_err(),
            PatronTemplateProblem::Sections
        );
    }
}
