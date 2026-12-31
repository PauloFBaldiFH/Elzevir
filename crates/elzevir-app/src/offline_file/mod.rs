// SPDX-License-Identifier: GPL-3.0-or-later
//! The two files a desk without a server hands in: Koha's `.koc`, version 1.0, and a
//! spreadsheet of four columns (docs/specs/circulation/offline.md, items 6 to 15).

use elzevir_domain::call_number::folded;
use elzevir_domain::catalog::Money;
use elzevir_domain::offline::{OfflineAct, OfflineLine};
use elzevir_domain::written_forms::DateForm;
use jiff::civil::{Date, DateTime, Time};

use crate::import::table::{Encoding, TableRow};
use crate::loans::MAX_BARCODE_LENGTH;
use crate::marc_mapping::items::cents;
use crate::patrons::MAX_CARDNUMBER;

mod blank;
mod koc;
mod sheet;
#[cfg(test)]
mod tests;

pub use blank::BlankSheet;

/// Most lines of one file.
pub const MAX_OFFLINE_LINES: usize = 10_000;
/// Most bytes of one file.
pub const MAX_OFFLINE_BYTES: usize = 8 * 1024 * 1024;

/// A column of the spreadsheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    /// When it happened.
    Time,
    /// Checkout, return, or payment.
    Act,
    /// The patron's card number, empty for a return.
    Card,
    /// The Item's barcode or, for a payment, how much was paid.
    BarcodeOrAmount,
}

impl Column {
    /// Every column, in the order of the spreadsheet handed out.
    pub const ALL: [Self; 4] = [Self::Time, Self::Act, Self::Card, Self::BarcodeOrAmount];
}

/// The three acts, as a word of the file names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActWord {
    /// The patron took the Item.
    Checkout,
    /// The Item came back.
    Return,
    /// The patron paid.
    Payment,
}

/// The words a spreadsheet may use. They are compared without case, accents, or signs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetWords {
    /// The headings of the columns.
    pub headings: Vec<(String, Column)>,
    /// The names of the acts.
    pub acts: Vec<(String, ActWord)>,
}

impl SheetWords {
    fn column(&self, heading: &str) -> Option<Column> {
        named(&self.headings, heading)
    }

    fn act(&self, word: &str) -> Option<ActWord> {
        named(&self.acts, word)
    }
}

fn named<T: Copy>(words: &[(String, T)], text: &str) -> Option<T> {
    let text = folded(text);
    words
        .iter()
        .find(|(word, _)| !text.is_empty() && folded(word) == text)
        .map(|(_, meaning)| *meaning)
}

/// What a file says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfflineFile {
    /// The lines that were read, in the order of the file.
    pub lines: Vec<OfflineLine>,
    /// The lines that were not. They are shown and never received, and the same file can be
    /// sent again once they are put right.
    pub unread: Vec<UnreadLine>,
}

/// A line that could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnreadLine {
    /// Its number in the file, from 1, counting the heading.
    pub number: u64,
    /// What is wrong with it.
    pub fault: LineFault,
}

/// What is wrong with a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LineFault {
    /// The date or the time is missing or is none.
    #[error("no date and time that can be read")]
    Time,
    /// The act is none of the three.
    #[error("neither a checkout, a return, nor a payment")]
    Act,
    /// The card number is missing or longer than any card number.
    #[error("no card number, or one too long")]
    Card,
    /// The barcode is missing or longer than any barcode.
    #[error("no barcode, or one too long")]
    Barcode,
    /// The amount is missing, is zero, or is none.
    #[error("no amount that can be read")]
    Amount,
    /// The file ends in the middle of the line, so its last value may be cut.
    #[error("the file ends before the end of this line")]
    Cut,
}

/// Why a whole file was refused. Nothing of it was read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FileRefusal {
    /// It is larger than [`MAX_OFFLINE_BYTES`].
    #[error("the file has more than {MAX_OFFLINE_BYTES} bytes")]
    TooLarge,
    /// It has more than [`MAX_OFFLINE_LINES`] lines.
    #[error("the file has more than {MAX_OFFLINE_LINES} lines")]
    TooManyLines,
    /// It is a workbook whose sheets expand to more than a workbook read here may have.
    #[error("the workbook has more cells than are read")]
    SheetTooLarge,
    /// It has no line besides the heading.
    #[error("the file has no operation")]
    Empty,
    /// It is a `.koc` of another version, which may mean other things by the same words.
    #[error("the file is of version {found}, not 1.0")]
    OtherVersion {
        /// The version it says it is, cut to 32 characters.
        found: String,
    },
    /// It is a spreadsheet without one of the four columns.
    #[error("the spreadsheet has no column {missing:?}")]
    NoColumn {
        /// The first column missing.
        missing: Column,
    },
    /// Two of its columns have the same meaning.
    #[error("the spreadsheet has two columns {column:?}")]
    TwoColumns {
        /// The column that is there twice.
        column: Column,
    },
    /// It is no table: a quotation mark without its pair, or a workbook that does not open.
    #[error("the file cannot be read as a table")]
    Unreadable {
        /// The line where reading stopped, when it is a text file.
        line: Option<u64>,
    },
}

/// Reads a file of offline operations. `form` is how the library writes dates; it only
/// decides between day and month, since a date with the year first is read as such.
///
/// # Errors
/// [`FileRefusal`] when the file as a whole is not one of the two.
pub fn read(input: &[u8], words: &SheetWords, form: DateForm) -> Result<OfflineFile, FileRefusal> {
    if input.len() > MAX_OFFLINE_BYTES {
        return Err(FileRefusal::TooLarge);
    }
    let file = if koc::is(input) {
        koc::read(input)?
    } else {
        sheet::read(input, words, form)?
    };
    if file.lines.is_empty() && file.unread.is_empty() {
        return Err(FileRefusal::Empty);
    }
    Ok(file)
}

impl OfflineFile {
    /// Adds what became of one more line.
    fn add(
        &mut self,
        number: u64,
        line: Result<OfflineLine, LineFault>,
    ) -> Result<(), FileRefusal> {
        if self.lines.len() + self.unread.len() == MAX_OFFLINE_LINES {
            return Err(FileRefusal::TooManyLines);
        }
        match line {
            Ok(line) => self.lines.push(line),
            Err(fault) => self.unread.push(UnreadLine { number, fault }),
        }
        Ok(())
    }
}

/// UTF-8 when it is so, else the encoding Windows programs write.
fn encoding(input: &[u8]) -> Encoding {
    if std::str::from_utf8(input).is_ok() {
        Encoding::Utf8
    } else {
        Encoding::Latin1
    }
}

/// The act a word names, with its values.
fn act(word: ActWord, card: &str, last: &str) -> Result<OfflineAct, LineFault> {
    let bounded = |text: &str, most: usize, fault: LineFault| {
        let text = text.trim();
        let fits =
            !text.is_empty() && text.chars().count() <= most && !text.chars().any(char::is_control);
        fits.then(|| text.to_owned()).ok_or(fault)
    };
    let card = || bounded(card, MAX_CARDNUMBER, LineFault::Card);
    let barcode = || bounded(last, MAX_BARCODE_LENGTH, LineFault::Barcode);
    Ok(match word {
        ActWord::Checkout => OfflineAct::Checkout {
            card: card()?,
            barcode: barcode()?,
        },
        ActWord::Return => OfflineAct::Return {
            barcode: barcode()?,
        },
        ActWord::Payment => OfflineAct::Payment {
            card: card()?,
            amount: cents(last.trim())
                .filter(|amount| *amount > Money(0))
                .ok_or(LineFault::Amount)?,
        },
    })
}

/// A date and a time, to the second: `2026-12-07 10:30:15`, the seconds optional, with a
/// space or a `T` between them, or the date as the library writes it.
fn moment(text: &str, form: DateForm) -> Option<DateTime> {
    let (date, time) = text.trim().split_once([' ', 'T'])?;
    Some(DateTime::from_parts(day(date, form)?, clock(time.trim())?))
}

fn day(text: &str, form: DateForm) -> Option<Date> {
    let sign = ['-', '/', '.']
        .into_iter()
        .find(|sign| text.contains(*sign))?;
    let mut parts = text.split(sign);
    let [first, second, third] = [parts.next()?, parts.next()?, parts.next()?];
    if parts.next().is_some() {
        return None;
    }
    let (year, month, day) = match (sign, form) {
        ('-', _) => (first, second, third),
        ('/', DateForm::MonthDayYear) => (third, first, second),
        _ => (third, second, first),
    };
    Date::new(
        number(year, 4..=4)?,
        number(month, 1..=2)?.try_into().ok()?,
        number(day, 1..=2)?.try_into().ok()?,
    )
    .ok()
}

fn clock(text: &str) -> Option<Time> {
    let mut parts = text.split(':');
    let mut next = |lengths| {
        parts
            .next()
            .map(|part| number(part, lengths)?.try_into().ok())
    };
    let hour: i8 = next(1..=2)??;
    let minute: i8 = next(2..=2)??;
    let second: i8 = next(2..=2).unwrap_or(Some(0))?;
    if parts.next().is_some() {
        return None;
    }
    Time::new(hour, minute, second, 0).ok()
}

fn number(text: &str, lengths: std::ops::RangeInclusive<usize>) -> Option<i16> {
    (lengths.contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())?
}
