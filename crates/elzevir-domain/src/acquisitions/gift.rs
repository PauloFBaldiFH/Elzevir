// SPDX-License-Identifier: GPL-3.0-or-later
//! What enters the library without a purchase: the entry, its titles and what became of
//! each (docs/specs/acquisitions/gifts.md, items 17 to 26).

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// The most characters of the entry's note.
pub const MAX_ENTRY_NOTE: usize = 2_000;
/// The most characters of a title.
pub const MAX_TITLE: usize = 500;
/// The most characters of an author.
pub const MAX_AUTHOR: usize = 200;
/// The most characters of an ISBN as typed, with its hyphens, and of a year.
pub const MAX_SHORT: usize = 40;
/// The most copies of one title in an entry.
pub const MAX_COPIES: u16 = 1_000;
/// The most titles of one entry.
pub const MAX_TITLES: usize = 2_000;

/// How the material came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GiftKind {
    /// Given.
    #[default]
    Gift,
    /// Given by another library or institution in exchange for material of this one.
    Exchange,
}

impl GiftKind {
    /// Every kind.
    pub const ALL: [Self; 2] = [Self::Gift, Self::Exchange];

    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gift => "gift",
            Self::Exchange => "exchange",
        }
    }

    /// Reads a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }

    /// The source an Item made from the entry has.
    #[must_use]
    pub const fn source(self) -> ItemSource {
        match self {
            Self::Gift => ItemSource::Gift,
            Self::Exchange => ItemSource::Exchange,
        }
    }
}

/// How the library came to have an Item (`bf:immediateAcquisition`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemSource {
    /// Bought: an order line made it.
    Purchase,
    /// Given.
    Gift,
    /// Received in an exchange.
    Exchange,
}

impl ItemSource {
    /// Every source.
    pub const ALL: [Self; 3] = [Self::Purchase, Self::Gift, Self::Exchange];

    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Purchase => "purchase",
            Self::Gift => "gift",
            Self::Exchange => "exchange",
        }
    }

    /// Reads a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.as_str() == name)
    }
}

/// Where a refused title goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Destination {
    /// Back to whoever brought it.
    Returned,
    /// On to another library, school or reader.
    PassedOn,
    /// Discarded or recycled.
    Discarded,
}

impl Destination {
    /// Every destination, in the order the pages offer them.
    pub const ALL: [Self; 3] = [Self::Returned, Self::PassedOn, Self::Discarded];

    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Returned => "returned",
            Self::PassedOn => "passed_on",
            Self::Discarded => "discarded",
        }
    }

    /// Reads a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|place| place.as_str() == name)
    }
}

/// Which text is too long.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GiftField {
    /// The entry's note.
    Note,
    /// A title.
    Title,
    /// An author.
    Author,
    /// An ISBN.
    Isbn,
    /// A year.
    Year,
}

impl GiftField {
    /// The most characters it takes.
    #[must_use]
    pub const fn limit(self) -> usize {
        match self {
            Self::Note => MAX_ENTRY_NOTE,
            Self::Title => MAX_TITLE,
            Self::Author => MAX_AUTHOR,
            Self::Isbn | Self::Year => MAX_SHORT,
        }
    }
}

/// Why an entry or a title is refused by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GiftRefusal {
    /// A text is over its limit.
    #[error("{0:?} is too long")]
    TooLong(GiftField),
    /// The day it came is still to come.
    #[error("the day received is after today")]
    NotYet,
    /// An exchange names nobody.
    #[error("an exchange needs who it was made with")]
    ExchangeWithoutDonor,
    /// A title has no name.
    #[error("a title is needed")]
    TitleMissing,
    /// The number of copies is not between 1 and [`MAX_COPIES`].
    #[error("copies are 1 to 1000")]
    Copies,
}

/// `typed` trimmed, within the limit of `field`.
fn text(typed: &str, field: GiftField) -> Result<String, GiftRefusal> {
    let text = typed.trim();
    if text.chars().count() > field.limit() {
        return Err(GiftRefusal::TooLong(field));
    }
    Ok(text.to_owned())
}

/// Checks an entry (items 17 to 19) and gives its note, trimmed: `donor` says whether it
/// names one.
///
/// # Errors
/// [`GiftRefusal`], the first problem.
pub fn check_entry(
    kind: GiftKind,
    donor: bool,
    received_on: Date,
    note: &str,
    today: Date,
) -> Result<String, GiftRefusal> {
    if kind == GiftKind::Exchange && !donor {
        return Err(GiftRefusal::ExchangeWithoutDonor);
    }
    if received_on > today {
        return Err(GiftRefusal::NotYet);
    }
    text(note, GiftField::Note)
}

/// One title of an entry, as staff read it from the book in hand (item 20).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GiftTitle {
    /// The title.
    pub title: String,
    /// The author.
    pub author: String,
    /// The ISBN, as typed or read.
    pub isbn: String,
    /// The year.
    pub year: String,
    /// How many copies came.
    pub copies: u16,
}

impl GiftTitle {
    /// The title trimmed and checked (item 20). An ISBN is kept as typed: a book with a
    /// wrong number printed on it is given all the same, and the record made on accepting
    /// it has the catalog's own check.
    ///
    /// # Errors
    /// [`GiftRefusal`], the first problem in the order of the form.
    pub fn checked(self) -> Result<Self, GiftRefusal> {
        let title = text(&self.title, GiftField::Title)?;
        if title.is_empty() {
            return Err(GiftRefusal::TitleMissing);
        }
        let checked = Self {
            title,
            author: text(&self.author, GiftField::Author)?,
            isbn: text(&self.isbn, GiftField::Isbn)?,
            year: text(&self.year, GiftField::Year)?,
            copies: self.copies,
        };
        if (1..=MAX_COPIES).contains(&checked.copies) {
            Ok(checked)
        } else {
            Err(GiftRefusal::Copies)
        }
    }
}

/// How `copies` split when only `accepted` of them are (item 22): how many stay waiting.
///
/// # Errors
/// [`GiftRefusal::Copies`] for none, or for more than came.
pub const fn left_waiting(copies: u16, accepted: u16) -> Result<u16, GiftRefusal> {
    if accepted == 0 || accepted > copies {
        return Err(GiftRefusal::Copies);
    }
    Ok(copies - accepted)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn the_stored_names_read_back() {
        for kind in GiftKind::ALL {
            assert_eq!(GiftKind::from_name(kind.as_str()), Some(kind));
        }
        for source in ItemSource::ALL {
            assert_eq!(ItemSource::from_name(source.as_str()), Some(source));
        }
        for place in Destination::ALL {
            assert_eq!(Destination::from_name(place.as_str()), Some(place));
        }
        assert_eq!(GiftKind::from_name("purchase"), None);
        assert_eq!(GiftKind::Exchange.source(), ItemSource::Exchange);
    }

    #[test]
    fn a_gift_may_be_anonymous_and_an_exchange_may_not() {
        let today = date(2027, 3, 10);
        let check = |kind, donor, day| check_entry(kind, donor, day, " Caixa da feira ", today);
        assert_eq!(
            check(GiftKind::Gift, false, today),
            Ok("Caixa da feira".to_owned())
        );
        assert_eq!(
            check(GiftKind::Exchange, false, today),
            Err(GiftRefusal::ExchangeWithoutDonor)
        );
        assert!(check(GiftKind::Exchange, true, today).is_ok());
        assert_eq!(
            check(GiftKind::Gift, true, date(2027, 3, 11)),
            Err(GiftRefusal::NotYet)
        );
        let long = "é".repeat(MAX_ENTRY_NOTE + 1);
        assert_eq!(
            check_entry(GiftKind::Gift, false, today, &long, today),
            Err(GiftRefusal::TooLong(GiftField::Note))
        );
    }

    #[test]
    fn a_title_needs_its_name_and_its_copies() {
        let title = |title: &str, copies| GiftTitle {
            title: title.to_owned(),
            isbn: " 978-85-0000-000-1 ".to_owned(),
            copies,
            ..GiftTitle::default()
        };
        assert_eq!(title(" ", 1).checked(), Err(GiftRefusal::TitleMissing));
        assert_eq!(title("O rio", 0).checked(), Err(GiftRefusal::Copies));
        assert_eq!(
            title("O rio", MAX_COPIES + 1).checked(),
            Err(GiftRefusal::Copies)
        );
        let kept = title(" O rio ", MAX_COPIES).checked().unwrap();
        assert_eq!(
            (kept.title.as_str(), kept.isbn.as_str()),
            ("O rio", "978-85-0000-000-1")
        );
        assert_eq!(
            title(&"a".repeat(MAX_TITLE + 1), 1).checked(),
            Err(GiftRefusal::TooLong(GiftField::Title))
        );
    }

    #[test]
    fn accepting_some_copies_leaves_the_others_waiting() {
        assert_eq!(left_waiting(3, 3), Ok(0));
        assert_eq!(left_waiting(3, 1), Ok(2));
        assert_eq!(left_waiting(3, 0), Err(GiftRefusal::Copies));
        assert_eq!(left_waiting(3, 4), Err(GiftRefusal::Copies));
    }
}
