// SPDX-License-Identifier: GPL-3.0-or-later
//! What acquisitions need from a vendor: its addresses and phone, the currencies and taxes
//! of its prices, its discount, delivery time, payment methods and other names
//! (docs/specs/acquisitions/vendors.md, items 14 to 19).

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::currency::CurrencyCode;
use super::rate::{Discount, TaxRate};

/// The longest postal or physical address, in characters (item 14).
pub const MAX_ADDRESS: usize = 1_000;

/// The longest phone, fax, account number or type, in characters (item 14).
pub const MAX_SHORT_TEXT: usize = 100;

/// The longest website, in characters, as Koha's `url` (item 14).
pub const MAX_WEBSITE: usize = 255;

/// The longest delivery time, in days (item 17).
pub const MAX_DELIVERY_DAYS: u16 = 999;

/// The longest payment method name, in characters (item 18).
pub const MAX_PAYMENT_METHOD: usize = 100;

/// The most payment methods a vendor names (item 18).
pub const MAX_PAYMENT_METHODS: usize = 50;

/// The longest other name, in characters (item 19).
pub const MAX_OTHER_NAME: usize = 200;

/// The most other names a vendor has (item 19).
pub const MAX_OTHER_NAMES: usize = 50;

/// The acquisitions fields of a vendor (items 14 to 19). Empty texts mean "none".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Purchasing {
    /// The postal address, on several lines (Koha: `postal`).
    pub postal_address: String,
    /// The physical address, on several lines (Koha: `address1` to `address4`).
    pub physical_address: String,
    /// The vendor's phone.
    pub phone: String,
    /// The vendor's fax.
    pub fax: String,
    /// The vendor's website; linked only when it begins with `http://` or `https://`.
    pub website: String,
    /// The library's number at the vendor (Koha: `accountnumber`).
    pub account_number: String,
    /// What kind of vendor it is, in the library's words (Koha: `type`).
    pub kind: String,
    /// The currency of its list prices; `None` is the library's active one (item 15).
    pub list_currency: Option<CurrencyCode>,
    /// The currency of its invoices; `None` is the library's active one (item 15).
    pub invoice_currency: Option<CurrencyCode>,
    /// Whether its list prices include tax (Koha: `listincgst`).
    pub list_includes_tax: bool,
    /// Whether its invoice prices include tax (Koha: `invoiceincgst`).
    pub invoice_includes_tax: bool,
    /// The tax rate the library is charged (item 16).
    pub tax_rate: Option<TaxRate>,
    /// The discount on everything ordered from it (item 16).
    pub discount: Option<Discount>,
    /// Its usual delivery time in days (item 17).
    pub delivery_days: Option<u16>,
    /// The payment methods it takes, by the names they had when chosen (item 18).
    pub payment_methods: Vec<String>,
    /// Its other names, in the order given (item 19; Koha: `aqbookseller_aliases`).
    pub other_names: Vec<String>,
}

impl Purchasing {
    /// The fields of a new vendor: list and invoice prices include tax, as Koha's form
    /// starts (item 15).
    #[must_use]
    pub fn new_vendor() -> Self {
        Self {
            list_includes_tax: true,
            invoice_includes_tax: true,
            ..Self::default()
        }
    }

    /// The fields as stored: texts trimmed, empty payment methods and other names dropped,
    /// a payment method named twice kept once (items 14 to 19).
    ///
    /// # Errors
    /// [`PurchasingRefusal`] naming the first rule broken; an other name's problem names
    /// its row, counted from 1 among the rows sent.
    pub fn checked(self, vendor_name: &str) -> Result<Self, PurchasingRefusal> {
        let text = |value: &str, most, field| {
            let value = value.trim();
            if value.chars().count() > most {
                Err(PurchasingRefusal::TooLong(field))
            } else {
                Ok(value.to_owned())
            }
        };
        if self
            .delivery_days
            .is_some_and(|days| days > MAX_DELIVERY_DAYS)
        {
            return Err(PurchasingRefusal::DeliveryTooLong);
        }
        Ok(Self {
            postal_address: text(
                &self.postal_address,
                MAX_ADDRESS,
                PurchasingField::PostalAddress,
            )?,
            physical_address: text(
                &self.physical_address,
                MAX_ADDRESS,
                PurchasingField::PhysicalAddress,
            )?,
            phone: text(&self.phone, MAX_SHORT_TEXT, PurchasingField::Phone)?,
            fax: text(&self.fax, MAX_SHORT_TEXT, PurchasingField::Fax)?,
            website: text(&self.website, MAX_WEBSITE, PurchasingField::Website)?,
            account_number: text(
                &self.account_number,
                MAX_SHORT_TEXT,
                PurchasingField::AccountNumber,
            )?,
            kind: text(&self.kind, MAX_SHORT_TEXT, PurchasingField::Kind)?,
            payment_methods: payment_methods(self.payment_methods)?,
            other_names: other_names(self.other_names, vendor_name)?,
            ..self
        })
    }

    /// Whether the website can be linked: it begins with `http://` or `https://`.
    #[must_use]
    pub fn links_website(&self) -> bool {
        let lower = self.website.to_ascii_lowercase();
        lower.starts_with("http://") || lower.starts_with("https://")
    }
}

fn payment_methods(methods: Vec<String>) -> Result<Vec<String>, PurchasingRefusal> {
    let mut kept: Vec<String> = Vec::new();
    for method in methods {
        let method = method.trim();
        if method.is_empty()
            || kept
                .iter()
                .any(|seen| seen.to_lowercase() == method.to_lowercase())
        {
            continue;
        }
        if method.chars().count() > MAX_PAYMENT_METHOD {
            return Err(PurchasingRefusal::TooLong(PurchasingField::PaymentMethod));
        }
        kept.push(method.to_owned());
    }
    if kept.len() > MAX_PAYMENT_METHODS {
        return Err(PurchasingRefusal::TooManyPaymentMethods);
    }
    Ok(kept)
}

fn other_names(names: Vec<String>, vendor_name: &str) -> Result<Vec<String>, PurchasingRefusal> {
    let vendor_name = folded(vendor_name);
    let mut kept: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for (index, name) in names.into_iter().enumerate() {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let row = index + 1;
        let refused = |problem| PurchasingRefusal::OtherName { row, problem };
        if name.chars().count() > MAX_OTHER_NAME {
            return Err(refused(OtherNameProblem::TooLong));
        }
        let key = folded(name);
        if key == vendor_name {
            return Err(refused(OtherNameProblem::SameAsName));
        }
        if seen.contains(&key) {
            return Err(refused(OtherNameProblem::Twice));
        }
        seen.push(key);
        kept.push(name.to_owned());
    }
    if kept.len() > MAX_OTHER_NAMES {
        return Err(PurchasingRefusal::TooManyOtherNames { count: kept.len() });
    }
    Ok(kept)
}

/// The key two other names, or an other name and the vendor's name, are compared by
/// (item 19): trimmed, without accents and in lower case.
#[must_use]
pub fn other_name_key(text: &str) -> String {
    folded(text)
}

/// `text` trimmed, without accents and in lower case, as other names are compared.
fn folded(text: &str) -> String {
    // Lowered as a whole, so a final Greek sigma stays final on both sides.
    text.trim()
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

/// A text field of [`Purchasing`], for the refusal that names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PurchasingField {
    /// The postal address.
    PostalAddress,
    /// The physical address.
    PhysicalAddress,
    /// The phone.
    Phone,
    /// The fax.
    Fax,
    /// The website.
    Website,
    /// The account number.
    AccountNumber,
    /// The type.
    Kind,
    /// A payment method.
    PaymentMethod,
}

impl PurchasingField {
    /// The field's name in forms and messages.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PostalAddress => "postal_address",
            Self::PhysicalAddress => "physical_address",
            Self::Phone => "phone",
            Self::Fax => "fax",
            Self::Website => "website",
            Self::AccountNumber => "account_number",
            Self::Kind => "kind",
            Self::PaymentMethod => "payment_method",
        }
    }
}

/// What is wrong with one other name (item 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OtherNameProblem {
    /// Longer than 200 characters.
    #[error("the other name takes at most 200 characters")]
    TooLong,
    /// The vendor's own name, ignoring case and accents.
    #[error("the other name is the vendor's name")]
    SameAsName,
    /// An earlier other name, ignoring case and accents.
    #[error("the other name was typed twice")]
    Twice,
}

/// Why the acquisitions fields of a vendor were refused (items 14 to 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PurchasingRefusal {
    /// A text is longer than its field takes.
    #[error("the {} is too long", .0.as_str())]
    TooLong(PurchasingField),
    /// The delivery time is above 999 days.
    #[error("the delivery time takes at most 999 days")]
    DeliveryTooLong,
    /// More than 50 payment methods.
    #[error("a vendor names at most 50 payment methods")]
    TooManyPaymentMethods,
    /// More than 50 other names remain once empty rows are dropped.
    #[error("{count} other names; a vendor has at most 50")]
    TooManyOtherNames {
        /// Other names sent that are not empty.
        count: usize,
    },
    /// An other name breaks its rule.
    #[error("other name {row}: {problem}")]
    OtherName {
        /// The row, counted from 1 among the rows sent.
        row: usize,
        /// What is wrong.
        problem: OtherNameProblem,
    },
}

impl PurchasingRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::TooLong(_) => "vendor-error-field-too-long",
            Self::DeliveryTooLong => "vendor-error-delivery-too-long",
            Self::TooManyPaymentMethods => "vendor-error-too-many-payment-methods",
            Self::TooManyOtherNames { .. } => "vendor-error-too-many-other-names",
            Self::OtherName { problem, .. } => match problem {
                OtherNameProblem::TooLong => "vendor-error-other-name-too-long",
                OtherNameProblem::SameAsName => "vendor-error-other-name-same",
                OtherNameProblem::Twice => "vendor-error-other-name-twice",
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Purchasing {
        Purchasing {
            other_names: list.iter().map(|name| (*name).to_owned()).collect(),
            ..Purchasing::new_vendor()
        }
    }

    #[test]
    fn texts_are_trimmed_and_empty_rows_dropped() {
        let checked = Purchasing {
            phone: "  (11) 5555-0100 ".into(),
            payment_methods: vec![" Boleto ".into(), String::new(), "boleto".into()],
            other_names: vec!["  ".into(), " Livraria do Centro ".into()],
            ..Purchasing::new_vendor()
        }
        .checked("Editora Exemplo")
        .unwrap();
        assert_eq!(checked.phone, "(11) 5555-0100");
        assert_eq!(checked.payment_methods, ["Boleto"]);
        assert_eq!(checked.other_names, ["Livraria do Centro"]);
        assert!(checked.list_includes_tax && checked.invoice_includes_tax);
    }

    #[test]
    fn an_other_name_like_the_name_or_typed_twice_is_refused_by_row() {
        assert_eq!(
            names(&["", "EDITORA ÉXEMPLO"]).checked("Editora Exemplo"),
            Err(PurchasingRefusal::OtherName {
                row: 2,
                problem: OtherNameProblem::SameAsName
            })
        );
        assert_eq!(
            names(&["Livraria Sul", "livraria súl"]).checked("Editora Exemplo"),
            Err(PurchasingRefusal::OtherName {
                row: 2,
                problem: OtherNameProblem::Twice
            })
        );
        let long = "x".repeat(MAX_OTHER_NAME + 1);
        assert_eq!(
            names(&[long.as_str()]).checked("Editora Exemplo"),
            Err(PurchasingRefusal::OtherName {
                row: 1,
                problem: OtherNameProblem::TooLong
            })
        );
    }

    #[test]
    fn limits_are_refused() {
        let many: Vec<String> = (0..=MAX_OTHER_NAMES).map(|n| format!("Nome {n}")).collect();
        let refusal = Purchasing {
            other_names: many,
            ..Purchasing::default()
        }
        .checked("Editora");
        assert_eq!(
            refusal,
            Err(PurchasingRefusal::TooManyOtherNames { count: 51 })
        );
        let website = Purchasing {
            website: "w".repeat(MAX_WEBSITE + 1),
            ..Purchasing::default()
        };
        assert_eq!(
            website.checked("Editora"),
            Err(PurchasingRefusal::TooLong(PurchasingField::Website))
        );
        let late = Purchasing {
            delivery_days: Some(1_000),
            ..Purchasing::default()
        };
        assert_eq!(
            late.checked("Editora"),
            Err(PurchasingRefusal::DeliveryTooLong)
        );
    }

    #[test]
    fn only_web_addresses_are_linked() {
        let site = |website: &str| Purchasing {
            website: website.into(),
            ..Purchasing::default()
        };
        assert!(site("HTTPS://exemplo.org").links_website());
        assert!(!site("exemplo.org").links_website());
        assert!(!site("javascript:alert(1)").links_website());
    }
}
