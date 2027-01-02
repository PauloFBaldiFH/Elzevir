// SPDX-License-Identifier: GPL-3.0-or-later
//! A MARC file of orders, read as the quote of a vendor, and the rules a connection has for
//! such files (docs/specs/acquisitions/order-files.md).
//!
//! Koha: `Koha::MarcOrder`, `misc/cronjobs/marc_ordering_process.pl`, `marc_order_accounts`.

use std::sync::Arc;

use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::MAX_QUANTITY;
use elzevir_domain::acquisitions::rate::Discount;
use elzevir_domain::catalog::{IdentifierKind, MatchRule};
use elzevir_marc::Record;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{
    CopyAsked, EdiConnectionId, EdiKind, EdiRefusal, FoundMessage, LineRecord, LineSeen,
    LineTrouble, MAX_DESCRIPTION, MAX_FILE_NAME, MessageSeen, QuoteLine, QuoteRead, ReceivedFile,
    VendorRef,
};
use crate::file_ordering::{PlanProblem, amount};
use crate::import::ImportOptions;
use crate::import::ordering::{OrderRecord, OrderSource, order_sources};
use crate::import_detection::{ImportFormat, MAX_DETECTION_BYTES, detect_format};
use crate::matching::match_keys;
use crate::order_file::{
    FileOrder, FileOrderProblem, FilePrice, ItemOrder, MarcOrderMapping, Place, first_value,
};

/// The most records of one file (item 3).
pub const MAX_ORDER_RECORDS: u64 = 2_000;
/// The most rules of one connection.
pub const MAX_RULES: usize = 50;
/// Most characters of the value a rule looks for.
pub const MAX_RULE_VALUE: usize = 200;
/// What the message of a MARC file has for its own number, which no interchange gives
/// beside a digest for the number of the interchange.
pub const MARC_REFERENCE: &str = "MARC";

/// How the library writes its orders in MARC (`[acquisitions.marc_order]`), and its numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarcTerms {
    /// Where each value is.
    pub mapping: MarcOrderMapping,
    /// How prices are written.
    pub mark: DecimalMark,
}

impl Default for MarcTerms {
    fn default() -> Self {
        Self {
            mapping: MarcOrderMapping::default(),
            mark: DecimalMark::Point,
        }
    }
}

/// Shared by every line that is read with them.
pub type SharedMarcTerms = Arc<MarcTerms>;

/// How a rule finds a title in the catalog (item 8).
///
/// Koha: `marc_order_accounts.matcher_id`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FindsBy {
    /// The number of the record, with who gives it.
    ControlNumber,
    /// The ISBN.
    Isbn,
    /// The ISSN.
    Issn,
}

impl FindsBy {
    /// Each of them, in the order offered.
    pub const ALL: [Self; 3] = [Self::Isbn, Self::Issn, Self::ControlNumber];

    /// As it is stored, and as Fluent keys use it.
    #[must_use]
    pub const fn stored(self) -> &'static str {
        match self {
            Self::ControlNumber => "control",
            Self::Isbn => "isbn",
            Self::Issn => "issn",
        }
    }

    /// The one stored as `text`.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.stored() == text)
    }

    /// The rule of the import that looks so.
    #[must_use]
    pub const fn rule(self) -> MatchRule {
        match self {
            Self::ControlNumber => MatchRule::ControlNumber,
            Self::Isbn => MatchRule::Isbn,
            Self::Issn => MatchRule::Issn,
        }
    }
}

/// A rule of a connection for its MARC files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OrderRuleId(pub i64);

/// What a rule says (item 8).
///
/// Koha: `marc_order_accounts`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderRule {
    /// What the staff call it.
    pub description: String,
    /// The fund of the copies for which the file names none (Koha: `budget_id`).
    pub fund: Option<FundId>,
    /// The field and subfield of the first record that says which files it takes, `949$a`;
    /// empty for every file (Koha: `match_field`).
    pub field: String,
    /// The value it has there (Koha: `match_value`).
    pub value: String,
    /// Where the name of the basket is; empty for the name of the file (Koha:
    /// `basket_name_field`).
    pub name_field: String,
    /// How a title is found in the catalog; none for a new record each time.
    pub finds: Option<FindsBy>,
}

/// `text` as the place of a value in a record, as it is stored; empty stays empty.
fn place(text: &str) -> Result<String, EdiRefusal> {
    match text.trim() {
        "" => Ok(String::new()),
        text => (text.parse::<Place>())
            .map(|place| place.to_string())
            .map_err(|_| EdiRefusal::BadField),
    }
}

impl OrderRule {
    /// The rule as stored.
    ///
    /// # Errors
    ///
    /// The description, a field or the value is not taken, or one of the field and the value
    /// is missing.
    pub fn checked(&self) -> Result<Self, EdiRefusal> {
        let description = self.description.trim();
        let length = description.chars().count();
        if !(1..=MAX_DESCRIPTION).contains(&length) || description.chars().any(char::is_control) {
            return Err(EdiRefusal::BadDescription);
        }
        let (field, value) = (place(&self.field)?, self.value.trim());
        if field.is_empty() != value.is_empty()
            || value.chars().count() > MAX_RULE_VALUE
            || value.chars().any(char::is_control)
        {
            return Err(EdiRefusal::BadRuleValue);
        }
        Ok(Self {
            description: description.to_owned(),
            fund: self.fund,
            field,
            value: value.to_owned(),
            name_field: place(&self.name_field)?,
            finds: self.finds,
        })
    }

    /// Whether it takes the file whose first record is `first` (item 9).
    ///
    /// Koha: `Koha::MarcOrder::match_file_to_account`
    #[must_use]
    pub fn takes(&self, first: &Record) -> bool {
        self.field.is_empty() || said(first, &self.field).is_some_and(|said| said == self.value)
    }

    /// The name that the first record gives the basket.
    ///
    /// Koha: `Koha::MarcOrder::_check_file_for_basket_name`
    #[must_use]
    pub fn basket_name(&self, first: &Record) -> Option<String> {
        said(first, &self.name_field)
    }
}

/// What `record` has at the place written `at`, if anything.
fn said(record: &Record, at: &str) -> Option<String> {
    let said = first_value(record, at.parse().ok()?)?;
    let said = said.trim();
    (!said.is_empty()).then(|| said.to_owned())
}

/// A rule, as the page of a connection lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRule {
    /// The rule.
    pub id: OrderRuleId,
    /// What it says.
    pub rule: OrderRule,
    /// The code and the name of its fund.
    pub fund_name: String,
}

/// Why a record of a file is not ordered (orders.md, item 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordTrouble {
    /// The import cannot read it.
    Unreadable,
    /// Its fields cannot be paired, or its Items ask for what cannot be.
    Fields(FileOrderProblem),
    /// A value of it is not what it should be.
    Value(PlanProblem),
}

/// The ending of the name of a file of MARC records, by what is in `bytes`; `None` for
/// another kind of file.
#[must_use]
pub fn marc_extension(bytes: &[u8]) -> Option<&'static str> {
    let prefix = bytes.get(..MAX_DETECTION_BYTES).unwrap_or(bytes);
    let format = detect_format(prefix).format;
    [
        (ImportFormat::Iso2709, "mrc"),
        (ImportFormat::MarcXml, "xml"),
        (ImportFormat::MarcText, "mrk"),
    ]
    .into_iter()
    .find_map(|(one, extension)| (one == format).then_some(extension))
}

/// Whether `bytes` are a file of MARC records, by what is in them.
#[must_use]
pub fn is_marc(bytes: &[u8]) -> bool {
    marc_extension(bytes).is_some()
}

/// A file as it was read, with its first record.
#[derive(Debug)]
pub struct MarcQuote {
    /// The quote.
    pub read: QuoteRead,
    /// The first record that could be read, by which a rule takes the file.
    pub first: Option<Record>,
}

/// The records of `bytes`; `None` when it is none of MARC, or has too many.
fn records(bytes: &[u8], options: &ImportOptions) -> Option<Vec<OrderSource>> {
    let (count, sources) = order_sources(bytes, options, |index| index < MAX_ORDER_RECORDS).ok()?;
    (1..=MAX_ORDER_RECORDS).contains(&count).then_some(sources)
}

impl ReceivedFile {
    /// Reads the MARC file `bytes`, which came from `connection` (items 1 and 3).
    ///
    /// # Errors
    ///
    /// [`EdiRefusal::NoRecords`] when it cannot be read or has none, and
    /// [`EdiRefusal::TooManyRecords`] when it has more than are taken.
    pub fn of_marc(
        name: &str,
        bytes: Vec<u8>,
        connection: EdiConnectionId,
    ) -> Result<Self, EdiRefusal> {
        let (count, _) = order_sources(bytes.as_slice(), &ImportOptions::default(), |_| false)
            .map_err(|_| EdiRefusal::NoRecords)?;
        if count == 0 {
            return Err(EdiRefusal::NoRecords);
        }
        if count > MAX_ORDER_RECORDS {
            return Err(EdiRefusal::TooManyRecords);
        }
        let name: String = (name.chars().filter(|one| !one.is_control()))
            .take(MAX_FILE_NAME)
            .collect();
        let message = FoundMessage {
            interchange_at: 0,
            message_at: 0,
            sender: String::new(),
            interchange: format!("{:x}", Sha256::digest(&bytes)),
            reference: MARC_REFERENCE.to_owned(),
            kind: Ok(EdiKind::Quote),
            number: name.clone(),
            order_number: None,
            lines: u32::try_from(count).unwrap_or(u32::MAX),
            warnings: 0,
            test: false,
        };
        Ok(Self {
            name,
            bytes,
            messages: vec![message],
            of: Some(connection),
        })
    }
}

/// What the file says, for its page (edifact.md, item 33); what each record orders is in what
/// applying it does.
pub(super) fn seen(bytes: &[u8]) -> Option<MessageSeen> {
    let lines = (records(bytes, &ImportOptions::default())?.iter())
        .map(|source| {
            let mut line = LineSeen {
                number: (source.index + 1).to_string(),
                ..LineSeen::default()
            };
            if let Ok(found) = &source.read {
                line.title.clone_from(&found.record.work_title);
                line.author = (found.record.contributions.iter().find(|one| one.primary))
                    .map(|one| one.heading.clone())
                    .unwrap_or_default();
                line.products = (found.record.instance.identifiers.iter())
                    .filter(|one| one.kind == IdentifierKind::Isbn)
                    .map(|one| one.value.clone())
                    .collect();
            }
            line
        })
        .collect();
    Some(MessageSeen {
        marc: true,
        lines,
        ..MessageSeen::default()
    })
}

impl MarcQuote {
    /// The orders of `bytes`; `None` when they no longer read (item 4).
    #[must_use]
    pub fn of(bytes: &[u8], terms: &MarcTerms, options: &ImportOptions) -> Option<Self> {
        let sources = records(bytes, options)?;
        let first = (sources.iter())
            .find_map(|source| source.read.as_ref().ok())
            .map(|found| found.marc.clone());
        let lines = (sources.into_iter())
            .map(|source| {
                source.read.map_or_else(
                    |_| unread(LineRecord::Unread, RecordTrouble::Unreadable),
                    |found| line(found, terms),
                )
            })
            .collect();
        Some(Self {
            read: QuoteRead {
                order_number: None,
                currency: String::new(),
                lines,
            },
            first,
        })
    }
}

/// A line that cannot be ordered.
fn unread(record: LineRecord, why: RecordTrouble) -> QuoteLine {
    QuoteLine {
        trouble: Some(LineTrouble::Record(why)),
        ..QuoteLine::of_file(record)
    }
}

/// The line of a record.
fn line(found: OrderRecord, terms: &MarcTerms) -> QuoteLine {
    let OrderRecord { record, marc } = found;
    let numbers = (match_keys(&record).into_iter())
        .filter(|key| key.rule == MatchRule::Isbn)
        .map(|key| key.key)
        .collect();
    let order = match crate::order_file::read(&marc, &terms.mapping) {
        Ok(order) => order,
        Err(problem) => return unread(LineRecord::Whole(record), RecordTrouble::Fields(problem)),
    };
    match ordered(&order, terms.mark) {
        Ok(ordered) => QuoteLine {
            numbers,
            ..ordered.line(LineRecord::Whole(record))
        },
        Err(problem) => unread(LineRecord::Whole(record), RecordTrouble::Value(problem)),
    }
}

/// What a record orders, with its texts read.
struct Ordered {
    copies: Vec<CopyAsked>,
    price: Option<Amount>,
    replacement: Option<Amount>,
    discount: Option<Discount>,
}

impl Ordered {
    fn line(self, record: LineRecord) -> QuoteLine {
        QuoteLine {
            quantity: u16::try_from(self.copies.len()).unwrap_or(u16::MAX),
            copies: Ok(self.copies),
            price: self.price,
            replacement: self.replacement,
            discount: self.discount,
            ..QuoteLine::of_file(record)
        }
    }
}

/// Koha: `Koha::MarcOrder::_create_item_fields_from_syspref`, `create_items_and_generate_order_hash`
fn ordered(order: &FileOrder, mark: DecimalMark) -> Result<Ordered, PlanProblem> {
    let record = &order.record;
    let number =
        |text: &Option<String>| (text.as_deref()).map(|text| amount(text, mark)).transpose();
    let copies = if order.items.is_empty() {
        let quantity = match record.quantity.as_deref().map(str::trim) {
            None | Some("") => 1,
            Some(text) => (text.parse::<u16>().ok())
                .filter(|quantity| *quantity <= MAX_QUANTITY)
                .ok_or_else(|| PlanProblem::Quantity(text.to_owned()))?,
        };
        let one = CopyAsked {
            fund: text(record.fund.as_ref()),
            ..CopyAsked::default()
        };
        vec![one; usize::from(quantity)]
    } else {
        (order.items.iter())
            .map(|item| Ok(copy(item, number(&item.price)?)))
            .collect::<Result<Vec<_>, PlanProblem>>()?
    };
    let price = match &record.price {
        None => None,
        Some(FilePrice::Found(amount)) => Some(*amount),
        Some(FilePrice::Mapped(text)) => Some(amount(text, mark)?),
    };
    let discount = match record.discount.as_deref() {
        None => None,
        Some(text) => {
            Discount::parse(text, mark).map_err(|_| PlanProblem::Discount(text.to_owned()))?
        }
    };
    Ok(Ordered {
        copies,
        price,
        replacement: number(&record.replacement_price)?,
        discount,
    })
}

fn text(said: Option<&String>) -> String {
    said.map(|said| said.trim().to_owned()).unwrap_or_default()
}

/// A copy, with its place where the sequence of EDIFACT is and its collection where the
/// sublocation is.
fn copy(item: &ItemOrder, price: Option<Amount>) -> CopyAsked {
    CopyAsked {
        fund: text(item.fund.as_ref()),
        branch: text(item.home_branch.as_ref()),
        kind: text(item.policy.as_ref()),
        sequence: text(item.location.as_ref()),
        sublocation: text(item.collection.as_ref()),
        shelfmark: text(item.call_number.as_ref()),
        barcode: text(item.barcode.as_ref()),
        rotation: String::new(),
        holding: text(item.holding_branch.as_ref()),
        number: text(item.copy_number.as_ref()),
        price,
    }
}

impl QuoteLine {
    /// A line of a file that orders nothing yet.
    fn of_file(record: LineRecord) -> Self {
        Self {
            record,
            numbers: Vec::new(),
            quantity: 0,
            copies: Ok(Vec::new()),
            price: None,
            unit: None,
            note: String::new(),
            vendor_note: String::new(),
            vendor_ref: VendorRef::default(),
            replacement: None,
            discount: None,
            of_file: true,
            trouble: None,
        }
    }
}
