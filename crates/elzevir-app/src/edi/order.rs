// SPDX-License-Identifier: GPL-3.0-or-later
//! The order of a basket as an EDIFACT file (docs/specs/acquisitions/edifact.md, items 37 to
//! 48): what a connection says of its orders, and the text from what is known of the basket.
//!
//! Koha: `Koha::EDI::create_edi_order`, `Koha::Edifact::Order`.

use elzevir_domain::catalog::{isbn10, isbn13};
use elzevir_edifact::{Amount, CopyFact, Envelope, MAX_NUMBER, Order, OrderLine, Party};
use jiff::civil::DateTime;
use serde::{Deserialize, Serialize};

use super::{EdiConnectionId, EdiRefusal, GivenBy, OwnCode, VendorRef};
use crate::baskets::BasketId;
use crate::order_lines::LineId;

/// An order that was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EdiOrderId(pub i64);

/// Whether orders go by a connection (item 37).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OrdersGo {
    /// They do not.
    #[default]
    No,
    /// They go marked as a test, which the vendor does not act upon.
    AsTest,
    /// They go for real.
    ForReal,
}

impl OrdersGo {
    /// Each of them, in the order offered.
    pub const ALL: [Self; 3] = [Self::No, Self::AsTest, Self::ForReal];

    /// As it is stored, and as Fluent keys use it.
    #[must_use]
    pub const fn stored(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::AsTest => "test",
            Self::ForReal => "real",
        }
    }

    /// The one stored as `text`.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.stored() == text)
    }
}

/// What the number of an order is (item 38).
///
/// Koha: `vendor_edi_accounts.po_is_basketname`
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OrderNumber {
    /// The number of the basket.
    #[default]
    Basket,
    /// Its name.
    Name,
}

impl OrderNumber {
    /// Each of them, in the order offered.
    pub const ALL: [Self; 2] = [Self::Basket, Self::Name];

    /// As it is stored, and as Fluent keys use it.
    #[must_use]
    pub const fn stored(self) -> &'static str {
        match self {
            Self::Basket => "basket",
            Self::Name => "name",
        }
    }

    /// The one stored as `text`.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.stored() == text)
    }
}

/// Which place of a copy is told (item 38).
///
/// Koha: the `EdifactLSQ` and `EdifactLSL` preferences
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CopyPlace {
    /// Its shelving place.
    Sublocation,
    /// Its collection.
    Collection,
}

impl CopyPlace {
    /// Each of them, in the order offered.
    pub const ALL: [Self; 2] = [Self::Sublocation, Self::Collection];

    /// As it is stored, and as Fluent keys use it.
    #[must_use]
    pub const fn stored(self) -> &'static str {
        match self {
            Self::Sublocation => "sublocation",
            Self::Collection => "collection",
        }
    }

    /// The one stored as `text`.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.stored() == text)
    }
}

/// How orders go by a connection (items 37 and 38). A new one takes none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrdersBy {
    /// Whether they do.
    pub go: OrdersGo,
    /// What the number of an order is.
    pub number: OrderNumber,
    /// What goes as the sequence of a copy (`LSQ`).
    pub sequence: Option<CopyPlace>,
    /// What goes as its sublocation (`LSL`).
    pub sublocation: Option<CopyPlace>,
    /// Whether an order that answers a quote is marked so (item 66; Koha: the standard
    /// `BIC`).
    #[serde(default)]
    pub marks_answers: bool,
}

/// What is known of a basket to write its order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderFacts {
    /// The basket.
    pub basket: BasketId,
    /// Its name.
    pub name: String,
    /// What is said to the vendor of all of it.
    pub note: String,
    /// The vendor's code, and who gives it.
    pub vendor: (String, GivenBy),
    /// How the connection takes orders.
    pub by: OrdersBy,
    /// The code of the branch that pays, or that of the whole library.
    pub buyer: Option<OwnCode>,
    /// The lines that were ordered.
    pub lines: Vec<LineFacts>,
}

/// What is known of a line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineFacts {
    /// Its number; the vendor sends it back.
    pub line: i64,
    /// The ISBN of the title as it is kept.
    pub isbn: Option<String>,
    /// Another EAN of it.
    pub ean: Option<String>,
    /// Its ISSN.
    pub issn: Option<String>,
    /// Its author.
    pub author: Option<String>,
    /// The title.
    pub title: String,
    /// Who publishes it.
    pub publisher: Option<String>,
    /// When it was published, as written.
    pub published: Option<String>,
    /// How many copies.
    pub quantity: u16,
    /// The code of the fund that pays.
    pub fund: String,
    /// The note for the vendor.
    pub note: String,
    /// The list price, in millionths.
    pub price: i64,
    /// Its currency.
    pub currency: Option<String>,
    /// What is known of each copy.
    pub copies: Vec<CopyKnown>,
    /// What the vendor called it in a quote (item 66).
    pub called: VendorRef,
}

/// What is known of a copy, in the codes the vendor is told (item 43).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopyKnown {
    /// The branch it is for.
    pub branch: Option<String>,
    /// The kind of Item.
    pub kind: Option<String>,
    /// Its shelving place.
    pub sublocation: Option<String>,
    /// Its collection.
    pub collection: Option<String>,
    /// Its shelfmark.
    pub shelfmark: Option<String>,
}

impl CopyKnown {
    fn place(&self, place: Option<CopyPlace>) -> Option<&String> {
        match place? {
            CopyPlace::Sublocation => self.sublocation.as_ref(),
            CopyPlace::Collection => self.collection.as_ref(),
        }
    }

    /// Koha: `Koha::Edifact::Order::gir_segments`
    fn told(&self, fund: &str, by: OrdersBy) -> Vec<(CopyFact, String)> {
        let fund = fund.to_owned();
        [
            (CopyFact::Fund, Some(&fund)),
            (CopyFact::Branch, self.branch.as_ref()),
            (CopyFact::StockCategory, self.kind.as_ref()),
            (CopyFact::Sequence, self.place(by.sequence)),
            (CopyFact::Sublocation, self.place(by.sublocation)),
            (CopyFact::Shelfmark, self.shelfmark.as_ref()),
        ]
        .into_iter()
        .filter_map(|(fact, value)| Some((fact, value?.trim().to_owned())))
        .filter(|(_, value)| !value.is_empty())
        .collect()
    }
}

/// An order as a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderFile {
    /// Its number, which the vendor names in what it answers.
    pub number: String,
    /// Whether it is a test.
    pub test: bool,
    /// The file.
    pub bytes: Vec<u8>,
    /// How many of its titles have no number.
    pub unnumbered: usize,
}

impl OrderFacts {
    /// The file of the order `id`, made at `at` in the time of the library. The same facts,
    /// number and time give the same bytes (item 46).
    ///
    /// # Errors
    ///
    /// Why there can be none (item 40).
    pub fn file(&self, id: EdiOrderId, at: DateTime) -> Result<OrderFile, EdiRefusal> {
        if self.lines.is_empty() {
            return Err(EdiRefusal::NothingOrdered);
        }
        let buyer = self.buyer.as_ref().ok_or(EdiRefusal::NoOwnCode)?;
        let currency = self.currency()?;
        let number = self.number()?;
        let test = match self.by.go {
            OrdersGo::No => return Err(EdiRefusal::NoOrdersConnection),
            OrdersGo::AsTest => true,
            OrdersGo::ForReal => false,
        };
        let party = |code: &str, given_by: &str| Party {
            code: code.to_owned(),
            given_by: given_by.to_owned(),
        };
        let envelope = Envelope {
            sender: party(&buyer.code, &buyer.given_by),
            recipient: party(&self.vendor.0, self.vendor.1.code()),
            prepared: at,
            reference: format!("{:014}", id.0),
            application: "ORDERS".to_owned(),
            test,
        };
        let lines: Vec<OrderLine> = self.lines.iter().map(|one| one.told(self.by)).collect();
        let bare = |one: &&OrderLine| one.ean.is_none() && one.other.is_none();
        let unnumbered = lines.iter().filter(bare).count();
        let order = Order {
            reference: format!("ME{:012}", id.0),
            number: number.clone(),
            note: self.note.clone(),
            currency,
            answers_quote: self.by.marks_answers
                && self.lines.iter().any(|line| !line.called.is_empty()),
            lines,
        };
        Ok(OrderFile {
            number,
            test,
            bytes: order.write(&envelope),
            unnumbered,
        })
    }

    /// The number of the order.
    ///
    /// Koha: `Koha::Edifact::Order::beginning_of_message`, `purchase_order_number`
    fn number(&self) -> Result<String, EdiRefusal> {
        match self.by.number {
            OrderNumber::Basket => Ok(format!("{:011}", self.basket.0)),
            OrderNumber::Name if self.name.trim().chars().count() > MAX_NUMBER => {
                Err(EdiRefusal::NameTooLong)
            }
            OrderNumber::Name => Ok(self.name.trim().to_owned()),
        }
    }

    /// The one currency of the lines; none in a library without currencies.
    fn currency(&self) -> Result<Option<String>, EdiRefusal> {
        let mut currencies = self.lines.iter().map(|line| &line.currency);
        let first = currencies.next().cloned().flatten();
        if currencies.all(|other| *other == first) {
            Ok(first)
        } else {
            Err(EdiRefusal::MixedCurrencies)
        }
    }
}

impl LineFacts {
    /// Koha: `Koha::Edifact::Order::order_line`, `item_description`
    fn told(&self, by: OrdersBy) -> OrderLine {
        let book = self.isbn.as_deref().and_then(isbn13);
        let other = match (book.as_deref().and_then(isbn10), &self.issn) {
            (Some(ten), _) => Some((ten, "IB")),
            (None, Some(serial)) => Some((serial.replace('-', ""), "IS")),
            (None, None) => None,
        };
        let product = Some(self.called.product.trim()).filter(|number| !number.is_empty());
        // What the catalog has goes first: somebody may have corrected it.
        let ean = (book.or_else(|| self.ean.as_deref().and_then(thirteen)))
            .or_else(|| product.and_then(thirteen));
        let told = |number: &&str| thirteen(number).is_none() && isbn13(number).is_none();
        let vendor_line = Some(&self.called).filter(|called| !called.number.is_empty());
        let described = [
            ("009", self.author.as_deref()),
            ("050", Some(self.title.as_str())),
            ("109", self.publisher.as_deref()),
            ("170", self.published.as_deref()),
        ];
        OrderLine {
            ean,
            other,
            description: (described.into_iter())
                .filter_map(|(code, text)| Some((code, text?.trim().to_owned())))
                .filter(|(_, text)| !text.is_empty())
                .collect(),
            quantity: self.quantity.into(),
            copies: (self.copies.iter())
                .map(|copy| copy.told(&self.fund, by))
                .filter(|facts| !facts.is_empty())
                .collect(),
            note: self.note.clone(),
            // Koha writes a price of zero too: a vendor takes none for zero all the same.
            price: Some(Amount(self.price)),
            number: self.line.to_string(),
            vendor_product: product.filter(told).map(str::to_owned),
            vendor_line: vendor_line
                .map(|called| (called.qualifier.clone(), called.number.clone())),
        }
    }
}

/// The thirteen digits of an EAN.
fn thirteen(text: &str) -> Option<String> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    (digits.len() == 13).then_some(digits)
}

/// An order that was made, as the page of its basket lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiOrder {
    /// The order.
    pub id: EdiOrderId,
    /// Its number.
    pub number: String,
    /// Whether it is a test.
    pub test: bool,
    /// When it was made, in the time of the library.
    pub made_at: DateTime,
    /// How it goes to the vendor.
    pub goes: Goes,
}

/// How an order goes to the vendor (item 83).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goes {
    /// By whoever downloads it.
    ByHand,
    /// It waits for the next round.
    Waits,
    /// It was put in the folder then.
    Went(DateTime),
}

/// What the page of a basket says of its orders by EDIFACT (items 39 and 46).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasketOrders {
    /// The connection that takes the orders of its vendor, and whether as a test; none when
    /// no connection does.
    pub by: Option<(EdiConnectionId, bool)>,
    /// The orders made of it, the newest first.
    pub made: Vec<EdiOrder>,
    /// Whether an order made now would not be the same as the newest.
    pub changed: bool,
}

/// A line of an order, by the number the vendor sends back.
#[must_use]
pub fn line_of(reference: &str) -> Option<LineId> {
    reference.trim().parse().ok().map(LineId)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> OrderFacts {
        OrderFacts {
            basket: BasketId(12),
            name: "Ficção 2027".to_owned(),
            note: String::new(),
            vendor: ("7890000000017".to_owned(), GivenBy::Ean),
            by: OrdersBy {
                go: OrdersGo::ForReal,
                sequence: Some(CopyPlace::Collection),
                ..OrdersBy::default()
            },
            buyer: Some(OwnCode {
                branch: None,
                code: "7890000000024".to_owned(),
                given_by: "14".to_owned(),
            }),
            lines: vec![LineFacts {
                line: 1202,
                isbn: Some("978-0-00-000002-6".to_owned()),
                title: "O livro inventado".to_owned(),
                quantity: 1,
                fund: "LIVROS".to_owned(),
                price: 25_500_000,
                currency: Some("BRL".to_owned()),
                copies: vec![CopyKnown {
                    branch: Some("CENTRAL".to_owned()),
                    sublocation: Some("ESTANTE".to_owned()),
                    collection: Some("FIC".to_owned()),
                    ..CopyKnown::default()
                }],
                ..LineFacts::default()
            }],
        }
    }

    fn file(facts: &OrderFacts) -> Result<OrderFile, EdiRefusal> {
        let at = jiff::civil::date(2027, 1, 4).at(9, 5, 0, 0);
        facts.file(EdiOrderId(42), at)
    }

    fn text(facts: &OrderFacts) -> String {
        let bytes = file(facts).unwrap().bytes;
        bytes.into_iter().map(char::from).collect()
    }

    #[test]
    fn an_order_says_what_the_connection_says_of_it() {
        let text = text(&facts());
        assert!(text.contains("+00000000000042++ORDERS'"), "{text}");
        assert!(text.contains("BGM+220+00000000012+9'"), "{text}");
        assert!(text.contains("LIN+1++9780000000026:EN'PIA+5+"), "{text}");
        assert!(
            text.contains("GIR+001+LIVROS:LFN+CENTRAL:LLO+FIC:LSQ'"),
            "{text}"
        );
        assert!(text.contains("PRI+AAE:25.50:CA'RFF+LI:1202'"), "{text}");

        let mut named = facts();
        named.by.number = OrderNumber::Name;
        named.by.go = OrdersGo::AsTest;
        let made = file(&named).unwrap();
        assert_eq!(
            (&*made.number, made.test, made.unnumbered),
            ("Ficção 2027", true, 0)
        );
        assert_eq!(file(&named).unwrap(), made, "the same every time");
    }

    #[test]
    fn an_order_that_would_not_be_understood_is_refused() {
        let refused = |change: &dyn Fn(&mut OrderFacts)| {
            let mut facts = facts();
            change(&mut facts);
            file(&facts).unwrap_err()
        };
        assert_eq!(
            refused(&|one| one.lines.clear()),
            EdiRefusal::NothingOrdered
        );
        assert_eq!(refused(&|one| one.buyer = None), EdiRefusal::NoOwnCode);
        assert_eq!(
            refused(&|one| one.by.go = OrdersGo::No),
            EdiRefusal::NoOrdersConnection
        );
        let other = LineFacts {
            currency: Some("EUR".to_owned()),
            ..facts().lines.remove(0)
        };
        assert_eq!(
            refused(&|one| one.lines.push(other.clone())),
            EdiRefusal::MixedCurrencies
        );
        assert_eq!(
            refused(&|one| {
                one.by.number = OrderNumber::Name;
                one.name = "x".repeat(36);
            }),
            EdiRefusal::NameTooLong
        );
    }

    #[test]
    fn a_title_goes_by_whatever_number_it_has() {
        let of = |change: &dyn Fn(&mut LineFacts)| {
            let mut line = LineFacts::default();
            change(&mut line);
            let told = line.told(OrdersBy::default());
            (told.ean, told.other)
        };
        let ten = |one: &mut LineFacts| one.isbn = Some("0-00-000002-7".to_owned());
        let (ean, other) = of(&ten);
        assert!(ean.is_some_and(|ean| ean.starts_with("978000000002")));
        assert_eq!(other, Some(("0000000027".to_owned(), "IB")));
        assert_eq!(
            of(&|one| one.ean = Some("7890000000031".to_owned())),
            (Some("7890000000031".to_owned()), None)
        );
        assert_eq!(
            of(&|one| one.issn = Some("0000-0000".to_owned())),
            (None, Some(("00000000".to_owned(), "IS")))
        );
        assert_eq!(of(&|_| {}), (None, None));
    }
}
