// SPDX-License-Identifier: GPL-3.0-or-later
//! The rows of a recipe's patron member as registrations (ADR 0020, spec
//! `import-recipe.md`, "Writing patrons", points 3 and 5).
//!
//! A [`PatronProjector`] turns one decoded row into a [`ProjectedPatron`]
//! with the checks that need no store, or names why the row is refused. The
//! rehearsal counts these outcomes and the paged write writes them; neither
//! ever reports a cell.
use std::borrow::Cow;

use super::patrons::{BRANCH, CATEGORY, Choice, PatronMapping};
use super::project::identity;
use super::rehearse::present;
use super::{Column, Member};
use crate::patrons::{PatronField, PatronFields, PatronRefusal, ReadingHistory, checked_patron};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Cpf, PatronCategoryId};
use jiff::civil::Date;
use serde::Serialize;

/// Longest external id, in bytes, as in a registration plan.
pub const MAX_EXTERNAL_ID_BYTES: usize = 256;

/// Why a patron row is not written. Names the rule, never the value.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PatronReason {
    /// A key column is missing.
    Key,
    /// The key repeats an earlier row's key.
    DuplicateKey,
    /// The external id is longer than [`MAX_EXTERNAL_ID_BYTES`] or holds a
    /// control character.
    ExternalId,
    /// The card number is missing or too long.
    Cardnumber,
    /// The surname is missing or too long.
    Surname,
    /// The first name is too long.
    FirstName,
    /// The CPF has invalid check digits.
    Cpf,
    /// The date of birth is not a date or falls after enrolment.
    DateOfBirth,
    /// The e-mail address is too long or has no `@` between two parts.
    Email,
    /// The phone number is too long.
    Phone,
    /// The address is too long.
    Address,
    /// The expiry is not a date or falls before enrolment.
    Expires,
    /// The staff note is too long.
    StaffNote,
    /// The branch value is missing or not in its map; on a write preview,
    /// the branch does not exist.
    Branch,
    /// The category value is missing or not in its map; on a write preview,
    /// the category does not exist.
    Category,
    /// Another row of the set has the same card number.
    DuplicateCardnumber,
    /// Another row of the set has the same CPF.
    DuplicateCpf,
    /// On a write preview: another patron holds this card number, now or as
    /// a former card.
    CardnumberTaken,
    /// On a write preview: another patron holds this CPF.
    CpfTaken,
    /// On a write preview: the category has a required additional field,
    /// which no target fills.
    RequiredField,
}

impl PatronReason {
    /// The reason the registration writer's refusal stands for, if it is
    /// one a recipe row can meet.
    #[must_use]
    pub const fn of_refusal(refusal: &PatronRefusal) -> Option<Self> {
        Some(match refusal {
            PatronRefusal::BadField(field) => return Self::of(*field),
            PatronRefusal::UnknownBranch => Self::Branch,
            PatronRefusal::UnknownCategory => Self::Category,
            PatronRefusal::CardnumberTaken => Self::CardnumberTaken,
            PatronRefusal::CpfTaken => Self::CpfTaken,
            PatronRefusal::BadExtra(..) => Self::RequiredField,
            _ => return None,
        })
    }

    const fn of(field: PatronField) -> Option<Self> {
        Some(match field {
            PatronField::Cardnumber => Self::Cardnumber,
            PatronField::Surname => Self::Surname,
            PatronField::FirstName => Self::FirstName,
            PatronField::Cpf => Self::Cpf,
            // No target fills the preferred name, the external identifier or the second e-mail.
            PatronField::PreferredName | PatronField::ExternalId | PatronField::SecondEmail => {
                return None;
            }
            PatronField::DateOfBirth => Self::DateOfBirth,
            PatronField::Email => Self::Email,
            // No target fills the mobile number; its checks are the phone's.
            PatronField::Phone | PatronField::MobileNumber => Self::Phone,
            PatronField::Address => Self::Address,
            PatronField::Expires => Self::Expires,
            PatronField::StaffNote => Self::StaffNote,
        })
    }
}

/// One row of the patron member, ready for the registration writer.
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectedPatron {
    /// Logical row of the member, counting the header as 1.
    pub row: u64,
    /// The external id the row is matched by. Remains private.
    pub external_id: String,
    /// The registration, checked as the writer checks it.
    pub fields: PatronFields,
}

impl std::fmt::Debug for ProjectedPatron {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProjectedPatron")
            .field("row", &self.row)
            .finish_non_exhaustive()
    }
}

/// What one row of the patron member comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatronRow {
    /// Every cell is missing; the row describes no patron.
    Blank,
    /// The row is refused for this reason.
    Refused(PatronReason),
    /// The row is a registration.
    Patron(Box<ProjectedPatron>),
}

/// How a branch or category is read from a row.
enum Source<'r, T> {
    Fixed(T),
    Mapped {
        index: usize,
        map: &'r std::collections::BTreeMap<String, i64>,
    },
}

/// A complete patron mapping compiled against its member.
pub struct PatronProjector<'r> {
    columns: &'r [Column],
    key: &'r [usize],
    /// Zero-based column and the target it fills.
    fields: Vec<(usize, &'r str)>,
    branch: Source<'r, BranchId>,
    category: Source<'r, PatronCategoryId>,
    enrolled: Date,
}

impl<'r> PatronProjector<'r> {
    /// The projector of a valid mapping over its member; `None` while the
    /// mapping is a draft or the member has no key.
    #[must_use]
    pub fn new(mapping: &'r PatronMapping, member: &'r Member) -> Option<Self> {
        let key = member.primary_key.as_deref()?;
        let enrolled = mapping.enrolled?;
        mapping.agency.as_ref()?;
        let branch = source(&mapping.branch, BranchId)?;
        let category = source(&mapping.category, PatronCategoryId)?;
        let fields = mapping
            .columns
            .iter()
            .filter(|decision| {
                !matches!(decision.target.as_str(), BRANCH | CATEGORY)
                    && super::patrons::PATRON_TARGETS.contains(&decision.target.as_str())
            })
            .filter_map(|decision| Some((decision.position.checked_sub(1)?, &*decision.target)))
            .collect();
        Some(Self {
            columns: &member.columns,
            key,
            fields,
            branch,
            category,
            enrolled,
        })
    }

    /// Reads one decoded row of the member, `row` counting the header as 1.
    #[must_use]
    pub fn project(&self, row: u64, cells: &[String]) -> PatronRow {
        if self
            .columns
            .iter()
            .zip(cells)
            .all(|(column, cell)| present(column, cell).is_none())
        {
            return PatronRow::Blank;
        }
        match self.registration(cells) {
            Ok((external_id, fields)) => PatronRow::Patron(Box::new(ProjectedPatron {
                row,
                external_id,
                fields,
            })),
            Err(reason) => PatronRow::Refused(reason),
        }
    }

    /// The external id of a row: the key cell as read for a one-column key,
    /// the `[header, value]` pairs otherwise.
    #[must_use]
    pub fn external_id(&self, cells: &[String]) -> Option<String> {
        match self.key {
            [position] => {
                let index = position.checked_sub(1)?;
                present(self.columns.get(index)?, cells.get(index)?).map(Cow::into_owned)
            }
            key => identity(self.columns, key, cells),
        }
    }

    fn registration(&self, cells: &[String]) -> Result<(String, PatronFields), PatronReason> {
        let external_id = self.external_id(cells).ok_or(PatronReason::Key)?;
        if external_id.len() > MAX_EXTERNAL_ID_BYTES || external_id.chars().any(char::is_control) {
            return Err(PatronReason::ExternalId);
        }
        let mut fields = blank(
            self.read(&self.branch, cells, BranchId, PatronReason::Branch)?,
            self.read(
                &self.category,
                cells,
                PatronCategoryId,
                PatronReason::Category,
            )?,
            self.enrolled,
        );
        for &(index, target) in &self.fields {
            let (Some(column), Some(cell)) = (self.columns.get(index), cells.get(index)) else {
                continue;
            };
            let Some(value) = present(column, cell) else {
                continue;
            };
            fill(&mut fields, target, &value)?;
        }
        let fields = checked_patron(fields).map_err(|refusal| {
            // `checked_patron` refuses only fields, and of those only the ones a target fills.
            PatronReason::of_refusal(&refusal).unwrap_or(PatronReason::Cardnumber)
        })?;
        Ok((external_id, fields))
    }

    fn read<T: Copy>(
        &self,
        source: &Source<'_, T>,
        cells: &[String],
        make: fn(i64) -> T,
        reason: PatronReason,
    ) -> Result<T, PatronReason> {
        match source {
            Source::Fixed(id) => Ok(*id),
            Source::Mapped { index, map } => {
                let value = self
                    .columns
                    .get(*index)
                    .zip(cells.get(*index))
                    .and_then(|(column, cell)| present(column, cell))
                    .ok_or(reason)?;
                map.get(value.as_ref()).copied().map(make).ok_or(reason)
            }
        }
    }
}

/// Whether the registration takes this value of `target` when nothing else in
/// the row is wrong. Dates are compared with `enrolled` when it is known.
pub(super) fn admits(target: &str, value: &str, enrolled: Option<Date>) -> bool {
    let open = if target == "expires" {
        Date::MIN
    } else {
        Date::MAX
    };
    let mut fields = blank(BranchId(1), PatronCategoryId(1), enrolled.unwrap_or(open));
    "1".clone_into(&mut fields.cardnumber);
    "1".clone_into(&mut fields.surname);
    fill(&mut fields, target, value).is_ok() && checked_patron(fields).is_ok()
}

/// A registration with nothing filled but what every row has.
fn blank(branch: BranchId, category: PatronCategoryId, enrolled: Date) -> PatronFields {
    PatronFields {
        cardnumber: String::new(),
        surname: String::new(),
        first_name: None,
        preferred_name: None,
        second_email: None,
        external_id: None,
        cpf: None,
        date_of_birth: None,
        email: None,
        phone: None,
        mobile_number: None,
        address: None,
        branch,
        category,
        enrolled,
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    }
}

fn source<T>(choice: &Choice, make: fn(i64) -> T) -> Option<Source<'_, T>> {
    match choice {
        Choice::Pending(_) => None,
        Choice::Fixed(id) => Some(Source::Fixed(make(*id))),
        Choice::Mapped(map) => Some(Source::Mapped {
            index: map.column.checked_sub(1)?,
            map: &map.map,
        }),
    }
}

fn fill(fields: &mut PatronFields, target: &str, value: &str) -> Result<(), PatronReason> {
    let text = || Some(value.to_owned());
    match target {
        "cardnumber" => value.clone_into(&mut fields.cardnumber),
        "surname" => value.clone_into(&mut fields.surname),
        "first_name" => fields.first_name = text(),
        "cpf" => fields.cpf = Some(Cpf::parse(value).map_err(|_| PatronReason::Cpf)?),
        "email" => fields.email = text(),
        "phone" => fields.phone = text(),
        "address" => fields.address = text(),
        "date_of_birth" => {
            fields.date_of_birth = Some(value.parse().map_err(|_| PatronReason::DateOfBirth)?);
        }
        "expires" => fields.expires = Some(value.parse().map_err(|_| PatronReason::Expires)?),
        "staff_note" => fields.staff_note = text(),
        // The projector keeps only the targets above.
        _ => {}
    }
    Ok(())
}
