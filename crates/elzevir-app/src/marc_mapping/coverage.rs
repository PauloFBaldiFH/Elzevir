// SPDX-License-Identifier: GPL-3.0-or-later
//! What of a MARC21 record stays only in its source record
//! (docs/specs/catalog/marc-coverage.md, items 5 to 9). The register says what the reader
//! does with each field, and this module applies it to one record.

use elzevir_data::marc_coverage::{self, Coverage, FieldCoverage, Occurrences};
use elzevir_marc::{Field, Record};

use super::locators::is_web;
use super::{DataField, books, instance, items};

/// Which part of a field stayed in the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LeftPart {
    /// All of it.
    Whole,
    /// All of it, because only the first field of the tag is read.
    AfterFirst,
    /// Some subfields.
    Subfields,
}

/// Subfield codes, as bits: `a` to `z`, then `0` to `9`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Codes(u64);

/// The codes a subfield can have, in the order they are written.
const CODES: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";

impl Codes {
    fn insert(&mut self, code: u8) {
        if let Some(at) = CODES.iter().position(|other| *other == code) {
            self.0 |= 1 << at;
        }
    }

    /// These and those.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether there is none.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Each code, letters first.
    pub fn iter(self) -> impl Iterator<Item = char> {
        CODES
            .iter()
            .enumerate()
            .filter(move |(at, _)| self.0 & (1 << at) != 0)
            .map(|(_, code)| char::from(*code))
    }
}

/// Something of a record that stayed in the source: once for each tag and part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Left {
    /// The tag.
    pub tag: [u8; 3],
    /// What happens to it; none for a local field and for one of an old MARC version.
    pub coverage: Option<Coverage>,
    /// Which part stayed.
    pub part: LeftPart,
    /// The subfields, for [`LeftPart::Subfields`].
    pub codes: Codes,
}

/// What stayed in the source of one MARC21 record, and the prices nobody could read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordLeft {
    /// Fields and subfields.
    pub fields: Vec<Left>,
    /// The Items, counted from 0, with a price (`952 $g` or `$v`) that is not a number.
    pub prices: Vec<usize>,
}

impl RecordLeft {
    fn add(&mut self, tag: [u8; 3], coverage: Option<Coverage>, part: LeftPart, codes: Codes) {
        let same = (self.fields.iter_mut()).find(|left| left.tag == tag && left.part == part);
        match same {
            Some(left) => left.codes = left.codes.with(codes),
            None => self.fields.push(Left {
                tag,
                coverage,
                part,
                codes,
            }),
        }
    }
}

/// What of `record`, in MARC21 and UTF-8, the model does not have.
#[must_use]
pub fn left_in_source(record: &Record) -> RecordLeft {
    let mut left = RecordLeft::default();
    let mut firsts: Vec<[u8; 3]> = Vec::new();
    let mut items = 0;
    for field in &record.fields {
        match field {
            Field::Control { tag, value } => {
                let tag = *tag.as_bytes();
                if coded_left(tag, value, record) {
                    let coverage = marc_coverage::of(tag).map(|line| line.coverage);
                    left.add(tag, coverage, LeftPart::Whole, Codes::default());
                }
            }
            Field::Data {
                tag,
                indicators,
                subfields,
            } => {
                let tag = *tag.as_bytes();
                let field = DataField {
                    indicators: *indicators,
                    subfields,
                };
                if tag == *b"952" {
                    if price_unread(field) {
                        left.prices.push(items);
                    }
                    items += 1;
                }
                let Some(line) = marc_coverage::of(tag) else {
                    left.add(tag, None, LeftPart::Whole, Codes::default());
                    continue;
                };
                if let Some((part, codes)) = data_left(tag, field, line, &mut firsts) {
                    left.add(tag, Some(line.coverage), part, codes);
                }
            }
        }
    }
    left
}

/// The part of a field of the register that stays in the source.
fn data_left(
    tag: [u8; 3],
    field: DataField<'_>,
    line: &FieldCoverage,
    firsts: &mut Vec<[u8; 3]>,
) -> Option<(LeftPart, Codes)> {
    let whole = Some((LeftPart::Whole, Codes::default()));
    match line.coverage {
        Coverage::System => return None,
        Coverage::SourceOnly | Coverage::NotConverted => return whole,
        Coverage::Read => {}
    }
    // A number of a kind the model does not know, as the bar code of a disc.
    if tag == *b"024" && instance::identifier_of(tag, field).is_none() {
        return whole;
    }
    let once = match line.occurrences {
        Occurrences::All => false,
        Occurrences::First => true,
        Occurrences::FirstWithSecond(digit) => field.indicators[1] == digit,
    };
    if once {
        if firsts.contains(&tag) {
            return Some((LeftPart::AfterFirst, Codes::default()));
        }
        firsts.push(tag);
    }
    // The code in `$b` says what the term in `$a` does, and is the one that is read.
    let says_term = matches!(&tag, b"337" | b"338") && field.raw(b'b').is_some();
    let mut codes = Codes::default();
    for subfield in field.subfields {
        if says_term && subfield.code == b'a' {
            continue;
        }
        if line.left.as_bytes().contains(&subfield.code) && !subfield.value.trim_ascii().is_empty()
        {
            codes.insert(subfield.code);
        }
    }
    // An Item's address is kept when it is one of the web.
    if tag == *b"952" && field.raw(b'u').is_some_and(|address| !is_web(&address)) {
        codes.insert(b'u');
    }
    (!codes.is_empty()).then_some((LeftPart::Subfields, codes))
}

/// Whether a control field has a code that the model does not read: any of `006`, what
/// `007` says after the kind and form of the carrier, and the positions of `008` that
/// belong to the kind of material, which are read for a book.
fn coded_left(tag: [u8; 3], value: &[u8], record: &Record) -> bool {
    let codes = match &tag {
        b"006" => value.get(1..),
        b"007" => value.get(2..),
        b"008" if !books::is_book(record.leader[6], record.leader[7]) => value.get(18..35),
        _ => None,
    };
    codes.is_some_and(|codes| codes.iter().any(|code| !b" #|0".contains(code)))
}

/// Whether an Item has a price written in a way that is not read.
fn price_unread(field: DataField<'_>) -> bool {
    b"gv".iter().copied().any(|code| {
        field
            .raw(code)
            .is_some_and(|price| items::cents(&price).is_none())
    })
}
