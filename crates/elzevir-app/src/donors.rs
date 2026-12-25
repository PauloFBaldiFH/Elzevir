// SPDX-License-Identifier: GPL-3.0-or-later
//! The donors of the library, as commands and a read port
//! (docs/specs/acquisitions/gifts.md, items 1 to 14).
//!
//! The rules of one donor are pure, in [`elzevir_domain::acquisitions::donor`]. A command is
//! never logged whole: [`DonorCommand::audited`] is what `audit_log` keeps, with no name,
//! address or contact, so erasing a donor leaves no copy behind (item 14).

use elzevir_domain::acquisitions::donor::{Donor, DonorDetails, DonorKind, DonorRefusal};
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::staff::StaffId;

/// A donor's number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DonorId(pub i64);

/// The most donors a page of the list has (item 15).
pub const PAGE_SIZE: usize = 50;

/// What staff ask about a donor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DonorCommand {
    /// Registers a donor.
    Add {
        /// The donor.
        donor: Donor,
        /// Whether another donor may have the same name (item 5).
        same_name: bool,
        /// The library's day.
        today: Date,
    },
    /// Changes a donor.
    Edit {
        /// Which.
        id: DonorId,
        /// The version read.
        row_version: i64,
        /// The change.
        donor: DonorEdit,
        /// Whether another donor may have the same name (item 5).
        same_name: bool,
    },
    /// Erases the donor's data; the donor stays, without a name (item 10).
    Erase {
        /// Which.
        id: DonorId,
        /// The version read.
        row_version: i64,
    },
    /// Deletes a donor registered by mistake (item 8).
    Delete {
        /// Which.
        id: DonorId,
        /// The version read.
        row_version: i64,
    },
}

/// A change of a donor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DonorEdit {
    /// The whole donor, also when a person turns out to be a patron.
    Whole(Donor),
    /// Only the notes, for a donor who is a patron (item 4).
    Notes(String),
}

/// What `audit_log` keeps of a [`DonorCommand`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DonorAudit {
    /// The donor changed; none when it was registered, whose number is in its History.
    pub donor: Option<DonorId>,
}

impl DonorCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add { .. } => "gifts.add_donor",
            Self::Edit { .. } => "gifts.edit_donor",
            Self::Erase { .. } => "gifts.erase_donor",
            Self::Delete { .. } => "gifts.delete_donor",
        }
    }

    /// The donor it changes; none for a new one.
    #[must_use]
    pub const fn donor(&self) -> Option<DonorId> {
        match self {
            Self::Add { .. } => None,
            Self::Edit { id, .. } | Self::Erase { id, .. } | Self::Delete { id, .. } => Some(*id),
        }
    }

    /// What the audit log keeps: the donor's number, never the data.
    #[must_use]
    pub const fn audited(&self) -> DonorAudit {
        DonorAudit {
            donor: self.donor(),
        }
    }
}

/// What a donor command returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DonorOutput {
    /// The donor registered or changed.
    Saved(DonorId),
    /// The donor's data is gone.
    Erased(DonorId),
    /// The donor is gone.
    Deleted(DonorId),
}

impl DonorOutput {
    /// The donor it is about.
    #[must_use]
    pub const fn donor(self) -> DonorId {
        match self {
            Self::Saved(id) | Self::Erased(id) | Self::Deleted(id) => id,
        }
    }
}

/// Why a donor command is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DonorChangeRefusal {
    /// A rule of the donor alone.
    #[error(transparent)]
    Invalid(#[from] DonorRefusal),
    /// There is no such donor.
    #[error("there is no donor {}", .0.0)]
    Unknown(DonorId),
    /// The donor changed since it was read.
    #[error("the donor changed since it was read")]
    Stale,
    /// The donor's data was erased (item 10).
    #[error("the donor's data was erased")]
    Erased,
    /// No patron on file has the card number.
    #[error("no patron has this card number")]
    NoCardholder,
    /// The patron is already this donor (item 4).
    #[error("the patron is already donor {}", .0.0)]
    AlreadyDonor(DonorId),
    /// Another donor of the same kind has the name (item 5).
    #[error("donor {} has the same name", .0.0)]
    SameName(DonorId),
    /// Only the notes were sent for a donor who is not a patron.
    #[error("the donor is not a patron")]
    NotAPatron,
    /// Entries name the donor (item 8).
    #[error("{entries} entries name the donor")]
    HasEntries {
        /// How many.
        entries: u32,
    },
}

impl DonorChangeRefusal {
    /// The message staff read.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Invalid(DonorRefusal::NameMissing) => "donor-error-name",
            Self::Invalid(DonorRefusal::TooLong(_)) => "donor-error-too-long",
            Self::Invalid(DonorRefusal::BadEmail) => "donor-error-email",
            Self::Invalid(DonorRefusal::InstitutionWithCard) => "donor-error-institution-card",
            Self::Invalid(DonorRefusal::DataBesidesCard) => "donor-error-besides-card",
            Self::Unknown(_) => "donor-error-unknown",
            Self::Stale | Self::NotAPatron => "donor-error-stale",
            Self::Erased => "donor-error-erased",
            Self::NoCardholder => "donor-error-no-cardholder",
            Self::AlreadyDonor(_) => "donor-error-already",
            Self::SameName(_) => "donor-error-same-name",
            Self::HasEntries { .. } => "donor-error-has-entries",
        }
    }
}

/// Failure to read or change the donors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DonorsError {
    /// The command is refused.
    #[error(transparent)]
    Refused(#[from] DonorChangeRefusal),
    /// The writer is busy.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("donors unavailable: {0}")]
    Unavailable(String),
}

/// Who a stored donor is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredIdentity {
    /// Someone the library knows only as a donor.
    Own(DonorDetails),
    /// A patron, read from the patron's own record.
    Patron {
        /// Which.
        patron: PatronId,
        /// The card number.
        cardnumber: String,
        /// The whole name, address and contact.
        details: DonorDetails,
    },
    /// Nobody any more: the data was erased, or the patron anonymized.
    Erased(DonorKind),
}

impl StoredIdentity {
    /// The kind of the donor.
    #[must_use]
    pub const fn kind(&self) -> DonorKind {
        match self {
            Self::Own(details) => details.kind,
            Self::Patron { .. } => DonorKind::Person,
            Self::Erased(kind) => *kind,
        }
    }
}

/// A donor on file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredDonor {
    /// Its number.
    pub id: DonorId,
    /// Its version.
    pub row_version: i64,
    /// Who it is.
    pub identity: StoredIdentity,
    /// The library's notes.
    pub notes: String,
    /// The day it was registered.
    pub created_on: Date,
}

/// Who a line of the list names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DonorName {
    /// The donor's name.
    Known(String),
    /// A patron, whom the reader of the list may not see (item 9).
    Patron,
    /// Nobody any more.
    Erased,
}

/// A line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DonorLine {
    /// Its number.
    pub id: DonorId,
    /// Person or institution.
    pub kind: DonorKind,
    /// Its name.
    pub name: DonorName,
}

/// What the list asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DonorQuery {
    /// Any part of the name, or the number; empty for all.
    pub text: String,
    /// The account the patrons among them are named for, only those it sees (item 9); none
    /// for one who may not see patrons.
    pub names_for: Option<StaffId>,
    /// The page, from 0.
    pub page: usize,
}

/// A page of the list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DonorPage {
    /// Its lines.
    pub lines: Vec<DonorLine>,
    /// How many donors the query finds.
    pub total: usize,
}

/// The lines `query` finds among every donor, by name and then by number, those without a
/// name last (item 15). Pure: the store reads the donors and this chooses.
#[must_use]
pub fn found(mut lines: Vec<DonorLine>, query: &DonorQuery) -> DonorPage {
    let folded = crate::listing::sort_key;
    let text = folded(query.text.trim());
    if !query.text.trim().is_empty() {
        let number = query.text.trim().parse::<i64>().ok();
        lines.retain(|line| {
            number == Some(line.id.0)
                || matches!(&line.name, DonorName::Known(name)
                    if !text.is_empty() && folded(name).contains(&text))
        });
    }
    lines.sort_by_cached_key(|line| match &line.name {
        DonorName::Known(name) => (0, folded(name), line.id),
        DonorName::Patron => (1, String::new(), line.id),
        DonorName::Erased => (2, String::new(), line.id),
    });
    let total = lines.len();
    DonorPage {
        lines: lines
            .into_iter()
            .skip(query.page.saturating_mul(PAGE_SIZE))
            .take(PAGE_SIZE)
            .collect(),
        total,
    }
}

/// The donors on file.
pub trait Donors: Send + Sync {
    /// The page of the list `query` asks for.
    ///
    /// # Errors
    /// [`DonorsError::Unavailable`] when storage fails.
    fn donors(&self, query: &DonorQuery) -> Result<DonorPage, DonorsError>;

    /// The donor `id`; `None` when there is none.
    ///
    /// # Errors
    /// [`DonorsError::Unavailable`] when storage fails.
    fn donor(&self, id: DonorId) -> Result<Option<StoredDonor>, DonorsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`DonorsError`] when it is refused or storage fails.
    fn change_donor(
        &self,
        actor: StaffId,
        command: DonorCommand,
    ) -> Result<DonorOutput, DonorsError>;
}

#[cfg(test)]
mod tests {
    use elzevir_domain::acquisitions::donor::DonorForm;
    use jiff::civil::date;

    use super::*;

    fn line(id: i64, name: Option<&str>) -> DonorLine {
        DonorLine {
            id: DonorId(id),
            kind: DonorKind::Person,
            name: name.map_or(DonorName::Erased, |name| DonorName::Known(name.to_owned())),
        }
    }

    fn numbers(lines: Vec<DonorLine>, text: &str) -> Vec<i64> {
        let query = DonorQuery {
            text: text.to_owned(),
            ..DonorQuery::default()
        };
        found(lines, &query)
            .lines
            .iter()
            .map(|line| line.id.0)
            .collect()
    }

    #[test]
    fn the_list_is_by_name_and_found_by_any_part_or_number() {
        let lines = || {
            vec![
                line(1, None),
                line(2, Some("Zélia Fictícia")),
                line(3, Some("ágata Fictícia")),
                line(4, Some("Escola 2")),
                DonorLine {
                    name: DonorName::Patron,
                    ..line(5, None)
                },
            ]
        };
        assert_eq!(numbers(lines(), ""), [3, 4, 2, 5, 1]);
        assert_eq!(numbers(lines(), " FICTICIA "), [3, 2]);
        assert_eq!(numbers(lines(), "2"), [4, 2]);
        assert_eq!(numbers(lines(), "1"), [1]);
        // Only punctuation finds nothing, not everything.
        assert_eq!(numbers(lines(), "!"), [0; 0]);
    }

    #[test]
    fn a_page_has_fifty_and_says_how_many_there_are() {
        let lines = (1..=51).map(|id| line(id, Some("Ana"))).collect::<Vec<_>>();
        let page = |page| {
            let query = DonorQuery {
                page,
                ..DonorQuery::default()
            };
            let found = found(lines.clone(), &query);
            (found.lines.len(), found.total)
        };
        assert_eq!(page(0), (50, 51));
        assert_eq!(page(1), (1, 51));
        assert_eq!(page(2), (0, 51));
    }

    #[test]
    fn the_log_keeps_the_number_and_no_data() {
        let donor = DonorForm {
            name: "Ana Fictícia".to_owned(),
            email: "ana@example.org".to_owned(),
            ..DonorForm::default()
        }
        .checked()
        .unwrap();
        let logged = |command: DonorCommand| serde_json::to_string(&command.audited()).unwrap();
        let edited = DonorCommand::Edit {
            id: DonorId(7),
            row_version: 1,
            donor: DonorEdit::Whole(donor.clone()),
            same_name: false,
        };
        assert_eq!(logged(edited), r#"{"donor":7}"#);
        let added = DonorCommand::Add {
            donor,
            same_name: false,
            today: date(2027, 1, 2),
        };
        assert_eq!(logged(added), r#"{"donor":null}"#);
    }
}
