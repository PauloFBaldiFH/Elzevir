// SPDX-License-Identifier: GPL-3.0-or-later
//! What stops a patron from borrowing: the suspensions the system makes, and the
//! restrictions the staff place by their own decision
//! (docs/specs/circulation/suspension.md, items 14 to 21).

use elzevir_domain::patron::PatronId;
use elzevir_domain::suspension::{RestrictionKind, RestrictionOrigin, SuspensionEnd};
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::accounts::SendId;
use crate::discharges::DischargeId;

/// Most characters of a restriction type's name.
pub const MAX_TYPE_CHARS: usize = 100;

/// Most characters of a reason, and of the text the patron reads.
pub const MAX_REASON_CHARS: usize = 500;

/// A restriction placed by the staff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RestrictionId(pub i64);

/// A type of the library's register of restriction types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RestrictionTypeId(pub i64);

/// A restriction type as the library named it (Koha: `restriction_types`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestrictionType {
    /// Which type.
    pub id: RestrictionTypeId,
    /// Its name, as the desk shows it.
    pub name: String,
}

/// A change to the register of restriction types (item 14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestrictionTypeChange {
    /// A new type.
    Add {
        /// Its name.
        name: String,
    },
    /// Another name for a type; restrictions already placed keep the name they had.
    Rename {
        /// The type.
        id: RestrictionTypeId,
        /// Its new name.
        name: String,
    },
    /// The type is no longer offered; restrictions already placed keep its name.
    Remove {
        /// The type.
        id: RestrictionTypeId,
    },
}

impl RestrictionTypeChange {
    /// The change as stored: the name trimmed.
    ///
    /// # Errors
    ///
    /// [`RestrictionRefusal::BadTypeName`].
    pub fn checked(self) -> Result<Self, RestrictionRefusal> {
        let checked = |name: &str| {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > MAX_TYPE_CHARS {
                Err(RestrictionRefusal::BadTypeName)
            } else {
                Ok(name.to_owned())
            }
        };
        Ok(match self {
            Self::Add { name } => Self::Add {
                name: checked(&name)?,
            },
            Self::Rename { id, name } => Self::Rename {
                id,
                name: checked(&name)?,
            },
            remove @ Self::Remove { .. } => remove,
        })
    }
}

/// Restricts a patron by a decision of the staff (Koha: `AddDebarment` with `MANUAL` or a
/// type of the library).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestrictPatron {
    /// The patron.
    pub patron: PatronId,
    /// The type, when the library uses them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<RestrictionTypeId>,
    /// Why, for the staff.
    pub reason: String,
    /// What the patron reads in their own account, when the staff want to say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patron_text: Option<String>,
    /// The day the patron may borrow again; `None` until the staff lift it.
    pub until: Option<Date>,
    /// When, in the library's time zone.
    pub at: Zoned,
    /// The sending of the form, so that the same one sent twice restricts once
    /// (docs/specs/circulation/suspension.md, item 15a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<SendId>,
}

impl RestrictPatron {
    /// The request as stored: the texts trimmed, an empty text for the patron as none.
    ///
    /// # Errors
    ///
    /// A [`RestrictionRefusal`] for a missing or too long text, or a day that has come.
    pub fn checked(&self) -> Result<Self, RestrictionRefusal> {
        let patron_text = match self.patron_text.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(text) => Some(checked_text(text)?),
        };
        let today = self.at.date();
        if let Some(until) = self.until
            && until <= today
        {
            return Err(RestrictionRefusal::EndsAlready { until, today });
        }
        Ok(Self {
            reason: checked_text(&self.reason)?,
            patron_text,
            ..self.clone()
        })
    }
}

/// Lifts a restriction the staff placed (Koha: `DelDebarment`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiftManualRestriction {
    /// The patron.
    pub patron: PatronId,
    /// Which of their restrictions.
    pub restriction: RestrictionId,
    /// Why, for the staff.
    pub reason: String,
}

impl LiftManualRestriction {
    /// The request as stored: the reason trimmed.
    ///
    /// # Errors
    ///
    /// A [`RestrictionRefusal`] for a missing or too long reason.
    pub fn checked(&self) -> Result<Self, RestrictionRefusal> {
        Ok(Self {
            reason: checked_text(&self.reason)?,
            ..self.clone()
        })
    }
}

/// What the staff do with the restrictions of their own decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StaffRestrictionCommand {
    /// Restricts a patron (item 15).
    Place(RestrictPatron),
    /// Lifts one of these restrictions (item 18).
    Lift(LiftManualRestriction),
    /// Adds, renames or removes a type (item 14).
    ChangeType(RestrictionTypeChange),
}

impl StaffRestrictionCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Place(_) => "circ.restrict",
            Self::Lift(_) => "circ.lift_manual_restriction",
            Self::ChangeType(_) => "circ.change_restriction_type",
        }
    }
}

/// A text of a restriction, trimmed.
fn checked_text(text: &str) -> Result<String, RestrictionRefusal> {
    let text = text.trim();
    match text.chars().count() {
        0 => Err(RestrictionRefusal::ReasonRequired),
        length if length > MAX_REASON_CHARS => Err(RestrictionRefusal::TextTooLong { length }),
        _ => Ok(text.to_owned()),
    }
}

/// Why a restriction, its lifting or a change of the types was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RestrictionRefusal {
    /// The form was already sent, and the restriction it placed is still there.
    #[error("the form was already sent")]
    AlreadySent,
    /// No reason was written.
    #[error("a restriction, and lifting one, needs a reason")]
    ReasonRequired,
    /// A text is longer than [`MAX_REASON_CHARS`].
    #[error("the text has {length} characters, more than {MAX_REASON_CHARS}")]
    TextTooLong {
        /// How many characters it has.
        length: usize,
    },
    /// The restriction would hold on no day: it ends today or before.
    #[error("a restriction that ends on {until} stops nothing: today is {today}")]
    EndsAlready {
        /// The day asked for.
        until: Date,
        /// Today at the library.
        today: Date,
    },
    /// No such patron, or the patron was anonymized.
    #[error("no such patron")]
    UnknownPatron,
    /// The patron has no such restriction: another account lifted it, or it never was.
    #[error("the patron has no such restriction")]
    UnknownRestriction,
    /// It came with a closing, and only reversing the closing takes it off
    /// (docs/specs/circulation/discharge.md, item 14).
    #[error("the restriction holds until the closing is reversed")]
    OfClosing,
    /// The type is not in the register.
    #[error("no such restriction type")]
    UnknownType,
    /// The type's name is empty or longer than [`MAX_TYPE_CHARS`].
    #[error("a restriction type needs a name of 1 to {MAX_TYPE_CHARS} characters")]
    BadTypeName,
    /// Another type has this name, ignoring case.
    #[error("another restriction type has this name")]
    TypeTaken,
}

impl RestrictionRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::AlreadySent => "form-already-sent",
            Self::ReasonRequired => "restriction-error-reason",
            Self::TextTooLong { .. } => "restriction-error-long",
            Self::EndsAlready { .. } => "restriction-error-ended",
            Self::UnknownPatron => "patron-error-unknown",
            Self::UnknownRestriction => "restriction-error-gone",
            Self::OfClosing => "restriction-error-closing",
            Self::UnknownType => "restriction-type-error-unknown",
            Self::BadTypeName => "restriction-type-error-name",
            Self::TypeTaken => "restriction-type-error-taken",
        }
    }
}

/// A restriction of a patron that holds today.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldRestriction {
    /// Who or what made it.
    pub cause: RestrictionCause,
    /// When it ends.
    pub end: SuspensionEnd,
}

/// What made a restriction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestrictionCause {
    /// The system, by a rule; a patron has at most one of each kind.
    Rule(RuleRestriction),
    /// The staff, by their own decision (item 15).
    Staff(StaffRestriction),
    /// The closing of the record (docs/specs/circulation/discharge.md, item 14).
    Closing(ClosingRestriction),
}

/// The restriction a closing placed, which its reversal takes off (Koha: type `DISCHARGE`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosingRestriction {
    /// The statement.
    pub discharge: DischargeId,
    /// The day of the closing.
    pub since: Date,
    /// The login of the account that closed the record, while it exists.
    pub by: Option<String>,
}

/// A restriction a rule made, with what explains it (items 25 to 27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleRestriction {
    /// What made it.
    pub kind: RestrictionKind,
    /// The day it was made.
    pub since: Date,
    /// Why, with the values of the time; `None` when it was not recorded.
    pub origin: Option<RestrictionOrigin>,
}

/// A restriction the staff placed, as the desk sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffRestriction {
    /// Which restriction.
    pub id: RestrictionId,
    /// The name its type had when it was placed.
    pub type_name: Option<String>,
    /// Why, for the staff; none on a restriction that came from Koha without a comment.
    pub reason: Option<String>,
    /// What the patron reads in their own account.
    pub patron_text: Option<String>,
    /// The login of the account that placed it; none when it came from Koha or the account
    /// is gone.
    pub placed_by: Option<String>,
    /// The day it was placed.
    pub placed_on: Date,
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn asked(reason: &str, until: Option<Date>) -> RestrictPatron {
        RestrictPatron {
            patron: PatronId(1),
            kind: None,
            reason: reason.to_owned(),
            patron_text: Some("  ".to_owned()),
            until,
            at: "2026-12-21T23:30:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            send: None,
        }
    }

    #[test]
    fn a_restriction_needs_a_reason_and_a_day_still_to_come() {
        let kept = asked("  Danificou um livro ", Some(date(2026, 12, 22)))
            .checked()
            .unwrap();
        assert_eq!(kept.reason, "Danificou um livro");
        assert_eq!(kept.patron_text, None);
        assert_eq!(asked("x", None).checked().unwrap().until, None);
        assert_eq!(
            asked(" ", None).checked(),
            Err(RestrictionRefusal::ReasonRequired)
        );
        assert_eq!(
            asked(&"é".repeat(501), None).checked(),
            Err(RestrictionRefusal::TextTooLong { length: 501 })
        );
        // The library's day decides, not UTC's: it is still the 21st there.
        assert_eq!(
            asked("x", Some(date(2026, 12, 21))).checked(),
            Err(RestrictionRefusal::EndsAlready {
                until: date(2026, 12, 21),
                today: date(2026, 12, 21),
            })
        );
    }

    #[test]
    fn the_names_of_types_are_trimmed_and_bounded() {
        let add = |name: &str| {
            RestrictionTypeChange::Add {
                name: name.to_owned(),
            }
            .checked()
        };
        assert_eq!(
            add(" Conduta "),
            Ok(RestrictionTypeChange::Add {
                name: "Conduta".to_owned()
            })
        );
        assert_eq!(add(" "), Err(RestrictionRefusal::BadTypeName));
        assert_eq!(add(&"x".repeat(101)), Err(RestrictionRefusal::BadTypeName));
    }
}
