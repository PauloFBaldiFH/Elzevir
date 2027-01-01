// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing many patrons at once, with a preview, a number and an undoing
//! (docs/specs/circulation/patron-batches.md; evolution roadmap item W2-23; ADR 0026,
//! decision 10).

use std::collections::BTreeMap;

use elzevir_domain::catalog::BranchId;
use elzevir_domain::category_ages::AgeSide;
use elzevir_domain::patron::{PatronCategoryId, PatronFieldId, PatronFieldOptionId, PatronId};
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patron_fields::{ExtraProblem, ExtraValue, FieldKind, PatronFieldLine, checked_value};
use crate::patrons::{PatronCommand, PatronDesk, PatronDeskError, PatronOutput, PatronRefusal};
use crate::staff::StaffId;

/// Most card numbers of a typed list (item 5).
pub const MAX_LIST: usize = 1_000;

/// Most patrons of one batch (item 7).
pub const MAX_PATRONS: usize = 20_000;

/// Most patrons of one slice, which is one transaction of the writer (item 3).
pub const SLICE: usize = 500;

/// Patrons the preview shows (item 8).
pub const SAMPLE: usize = 50;

/// Rows on a page of the list of batches and of the patrons of one (items 14 and 17).
pub const BATCH_PAGE: usize = 50;

/// The number of an operation over many entities (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BatchId(pub i64);

/// What a batch changes in each patron: one thing (item 21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatronChange {
    /// The end of the enrolment (item 12).
    Expires(Date),
    /// The category, with what comes from it (item 22).
    Category(NewCategory),
    /// The patron's own library (item 23).
    Branch(BranchId),
    /// One additional field (item 24).
    Field(NewValue),
}

/// A change of category, with what each patron takes from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewCategory {
    /// The category.
    pub category: PatronCategoryId,
    /// The end of the enrolment it gives from the day of the change, when it is taken.
    pub expires: Option<Date>,
    /// Whether the notices become a copy of the category's.
    pub notices: bool,
    /// The category registrations wait in: a batch accepts none of them.
    pub waiting: Option<PatronCategoryId>,
}

/// The value given to one additional field, or none to leave it empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewValue {
    /// The field.
    pub field: PatronFieldId,
    /// The value that takes the place of every other.
    pub value: Option<ExtraValue>,
}

/// Why a patron is left as they are (items 22 and 24).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Obstacle {
    /// The field is for another category.
    OtherCategory,
    /// The registration waits for acceptance.
    Waiting,
    /// The patron has a guarantor, and the new category never has them.
    Guarantor,
}

/// What a batch does with one patron (item 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// The value goes from the first to the second, as they are stored.
    Changes(String, String),
    /// The patron already has the value.
    AlreadyRight,
    /// The patron does not have the value and cannot take it.
    LeftOut(Obstacle),
}

/// The value of a patron as a batch of a change of category keeps it: a part the change
/// does not touch is `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryValue {
    /// The category.
    pub category: PatronCategoryId,
    /// The end of the enrolment.
    pub expires: Option<Date>,
    /// The notices, as the store writes them.
    pub notices: Option<serde_json::Value>,
}

/// One value of an additional field as a batch keeps it: the number of an option, or the
/// text of any other field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HeldValue {
    /// The option of a list.
    Option(PatronFieldOptionId),
    /// A text, or a date as `YYYY-MM-DD`.
    Text(String),
}

impl From<&ExtraValue> for HeldValue {
    fn from(value: &ExtraValue) -> Self {
        match value {
            ExtraValue::Text(text) => Self::Text(text.clone()),
            ExtraValue::Date(day) => Self::Text(day.to_string()),
            ExtraValue::Option(option) => Self::Option(*option),
        }
    }
}

impl PatronChange {
    /// What the change does with a patron whose value is `current`, given what stands in
    /// the way of it. The preview and the writer both ask here.
    #[must_use]
    pub fn decide(&self, current: &str, obstacle: Option<Obstacle>) -> Decision {
        let Some(wanted) = self.wanted(current) else {
            return Decision::AlreadyRight;
        };
        match obstacle {
            Some(obstacle) => Decision::LeftOut(obstacle),
            None => Decision::Changes(current.to_owned(), wanted),
        }
    }

    /// The value after, or `None` when `current` is right already.
    fn wanted(&self, current: &str) -> Option<String> {
        let other = |wanted: String| (wanted != current).then_some(wanted);
        match self {
            Self::Expires(day) => other(day.to_string()),
            Self::Branch(branch) => other(branch.0.to_string()),
            Self::Category(new) => {
                // The store wrote `current`; what cannot be read is left alone.
                let mut value: CategoryValue = serde_json::from_str(current).ok()?;
                if value.category == new.category {
                    return None;
                }
                value.category = new.category;
                value.expires = new.expires;
                serde_json::to_string(&value).ok()
            }
            Self::Field(new) => {
                let held: Vec<HeldValue> = new.value.iter().map(HeldValue::from).collect();
                other(serde_json::to_string(&held).ok()?)
            }
        }
    }
}

/// The value as a batch may give it to many patrons (item 24).
///
/// # Errors
/// [`PatronRefusal::BadExtra`] when the field takes no such value, cannot be empty, or
/// takes a value of one patron only.
pub fn checked_new_value(
    field: &PatronFieldLine,
    value: Option<ExtraValue>,
) -> Result<NewValue, PatronRefusal> {
    let bad = |problem| Err(PatronRefusal::BadExtra(field.id, problem));
    if field.spec.unique {
        return bad(ExtraProblem::Taken);
    }
    let value = match value.map(checked_value).transpose() {
        Ok(value) => value.flatten(),
        Err(problem) => return bad(problem),
    };
    let fits = match (&value, &field.spec.kind) {
        (None, _) if field.spec.required => return bad(ExtraProblem::Missing),
        (None, _)
        | (Some(ExtraValue::Text(_)), FieldKind::Text)
        | (Some(ExtraValue::Date(_)), FieldKind::Date) => true,
        (Some(ExtraValue::Option(chosen)), FieldKind::List(options)) => {
            options.iter().any(|option| option.id == Some(*chosen))
        }
        _ => false,
    };
    if fits {
        Ok(NewValue {
            field: field.id,
            value,
        })
    } else {
        bad(ExtraProblem::Invalid)
    }
}

/// A write on the batches of patrons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatronBatchCommand {
    /// Opens a batch in the register, which gives its number: every slice names it, so the
    /// audit log does too.
    Open {
        /// How many patrons the whole batch is for.
        asked: u32,
        /// The change.
        change: PatronChange,
        /// When.
        at: Timestamp,
    },
    /// One slice of the change (item 3).
    Change {
        /// The batch.
        batch: BatchId,
        /// The patrons of this slice, at most [`SLICE`].
        patrons: Vec<PatronId>,
        /// Whether it is the last slice.
        last: bool,
        /// When.
        at: Timestamp,
    },
    /// One slice of the undoing of a batch, over the rows not touched yet (items 18 to 20).
    Undo {
        /// The batch.
        batch: BatchId,
        /// When.
        at: Timestamp,
    },
}

impl PatronBatchCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Open { .. } => "patrons.open_batch",
            Self::Change { .. } => "patrons.change_batch",
            Self::Undo { .. } => "patrons.undo_batch",
        }
    }

    /// The batch a slice names, and whether it undoes it; none for the opening.
    #[must_use]
    pub const fn batch(&self) -> Option<(BatchId, bool)> {
        match self {
            Self::Open { .. } => None,
            Self::Change { batch, .. } => Some((*batch, false)),
            Self::Undo { batch, .. } => Some((*batch, true)),
        }
    }
}

/// What one slice did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchSlice {
    /// The batch.
    pub batch: BatchId,
    /// The patrons it changed.
    pub changed: Vec<PatronId>,
    /// How many it left as they were: already right, left out, gone, or changed since.
    pub left: usize,
    /// Whether the batch, or its undoing, has ended.
    pub finished: bool,
}

/// How the patrons of a batch are chosen (item 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// Card numbers, as typed or scanned.
    Cards(Vec<String>),
    /// The patrons another page sends, by the numbers of their records (item 5).
    Patrons(Vec<PatronId>),
    /// Every patron the filter finds.
    Filter(PatronFilter),
}

/// A filter of patrons; what is filled adds up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronFilter {
    /// Only this category.
    pub category: Option<PatronCategoryId>,
    /// Only this branch.
    pub branch: Option<BranchId>,
    /// The enrolment ends on this day or later.
    pub expires_from: Option<Date>,
    /// The enrolment ends on this day or earlier.
    pub expires_to: Option<Date>,
    /// Outside the ages of their category, on this side, on the day of the preview
    /// (category-ages.md, item 12).
    pub ages: Option<AgeSide>,
    /// The category new registrations wait in, left out unless `category` names it
    /// (item 6). It is the library's, not the form's, so alone it chooses nobody.
    pub waiting: Option<PatronCategoryId>,
}

impl PatronFilter {
    /// Whether nothing is filled, which never means every patron.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.category.is_none()
            && self.branch.is_none()
            && self.expires_from.is_none()
            && self.expires_to.is_none()
            && self.ages.is_none()
    }
}

/// The card numbers of a typed list, each once, in the order typed.
#[must_use]
pub fn typed_cards(text: &str) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    text.split_whitespace()
        .filter(|number| seen.insert(*number))
        .map(str::to_owned)
        .collect()
}

/// Why a choice is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ChoiceRefusal {
    /// No card number, or a filter with nothing filled.
    #[error("nothing was chosen")]
    Empty,
    /// More card numbers than a list takes.
    #[error("{0} card numbers, more than a list takes")]
    ListTooLong(usize),
    /// More patrons than a batch takes.
    #[error("{0} patrons, more than a batch takes")]
    TooMany(usize),
}

/// The choice, when it can be read.
///
/// # Errors
/// [`ChoiceRefusal::Empty`], [`ChoiceRefusal::ListTooLong`], or [`ChoiceRefusal::TooMany`].
pub fn checked_choice(choice: Choice) -> Result<Choice, ChoiceRefusal> {
    match &choice {
        Choice::Cards(cards) if cards.is_empty() => Err(ChoiceRefusal::Empty),
        Choice::Cards(cards) if cards.len() > MAX_LIST => {
            Err(ChoiceRefusal::ListTooLong(cards.len()))
        }
        Choice::Patrons(patrons) if patrons.is_empty() => Err(ChoiceRefusal::Empty),
        Choice::Patrons(patrons) if patrons.len() > MAX_PATRONS => {
            Err(ChoiceRefusal::TooMany(patrons.len()))
        }
        Choice::Filter(filter) if filter.is_empty() => Err(ChoiceRefusal::Empty),
        Choice::Cards(_) | Choice::Patrons(_) | Choice::Filter(_) => Ok(choice),
    }
}

/// One patron in a preview or in a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedPatron {
    /// The patron.
    pub patron: PatronId,
    /// Card number.
    pub cardnumber: String,
    /// Surname.
    pub surname: String,
    /// First name.
    pub first_name: Option<String>,
    /// The value before, as stored.
    pub before: String,
    /// The value after, as stored.
    pub after: String,
    /// The value the patron has, when it changed since the batch or the one before cannot
    /// come back (items 19 and 26).
    pub since: Option<String>,
}

/// What a change would do, with nothing written (item 8).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preview {
    /// The patrons that would change, by surname and first name.
    pub changing: Vec<PatronId>,
    /// How many already have the value.
    pub right: usize,
    /// How many are left as they are, by reason.
    pub left_out: BTreeMap<Obstacle, usize>,
    /// The card numbers of the list that are nobody's.
    pub not_found: Vec<String>,
    /// How many of the patrons another page sent were anonymized or deleted.
    pub gone: usize,
    /// How many of the patrons that would change are outside the ages of the new category
    /// (category-ages.md, item 6).
    pub outside_ages: usize,
    /// The first [`SAMPLE`] patrons that would change.
    pub sample: Vec<ChangedPatron>,
}

/// How a batch or its undoing stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRow {
    /// Its number.
    pub id: BatchId,
    /// What it changed.
    pub change: PatronChange,
    /// Who asked, while the account exists.
    pub author: Option<String>,
    /// When it began.
    pub started_at: Timestamp,
    /// Whether every slice ended (item 4).
    pub finished: bool,
    /// How many patrons it was asked for.
    pub asked: u64,
    /// How many it changed.
    pub changed: u64,
    /// When it was undone and by whom.
    pub undone: Option<(Timestamp, Option<String>)>,
}

/// One batch with a page of its patrons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchPage {
    /// The batch.
    pub batch: BatchRow,
    /// The patrons of the page.
    pub patrons: Vec<ChangedPatron>,
    /// How many patrons the batch still names.
    pub total: usize,
    /// How many the undoing would give their value back to (item 19).
    pub to_undo: usize,
    /// How many hold another value now, or were left so by the undoing.
    pub changed_since: usize,
}

/// The batches of patrons, as the screens read them.
pub trait PatronBatches: Send + Sync {
    /// What `change` would do with the patrons of `choice` that `actor` sees, on `day`, which
    /// the ages are of (items 5 to 9; staff-profiles.md, item 42c).
    ///
    /// # Errors
    /// [`PatronDeskError`] when storage fails; the inner refusal for a choice with more
    /// patrons than a batch takes.
    fn preview(
        &self,
        actor: StaffId,
        choice: &Choice,
        change: &PatronChange,
        day: Date,
    ) -> Result<Result<Preview, ChoiceRefusal>, PatronDeskError>;

    /// How many of `patrons` the daily run would anonymize if their enrolment ended before it
    /// looks: they have nothing open, and were not active after `cutoff` (item 8a).
    ///
    /// # Errors
    /// [`PatronDeskError`] when storage fails.
    fn would_be_anonymized(
        &self,
        patrons: &[PatronId],
        cutoff: Date,
    ) -> Result<usize, PatronDeskError>;

    /// Page `page` (from 1) of the batches, the latest first, and how many there are.
    ///
    /// # Errors
    /// [`PatronDeskError`] when storage fails.
    fn batches(&self, page: usize) -> Result<(Vec<BatchRow>, usize), PatronDeskError>;

    /// What each batch did to this patron: the change, and the values before and after.
    ///
    /// # Errors
    /// [`PatronDeskError`] when storage fails.
    fn changes_of(
        &self,
        patron: PatronId,
    ) -> Result<Vec<(BatchId, PatronChange, String, String)>, PatronDeskError>;

    /// One batch, with page `page` (from 1) of its patrons; `None` when there is none.
    ///
    /// # Errors
    /// [`PatronDeskError`] when storage fails.
    fn batch(&self, id: BatchId, page: usize) -> Result<Option<BatchPage>, PatronDeskError>;
}

/// Changes `patrons`, slice by slice, each sent after the one before ended, so that the
/// desk waits for a slice and not for the batch (item 3). `None` when there is nobody.
///
/// # Errors
/// [`PatronDeskError`] when a slice is not written; the ones before it stay, under the same
/// batch (item 4).
pub fn change_all(
    desk: &dyn PatronDesk,
    actor: StaffId,
    patrons: &[PatronId],
    change: PatronChange,
    at: Timestamp,
) -> Result<Option<BatchId>, PatronDeskError> {
    let mut send = |command| one_slice(desk, actor, command);
    Ok(send_all(patrons, change, at, &mut send)?.map(|(batch, _)| batch))
}

/// The slices of [`change_all`], each given to `send`; the batch and how many patrons it
/// changed.
///
/// # Errors
/// The one `send` gives; the slices before it stay.
pub fn send_all(
    patrons: &[PatronId],
    change: PatronChange,
    at: Timestamp,
    send: &mut dyn FnMut(PatronBatchCommand) -> Result<BatchSlice, PatronDeskError>,
) -> Result<Option<(BatchId, usize)>, PatronDeskError> {
    let asked = u32::try_from(patrons.len()).unwrap_or(u32::MAX);
    if patrons.is_empty() {
        return Ok(None);
    }
    let batch = send(PatronBatchCommand::Open { asked, change, at })?.batch;
    let mut changed = 0;
    let slices = patrons.len().div_ceil(SLICE);
    for (slice, number) in patrons.chunks(SLICE).zip(1..) {
        let command = PatronBatchCommand::Change {
            batch,
            patrons: slice.to_vec(),
            last: number == slices,
            at,
        };
        changed += send(command)?.changed.len();
    }
    Ok(Some((batch, changed)))
}

/// Undoes a batch, slice by slice; how many patrons got their value back (items 18 to 20).
///
/// # Errors
/// [`PatronDeskError`] when a slice is refused or not written; the ones before it stay.
pub fn undo_all(
    desk: &dyn PatronDesk,
    actor: StaffId,
    batch: BatchId,
    at: Timestamp,
) -> Result<usize, PatronDeskError> {
    let mut undone = 0;
    loop {
        let done = one_slice(desk, actor, PatronBatchCommand::Undo { batch, at })?;
        undone += done.changed.len();
        if done.finished {
            return Ok(undone);
        }
    }
}

fn one_slice(
    desk: &dyn PatronDesk,
    actor: StaffId,
    command: PatronBatchCommand,
) -> Result<BatchSlice, PatronDeskError> {
    match desk.apply(actor, PatronCommand::Batch(command))? {
        PatronOutput::Batch(slice) => Ok(slice),
        _ => Err(PatronDeskError::Unavailable(
            "the writer answered with another result".to_owned(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_patron_changes_once() {
        let change = PatronChange::Expires(date(2027, 12, 31));
        let Decision::Changes(before, after) = change.decide("2026-12-31", None) else {
            panic!("no change");
        };
        assert_eq!(
            (before.as_str(), after.as_str()),
            ("2026-12-31", "2027-12-31")
        );
        assert_eq!(change.decide(&after, None), Decision::AlreadyRight);
    }

    /// Item 22: who is in the category is right already; the others take what was asked and
    /// nothing else, unless something stands in the way.
    #[test]
    fn a_category_moves_with_what_it_gives() {
        let change = PatronChange::Category(NewCategory {
            category: PatronCategoryId(2),
            expires: Some(date(2027, 12, 22)),
            notices: false,
            waiting: None,
        });
        let pupil = r#"{"category":1,"expires":"2026-12-31","notices":null}"#;
        let teacher = r#"{"category":2,"expires":"2026-12-31","notices":null}"#;
        assert_eq!(
            change.decide(pupil, None),
            Decision::Changes(
                pupil.to_owned(),
                r#"{"category":2,"expires":"2027-12-22","notices":null}"#.to_owned()
            )
        );
        assert_eq!(change.decide(teacher, None), Decision::AlreadyRight);
        assert_eq!(
            change.decide(teacher, Some(Obstacle::Guarantor)),
            Decision::AlreadyRight
        );
        assert_eq!(
            change.decide(pupil, Some(Obstacle::Guarantor)),
            Decision::LeftOut(Obstacle::Guarantor)
        );
    }

    fn class(kind: FieldKind) -> PatronFieldLine {
        PatronFieldLine {
            id: PatronFieldId(7),
            spec: crate::patron_fields::PatronFieldSpec {
                name: "Class".to_owned(),
                kind,
                repeatable: false,
                unique: false,
                required: false,
                categories: Vec::new(),
                opac_shown: false,
                searchable: false,
                printed_on_cards: false,
            },
            patrons: 0,
        }
    }

    /// Item 24: an option and a text that looks like its number are not the same value.
    #[test]
    fn a_field_takes_one_value_in_place_of_every_other() {
        let list = class(FieldKind::List(vec![crate::patron_fields::FieldOption {
            id: Some(PatronFieldOptionId(5)),
            label: "7A".to_owned(),
        }]));
        let five = ExtraValue::Option(PatronFieldOptionId(5));
        let change = PatronChange::Field(checked_new_value(&list, Some(five.clone())).unwrap());
        assert_eq!(change.decide("[5]", None), Decision::AlreadyRight);
        for current in ["[]", "[4,5]", r#"["5"]"#] {
            assert_eq!(
                change.decide(current, None),
                Decision::Changes(current.to_owned(), "[5]".to_owned())
            );
        }
        let empty = PatronChange::Field(checked_new_value(&list, None).unwrap());
        assert_eq!(empty.decide("[]", None), Decision::AlreadyRight);

        let refused = |field: &PatronFieldLine, value, problem| {
            assert_eq!(
                checked_new_value(field, value),
                Err(PatronRefusal::BadExtra(PatronFieldId(7), problem))
            );
        };
        let other = ExtraValue::Option(PatronFieldOptionId(6));
        refused(&list, Some(other), ExtraProblem::Invalid);
        refused(&class(FieldKind::Text), Some(five), ExtraProblem::Invalid);
        let long = ExtraValue::Text("x".repeat(256));
        refused(&class(FieldKind::Text), Some(long), ExtraProblem::Invalid);
        let mut required = class(FieldKind::Text);
        required.spec.required = true;
        let blank = ExtraValue::Text(" ".to_owned());
        refused(&required, Some(blank), ExtraProblem::Missing);
        required.spec.unique = true;
        let text = ExtraValue::Text("7A".to_owned());
        refused(&required, Some(text), ExtraProblem::Taken);
    }

    #[test]
    fn a_list_keeps_each_number_once_in_its_order() {
        assert_eq!(typed_cards(" 7\r\n3\t7\n\n1 "), ["7", "3", "1"]);
        assert!(typed_cards(" \n").is_empty());
    }

    #[test]
    fn nothing_chosen_is_not_everybody() {
        assert_eq!(
            checked_choice(Choice::Cards(Vec::new())),
            Err(ChoiceRefusal::Empty)
        );
        assert_eq!(
            checked_choice(Choice::Filter(PatronFilter::default())),
            Err(ChoiceRefusal::Empty)
        );
        let long = vec!["1".to_owned(); MAX_LIST + 1];
        assert_eq!(
            checked_choice(Choice::Cards(long)),
            Err(ChoiceRefusal::ListTooLong(MAX_LIST + 1))
        );
        assert_eq!(
            checked_choice(Choice::Patrons(Vec::new())),
            Err(ChoiceRefusal::Empty)
        );
        assert_eq!(
            checked_choice(Choice::Patrons(vec![PatronId(1); MAX_PATRONS + 1])),
            Err(ChoiceRefusal::TooMany(MAX_PATRONS + 1))
        );
        let filter = Choice::Filter(PatronFilter {
            expires_to: Some(date(2026, 12, 31)),
            ..PatronFilter::default()
        });
        assert_eq!(checked_choice(filter.clone()), Ok(filter));
    }
}
