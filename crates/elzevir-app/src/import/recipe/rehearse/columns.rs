// SPDX-License-Identifier: GPL-3.0-or-later
//! What keeps the values of each column from their destination, counted while
//! the rehearsal reads the member (ADR 0036, step 5b; spec
//! `import-recipe.md`, "Column diagnosis and declared cleaning", point 6).
//!
//! Counts, forms and row numbers only: never a cell and never a header, so
//! the patron member is diagnosed like any other.
use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use serde::Serialize;

use super::super::clean::{Clean, Form, Step, date_form, identifier_form};
use super::super::clean::{takes_date, takes_identifier};
use super::super::patrons::{Choice, PatronMapping};
use super::super::project::{CopyNumbers, item_fields};
use super::super::{Column, Decision, IGNORE, LINK, Member, PENDING, PRESERVE, TITLE};
use super::super::{item_field, patron_rows};
use super::{filled, item_values_fit};
use crate::import::sheet::DescriptionMapping;

/// How often something was seen, and where first.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// Times seen.
    pub count: u64,
    /// First logical row, counting the header as 1.
    pub first: u64,
}

/// How often one form was seen, and where first.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormCount {
    /// How the value is written.
    pub form: Form,
    /// Values written so.
    pub count: u64,
    /// First logical row, counting the header as 1.
    pub first: u64,
}

/// What one step would leave refused, for a column without a step.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepLeft {
    /// The step, by the name the CLI and Staff use.
    pub step: &'static str,
    /// Values that would still be refused.
    pub refused: u64,
}

/// The diagnosis of one column.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ColumnCount {
    /// 1-based member.
    pub member: usize,
    /// 1-based column of that member.
    pub position: usize,
    /// The destination, when the column has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The declared cleaning step, by the name the CLI and Staff use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clean: Option<&'static str>,
    /// Whether a row needs a value here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// Nonblank values, after `separator`.
    pub values: u64,
    /// Rows without a value here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blank: Option<Found>,
    /// Values with surrounding whitespace that the recipe keeps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spaced: Option<Found>,
    /// Values the destination cannot take, each looked at alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<Found>,
    /// Cells with more than one value for a field that takes one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub several: Option<Found>,
    /// How the values are written, before cleaning.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub forms: Vec<FormCount>,
    /// Values the declared step rewrote.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleaned: Option<Found>,
    /// Values the destination would refuse without the declared step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused_before: Option<Found>,
    /// How the values are written after the declared step.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub forms_after: Vec<FormCount>,
    /// Without a step, those that would leave fewer refused values.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepLeft>,
}

fn hit(found: &mut Option<Found>, row: u64) {
    found
        .get_or_insert(Found {
            count: 0,
            first: row,
        })
        .count += 1;
}

/// How the destination looks at one value.
enum Check<'r> {
    /// No destination.
    Free,
    /// The description, with a title beside it when the column is another.
    Description {
        mapping: DescriptionMapping,
        title: bool,
    },
    Item(&'static str),
    /// The column that numbers the copies of a title, with any number of
    /// values.
    Copies,
    Patron {
        target: &'r str,
        enrolled: Option<Date>,
    },
    Map(&'r BTreeMap<String, i64>),
}

impl Check<'_> {
    /// Whether the destination takes these values of one row.
    fn admits(&self, values: &[String]) -> bool {
        match self {
            Self::Free | Self::Copies => true,
            Self::Description {
                mapping,
                title: true,
            } => mapping.accepts_values([values]),
            Self::Description { mapping, .. } => {
                let title = ["x".to_owned()];
                mapping.accepts_values([title.as_slice(), values])
            }
            Self::Item(field) => item_values_fit(field, values),
            Self::Patron { target, enrolled } => values
                .iter()
                .all(|value| patron_rows::admits(target, value, *enrolled)),
            Self::Map(map) => values.iter().all(|value| map.contains_key(value)),
        }
    }

    fn admits_one(&self, value: &str) -> bool {
        self.admits(std::slice::from_ref(&value.to_owned()))
    }
}

/// What the row's own checks already said, so that a row they accepted is
/// not looked at again value by value.
#[derive(Clone, Copy, Default)]
pub(super) struct Accepted {
    /// The description checks accepted the title row.
    pub description: bool,
    /// The patron checks accepted the registration.
    pub patron: bool,
}

struct State<'r> {
    count: ColumnCount,
    index: usize,
    column: &'r Column,
    check: Check<'r>,
    /// Whether `separator` splits the cell where it is read.
    splits: bool,
    form: Option<fn(&str) -> Form>,
    before: BTreeMap<Form, Found>,
    after: BTreeMap<Form, Found>,
    /// Each step on offer and the refused values it would leave.
    left: Vec<(Clean, u64)>,
}

/// The columns of one member while it is read.
pub(super) struct Diagnosis<'r> {
    columns: &'r [Column],
    states: Vec<State<'r>>,
}

/// Where the decisions of a member send its columns.
pub(super) enum Side<'r> {
    /// The subject.
    Titles(&'r [Decision]),
    /// The item member.
    Copies(&'r [Decision]),
    /// The patron member.
    Patrons(&'r PatronMapping),
    /// A member read only for its keys or links.
    Keys,
}

impl<'r> Diagnosis<'r> {
    /// The columns of member `number` with a destination or in a key, which
    /// `referenced` adds to for keys that other members refer to.
    pub(super) fn new(
        number: usize,
        member: &'r Member,
        side: &Side<'r>,
        referenced: impl Iterator<Item = &'r [usize]>,
    ) -> Self {
        let primary: BTreeSet<usize> = member.primary_key.iter().flatten().copied().collect();
        let mut keys: BTreeSet<usize> = referenced.flatten().copied().collect();
        keys.extend(&primary);
        keys.extend(
            member
                .foreign_keys
                .iter()
                .flatten()
                .flat_map(|key| &key.columns),
        );
        let decisions = match side {
            Side::Titles(decisions) | Side::Copies(decisions) => *decisions,
            Side::Patrons(mapping) => mapping.columns.as_slice(),
            Side::Keys => &[],
        };
        let numbering = match side {
            Side::Titles(decisions) => {
                CopyNumbers::column(&item_fields(decisions), &member.columns)
            }
            _ => None,
        };
        let states = member
            .columns
            .iter()
            .enumerate()
            .filter_map(|(index, column)| {
                let target = decisions
                    .iter()
                    .find(|decision| decision.position == column.position)
                    .map(|decision| decision.target.as_str())
                    .filter(|target| !matches!(*target, PRESERVE | IGNORE | PENDING | LINK));
                let key = keys.contains(&column.position);
                if target.is_none() && !key {
                    return None;
                }
                Some(State::new(
                    ColumnCount {
                        member: number,
                        position: column.position,
                        target: target.map(str::to_owned),
                        clean: column.clean.map(|clean| Step::Clean(clean).name()),
                        required: primary.contains(&column.position)
                            || target.is_some_and(required),
                        values: 0,
                        blank: None,
                        spaced: None,
                        refused: None,
                        several: None,
                        forms: Vec::new(),
                        cleaned: None,
                        refused_before: None,
                        forms_after: Vec::new(),
                        steps: Vec::new(),
                    },
                    index,
                    column,
                    match target {
                        Some(_) if numbering.is_some_and(|(at, _)| at == index) => Check::Copies,
                        Some(target) => check(side, target),
                        None => Check::Free,
                    },
                    key,
                ))
            })
            .collect();
        Self {
            columns: &member.columns,
            states,
        }
    }

    /// Counts one decoded row; a row whose cells are all missing is left out.
    pub(super) fn observe(&mut self, row: u64, cells: &[String], accepted: Accepted) {
        let blank = self
            .columns
            .iter()
            .zip(cells)
            .all(|(column, cell)| parts(column, true, cell).next().is_none());
        if blank {
            return;
        }
        for state in &mut self.states {
            if let Some(cell) = cells.get(state.index) {
                state.observe(row, cell, accepted);
            }
        }
    }

    pub(super) fn finish(self) -> impl Iterator<Item = ColumnCount> {
        self.states.into_iter().map(State::finish)
    }
}

/// Destinations a row cannot leave blank.
fn required(target: &str) -> bool {
    matches!(
        target,
        TITLE | "cardnumber" | "surname" | "branch" | "category"
    )
}

fn check<'r>(side: &Side<'r>, target: &'r str) -> Check<'r> {
    if let Side::Patrons(mapping) = side {
        let map = match target {
            "branch" => &mapping.branch,
            "category" => &mapping.category,
            _ => {
                return Check::Patron {
                    target,
                    enrolled: mapping.enrolled,
                };
            }
        };
        return match map {
            Choice::Mapped(map) => Check::Map(&map.map),
            Choice::Fixed(_) | Choice::Pending(_) => Check::Free,
        };
    }
    if let Some(field) = item_field(target) {
        return Check::Item(field);
    }
    let title = target == TITLE;
    let names: Vec<String> = if title {
        vec![target.to_owned()]
    } else {
        vec![TITLE.to_owned(), target.to_owned()]
    };
    // A valid recipe names only targets the description compiles.
    DescriptionMapping::compile(&names)
        .map_or(Check::Free, |mapping| Check::Description { mapping, title })
}

/// The nonblank parts of a cell, before cleaning.
fn parts<'c>(column: &Column, splits: bool, cell: &'c str) -> impl Iterator<Item = &'c str> {
    let separator = column.separator.filter(|_| splits);
    let mut rest = Some(cell);
    std::iter::from_fn(move || {
        let text = rest?;
        let split = separator.and_then(|separator| text.split_once(separator));
        rest = split.map(|(_, tail)| tail);
        Some(split.map_or(text, |(head, _)| head))
    })
    .filter_map(move |part| filled(column, part))
}

impl<'r> State<'r> {
    fn new(
        count: ColumnCount,
        index: usize,
        column: &'r Column,
        check: Check<'r>,
        key: bool,
    ) -> Self {
        let target = count.target.as_deref();
        let dates = target.is_some_and(takes_date) || matches!(column.clean, Some(Clean::Date(_)));
        let form: Option<fn(&str) -> Form> = if dates {
            Some(date_form)
        } else if target.is_some_and(takes_identifier)
            || column.clean == Some(Clean::Identifier)
            || (key && target.is_none())
        {
            Some(identifier_form)
        } else {
            None
        };
        let left = match (&column.clean, target) {
            (None, Some(target)) => Clean::ALL
                .into_iter()
                .filter(|clean| clean.fits(target))
                .map(|clean| (clean, 0))
                .collect(),
            _ => Vec::new(),
        };
        Self {
            // Keys and patron fields read the whole cell.
            splits: matches!(
                check,
                Check::Description { .. } | Check::Item(_) | Check::Copies
            ),
            count,
            index,
            column,
            check,
            form,
            before: BTreeMap::new(),
            after: BTreeMap::new(),
            left,
        }
    }

    fn observe(&mut self, row: u64, cell: &str, accepted: Accepted) {
        let accepted = match self.check {
            Check::Free | Check::Copies => true,
            Check::Description { .. } => accepted.description,
            Check::Patron { .. } | Check::Map(_) => accepted.patron,
            Check::Item(_) => false,
        };
        let column = self.column;
        let mut values = Vec::new();
        let mut fit = true;
        for raw in parts(column, self.splits, cell) {
            let value = match column.clean {
                Some(clean) => clean.apply(raw),
                None => raw.into(),
            };
            let fits = accepted || self.check.admits_one(&value);
            self.count(row, raw, &value, fits);
            fit &= fits;
            values.push(value.into_owned());
        }
        if values.is_empty() {
            hit(&mut self.count.blank, row);
        } else if !accepted && fit && values.len() > 1 && !self.check.admits(&values) {
            hit(&mut self.count.several, row);
        }
    }

    /// Counts one value, `raw` before and `value` after the declared step.
    fn count(&mut self, row: u64, raw: &str, value: &str, fits: bool) {
        let count = &mut self.count;
        count.values += 1;
        if value.trim() != value {
            hit(&mut count.spaced, row);
        }
        if !fits {
            hit(&mut count.refused, row);
            for (clean, left) in &mut self.left {
                let cleaned = clean.apply(raw);
                if cleaned == raw || !self.check.admits_one(&cleaned) {
                    *left += 1;
                }
            }
        }
        if let Some(form) = self.form {
            let add = |forms: &mut BTreeMap<Form, Found>, value| {
                let found = forms.entry(form(value)).or_insert(Found {
                    count: 0,
                    first: row,
                });
                found.count += 1;
            };
            add(&mut self.before, raw);
            if self.column.clean.is_some() {
                add(&mut self.after, value);
            }
        }
        if self.column.clean.is_some() {
            if value != raw {
                hit(&mut count.cleaned, row);
            }
            let fitted = if value == raw {
                fits
            } else {
                self.check.admits_one(raw)
            };
            if !fitted {
                hit(&mut count.refused_before, row);
            }
        }
    }

    fn finish(self) -> ColumnCount {
        let mut count = self.count;
        count.forms = listed(self.before);
        count.forms_after = listed(self.after);
        if let Some(refused) = count.refused {
            count.steps = self
                .left
                .into_iter()
                .filter(|(_, left)| *left < refused.count)
                .map(|(clean, refused)| StepLeft {
                    step: Step::Clean(clean).name(),
                    refused,
                })
                .collect();
        }
        count
    }
}

fn listed(forms: BTreeMap<Form, Found>) -> Vec<FormCount> {
    forms
        .into_iter()
        .map(|(form, Found { count, first })| FormCount { form, count, first })
        .collect()
}
