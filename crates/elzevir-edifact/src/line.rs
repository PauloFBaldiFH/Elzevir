// SPDX-License-Identifier: GPL-3.0-or-later
//! A line of a message: a title, how many of it, for how much, and what each copy is to have
//! (docs/specs/acquisitions/edifact.md, items 12 to 18).

use jiff::civil::Date;

use crate::amount::Amount;
use crate::interchange::Warning;
use crate::message::{Charge, amount, charges, day, find};
use crate::segment::Segment;

/// A number that says which product it is, and of what kind: `EN` the 13 digits, `IB` the
/// ISBN of 10, `SA` the vendor's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductId {
    /// The number.
    pub number: String,
    /// Its kind.
    pub kind: String,
    /// Empty for that of the line itself; `5` says what the product is, `1` adds another
    /// number, `3` is what is sent in its place.
    pub function: String,
}

/// A price of one copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Price {
    /// What it is: `AAA` what is paid, without tax; `AAB` before discounts, without tax;
    /// `AAE` with tax, before discounts; `AAF` with everything.
    pub qualifier: String,
    /// How much.
    pub amount: Amount,
    /// The kind of price: `CA` of a catalog, `SRP` suggested by the publisher.
    pub kind: String,
}

/// What a note is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoteSubject {
    /// The line (`LIN`): in a response, what becomes of it.
    Line,
    /// What is sent in place of it (`SUB`).
    Substitute,
    /// For the staff (`LNO`).
    Internal,
    /// Anything else.
    Other,
}

/// A note of a line: a code of a list, a text, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// What it is about.
    pub subject: NoteSubject,
    /// The code; empty for a text alone.
    pub code: String,
    /// The list the code is of: `8B` and `7B` why it is not there, `12B` what was done with
    /// the order.
    pub list: String,
    /// The text, in one line.
    pub text: String,
}

/// What may be said of one copy (`GIR`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CopyFact {
    /// `LAC`.
    Barcode,
    /// `LAF`.
    FirstAccessionNumber,
    /// `LAL`.
    LastAccessionNumber,
    /// `LCL`.
    Classification,
    /// `LCO`.
    ItemNumber,
    /// `LCV`.
    Value,
    /// `LFH`.
    FeatureHeading,
    /// `LFN`.
    Fund,
    /// `LFS`.
    FilingSuffix,
    /// `LLN`.
    LoanCategory,
    /// `LLO`.
    Branch,
    /// `LLS`.
    LabelSublocation,
    /// `LQT`.
    Quantity,
    /// `LRS`.
    RecordSublocation,
    /// `LSM`.
    Shelfmark,
    /// `LSQ`: the location or the collection, as the library agreed with the vendor.
    Sequence,
    /// `LSL`: the other of the two.
    Sublocation,
    /// `LST`.
    StockCategory,
    /// `LSZ`.
    Size,
    /// `LVC`.
    ServicingCode,
    /// `LVT`.
    ServicingText,
    /// `LHC`.
    HoldingCode,
    /// `LRP`.
    RotationPlan,
    /// `LSC`.
    StatisticalCategory,
    /// `RIC`.
    InterestCategory,
}

impl CopyFact {
    /// Every one.
    pub const ALL: [Self; 25] = [
        Self::Barcode,
        Self::FirstAccessionNumber,
        Self::LastAccessionNumber,
        Self::Classification,
        Self::ItemNumber,
        Self::Value,
        Self::FeatureHeading,
        Self::Fund,
        Self::FilingSuffix,
        Self::LoanCategory,
        Self::Branch,
        Self::LabelSublocation,
        Self::Quantity,
        Self::RecordSublocation,
        Self::Shelfmark,
        Self::Sequence,
        Self::Sublocation,
        Self::StockCategory,
        Self::Size,
        Self::ServicingCode,
        Self::ServicingText,
        Self::HoldingCode,
        Self::RotationPlan,
        Self::StatisticalCategory,
        Self::InterestCategory,
    ];

    /// Its code in the message.
    ///
    /// Koha: `Koha::Edifact::Line::extract_gir`
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Barcode => "LAC",
            Self::FirstAccessionNumber => "LAF",
            Self::LastAccessionNumber => "LAL",
            Self::Classification => "LCL",
            Self::ItemNumber => "LCO",
            Self::Value => "LCV",
            Self::FeatureHeading => "LFH",
            Self::Fund => "LFN",
            Self::FilingSuffix => "LFS",
            Self::LoanCategory => "LLN",
            Self::Branch => "LLO",
            Self::LabelSublocation => "LLS",
            Self::Quantity => "LQT",
            Self::RecordSublocation => "LRS",
            Self::Shelfmark => "LSM",
            Self::Sequence => "LSQ",
            Self::Sublocation => "LSL",
            Self::StockCategory => "LST",
            Self::Size => "LSZ",
            Self::ServicingCode => "LVC",
            Self::ServicingText => "LVT",
            Self::HoldingCode => "LHC",
            Self::RotationPlan => "LRP",
            Self::StatisticalCategory => "LSC",
            Self::InterestCategory => "RIC",
        }
    }
}

/// What is said of one copy of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    /// Its number in the line (`001`).
    pub number: String,
    /// Each thing said, once.
    pub facts: Vec<(CopyFact, String)>,
}

impl Copy {
    /// What is said of `fact`.
    #[must_use]
    pub fn fact(&self, fact: CopyFact) -> Option<&str> {
        (self.facts.iter())
            .find(|(said, _)| *said == fact)
            .map(|(_, value)| value.as_str())
    }
}

/// A line that was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Its number in the message.
    pub number: String,
    /// What is done with it, in a response or an invoice: `2` cancelled, `3` changed, `4` not
    /// done, `5` accepted, `24` accepted with a change. Empty when it does not say.
    pub action: String,
    /// The numbers of the product, that of the line first.
    pub products: Vec<ProductId>,
    /// What the title is, by the codes of the trade (`050` the title, `010` the author): each
    /// code once, its texts joined by a space.
    pub description: Vec<(String, String)>,
    /// How many, by what each number is: `1` offered, `21` ordered, `47` invoiced, `12` sent,
    /// `83` still to come.
    pub quantities: Vec<(String, u32)>,
    /// Its dates, by what each is, as written.
    pub dates: Vec<(String, String)>,
    /// What each copy is to have.
    pub copies: Vec<Copy>,
    /// Its notes.
    pub notes: Vec<Note>,
    /// Its amounts, by what each is: `203` the line without tax, `128` with it, `52` the
    /// discount, `124` the tax.
    pub amounts: Vec<(String, Amount)>,
    /// Prices of one copy.
    pub prices: Vec<Price>,
    /// Other numbers of it: `LI` the library's order line, `QLI` the vendor's quote, `SLI`
    /// the vendor's order line.
    pub references: Vec<(String, String)>,
    /// What is added to its price or taken from it.
    pub charges: Vec<Charge>,
    /// The rate of its tax, in percent.
    pub tax_rate: Option<Amount>,
}

impl Line {
    /// Reads the segments of a line, `LIN` first.
    ///
    /// Koha: `Koha::Edifact::Line::_parse_lines`
    pub(crate) fn of(segments: &[Segment], warnings: &mut Vec<Warning>) -> Self {
        let first = segments.first();
        let said = |element| {
            first
                .and_then(|segment| segment.at(element, 0))
                .unwrap_or_default()
                .to_owned()
        };
        let mut line = Self {
            number: said(0),
            action: said(1),
            products: first
                .and_then(|segment| product(segment, 2, ""))
                .into_iter()
                .collect(),
            description: Vec::new(),
            quantities: Vec::new(),
            dates: Vec::new(),
            copies: Vec::new(),
            notes: Vec::new(),
            amounts: Vec::new(),
            prices: Vec::new(),
            references: Vec::new(),
            charges: Vec::new(),
            tax_rate: None,
        };
        for segment in segments.iter().skip(1) {
            line.take(segment, warnings);
        }
        // An amount of a charge was told already, if it cannot be read.
        line.charges = charges(segments, &line.number, &mut Vec::new());
        line
    }

    fn take(&mut self, segment: &Segment, warnings: &mut Vec<Warning>) {
        let pair = || {
            let code = segment.at(0, 0)?.to_owned();
            Some((code, segment.at(0, 1)?.to_owned()))
        };
        match segment.tag.as_str() {
            "PIA" => {
                let function = segment.at(0, 0).unwrap_or_default();
                // One segment takes up to five of them. Koha reads the first alone.
                let others = 1..segment.elements.len();
                self.products
                    .extend(others.filter_map(|at| product(segment, at, function)));
            }
            "IMD" => self.describe(segment),
            "QTY" => {
                let (Some(code), Some(text)) = (segment.at(0, 0), segment.at(0, 1)) else {
                    return;
                };
                if let Some(quantity) = quantity(text) {
                    self.quantities.push((code.to_owned(), quantity));
                } else {
                    warnings.push(self.unreadable(segment, code, text));
                }
            }
            "DTM" => self.dates.extend(pair()),
            // Koha: `tax_rate`, the first one; a rate of zero may be said by its letter.
            "TAX" if segment.at(0, 0) == Some("7") && self.tax_rate.is_none() => {
                let text = segment.at(4, 3).unwrap_or_default();
                self.tax_rate = match (text, segment.at(5, 0)) {
                    ("", Some("Z" | "E")) => Some(Amount(0)),
                    ("", _) => None,
                    (text, _) => {
                        let rate = Amount::read(text);
                        if rate.is_none() {
                            warnings.push(self.unreadable(segment, "7", text));
                        }
                        rate
                    }
                };
            }
            "RFF" => self.references.extend(pair()),
            "GIR" => self.copy(segment),
            "FTX" => self.notes.push(note(segment)),
            "MOA" => self.amounts.extend(amount(segment, &self.number, warnings)),
            "PRI" => {
                let (Some(code), Some(text)) = (segment.at(0, 0), segment.at(0, 1)) else {
                    return;
                };
                if let Some(amount) = Amount::read(text) {
                    self.prices.push(Price {
                        qualifier: code.to_owned(),
                        amount,
                        kind: segment.at(0, 2).unwrap_or_default().to_owned(),
                    });
                } else {
                    warnings.push(self.unreadable(segment, code, text));
                }
            }
            _ => {}
        }
    }

    fn unreadable(&self, segment: &Segment, code: &str, text: &str) -> Warning {
        Warning::Unreadable {
            line: self.number.clone(),
            what: format!("{} {code}", segment.tag),
            text: text.to_owned(),
        }
    }

    /// A part of what the title is. A text longer than 35 characters goes on in the next
    /// component, and one longer than 70 in another segment of the same code.
    ///
    /// Koha: `Koha::Edifact::Line::_format_item_description`
    fn describe(&mut self, segment: &Segment) {
        let Some(code) = segment.at(1, 0) else { return };
        let text = segment.joined(2, 3, "");
        if text.is_empty() {
            return;
        }
        if let Some((_, before)) = (self.description.iter_mut()).find(|(said, _)| said == code) {
            before.push(' ');
            before.push_str(&text);
        } else {
            self.description.push((code.to_owned(), text));
        }
    }

    /// What one segment says of a copy, which another one of the same number completes. Of a
    /// thing said twice in one segment the last is taken, and of one said again in another
    /// the first, as Koha does.
    fn copy(&mut self, segment: &Segment) {
        let number = segment.at(0, 0).unwrap_or_default();
        let known =
            (self.copies.iter()).position(|copy| !number.is_empty() && copy.number == number);
        let at = known.unwrap_or_else(|| {
            self.copies.push(Copy {
                number: number.to_owned(),
                facts: Vec::new(),
            });
            self.copies.len() - 1
        });
        let Some(copy) = self.copies.get_mut(at) else {
            return;
        };
        let before = copy.facts.len();
        for element in (1..segment.elements.len()).rev() {
            let fact = segment
                .at(element, 1)
                .and_then(|code| CopyFact::ALL.into_iter().find(|fact| fact.code() == code));
            if let (Some(fact), Some(value)) = (fact, segment.at(element, 0))
                && copy.fact(fact).is_none()
            {
                copy.facts.push((fact, value.to_owned()));
            }
        }
        if let Some(said_now) = copy.facts.get_mut(before..) {
            said_now.reverse();
        }
    }

    /// What the title is by `code`.
    #[must_use]
    pub fn described(&self, code: &str) -> Option<&str> {
        find(&self.description, code).map(String::as_str)
    }

    /// How many by `qualifier`.
    #[must_use]
    pub fn quantity(&self, qualifier: &str) -> Option<u32> {
        find(&self.quantities, qualifier).copied()
    }

    /// The amount of `qualifier`: the first one, as more than one is of a charge.
    ///
    /// Koha: `Koha::Edifact::Line::moa_amt`
    #[must_use]
    pub fn amount(&self, qualifier: &str) -> Option<Amount> {
        find(&self.amounts, qualifier).copied()
    }

    /// The price of `qualifier`.
    ///
    /// Koha: `Koha::Edifact::Line::pri_price`
    #[must_use]
    pub fn price(&self, qualifier: &str) -> Option<Amount> {
        (self.prices.iter())
            .find(|price| price.qualifier == qualifier)
            .map(|price| price.amount)
    }

    /// The number of `qualifier`.
    #[must_use]
    pub fn reference(&self, qualifier: &str) -> Option<&str> {
        find(&self.references, qualifier).map(String::as_str)
    }

    /// The day of `qualifier`: `44` when it will be there.
    #[must_use]
    pub fn date(&self, qualifier: &str) -> Option<Date> {
        day(find(&self.dates, qualifier)?)
    }
}

/// A whole number of copies; `3.0` is one.
fn quantity(text: &str) -> Option<u32> {
    let millionths = Amount::read(text)?.0;
    (millionths % 1_000_000 == 0)
        .then(|| u32::try_from(millionths / 1_000_000).ok())
        .flatten()
}

fn product(segment: &Segment, element: usize, function: &str) -> Option<ProductId> {
    Some(ProductId {
        number: segment.at(element, 0)?.to_owned(),
        kind: segment.at(element, 1).unwrap_or_default().to_owned(),
        function: function.to_owned(),
    })
}

fn note(segment: &Segment) -> Note {
    Note {
        subject: match segment.at(0, 0) {
            Some("LIN") => NoteSubject::Line,
            Some("SUB") => NoteSubject::Substitute,
            Some("LNO") => NoteSubject::Internal,
            _ => NoteSubject::Other,
        },
        code: segment.at(2, 0).unwrap_or_default().to_owned(),
        list: segment.at(2, 1).unwrap_or_default().to_owned(),
        text: segment.joined(3, 0, " "),
    }
}
