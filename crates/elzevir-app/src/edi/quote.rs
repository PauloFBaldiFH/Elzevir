// SPDX-License-Identifier: GPL-3.0-or-later
//! What the quote of a vendor asks of Acquisitions (docs/specs/acquisitions/edifact.md, items
//! 58 to 68): each of its lines as it was read, and what a person says to make a basket of it.
//!
//! Koha: `Koha::EDI::process_quote`, `quote_item`.

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::{MAX_LINE_NOTE, MAX_QUANTITY};
use elzevir_domain::acquisitions::rate::Discount;
use elzevir_domain::acquisitions::receipt::ItemStatusChange;
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{BranchId, InstanceId, PolicyId, isbn13};
use elzevir_edifact::{Copy, CopyFact, Line, NoteSubject, read};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::{RecordTrouble, SharedMarcTerms};
use crate::baskets::BasketId;
use crate::catalog::NewRecord;
use crate::order_record::{MAX_SHORT_CHARS, ShortRecord};

/// What is said of a copy, in the codes that the library and the vendor agreed on (item 63).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct CopyAsked {
    /// The code of the fund that pays.
    pub fund: String,
    /// The branch it is for.
    pub branch: String,
    /// The kind of Item.
    pub kind: String,
    /// The sequence (`LSQ`): a place or a collection, as the connection says.
    pub sequence: String,
    /// The sublocation (`LSL`), likewise.
    pub sublocation: String,
    /// The shelfmark, or else the class of the title.
    pub shelfmark: String,
    /// The barcode the vendor put in it.
    pub barcode: String,
    /// The rotation it goes on.
    pub rotation: String,
    /// The branch it is at, when it is another. Only a MARC file says it, and what follows.
    pub holding: String,
    /// Its number among the copies.
    pub number: String,
    /// What it costs.
    pub price: Option<Amount>,
}

impl CopyAsked {
    fn of(line: &Line, copy: Option<&Copy>) -> Self {
        let said = |fact| copy.and_then(|copy| copy.fact(fact)).unwrap_or_default();
        let text = |fact| said(fact).trim().to_owned();
        // Koha: `title_level_class`, by the scheme the library prefers.
        let class = [
            said(CopyFact::Shelfmark),
            said(CopyFact::Classification),
            line.described("230").unwrap_or_default(),
            line.described("240").unwrap_or_default(),
        ];
        Self {
            fund: text(CopyFact::Fund),
            branch: text(CopyFact::Branch),
            kind: text(CopyFact::StockCategory),
            sequence: text(CopyFact::Sequence),
            sublocation: text(CopyFact::Sublocation),
            shelfmark: (class.into_iter().map(str::trim))
                .find(|class| !class.is_empty())
                .unwrap_or_default()
                .to_owned(),
            barcode: text(CopyFact::Barcode),
            rotation: text(CopyFact::RotationPlan),
            ..Self::default()
        }
    }
}

/// What is said of each of `copies` copies of `line` (item 61), or how many are described.
///
/// # Errors
///
/// How many copies the line describes, when they are neither one nor `copies`.
pub fn copies_asked(line: &Line, copies: u16) -> Result<Vec<CopyAsked>, usize> {
    let mut described: Vec<CopyAsked> = Vec::new();
    for copy in &line.copies {
        // One description may be of several copies.
        let times = copy
            .fact(CopyFact::Quantity)
            .and_then(|text| text.trim().parse().ok());
        let one = CopyAsked::of(line, Some(copy));
        let room = usize::from(MAX_QUANTITY) + 1 - described.len().min(usize::from(MAX_QUANTITY));
        described.extend(std::iter::repeat_n(one, times.unwrap_or(1).min(room)));
    }
    let wanted = usize::from(copies);
    match described.as_slice() {
        [] => Ok(vec![CopyAsked::of(line, None); wanted]),
        [one] => Ok(vec![one.clone(); wanted]),
        each if each.len() == wanted => Ok(described),
        each => Err(each.len()),
    }
}

/// Completes each copy with what the one before it says and it does not (item 61).
///
/// Koha: `quote_item`, where `$item_hash` is the same for all the copies of a line.
fn as_the_one_before(mut copies: Vec<CopyAsked>) -> Vec<CopyAsked> {
    let mut before = CopyAsked::default();
    for copy in &mut copies {
        for (now, then) in [
            (&mut copy.branch, &before.branch),
            (&mut copy.kind, &before.kind),
            (&mut copy.sequence, &before.sequence),
            (&mut copy.sublocation, &before.sublocation),
            (&mut copy.shelfmark, &before.shelfmark),
        ] {
            if now.is_empty() {
                now.clone_from(then);
            }
        }
        before.clone_from(copy);
    }
    copies
}

/// What a line says of its title, for a record of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineRecord {
    /// In the few fields of EDIFACT.
    Short(ShortRecord),
    /// A whole record of a MARC file.
    Whole(Box<NewRecord>),
    /// A record that cannot be read.
    Unread,
}

impl LineRecord {
    /// The title; empty when it says none.
    #[must_use]
    pub fn title(&self) -> &str {
        match self {
            Self::Short(short) => &short.title,
            Self::Whole(record) => &record.work_title,
            Self::Unread => "",
        }
    }

    /// The record to make; `None` when it makes none.
    #[must_use]
    pub fn record(&self) -> Option<Box<NewRecord>> {
        match self {
            Self::Short(short) => short.record().ok().map(Box::new),
            Self::Whole(record) => Some(record.clone()),
            Self::Unread => None,
        }
    }
}

/// A line of a quote, as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteLine {
    /// What it says of the title, for a record of it.
    pub record: LineRecord,
    /// The numbers to look for the title by: the ISBNs in thirteen digits, then the others.
    pub numbers: Vec<String>,
    /// How many copies.
    pub quantity: u16,
    /// What is said of each, or how many are described.
    pub copies: Result<Vec<CopyAsked>, usize>,
    /// The list price.
    pub price: Option<Amount>,
    /// The price with all of it in, when it says.
    pub unit: Option<Amount>,
    /// The note for the library.
    pub note: String,
    /// The note for the vendor.
    pub vendor_note: String,
    /// What the vendor calls the line (item 66).
    pub vendor_ref: VendorRef,
    /// The replacement price, which only a MARC file says.
    pub replacement: Option<Amount>,
    /// The discount, likewise; that of the vendor when it does not.
    pub discount: Option<Discount>,
    /// It is a record of a MARC file, whose unit price is its price less the discount and
    /// whose copies have the barcodes they say (orders.md, item 15).
    pub of_file: bool,
    /// Why it cannot be ordered, whatever is picked.
    pub trouble: Option<LineTrouble>,
}

/// What a vendor calls a line of a quote, which goes back to it in the order (item 66).
///
/// Koha: `aqorders.suppliers_reference_number`, `suppliers_reference_qualifier`, `line_item_id`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VendorRef {
    /// `QLI` its line of the quote, `SLI` its order line; empty when it has neither.
    pub qualifier: String,
    /// The number.
    pub number: String,
    /// The number it gives the title.
    pub product: String,
}

impl VendorRef {
    /// Whether there is nothing of it to keep.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.number.is_empty() && self.product.is_empty()
    }
}

/// A quote, as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteRead {
    /// The number of the library's order, when it names one.
    pub order_number: Option<String>,
    /// The currency of its prices; empty when it does not say.
    pub currency: String,
    /// Its lines.
    pub lines: Vec<QuoteLine>,
}

/// As much of `text` as there is room for, in one line.
fn cut(text: &str, room: usize) -> String {
    let one_line = |one: char| if one.is_control() { ' ' } else { one };
    (text.trim().chars()).map(one_line).take(room).collect()
}

impl QuoteRead {
    /// The quote at this place of `bytes`; `None` when the file has none there.
    #[must_use]
    pub fn of(bytes: &[u8], (interchange_at, message_at): (usize, usize)) -> Option<Self> {
        let interchange = read(bytes).ok()?.into_iter().nth(interchange_at)?;
        let message = interchange.messages.into_iter().nth(message_at)?;
        let order_number = (message.references.iter())
            .find(|(what, number)| what == "ON" && !number.trim().is_empty())
            .map(|(_, number)| number.trim().to_owned());
        Some(Self {
            order_number,
            currency: message.currency,
            lines: message.lines.iter().map(QuoteLine::of).collect(),
        })
    }
}

impl QuoteLine {
    fn of(line: &Line) -> Self {
        let short = |code| cut(line.described(code).unwrap_or_default(), MAX_SHORT_CHARS);
        let author = match (short("010"), short("011")) {
            (surname, forename) if surname.is_empty() && forename.is_empty() => short("009"),
            (surname, forename) if forename.is_empty() => surname,
            (surname, forename) => cut(&format!("{surname}, {forename}"), MAX_SHORT_CHARS),
        };
        let publisher = match short("120") {
            publisher if publisher.is_empty() => short("109"),
            publisher => publisher,
        };
        let given: Vec<&str> = (line.products.iter())
            .map(|product| product.number.trim())
            .filter(|number| !number.is_empty())
            .collect();
        let isbn = given.iter().find(|number| isbn13(number).is_some());
        let ean = (given.iter()).find(|number| {
            isbn13(number).is_none()
                && number.len() == 13
                && number.bytes().all(|one| one.is_ascii_digit())
        });
        let mut numbers: Vec<String> = given.iter().filter_map(|number| isbn13(number)).collect();
        numbers.extend(ean.map(|ean| (*ean).to_owned()));
        let mut seen = BTreeSet::new();
        numbers.retain(|number| seen.insert(number.clone()));
        // Koha: `quantity`, one when the line does not say.
        let quantity = (line.quantities.last()).map_or(1, |(_, quantity)| *quantity);
        let quantity = u16::try_from(quantity).unwrap_or(u16::MAX);
        let price = |code| Amount::from_millionths(line.price(code)?.0).ok();
        let notes = |internal: bool| {
            let texts: Vec<&str> = (line.notes.iter())
                .filter(|note| (note.subject == NoteSubject::Internal) == internal)
                .map(|note| note.text.trim())
                .filter(|text| !text.is_empty())
                .collect();
            cut(&texts.join(" "), MAX_LINE_NOTE)
        };
        let called = ["QLI", "SLI"].into_iter().find_map(|what| {
            let number = line.reference(what)?.trim();
            (!number.is_empty()).then(|| (what.to_owned(), number.to_owned()))
        });
        let (qualifier, number) = called.unwrap_or_default();
        Self {
            record: LineRecord::Short(ShortRecord {
                title: short("050"),
                author,
                isbn: isbn.map(|isbn| (*isbn).to_owned()).unwrap_or_default(),
                ean: ean.map(|ean| (*ean).to_owned()).unwrap_or_default(),
                publisher,
                year: short("170"),
                edition: short("100"),
                series: short("190"),
                content: None,
            }),
            numbers,
            quantity,
            copies: copies_asked(line, quantity.min(MAX_QUANTITY)).map(as_the_one_before),
            price: price("AAE").or_else(|| price("AAB")),
            unit: price("AAF"),
            note: notes(true),
            vendor_note: notes(false),
            vendor_ref: VendorRef {
                qualifier,
                number,
                product: given
                    .first()
                    .map(|one| (*one).to_owned())
                    .unwrap_or_default(),
            },
            replacement: None,
            discount: None,
            of_file: false,
            trouble: None,
        }
    }
}

/// What the library settled of what is bought, for whoever applies a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryTerms {
    /// When a basket makes its Items, unless it says.
    pub items_made: ItemsMade,
    /// How a copy without a barcode is numbered.
    pub auto_barcode: AutoBarcode,
    /// How prices are rounded.
    pub rounding: PriceRounding,
    /// What receiving does to the status of an Item that was on order.
    pub item_status: ItemStatusChange,
    /// The library's today.
    pub today: Date,
    /// How its MARC files of orders are written. The audit log does not keep it.
    #[serde(skip)]
    pub marc: SharedMarcTerms,
}

/// What a person says to apply a quote or an invoice (items 62, 63 and 67).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picked {
    /// The lines to apply, by their place in the message, from 0.
    pub lines: BTreeSet<usize>,
    /// The fund of the copies with none.
    pub fund: Option<FundId>,
    /// The branch of the copies with none.
    pub branch: Option<BranchId>,
    /// The kind of Item of the copies with none.
    pub policy: Option<PolicyId>,
}

/// Why a line of a message cannot be applied (items 60 to 64, 71 and 72).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LineTrouble {
    /// No record has its numbers, and it says no title.
    #[error("the line has no title")]
    NoTitle,
    /// What it says of the title makes no record.
    #[error("the line makes no record")]
    BadRecord,
    /// It orders no copy, or too many.
    #[error("{0} copies")]
    BadQuantity(u16),
    /// It says a number of copies and describes another.
    #[error("the line has {said} copies and describes {described}")]
    CopiesDiffer {
        /// How many it says.
        said: u16,
        /// How many it describes.
        described: usize,
    },
    /// A copy has no fund, or this one that is not found.
    #[error("no fund {0}")]
    NoFund(String),
    /// A copy has no branch, or this one that is not known.
    #[error("no branch {0}")]
    NoBranch(String),
    /// It names no order line, or none there is.
    #[error("the line names no order line")]
    NoOrderLine,
    /// The number is of a line ordered here and of one ordered from Koha (item 105).
    #[error("the line names two order lines")]
    TwoOrderLines,
    /// The order line is of another vendor.
    #[error("the order line is of another vendor")]
    OtherVendor,
    /// The order line was cancelled.
    #[error("the order line was cancelled")]
    Cancelled,
    /// The order line was received whole.
    #[error("the order line was received")]
    Received,
    /// The basket of the order line is open, so it was not ordered.
    #[error("the basket of the order line is open")]
    NotOrdered,
    /// More copies than wait.
    #[error("{invoiced} copies, and {waiting} wait")]
    TooMany {
        /// How many it says.
        invoiced: u16,
        /// How many wait.
        waiting: u16,
    },
    /// It says no price.
    #[error("the line has no price")]
    NoPrice,
    /// The record of the MARC file cannot be ordered.
    #[error("the record of the file: {0:?}")]
    Record(RecordTrouble),
    /// A copy of the file has a barcode that another has.
    #[error("the barcode `{0}` is of another copy")]
    BarcodeTaken(String),
    /// A copy has no kind of Item, or this one that is not known.
    #[error("no kind of Item {0}")]
    NoPolicy(String),
}

/// The record that a line of a quote is for (item 60).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuotedTitle {
    /// A record of the catalog, and whether others have the number too.
    Found {
        /// The record.
        instance: InstanceId,
        /// Its title.
        title: String,
        /// Whether others have the number too.
        others: bool,
    },
    /// A record that applying makes.
    Made,
}

/// An order line that applying makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotedOrder {
    /// The fund that pays.
    pub fund: FundId,
    /// Its code.
    pub fund_code: String,
    /// How many copies.
    pub copies: u16,
    /// The price of one, for a MARC file, whose page has it from nowhere else.
    pub price: Option<Amount>,
}

/// What applying does with a line of a quote, as its page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotedLine {
    /// The record.
    pub title: QuotedTitle,
    /// The order lines, or why there are none.
    pub orders: Result<Vec<QuotedOrder>, LineTrouble>,
    /// The codes that are not known, or are of more than one thing, as the vendor wrote them.
    pub unknown: Vec<String>,
}

/// What a page asks for once, for the copies that have none (items 62 and 63).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Asks {
    /// The fund.
    pub fund: bool,
    /// The branch.
    pub branch: bool,
    /// The kind of Item.
    pub policy: bool,
}

/// What applying a quote does (item 58).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteSeen {
    /// The name the basket takes.
    pub name: String,
    /// Whether a copy waits for a fund, a branch or a kind of Item to be picked.
    pub asks: Asks,
    /// Another basket of the vendor with that name.
    pub namesake: Option<BasketId>,
    /// A currency that the registry does not offer.
    pub bad_currency: Option<String>,
    /// It is a MARC file, the connection has rules for such, and none takes it
    /// (order-files.md, item 9).
    pub no_rule: bool,
    /// The rule that takes it.
    pub rule: Option<String>,
    /// Its lines, in the order of the message.
    pub lines: Vec<QuotedLine>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(segments: &str) -> QuoteLine {
        let count = segments.matches('\'').count() + 4;
        let text = format!(
            "UNB+UNOC:3+1:14+2:14+270110:1200+1'UNH+1+QUOTES:D:96A:UN:EAN002'BGM+31C+Q1+9'\
             {segments}UNS+S'UNT+{count}+1'UNZ+1+1'"
        );
        let mut read = QuoteRead::of(text.as_bytes(), (0, 0)).unwrap();
        assert_eq!(read.lines.len(), 1);
        read.lines.remove(0)
    }

    #[test]
    fn a_line_says_the_title_the_prices_and_what_the_vendor_calls_it() {
        let one = line(
            "LIN+1++9780000000026:EN'PIA+5+0000000027:IB'IMD+L+010+:::Inventada'\
             IMD+L+011+:::Ana'IMD+L+050+:::O livro inventado'IMD+L+120+:::Editora'\
             IMD+L+170+:::2026'IMD+L+190+:::Mares'QTY+1:1'FTX+LIN+++Capa dura'FTX+LNO+++Ver sala'\
             PRI+AAE:20.5'PRI+AAF:18.45'RFF+QLI:77/1'",
        );
        let LineRecord::Short(record) = &one.record else {
            panic!("{:?}", one.record);
        };
        assert_eq!(record.title, "O livro inventado");
        assert_eq!(record.author, "Inventada, Ana");
        assert_eq!(record.series, "Mares");
        assert!(one.record.record().is_some());
        assert_eq!(
            one.numbers,
            ["9780000000026"],
            "both lengths are the same book"
        );
        assert_eq!((&*one.vendor_note, &*one.note), ("Capa dura", "Ver sala"));
        assert_eq!(one.price.map(Amount::millionths), Some(20_500_000));
        assert_eq!(one.unit.map(Amount::millionths), Some(18_450_000));
        assert_eq!(
            one.vendor_ref,
            VendorRef {
                qualifier: "QLI".to_owned(),
                number: "77/1".to_owned(),
                product: "9780000000026".to_owned(),
            }
        );
        assert_eq!(one.copies, Ok(vec![CopyAsked::default()]));
    }

    #[test]
    fn copies_are_the_ones_described_or_all_as_the_one() {
        let of = |segments: &str| line(segments).copies.map(|copies| copies.len());
        assert_eq!(of("LIN+1'QTY+1:3'"), Ok(3));
        assert_eq!(of("LIN+1'QTY+1:3'GIR+001+A:LFN'"), Ok(3));
        assert_eq!(of("LIN+1'QTY+1:2'GIR+001+A:LFN'GIR+002+B:LFN'"), Ok(2));
        assert_eq!(of("LIN+1'QTY+1:3'GIR+001+A:LFN'GIR+002+B:LFN'"), Err(2));
        assert_eq!(
            of("LIN+1'QTY+1:3'GIR+001+A:LFN+2:LQT'GIR+002+B:LFN'"),
            Ok(3)
        );
        assert_eq!(of("LIN+1'QTY+1:5'GIR+001+A:LFN+99999999:LQT'"), Err(1001));
        assert_eq!(of("LIN+1'"), Ok(1), "one when it does not say");
    }

    #[test]
    fn a_copy_is_as_the_one_before_it_where_it_does_not_say() {
        let copies = line(
            "LIN+1'QTY+1:2'GIR+001+A:LFN+Norte:LLO+Livro:LST+Sala:LSQ+Ciranda:LRP'\
             GIR+002+Sul:LLO'",
        )
        .copies
        .unwrap();
        let second = CopyAsked {
            branch: "Sul".to_owned(),
            kind: "Livro".to_owned(),
            sequence: "Sala".to_owned(),
            ..CopyAsked::default()
        };
        assert_eq!(copies[1], second, "its fund and its rotation are its own");
    }

    #[test]
    fn a_shelfmark_is_the_copy_s_or_else_the_title_s() {
        let of = |segments: &str| line(segments).copies.unwrap()[0].shelfmark.clone();
        assert_eq!(
            of("LIN+1'IMD+L+230+:::869.3'GIR+001+869.3 I62:LSM'"),
            "869.3 I62"
        );
        assert_eq!(of("LIN+1'IMD+L+230+:::869.3'GIR+001+870:LCL'"), "870");
        assert_eq!(of("LIN+1'IMD+L+230+:::869.3'"), "869.3");
    }
}
