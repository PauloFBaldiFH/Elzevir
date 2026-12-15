// SPDX-License-Identifier: GPL-3.0-or-later
//! What a print of cards reads of each patron (docs/specs/circulation/patron-cards.md,
//! items 14 and 39): the card values, read for every patron of a print in one pass, each
//! as the patron record shows it.

use elzevir_domain::card_design::{CardLanguage, CardPart, CardValues, OrderKey};
use jiff::civil::Date;

/// The most cards one print takes (item 43).
pub const MAX_PRINT: usize = 1_000;

/// One value of an additional patron field printed on cards (item 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintedValue {
    /// A text field's text, or a list field's option label.
    Text(String),
    /// A date field's date, written in the design's language.
    Date(Date),
}

/// What a card can print of one patron (item 14): never the CPF, the address, the
/// contacts, the date of birth or the notes (section 1, item 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronCardData {
    /// The given name, if registered.
    pub given_name: Option<String>,
    /// The surname.
    pub surname: String,
    /// The card number.
    pub card_number: String,
    /// The name of the patron's category.
    pub category: String,
    /// The name of the patron's home branch.
    pub home_branch: String,
    /// The date of the last enrolment.
    pub enrolled: Date,
    /// The date of expiry, if any.
    pub expires: Option<Date>,
    /// The values of each additional field printed on cards, by the field's number, in
    /// the order they were registered.
    pub fields: Vec<(i64, Vec<PrintedValue>)>,
}

impl PatronCardData {
    /// The given name and surname, as section 1, item 2 writes the name.
    #[must_use]
    pub fn full_name(&self) -> String {
        match self.given_name.as_deref().map(str::trim) {
            Some(given) if !given.is_empty() => format!("{given} {}", self.surname),
            _ => self.surname.clone(),
        }
    }

    /// The card's values, dates written in `language` (item 14); several values of one
    /// additional field are joined by a comma.
    #[must_use]
    pub fn values(&self, language: CardLanguage) -> CardValues {
        let mut values = vec![
            (CardPart::FullName, self.full_name()),
            (CardPart::Surname, self.surname.clone()),
            (CardPart::CardNumber, self.card_number.clone()),
            (CardPart::Category, self.category.clone()),
            (CardPart::HomeBranch, self.home_branch.clone()),
            (CardPart::EnrolledOn, language.format(self.enrolled)),
        ];
        if let Some(given) = &self.given_name {
            values.push((CardPart::GivenName, given.clone()));
        }
        if let Some(expires) = self.expires {
            values.push((CardPart::ExpiresOn, language.format(expires)));
        }
        for (field, printed) in &self.fields {
            let written: Vec<String> = printed
                .iter()
                .map(|value| match value {
                    PrintedValue::Text(text) => text.clone(),
                    PrintedValue::Date(date) => language.format(*date),
                })
                .collect();
            values.push((CardPart::AdditionalField(*field), written.join(", ")));
        }
        CardValues(values)
    }

    /// What ordering reads of the card (item 40.5).
    #[must_use]
    pub fn order_key(&self) -> OrderKey<'_> {
        OrderKey {
            card_number: &self.card_number,
            given_name: self.given_name.as_deref().unwrap_or_default(),
            surname: &self.surname,
        }
    }
}
