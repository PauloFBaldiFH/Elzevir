// SPDX-License-Identifier: GPL-3.0-or-later
//! What a message says, for whoever is to look at it
//! (docs/specs/acquisitions/edifact.md, item 33).

use elzevir_edifact::{Line, NoteSubject, read};
use jiff::civil::Date;

pub use elzevir_edifact::Warning as Trouble;

use super::OwnCode;

/// Why a line is not there, by the codes of the trade (`EDItEUR`'s list 8B, of which 7B is a
/// part).
///
/// Koha: `Koha::Edifact::Line::translate_8B`
const WHY_NOT: [&str; 33] = [
    "AB", "AD", "AU", "CS", "FQ", "HK", "IB", "IP", "MD", "NK", "NN", "NP", "NQ", "NS", "OB", "OF",
    "OP", "OR", "PK", "PN", "RE", "RF", "RM", "RP", "RR", "SD", "SN", "SO", "ST", "TO", "TU", "UB",
    "UC",
];

/// What was done with a line of an order, by the codes of the trade (`EDItEUR`'s list 12B).
///
/// Koha: `Koha::Edifact::Line::translate_12B`
const WHAT_WAS_DONE: [&str; 40] = [
    "100", "101", "102", "103", "104", "110", "200", "201", "202", "203", "205", "206", "207",
    "210", "220", "221", "222", "223", "300", "301", "400", "401", "402", "403", "404", "405",
    "406", "407", "408", "409", "410", "411", "412", "500", "800", "900", "901", "902", "903",
    "999",
];

/// What a message says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessageSeen {
    /// It is a file of MARC records, which says nothing but its lines.
    pub marc: bool,
    /// What it does: `9` the original, `7` the same again, `1` a cancellation, `4` a change,
    /// `27` a refusal, `29` an acceptance.
    pub function: String,
    /// The day of the document.
    pub day: Option<Date>,
    /// The code of who sent it.
    pub sender: String,
    /// The code of who it is for.
    pub recipient: String,
    /// The library says its codes, and this is none of them.
    pub for_another: bool,
    /// The number of the interchange.
    pub interchange: String,
    /// Its own number there.
    pub reference: String,
    /// The currency of its amounts; empty when it does not say.
    pub currency: String,
    /// What does not add up in it, and in its interchange.
    pub troubles: Vec<Trouble>,
    /// Its lines.
    pub lines: Vec<LineSeen>,
}

/// What a line says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineSeen {
    /// Its number in the message.
    pub number: String,
    /// What is done with it, by the code of the standard; empty when it does not say.
    pub action: String,
    /// The title.
    pub title: String,
    /// The author.
    pub author: String,
    /// The numbers of the product, each once.
    pub products: Vec<String>,
    /// How many, by what each number is.
    pub quantities: Vec<(String, u32)>,
    /// The price of one copy in millionths, and what it is by the code of the standard.
    pub price: Option<(String, i64)>,
    /// The order line of the library it is about.
    pub order_line: Option<String>,
    /// The day it will be there.
    pub available_on: Option<Date>,
    /// What the vendor says of it by a code.
    pub answers: Vec<Answer>,
    /// What it says in words.
    pub notes: Vec<String>,
}

/// What a vendor says by a code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Of a list of the trade, with a name in the interface.
    Known(&'static str),
    /// Another one.
    Other(String),
}

impl Answer {
    fn of(list: &str, code: &str) -> Self {
        let codes: &[&'static str] = match list {
            "8B" | "7B" => &WHY_NOT,
            "12B" => &WHAT_WAS_DONE,
            _ => &[],
        };
        (codes.iter())
            .find(|known| **known == code)
            .map_or_else(|| Self::Other(code.to_owned()), |known| Self::Known(known))
    }

    /// Every code that has a name in the interface.
    pub fn known() -> impl Iterator<Item = &'static str> {
        WHY_NOT.into_iter().chain(WHAT_WAS_DONE)
    }
}

/// What the message at this place of `bytes` says; `None` when the file has none there.
#[must_use]
pub fn seen(
    bytes: &[u8],
    (interchange_at, message_at): (usize, usize),
    own: &[OwnCode],
) -> Option<MessageSeen> {
    if super::is_marc(bytes) {
        return super::marc::seen(bytes);
    }
    let interchange = read(bytes).ok()?.into_iter().nth(interchange_at)?;
    let mut troubles = interchange.warnings;
    let message = interchange.messages.into_iter().nth(message_at)?;
    let day = message.date("137");
    troubles.extend(message.warnings);
    let recipient = interchange.recipient.code;
    let ours = |own: &OwnCode| own.code.eq_ignore_ascii_case(&recipient);
    Some(MessageSeen {
        marc: false,
        function: message.function,
        day,
        sender: interchange.sender.code,
        for_another: !own.is_empty() && !own.iter().any(ours),
        recipient,
        interchange: interchange.reference,
        reference: message.reference,
        currency: message.currency,
        troubles,
        lines: message.lines.iter().map(line).collect(),
    })
}

fn line(line: &Line) -> LineSeen {
    let text = |code| line.described(code).unwrap_or_default();
    let (surname, forename) = (text("010"), text("011"));
    let author = match (surname, forename) {
        (surname, "") => surname.to_owned(),
        (surname, forename) => format!("{surname}, {forename}"),
    };
    let mut products: Vec<String> = Vec::new();
    for product in &line.products {
        if !products.contains(&product.number) {
            products.push(product.number.clone());
        }
    }
    let of_it = (line.notes.iter()).filter(|note| note.subject != NoteSubject::Internal);
    LineSeen {
        number: line.number.clone(),
        action: line.action.clone(),
        title: text("050").to_owned(),
        author,
        products,
        quantities: line.quantities.clone(),
        price: (line.prices.first()).map(|price| (price.qualifier.clone(), price.amount.0)),
        order_line: line.reference("LI").map(str::to_owned),
        available_on: line.date("44"),
        answers: (of_it.filter(|note| !note.code.is_empty()))
            .map(|note| Answer::of(&note.list, &note.code))
            .collect(),
        notes: (line.notes.iter())
            .filter(|note| !note.text.is_empty())
            .map(|note| note.text.clone())
            .collect(),
    }
}
