// SPDX-License-Identifier: GPL-3.0-or-later
//! The entries without a purchase, as commands and a read port
//! (docs/specs/acquisitions/gifts.md, items 17 to 26).
//!
//! The rules of an entry and of a title are pure, in
//! [`elzevir_domain::acquisitions::gift`]. Accepting a title makes its Items with the same
//! code as an order line's, so an Item given has nothing an Item bought has not.

use elzevir_domain::acquisitions::gift::{Destination, GiftKind, GiftRefusal, GiftTitle};
use elzevir_domain::catalog::{
    BranchId, CollectionId, InstanceId, ItemId, PolicyId, SublocationId,
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::accounts::SendId;
use crate::catalog::NewRecord;
use crate::donors::{DonorId, DonorName};
use crate::order_line_items::{ItemsRefusal, LineCopies};
use crate::staff::StaffId;

/// An entry's number, which the staff read on its page and its agreement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct GiftEntryId(pub i64);

/// A title of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct GiftTitleId(pub i64);

/// The entries one page of the list shows.
pub const PAGE_SIZE: usize = 50;

/// What an entry holds besides its titles (items 17 to 19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GiftEntry {
    /// Gift or exchange.
    pub kind: GiftKind,
    /// Who gave it; none for an anonymous gift.
    pub donor: Option<DonorId>,
    /// The branch that received it.
    pub branch: BranchId,
    /// The day it came.
    pub received_on: Date,
    /// The library's note. It is free text, which may name a person, so `audit_log` does
    /// not keep it (item 26).
    #[serde(default, skip_serializing)]
    pub note: String,
}

/// The record an accepted title is a copy of (item 22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AcceptedAs {
    /// One the catalog has.
    Stored(InstanceId),
    /// A new one, stored in the same write.
    New(Box<NewRecord>),
}

/// The acceptance of a title (item 22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acceptance {
    /// The title.
    pub title: GiftTitleId,
    /// The version the person read.
    pub row_version: i64,
    /// Its record.
    pub record: AcceptedAs,
    /// How many of its copies are accepted; the others stay waiting.
    pub accepted: u16,
    /// What the Items take.
    pub copies: LineCopies,
    /// The library's day.
    pub today: Date,
}

/// A change to the entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GiftCommand {
    /// Opens an entry.
    Create {
        /// What it holds.
        entry: GiftEntry,
        /// The library's day.
        today: Date,
        /// The sending of the form, so that the same one sent twice opens one entry
        /// (docs/specs/acquisitions/orders.md, item 29).
        #[serde(default)]
        send: Option<SendId>,
    },
    /// Changes what an entry holds.
    Edit {
        /// The entry.
        id: GiftEntryId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        entry: GiftEntry,
        /// The library's day.
        today: Date,
    },
    /// Deletes an entry none of whose titles was accepted.
    Delete {
        /// The entry.
        id: GiftEntryId,
        /// The version the person read.
        row_version: i64,
    },
    /// Writes down a title that came.
    AddTitle {
        /// The entry.
        entry: GiftEntryId,
        /// The title.
        title: GiftTitle,
        /// The sending of the form, so that the same one sent twice is done once
        /// (docs/specs/acquisitions/orders.md, item 29).
        #[serde(default)]
        send: Option<SendId>,
    },
    /// Corrects a title that waits for a decision or was refused.
    EditTitle {
        /// The entry, for the History.
        entry: GiftEntryId,
        /// The title.
        id: GiftTitleId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        title: GiftTitle,
    },
    /// Takes a title out of its entry, written down by mistake.
    RemoveTitle {
        /// The entry, for the History.
        entry: GiftEntryId,
        /// The title.
        id: GiftTitleId,
        /// The version the person read.
        row_version: i64,
    },
    /// Refuses a title, with where it goes.
    Refuse {
        /// The entry, for the History.
        entry: GiftEntryId,
        /// The title.
        id: GiftTitleId,
        /// The version the person read.
        row_version: i64,
        /// Where it goes.
        destination: Destination,
        /// The library's day.
        today: Date,
    },
    /// Accepts a title, waiting or refused before, and makes its Items.
    Accept {
        /// The entry, for the History.
        entry: GiftEntryId,
        /// The acceptance.
        acceptance: Box<Acceptance>,
    },
    /// Puts a decided title back to wait: a refused one, or an accepted one whose Items were
    /// all deleted.
    Reopen {
        /// The entry, for the History.
        entry: GiftEntryId,
        /// The title.
        id: GiftTitleId,
        /// The version the person read.
        row_version: i64,
    },
}

impl GiftCommand {
    /// The audit kind.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Create { .. } => "gifts.create",
            Self::Edit { .. } => "gifts.edit",
            Self::Delete { .. } => "gifts.delete",
            Self::AddTitle { .. } => "gifts.add_title",
            Self::EditTitle { .. } => "gifts.edit_title",
            Self::RemoveTitle { .. } => "gifts.remove_title",
            Self::Refuse { .. } => "gifts.refuse",
            Self::Accept { .. } => "gifts.accept",
            Self::Reopen { .. } => "gifts.reopen",
        }
    }

    /// The entry it changes; none for a new one, whose number comes with the answer.
    #[must_use]
    pub const fn entry(&self) -> Option<GiftEntryId> {
        match self {
            Self::Create { .. } => None,
            Self::Edit { id, .. } | Self::Delete { id, .. } => Some(*id),
            Self::AddTitle { entry, .. }
            | Self::EditTitle { entry, .. }
            | Self::RemoveTitle { entry, .. }
            | Self::Refuse { entry, .. }
            | Self::Accept { entry, .. }
            | Self::Reopen { entry, .. } => Some(*entry),
        }
    }
}

/// What a command did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GiftOutput {
    /// The entry, new or changed.
    Saved(GiftEntryId),
    /// The entry is gone.
    Deleted(GiftEntryId),
    /// A title of the entry changed.
    TitleSaved(GiftEntryId, GiftTitleId),
    /// A title of the entry was accepted.
    Accepted(Box<Accepted>),
}

/// An accepted title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    /// Its entry.
    pub entry: GiftEntryId,
    /// The title.
    pub title: GiftTitleId,
    /// Its record.
    pub instance: InstanceId,
    /// The Items made.
    pub items: Vec<ItemId>,
}

impl GiftOutput {
    /// The entry it is about.
    #[must_use]
    pub fn entry(&self) -> GiftEntryId {
        match self {
            Self::Saved(id) | Self::Deleted(id) | Self::TitleSaved(id, _) => *id,
            Self::Accepted(accepted) => accepted.entry,
        }
    }
}

/// Why a change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum GiftChangeRefusal {
    /// A rule of the entry or of the title.
    #[error(transparent)]
    Invalid(#[from] GiftRefusal),
    /// The form was already sent, and the title is in the entry (orders.md, item 29).
    #[error("the form was already sent")]
    AlreadySent,
    /// The form was already sent, and this is the entry it opened (orders.md, item 29).
    #[error("the form was already sent")]
    AlreadyOpened(GiftEntryId),
    /// There is no such entry.
    #[error("there is no entry {}", .0.0)]
    UnknownEntry(GiftEntryId),
    /// The entry has no such title.
    #[error("the entry has no such title")]
    UnknownTitle,
    /// Someone else changed it since it was read.
    #[error("it changed since it was read")]
    Stale,
    /// There is no such donor.
    #[error("there is no such donor")]
    UnknownDonor,
    /// The donor's data was erased, so a new entry cannot name it.
    #[error("the donor's data was erased")]
    ErasedDonor,
    /// There is no such branch.
    #[error("there is no such branch")]
    UnknownBranch,
    /// The entry has as many titles as it takes.
    #[error("the entry is full")]
    TooManyTitles,
    /// The title was accepted, so it is a book of the library now.
    #[error("the title was accepted")]
    AlreadyAccepted,
    /// The title already waits for a decision.
    #[error("the title already waits")]
    AlreadyWaiting,
    /// Titles of the entry were accepted, so it is not deleted.
    #[error("{titles} titles were accepted")]
    HasAccepted {
        /// How many.
        titles: u32,
    },
    /// Items made from the title are still in the catalog.
    #[error("{items} Items are still in the catalog")]
    HasItems {
        /// How many.
        items: u32,
    },
    /// There is no such record.
    #[error("there is no such record")]
    UnknownRecord,
    /// The catalog refused the new record.
    #[error("the record was refused")]
    RecordRefused,
    /// The author typed is no authority of the catalog, where the library has who catalogs
    /// choose one (docs/specs/catalog/quality-rules.md, item 37).
    #[error("the author is not an authority of the catalog")]
    AuthorNotInCatalog,
    /// A rule of the Items.
    #[error("the items were refused")]
    Items(ItemsRefusal),
}

impl GiftChangeRefusal {
    /// The message staff read.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Invalid(GiftRefusal::TooLong(_)) => "gift-error-too-long",
            Self::Invalid(GiftRefusal::NotYet) => "gift-error-not-yet",
            Self::Invalid(GiftRefusal::ExchangeWithoutDonor) => "gift-error-exchange",
            Self::Invalid(GiftRefusal::TitleMissing) => "gift-error-title",
            Self::Invalid(GiftRefusal::Copies) => "gift-error-copies",
            Self::AlreadySent | Self::AlreadyOpened(_) => "form-already-sent",
            Self::UnknownEntry(_) => "gift-error-entry-gone",
            Self::UnknownTitle => "gift-error-title-gone",
            Self::Stale => "gift-error-stale",
            Self::UnknownDonor => "gift-error-donor-unknown",
            Self::ErasedDonor => "gift-error-donor-erased",
            Self::UnknownBranch => "gift-error-branch",
            Self::TooManyTitles => "gift-error-full",
            Self::AlreadyAccepted => "gift-error-accepted",
            Self::AlreadyWaiting => "gift-error-waiting",
            Self::HasAccepted { .. } => "gift-error-has-accepted",
            Self::HasItems { .. } => "gift-error-has-items",
            Self::UnknownRecord => "gift-error-record-gone",
            Self::RecordRefused => "order-line-error-record-refused",
            Self::AuthorNotInCatalog => "order-line-error-author-not-in-catalog",
            Self::Items(refusal) => refusal.message_key(),
        }
    }
}

/// Why the entries could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GiftsError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] GiftChangeRefusal),
    /// The writer has too much waiting.
    #[error("the writer is busy")]
    Busy,
    /// The storage failed.
    #[error("gifts unavailable: {0}")]
    Unavailable(String),
}

/// What became of a title (items 21 to 24).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Nobody decided yet.
    Waiting,
    /// It stays, as copies of a record.
    Accepted {
        /// The record; none once it is deleted from the catalog.
        instance: Option<InstanceId>,
        /// The Items made from it that the catalog still has.
        items: u32,
        /// The day it was accepted.
        on: Date,
    },
    /// It does not stay.
    Refused {
        /// Where it goes.
        destination: Destination,
        /// The day it was refused.
        on: Date,
    },
}

/// A title as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredTitle {
    /// The title's number.
    pub id: GiftTitleId,
    /// Its version, for a change to be refused when someone else made one.
    pub row_version: i64,
    /// What it holds.
    pub title: GiftTitle,
    /// What became of it.
    pub decision: Decision,
}

/// An entry as stored, with its titles in the order they were written down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEntry {
    /// The entry's number.
    pub id: GiftEntryId,
    /// Its version.
    pub row_version: i64,
    /// What it holds.
    pub entry: GiftEntry,
    /// How the pages may call the donor (item 9).
    pub donor: Option<DonorName>,
    /// The titles.
    pub titles: Vec<StoredTitle>,
}

/// Why an entry has no agreement and no letter of thanks (item 32).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoPapers {
    /// Nobody was named, so there is nobody to sign or to thank.
    Anonymous,
    /// The donor's data was erased.
    DonorErased,
    /// Every title went back to who brought it, or none was written down.
    NothingGiven,
}

impl StoredEntry {
    /// Whether the entry's agreement and letter of thanks can be printed (item 32).
    ///
    /// # Errors
    /// [`NoPapers`], why not.
    pub fn papers(&self) -> Result<DonorId, NoPapers> {
        let donor = self.entry.donor.ok_or(NoPapers::Anonymous)?;
        if self.donor == Some(DonorName::Erased) {
            return Err(NoPapers::DonorErased);
        }
        let returned = |title: &StoredTitle| {
            matches!(
                title.decision,
                Decision::Refused {
                    destination: Destination::Returned,
                    ..
                }
            )
        };
        if self.titles.iter().all(returned) {
            return Err(NoPapers::NothingGiven);
        }
        Ok(donor)
    }
}

/// How many copies of an entry, or of several, are in each situation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CopyCounts {
    /// Waiting for a decision.
    pub waiting: u32,
    /// Accepted.
    pub accepted: u32,
    /// Refused.
    pub refused: u32,
}

/// One entry of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryLine {
    /// The entry's number.
    pub id: GiftEntryId,
    /// Gift or exchange.
    pub kind: GiftKind,
    /// How the pages may call the donor; none for an anonymous gift.
    pub donor: Option<(DonorId, DonorName)>,
    /// The branch.
    pub branch: BranchId,
    /// The day it came.
    pub received_on: Date,
    /// Its copies.
    pub copies: CopyCounts,
}

/// Which entries the list shows (part 2b).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntryQuery {
    /// Only the ones with a title still waiting.
    pub waiting: bool,
    /// Only the ones of this donor.
    pub donor: Option<DonorId>,
    /// The account a donor who is a patron is named for, when it sees them; none for one who
    /// may not see patrons.
    pub names_for: Option<StaffId>,
    /// The page, from 0.
    pub page: usize,
}

/// A page of the list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EntryPage {
    /// The entries, the latest received first.
    pub lines: Vec<EntryLine>,
    /// How many there are in all.
    pub total: usize,
}

/// Where Items stand and how they are lent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemPlace {
    /// The home branch.
    pub branch: BranchId,
    /// The circulation policy; none when it is still to choose.
    pub policy: Option<PolicyId>,
    /// The sublocation.
    pub location: Option<SublocationId>,
    /// The collection.
    pub collection: Option<CollectionId>,
}

/// The entries without a purchase.
pub trait Gifts: Send + Sync {
    /// A page of the entries.
    ///
    /// # Errors
    /// [`GiftsError::Unavailable`].
    fn gift_entries(&self, query: &EntryQuery) -> Result<EntryPage, GiftsError>;

    /// One entry; a donor who is a patron is named when `names_for` sees them.
    ///
    /// # Errors
    /// [`GiftsError::Unavailable`].
    fn gift_entry(
        &self,
        id: GiftEntryId,
        names_for: Option<StaffId>,
    ) -> Result<Option<StoredEntry>, GiftsError>;

    /// The place of the Item made last from the entry, which the next one mostly shares
    /// (item 31).
    ///
    /// # Errors
    /// [`GiftsError::Unavailable`].
    fn last_place(&self, id: GiftEntryId) -> Result<Option<ItemPlace>, GiftsError>;

    /// Changes the entries.
    ///
    /// # Errors
    /// [`GiftsError`].
    fn change_gifts(&self, actor: StaffId, command: GiftCommand) -> Result<GiftOutput, GiftsError>;
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn the_log_names_the_donor_by_number_and_leaves_the_note_out() {
        let command = GiftCommand::Create {
            entry: GiftEntry {
                kind: GiftKind::Gift,
                donor: Some(DonorId(7)),
                branch: BranchId(1),
                received_on: date(2027, 3, 10),
                note: "Da família de Ana Fictícia".to_owned(),
            },
            today: date(2027, 3, 10),
            send: None,
        };
        let logged = serde_json::to_string(&command).unwrap();
        assert!(logged.contains("\"donor\":7"), "{logged}");
        assert!(!logged.contains("Ana"), "{logged}");
        assert_eq!(command.entry(), None);
        assert_eq!(command.kind(), "gifts.create");
    }

    #[test]
    fn papers_need_someone_to_sign_and_something_given() {
        let title = |decision| StoredTitle {
            id: GiftTitleId(1),
            row_version: 1,
            title: GiftTitle::default(),
            decision,
        };
        let refused = |destination| {
            title(Decision::Refused {
                destination,
                on: date(2027, 3, 10),
            })
        };
        let entry = |donor: Option<DonorName>, titles| StoredEntry {
            id: GiftEntryId(1),
            row_version: 1,
            entry: GiftEntry {
                kind: GiftKind::Gift,
                donor: donor.as_ref().map(|_| DonorId(7)),
                branch: BranchId(1),
                received_on: date(2027, 3, 10),
                note: String::new(),
            },
            donor,
            titles,
        };
        let ana = || Some(DonorName::Known("Ana Fictícia".to_owned()));
        let waiting = || vec![title(Decision::Waiting)];
        assert_eq!(entry(ana(), waiting()).papers(), Ok(DonorId(7)));
        assert_eq!(
            entry(Some(DonorName::Patron), waiting()).papers(),
            Ok(DonorId(7))
        );
        assert_eq!(entry(None, waiting()).papers(), Err(NoPapers::Anonymous));
        assert_eq!(
            entry(Some(DonorName::Erased), waiting()).papers(),
            Err(NoPapers::DonorErased)
        );
        assert_eq!(
            entry(ana(), Vec::new()).papers(),
            Err(NoPapers::NothingGiven)
        );
        // What went back was not given; what the library passed on or discarded was.
        let returned = refused(Destination::Returned);
        assert_eq!(
            entry(ana(), vec![returned.clone()]).papers(),
            Err(NoPapers::NothingGiven)
        );
        let passed_on = refused(Destination::PassedOn);
        assert!(entry(ana(), vec![returned, passed_on]).papers().is_ok());
    }
}
