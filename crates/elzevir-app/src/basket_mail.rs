// SPDX-License-Identifier: GPL-3.0-or-later
//! A basket's order sent to its vendor by e-mail (docs/specs/acquisitions/orders.md,
//! item 8): who it goes to, which lines it lists, its text, and the mail server that
//! sends it at once.

use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::vendor::Contact;
use elzevir_domain::notice_text::{NoticeText, fill};

use crate::baskets::{BasketChangeRefusal, StoredBasket};
use crate::notices::MailNowError;
use crate::order_lines::StoredLine;
use crate::serial_claims::Recipient;
use crate::vendors::StoredVendor;

/// A basket's order ready to be written: its recipients and the lines it lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedOrder<'a> {
    /// The vendor's name.
    pub vendor_name: String,
    /// The basket's name.
    pub basket_name: String,
    /// The contact it goes to.
    pub to: Recipient,
    /// The other contacts that receive orders, in copy.
    pub copies: Vec<Recipient>,
    /// The lines it lists: new and ordered ones, in the basket's order.
    pub lines: Vec<&'a StoredLine>,
}

/// The order of `basket` from `vendor`, listing those of `lines` that are new or ordered.
///
/// Koha: `C4::Letters::SendAlerts` (`orderacquisition`: the orders with status `new` or
/// `ordered`; the contacts of [`elzevir_domain::acquisitions::vendor::Vendor::order_recipients`])
///
/// # Errors
/// [`BasketChangeRefusal::NothingToOrder`] when no line is new or ordered, and
/// [`BasketChangeRefusal::NoOrdersContact`] when no contact receives orders (Koha:
/// `no_email`).
pub fn prepare_order<'a>(
    vendor: &StoredVendor,
    basket: &StoredBasket,
    lines: &'a [StoredLine],
) -> Result<PreparedOrder<'a>, BasketChangeRefusal> {
    let lines: Vec<&StoredLine> = lines
        .iter()
        .filter(|line| matches!(line.status, LineStatus::New | LineStatus::Ordered))
        .collect();
    if lines.is_empty() {
        return Err(BasketChangeRefusal::NothingToOrder);
    }
    let (to, copies) = vendor
        .vendor
        .order_recipients()
        .ok_or(BasketChangeRefusal::NoOrdersContact)?;
    let recipient = |contact: &Contact| Recipient {
        name: contact.name.clone(),
        email: contact.email.clone(),
    };
    Ok(PreparedOrder {
        vendor_name: vendor.vendor.name.clone(),
        basket_name: basket.basket.name.clone(),
        to: recipient(to),
        copies: copies.into_iter().map(recipient).collect(),
        lines,
    })
}

/// An order's e-mail as the page wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderMessage {
    /// The contact it goes to.
    pub to: Recipient,
    /// The other contacts, in copy.
    pub copies: Vec<Recipient>,
    /// The subject, one line.
    pub subject: String,
    /// The plain text.
    pub body: String,
}

impl PreparedOrder<'_> {
    /// The order's e-mail: `text` with the vendor's, the recipient's and the basket's
    /// names and `lines`, one per line as the page wrote them. Names and lines are put
    /// in as they are, so a brace in them is not read as a placeholder.
    #[must_use]
    pub fn message(&self, text: &NoticeText, lines: &[String]) -> OrderMessage {
        let lines = lines.join("\n");
        let values = [
            ("vendor", self.vendor_name.as_str()),
            ("contact", self.to.name.as_str()),
            ("basket", self.basket_name.as_str()),
            ("lines", lines.as_str()),
        ];
        OrderMessage {
            to: self.to.clone(),
            copies: self.copies.clone(),
            subject: fill(&text.subject, &values),
            body: fill(&text.body, &values),
        }
    }
}

/// The library's mail server for orders, which go at once and not through the notice
/// queue (item 8).
pub trait OrderMail: Send + Sync {
    /// Sends `message` from the acquisitions sender, with the acquisitions reply address.
    ///
    /// Koha: `C4::Letters::SendAlerts` (`orderacquisition`)
    ///
    /// # Errors
    ///
    /// When an address does not read, or the server refuses or cannot be reached.
    fn send_order(&self, message: &OrderMessage) -> Result<(), MailNowError>;
}
