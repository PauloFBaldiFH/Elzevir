// SPDX-License-Identifier: GPL-3.0-or-later
//! A vendor's invoice: its number, dates and shipping cost, whether it is open, and how
//! two numbers are told apart (docs/specs/acquisitions/receiving.md, items 1 to 5).
//!
//! The vendor, the shipping fund and the lines received on it are kept outside the
//! domain, as a basket's vendor and contract are.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::amount::Amount;

/// Most characters of an invoice's number. Koha's `aqinvoices.invoicenumber` has no limit.
pub const MAX_INVOICE_NUMBER: usize = 100;

/// An invoice's fields as staff filled them in; [`InvoiceDraft::checked`] makes them an
/// [`Invoice`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceDraft {
    /// Its number, as the vendor wrote it.
    pub number: String,
    /// The day the vendor shipped it (Koha: `shipmentdate`).
    pub shipped_on: Option<Date>,
    /// The day of the bill (Koha: `billingdate`).
    pub billed_on: Option<Date>,
    /// The shipping cost, in millionths of the library's currency (Koha: `shipmentcost`).
    pub shipping: Option<Amount>,
}

/// A checked invoice header (item 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invoice {
    /// Its number, 1 to 100 characters, trimmed.
    pub number: String,
    /// The day it was shipped.
    pub shipped_on: Option<Date>,
    /// The day of the bill.
    pub billed_on: Option<Date>,
    /// The shipping cost, zero or more; `None` when there is none.
    pub shipping: Option<Amount>,
}

/// Why an invoice was refused (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum InvoiceRefusal {
    /// The number is empty once trimmed (Koha: `AddInvoice` makes nothing).
    #[error("the invoice needs a number")]
    NumberMissing,
    /// The number is longer than 100 characters or holds a control character.
    #[error("the invoice's number takes 1 to 100 characters")]
    NumberTooLong,
}

impl InvoiceRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NumberMissing => "invoice-error-number-missing",
            Self::NumberTooLong => "invoice-error-number-too-long",
        }
    }
}

impl InvoiceDraft {
    /// The invoice, trimmed and checked (item 1). The shipping cost is an [`Amount`], so
    /// it is never negative: a credit goes in an adjustment (item 6).
    ///
    /// Koha: `C4::Acquisition::AddInvoice` and `ModInvoice`.
    ///
    /// # Errors
    /// [`InvoiceRefusal`] for a number that is empty, too long or holds a control character.
    pub fn checked(self) -> Result<Invoice, InvoiceRefusal> {
        let number = self.number.trim();
        if number.is_empty() {
            return Err(InvoiceRefusal::NumberMissing);
        }
        if number.chars().count() > MAX_INVOICE_NUMBER || number.chars().any(char::is_control) {
            return Err(InvoiceRefusal::NumberTooLong);
        }
        Ok(Invoice {
            number: number.to_owned(),
            shipped_on: self.shipped_on,
            billed_on: self.billed_on,
            shipping: self.shipping,
        })
    }
}

impl Invoice {
    /// The fields again, as a form shows them.
    #[must_use]
    pub fn draft(&self) -> InvoiceDraft {
        InvoiceDraft {
            number: self.number.clone(),
            shipped_on: self.shipped_on,
            billed_on: self.billed_on,
            shipping: self.shipping,
        }
    }

    /// The key two numbers of one vendor are compared by when warning of a repeated one
    /// (item 3).
    #[must_use]
    pub fn number_key(&self) -> String {
        number_key(&self.number)
    }
}

/// The key of an invoice number: trimmed and lowercased, so `NF-12 ` and `nf-12` are the
/// same number (item 3). Koha compares with `LIKE '%number%'`, so it also finds numbers
/// that only contain the one typed; the Elzevir does not, on purpose.
///
/// Koha: `acqui/parcels.pl`, `AcqWarnOnDuplicateInvoice`, `GetInvoices(invoicenumber)`.
#[must_use]
pub fn number_key(number: &str) -> String {
    number.trim().to_lowercase()
}

/// Whether an invoice is open or closed, and since when (item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InvoiceState {
    /// It still receives lines.
    Open,
    /// It was closed on this day (Koha: `closedate`).
    Closed(Date),
}

/// Why closing or reopening was refused (item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum InvoiceStateRefusal {
    /// The invoice is closed already.
    #[error("the invoice is closed already")]
    AlreadyClosed,
    /// The invoice is open, so there is nothing to reopen.
    #[error("the invoice is open")]
    NotClosed,
}

impl InvoiceStateRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::AlreadyClosed => "invoice-error-already-closed",
            Self::NotClosed => "invoice-error-not-closed",
        }
    }
}

impl InvoiceState {
    /// The state of a stored closing day.
    #[must_use]
    pub const fn of(closed_on: Option<Date>) -> Self {
        match closed_on {
            Some(day) => Self::Closed(day),
            None => Self::Open,
        }
    }

    /// The closing day, if closed.
    #[must_use]
    pub const fn closed_on(self) -> Option<Date> {
        match self {
            Self::Open => None,
            Self::Closed(day) => Some(day),
        }
    }

    /// The invoice closed on `today`.
    ///
    /// Koha: `C4::Acquisition::CloseInvoice`, which sets the day again on a closed one;
    /// here a closed invoice is refused, since the person read it open.
    ///
    /// # Errors
    /// [`InvoiceStateRefusal::AlreadyClosed`] when it is closed.
    pub const fn close(self, today: Date) -> Result<Self, InvoiceStateRefusal> {
        match self {
            Self::Open => Ok(Self::Closed(today)),
            Self::Closed(_) => Err(InvoiceStateRefusal::AlreadyClosed),
        }
    }

    /// The invoice open again.
    ///
    /// Koha: `C4::Acquisition::ReopenInvoice`.
    ///
    /// # Errors
    /// [`InvoiceStateRefusal::NotClosed`] when it is open.
    pub const fn reopen(self) -> Result<Self, InvoiceStateRefusal> {
        match self {
            Self::Open => Err(InvoiceStateRefusal::NotClosed),
            Self::Closed(_) => Ok(Self::Open),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn draft(number: &str) -> InvoiceDraft {
        InvoiceDraft {
            number: number.to_owned(),
            ..InvoiceDraft::default()
        }
    }

    #[test]
    fn a_number_is_trimmed_and_needs_one_to_a_hundred_characters() {
        assert_eq!(draft("  NF 12 ").checked().unwrap().number, "NF 12");
        assert_eq!(draft("   ").checked(), Err(InvoiceRefusal::NumberMissing));
        assert_eq!(
            draft(&"9".repeat(MAX_INVOICE_NUMBER))
                .checked()
                .unwrap()
                .number,
            "9".repeat(MAX_INVOICE_NUMBER)
        );
        assert_eq!(
            draft(&"9".repeat(MAX_INVOICE_NUMBER + 1)).checked(),
            Err(InvoiceRefusal::NumberTooLong)
        );
        assert_eq!(
            draft("NF\u{7}12").checked(),
            Err(InvoiceRefusal::NumberTooLong)
        );
    }

    #[test]
    fn the_fields_come_back_as_typed() {
        let typed = InvoiceDraft {
            number: "NF-77".to_owned(),
            shipped_on: Some(date(2026, 12, 1)),
            billed_on: Some(date(2026, 12, 3)),
            shipping: Some(Amount::from_millionths(12_500_000).unwrap()),
        };
        assert_eq!(typed.clone().checked().unwrap().draft(), typed);
    }

    #[test]
    fn numbers_compare_trimmed_and_without_case() {
        assert_eq!(number_key(" NF-Ä12 "), number_key("nf-ä12"));
        // Koha's `LIKE '%1%'` also finds `12`; whole numbers only here.
        assert_ne!(number_key("1"), number_key("12"));
    }

    #[test]
    fn an_invoice_closes_and_reopens_once() {
        let today = date(2026, 12, 17);
        let closed = InvoiceState::Open.close(today).unwrap();
        assert_eq!(closed.closed_on(), Some(today));
        assert_eq!(closed.close(today), Err(InvoiceStateRefusal::AlreadyClosed));
        assert_eq!(closed.reopen(), Ok(InvoiceState::Open));
        assert_eq!(
            InvoiceState::Open.reopen(),
            Err(InvoiceStateRefusal::NotClosed)
        );
        assert_eq!(InvoiceState::of(Some(today)), closed);
    }
}
