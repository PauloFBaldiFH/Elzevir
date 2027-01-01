// SPDX-License-Identifier: GPL-3.0-or-later
//! A message: what it is, whom it names, and its lines
//! (docs/specs/acquisitions/edifact.md, items 8 to 11).

use jiff::civil::Date;

use crate::amount::Amount;
use crate::interchange::{Party, Warning};
use crate::line::Line;
use crate::segment::Segment;

/// What a message is for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MessageKind {
    /// `QUOTES`: what the vendor offers.
    Quote,
    /// `ORDERS`: what the library buys.
    Order,
    /// `ORDRSP`: what the vendor answers to an order.
    OrderResponse,
    /// `INVOIC`: what it charges for.
    Invoice,
    /// Another one of the standard, by its code.
    Other(String),
}

impl MessageKind {
    fn of(code: &str) -> Self {
        match code {
            "QUOTES" => Self::Quote,
            "ORDERS" => Self::Order,
            "ORDRSP" => Self::OrderResponse,
            "INVOIC" => Self::Invoice,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// Somebody a message names, by what they are in it: `BY` who buys, `SU` who sells, `DP`
/// where it goes, `IV` who pays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedParty {
    /// What they are.
    pub role: String,
    /// Their code.
    pub party: Party,
}

/// Something added to the price or taken from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Charge {
    /// Whether it is taken from the price.
    pub allowance: bool,
    /// What it is for: `DL` is the delivery, `DI` a discount.
    pub service: String,
    /// How much, when it is said as an amount.
    pub amount: Option<Amount>,
}

/// A message that was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// The number its sender gave it within the interchange.
    pub reference: String,
    /// What it is for.
    pub kind: MessageKind,
    /// The kind of document (`220` an order, `31C` a quote, `380` an invoice).
    pub code: String,
    /// The number of the document: of the invoice, of the quote, of the response.
    pub number: String,
    /// What it does: `9` the original, `7` the same again, `1` a cancellation, `4` a change,
    /// `27` a refusal, `29` an acceptance.
    pub function: String,
    /// Its dates, by what each is, as written.
    pub dates: Vec<(String, String)>,
    /// Other documents it names: `ON` an order of the library.
    pub references: Vec<(String, String)>,
    /// Who buys, who sells, and others.
    pub parties: Vec<NamedParty>,
    /// The currency of its amounts; empty when it does not say.
    pub currency: String,
    /// What is charged for the whole of it.
    pub charges: Vec<Charge>,
    /// Its totals, by what each is: `129` all the lines, `9` what is to be paid.
    pub totals: Vec<(String, Amount)>,
    /// Its lines.
    pub lines: Vec<Line>,
    /// What does not add up in it.
    pub warnings: Vec<Warning>,
}

impl Message {
    /// Reads the segments from the header of a message to its trailer.
    ///
    /// Koha: `Koha::Edifact::Message::new`, `lineitems`
    pub(crate) fn of(segments: &[Segment]) -> Self {
        let first = |tag: &str| segments.iter().find(|segment| segment.tag == tag);
        let said = |segment: Option<&Segment>, element, component| {
            segment
                .and_then(|segment| segment.at(element, component))
                .unwrap_or_default()
                .to_owned()
        };
        let (header, beginning) = (first("UNH"), first("BGM"));
        let mut message = Self {
            reference: said(header, 0, 0),
            kind: MessageKind::of(&said(header, 1, 0)),
            code: said(beginning, 0, 0),
            number: said(beginning, 1, 0),
            function: said(beginning, 2, 0),
            dates: Vec::new(),
            references: Vec::new(),
            parties: Vec::new(),
            currency: String::new(),
            charges: Vec::new(),
            totals: Vec::new(),
            lines: Vec::new(),
            warnings: Vec::new(),
        };
        let start = |tags: &[&str]| {
            (segments.iter())
                .position(|segment| tags.contains(&segment.tag.as_str()))
                .unwrap_or(segments.len())
        };
        let end = start(&["UNS", "CNT", "UNT"]);
        let lines = start(&["LIN"]).min(end);
        message.head(segments.get(..lines).unwrap_or_default());
        let of_lines = segments.get(lines..end).unwrap_or_default();
        for line in of_lines.chunk_by(|_, next| next.tag != "LIN") {
            message.lines.push(Line::of(line, &mut message.warnings));
        }
        message.foot(segments.get(end..).unwrap_or_default(), segments.len());
        message
    }

    /// What comes before the lines.
    fn head(&mut self, segments: &[Segment]) {
        let pair = |segment: &Segment| {
            let code = segment.at(0, 0)?.to_owned();
            Some((code, segment.at(0, 1)?.to_owned()))
        };
        for segment in segments {
            match segment.tag.as_str() {
                "DTM" => self.dates.extend(pair(segment)),
                "RFF" => self.references.extend(pair(segment)),
                "CUX" if self.currency.is_empty() => {
                    segment
                        .at(0, 1)
                        .unwrap_or_default()
                        .clone_into(&mut self.currency);
                }
                "NAD" => self.parties.push(NamedParty {
                    role: segment.at(0, 0).unwrap_or_default().to_owned(),
                    party: Party {
                        code: segment.at(1, 0).unwrap_or_default().to_owned(),
                        given_by: segment.at(1, 2).unwrap_or_default().to_owned(),
                    },
                }),
                _ => {}
            }
        }
        self.charges = charges(segments, "", &mut self.warnings);
    }

    /// What comes after the lines: the totals, and the counts that say whether all arrived.
    fn foot(&mut self, segments: &[Segment], whole: usize) {
        for segment in segments {
            match segment.tag.as_str() {
                "MOA" => self.totals.extend(amount(segment, "", &mut self.warnings)),
                // `2` counts the lines; `1` adds up the quantities, which each vendor does in
                // its own way.
                "CNT" if segment.at(0, 0) == Some("2") => {
                    let said = segment.at(0, 1).unwrap_or_default();
                    if Amount::read(said) != whole_number(self.lines.len()) {
                        self.warnings.push(Warning::Lines {
                            said: said.to_owned(),
                            found: self.lines.len(),
                        });
                    }
                }
                "UNT" => {
                    let said = segment.at(0, 0).unwrap_or_default();
                    if said.parse() != Ok(whole) {
                        self.warnings.push(Warning::Segments {
                            said: said.to_owned(),
                            found: whole,
                        });
                    }
                    let closed = segment.at(1, 0).unwrap_or_default();
                    if closed != self.reference {
                        self.warnings.push(Warning::Reference {
                            opened: self.reference.clone(),
                            closed: closed.to_owned(),
                        });
                    }
                }
                _ => {}
            }
        }
    }

    /// The date of `qualifier`: `137` of the message, `131` of the tax, `36` the last day of a
    /// quote. `None` when it is absent or is no day.
    ///
    /// Koha: `Koha::Edifact::Message::message_date`, `tax_point_date`, `expiry_date`
    #[must_use]
    pub fn date(&self, qualifier: &str) -> Option<Date> {
        day(find(&self.dates, qualifier)?)
    }

    /// The code of who has `role` in it.
    ///
    /// Koha: `Koha::Edifact::Message::buyer_ean`, `supplier_ean`
    #[must_use]
    pub fn party(&self, role: &str) -> Option<&Party> {
        (self.parties.iter())
            .find(|named| named.role == role)
            .map(|named| &named.party)
    }

    /// The number of the library's order it names.
    ///
    /// Koha: `Koha::Edifact::Message::purchase_order_number`
    #[must_use]
    pub fn order_number(&self) -> Option<&str> {
        find(&self.references, "ON").map(String::as_str)
    }

    /// What the delivery costs. `None` when it charges none.
    ///
    /// Koha: `Koha::Edifact::Message::shipment_charge`, which adds up every amount before the
    /// lines, whatever it is.
    #[must_use]
    pub fn delivery(&self) -> Option<Amount> {
        let mut found = (self.charges.iter())
            .filter(|charge| !charge.allowance && charge.service == "DL")
            .filter_map(|charge| charge.amount)
            .peekable();
        found.peek()?;
        found
            .try_fold(0_i64, |sum, amount| sum.checked_add(amount.0))
            .map(Amount)
    }
}

/// `count` as an amount, to compare with how a vendor writes it (`3`, `3.0`).
fn whole_number(count: usize) -> Option<Amount> {
    Amount::read(&count.to_string())
}

/// The first value of `qualifier`.
pub(crate) fn find<'a, T>(pairs: &'a [(String, T)], qualifier: &str) -> Option<&'a T> {
    (pairs.iter())
        .find(|(code, _)| code == qualifier)
        .map(|(_, value)| value)
}

/// The day of a date as the trade writes it: `20240123`, and with an hour after it.
pub(crate) fn day(text: &str) -> Option<Date> {
    let digits = text.get(..8)?;
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Date::new(
        digits.get(..4)?.parse().ok()?,
        digits.get(4..6)?.parse().ok()?,
        digits.get(6..)?.parse().ok()?,
    )
    .ok()
}

/// What an amount (`MOA`) is, and how much. One that cannot be read is told.
pub(crate) fn amount(
    segment: &Segment,
    line: &str,
    warnings: &mut Vec<Warning>,
) -> Option<(String, Amount)> {
    let qualifier = segment.at(0, 0)?;
    let text = segment.at(0, 1)?;
    let read = Amount::read(text);
    if read.is_none() {
        warnings.push(Warning::Unreadable {
            line: line.to_owned(),
            what: format!("{} {qualifier}", segment.tag),
            text: text.to_owned(),
        });
    }
    Some((qualifier.to_owned(), read?))
}

/// The charges and the allowances among `segments`, each with the first amount after it.
pub(crate) fn charges(
    segments: &[Segment],
    line: &str,
    warnings: &mut Vec<Warning>,
) -> Vec<Charge> {
    let mut charges: Vec<Charge> = Vec::new();
    let mut open = false;
    for segment in segments {
        match segment.tag.as_str() {
            "ALC" => {
                charges.push(Charge {
                    allowance: segment.at(0, 0) == Some("A"),
                    service: segment.at(4, 0).unwrap_or_default().to_owned(),
                    amount: None,
                });
                open = true;
            }
            "MOA" if open => {
                if let Some(charge) = charges.last_mut() {
                    charge.amount = amount(segment, line, warnings).map(|(_, amount)| amount);
                }
                open = false;
            }
            // What may be between a charge and its amount.
            "ALI" | "DTM" | "QTY" | "RNG" | "PCD" => {}
            _ => open = false,
        }
    }
    charges
}
