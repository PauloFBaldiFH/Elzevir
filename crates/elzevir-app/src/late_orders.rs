// SPDX-License-Identifier: GPL-3.0-or-later
//! Late order lines and their claims (docs/specs/acquisitions/late-orders.md, items 1 to 4,
//! 6, 9, 10, 13 and 14): which lines the late list shows, which vendors it offers, what the
//! writer records when lines are claimed from their vendor, and the expected date staff
//! change from the list.

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::late_order::{Delay, LineWait, Window};
use elzevir_domain::acquisitions::vendor::Contact;
use elzevir_domain::notice_text::{NoticeText, fill};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::basket_mail::OrderMessage;
use crate::baskets::BasketId;
use crate::order_lines::LineId;
use crate::serial_claims::Recipient;
use crate::staff::StaffId;
use crate::vendors::{StoredVendor, VendorId};

/// The most lines one claim names, as for serial issues.
pub const MAX_CLAIMED: usize = 1_000;

/// A line that can be claimed, with what the late list shows of it (items 4 and 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingLine {
    /// The line.
    pub line: LineId,
    /// Its version, which a change of its expected date must name (item 6).
    pub row_version: i64,
    /// Its basket.
    pub basket: BasketId,
    /// The basket's name.
    pub basket_name: String,
    /// The basket's vendor.
    pub vendor: VendorId,
    /// The vendor's name.
    pub vendor_name: String,
    /// The title of the record the line buys; `None` when the record was deleted.
    pub title: Option<String>,
    /// What the late rule reads.
    pub wait: LineWait,
    /// The day of each claim, oldest first (Koha: `aqorders_claims.claimed_on`).
    pub claims: Vec<Date>,
    /// What the page and the export show besides (items 5 and 7).
    pub details: LineDetails,
}

/// What the late list shows of a line besides the late rule, as Koha's columns
/// (`acqui/lateorders.tt`, items 5 and 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineDetails {
    /// The record's main contributor.
    pub author: Option<String>,
    /// The record's publisher.
    pub publisher: Option<String>,
    /// The record's date of publication, as written.
    pub published: Option<String>,
    /// The record's first ISBN.
    pub isbn: Option<String>,
    /// The day the basket was created.
    pub basket_created_on: Date,
    /// The library that manages the basket.
    pub branch: Option<String>,
    /// The budget of the line's fund.
    pub budget: String,
    /// The line's fund.
    pub fund: String,
    /// The line's internal note.
    pub note: String,
    /// The line's note for the vendor.
    pub vendor_note: String,
    /// The retail price of one copy (Koha: `rrp`).
    pub retail: Amount,
    /// The list price of one copy in the line's currency (Koha: `listprice`).
    pub list_price: Amount,
    /// The line's currency; `None` for the library's own.
    pub currency: Option<String>,
}

impl WaitingLine {
    /// The expected delivery date (item 3).
    #[must_use]
    pub fn expected_on(&self) -> Option<Date> {
        self.wait.expected_on()
    }
}

/// What the late list asks (items 2, 3 and 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LateQuery {
    /// How many days ago the basket must have been closed.
    pub delay: Delay,
    /// The expected delivery window.
    pub window: Window,
    /// Only this vendor's lines, when given.
    pub vendor: Option<VendorId>,
    /// Today, in the library's time zone.
    pub today: Date,
}

/// A vendor the late list offers (item 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LateVendor {
    /// The vendor.
    pub vendor: VendorId,
    /// Its name.
    pub name: String,
}

/// The late list: its lines, oldest expected date first and then by line, and the vendors
/// that have late lines for the delay and window, by name (item 5).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LateList {
    /// The late lines, of the chosen vendor when one was chosen.
    pub lines: Vec<WaitingLine>,
    /// The vendors with late lines, whichever was chosen.
    pub vendors: Vec<LateVendor>,
}

/// Picks the late lines of `waiting` for `query` (items 1 and 5).
///
/// Koha: `acqui/lateorders.pl` with `Koha::Acquisition::Orders::filter_by_lates`
#[must_use]
pub fn late_list(waiting: Vec<WaitingLine>, query: &LateQuery) -> LateList {
    let late: Vec<WaitingLine> = waiting
        .into_iter()
        .filter(|line| line.wait.is_late(query.delay, query.window, query.today))
        .collect();
    let mut vendors: Vec<LateVendor> = late
        .iter()
        .map(|line| (line.vendor, line.vendor_name.clone()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|(vendor, name)| LateVendor { vendor, name })
        .collect();
    vendors.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.vendor.cmp(&b.vendor))
    });
    let mut lines: Vec<WaitingLine> = late
        .into_iter()
        .filter(|line| query.vendor.is_none_or(|vendor| line.vendor == vendor))
        .collect();
    lines.sort_by_key(|line| (line.expected_on(), line.line));
    LateList { lines, vendors }
}

/// A claim the e-mail named, for the writer to record (items 10, 13 and 14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderClaim {
    /// The vendor claimed from.
    pub vendor: VendorId,
    /// The lines the e-mail named, in its order.
    pub lines: Vec<LineId>,
    /// Today in the library's time zone: the claim's day.
    pub today: Date,
}

/// A new expected date for a line waiting for its copies (item 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryChange {
    /// The line.
    pub line: LineId,
    /// The version the form was read at.
    pub row_version: i64,
    /// The day typed; `None` clears it, so the line again takes its basket's closing day
    /// plus the vendor's delivery time (item 3).
    pub delivery_on: Option<Date>,
}

/// A change made from the late list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LateOrderCommand {
    /// Records one claim for each of the vendor's lines that can still be claimed
    /// (items 13 and 14).
    Claim(OrderClaim),
    /// Changes a waiting line's expected date (item 6).
    ChangeDelivery(DeliveryChange),
    /// Brings Koha's claims of the lines the switch brought (item 15).
    MigrateKoha(Vec<crate::koha_migration::KohaOrderClaims>),
}

impl LateOrderCommand {
    /// The command kind kept in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Claim(_) => "acquisitions.claim_order_lines",
            Self::ChangeDelivery(_) => "acquisitions.change_delivery_date",
            Self::MigrateKoha(_) => "acquisitions.migrate_koha_order_claims",
        }
    }

    /// Whether the command changes a line's expected date, which needs basket management
    /// rather than receiving (items 6 and 8).
    #[must_use]
    pub const fn changes_a_delivery_date(&self) -> bool {
        matches!(self, Self::ChangeDelivery(_))
    }

    /// The permission it needs (late-orders.md, items 6 and 8). The writer then checks the
    /// basket of a delivery date.
    ///
    /// Koha: `acquisition.order_manage`, which `moddeliverydate.pl` asks, and
    /// `acquisition.order_receive`, which `lateorders.pl` asks.
    #[must_use]
    pub const fn permission(&self) -> crate::staff::Permission {
        if self.changes_a_delivery_date() {
            crate::staff::Permission::Orders
        } else {
            crate::staff::Permission::ReceiveOrders
        }
    }
}

/// What a claim recorded (item 14).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimRecorded {
    /// The lines that got a claim.
    pub claimed: Vec<LineId>,
    /// The lines no longer claimable when recorded, left without one.
    pub kept: Vec<LineId>,
}

/// What the switch of Koha's claims did (item 15).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimsSwitched {
    /// Claims brought.
    pub claims: usize,
    /// Lines that got their claims.
    pub lines: usize,
    /// Lines that already had claims here, so Koha's are not brought again.
    pub lines_again: usize,
    /// Koha's numbers of the lines that did not come, whose claims are left out.
    pub missing: Vec<u64>,
}

/// What a late order command did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LateOrderOutput {
    /// The claims were recorded.
    Claimed(ClaimRecorded),
    /// The expected date was saved; the line is now at `row_version`.
    DeliveryChanged {
        /// The line.
        line: LineId,
        /// Its new version.
        row_version: i64,
    },
    /// Koha's claims were brought.
    Switched(ClaimsSwitched),
}

/// Why a claim or a change of expected date is refused before anything is recorded
/// (items 6 and 10).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum LateOrderRefusal {
    /// No such vendor.
    #[error("no such vendor")]
    UnknownVendor,
    /// The claim names no line (Koha: `no_order_selected`).
    #[error("no line chosen")]
    Empty,
    /// More than [`MAX_CLAIMED`] lines.
    #[error("too many lines in one claim")]
    TooMany,
    /// A line named twice.
    #[error("a line is named twice")]
    Repeated(LineId),
    /// No such line.
    #[error("no such line")]
    UnknownLine(LineId),
    /// The line is in a basket of another vendor.
    #[error("the line is another vendor's")]
    OtherVendor(LineId),
    /// The line changed since the form was read.
    #[error("the line changed since it was read")]
    Stale(LineId),
    /// The line waits for nothing: its basket is open, or it is new, received in full or
    /// cancelled.
    #[error("the line is not waiting for copies")]
    NotWaiting(LineId),
    /// The staff member may not manage the line's basket (orders.md, item 4).
    #[error("the line's basket is not yours to manage")]
    NotYours(LineId),
    /// The vendor has no contact for acquisitions claims with an address (item 11; Koha:
    /// `no_email`).
    #[error("the vendor has no contact for claims")]
    NoClaimsContact,
}

impl LateOrderRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownVendor => "late-order-error-unknown-vendor",
            Self::Empty => "late-order-error-empty",
            Self::TooMany => "late-order-error-too-many",
            Self::Repeated(_) => "late-order-error-repeated",
            Self::UnknownLine(_) => "late-order-error-unknown-line",
            Self::OtherVendor(_) => "late-order-error-other-vendor",
            Self::Stale(_) => "late-order-error-stale",
            Self::NotWaiting(_) => "late-order-error-not-waiting",
            Self::NotYours(_) => "late-order-error-not-yours",
            Self::NoClaimsContact => "late-order-error-no-contact",
        }
    }
}

impl OrderClaim {
    /// The claim if its list of lines can be recorded: one to [`MAX_CLAIMED`] lines, each
    /// once (item 10); the writer checks each line's vendor and state.
    ///
    /// # Errors
    /// [`LateOrderRefusal::Empty`], [`LateOrderRefusal::TooMany`] or
    /// [`LateOrderRefusal::Repeated`].
    pub fn checked(self) -> Result<Self, LateOrderRefusal> {
        check_lines(&self.lines)?;
        Ok(self)
    }
}

/// A claim ready to be written: its recipients and the lines it names (items 10 and 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedClaim<'a> {
    /// The vendor's name.
    pub vendor_name: String,
    /// The contact it goes to.
    pub to: Recipient,
    /// The other contacts for acquisitions claims, in copy.
    pub copies: Vec<Recipient>,
    /// The lines it names, in the order ticked.
    pub lines: Vec<&'a WaitingLine>,
}

/// The claim of `ticked` from `vendor`, taken from `waiting` in the order ticked.
///
/// Koha: `C4::Letters::SendAlerts` (`claimacquisition`: the vendor of the first order; the
/// contacts with `claimacquisition`, ordered `acqprimary DESC`, the first in `To` and the
/// rest in `Cc`)
///
/// # Errors
/// The refusals of [`OrderClaim::checked`], [`LateOrderRefusal::UnknownLine`] for a line
/// that waits for nothing, [`LateOrderRefusal::OtherVendor`] for another vendor's line, and
/// [`LateOrderRefusal::NoClaimsContact`] (Koha: `no_email`).
pub fn prepare_claim<'a>(
    vendor: &StoredVendor,
    ticked: &[LineId],
    waiting: &'a [WaitingLine],
) -> Result<PreparedClaim<'a>, LateOrderRefusal> {
    check_lines(ticked)?;
    let lines = ticked
        .iter()
        .map(|id| {
            let line = waiting
                .iter()
                .find(|line| line.line == *id)
                .ok_or(LateOrderRefusal::UnknownLine(*id))?;
            if line.vendor == vendor.id {
                Ok(line)
            } else {
                Err(LateOrderRefusal::OtherVendor(*id))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (to, copies) = vendor
        .vendor
        .acquisitions_claim_recipients()
        .ok_or(LateOrderRefusal::NoClaimsContact)?;
    let recipient = |contact: &Contact| Recipient {
        name: contact.name.clone(),
        email: contact.email.clone(),
    };
    Ok(PreparedClaim {
        vendor_name: vendor.vendor.name.clone(),
        to: recipient(to),
        copies: copies.into_iter().map(recipient).collect(),
        lines,
    })
}

impl PreparedClaim<'_> {
    /// The claim's e-mail: `text` with the vendor's and the recipient's names and `lines`,
    /// one per line as the page wrote them (item 12). Names and lines are put in as they
    /// are, so a brace in them is not read as a placeholder.
    #[must_use]
    pub fn message(&self, text: &NoticeText, lines: &[String]) -> OrderMessage {
        let lines = lines.join("\n");
        let values = [
            ("vendor", self.vendor_name.as_str()),
            ("contact", self.to.name.as_str()),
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

/// Whether `lines` can make one claim: one to [`MAX_CLAIMED`] lines, each once (item 10).
fn check_lines(lines: &[LineId]) -> Result<(), LateOrderRefusal> {
    if lines.is_empty() {
        return Err(LateOrderRefusal::Empty);
    }
    if lines.len() > MAX_CLAIMED {
        return Err(LateOrderRefusal::TooMany);
    }
    let mut seen = BTreeSet::new();
    if let Some(line) = lines.iter().find(|line| !seen.insert(**line)) {
        return Err(LateOrderRefusal::Repeated(*line));
    }
    Ok(())
}

/// A storage failure, or a refusal, while reading late lines or recording a claim.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LateOrdersError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] LateOrderRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("late orders unavailable: {0}")]
    Unavailable(String),
}

/// Late lines and their claims in storage.
pub trait LateOrders: Send + Sync {
    /// Every line that can be claimed (item 9), with its claims.
    ///
    /// # Errors
    /// [`LateOrdersError::Unavailable`] when storage fails.
    fn waiting_lines(&self) -> Result<Vec<WaitingLine>, LateOrdersError>;

    /// The day of each claim of `line`, oldest first, whatever the line's state (item 14).
    ///
    /// # Errors
    /// [`LateOrdersError::Unavailable`] when storage fails.
    fn claims_of(&self, line: LineId) -> Result<Vec<Date>, LateOrdersError>;

    /// The library's own text of the claim's e-mail (`ORDER_CLAIM`, item 12); `None` keeps
    /// the built-in one.
    ///
    /// # Errors
    /// [`LateOrdersError::Unavailable`] when storage fails.
    fn claim_text(&self) -> Result<Option<NoticeText>, LateOrdersError>;

    /// The late list for `query` (items 1 and 5).
    ///
    /// # Errors
    /// [`LateOrdersError::Unavailable`] when storage fails.
    fn late_lines(&self, query: &LateQuery) -> Result<LateList, LateOrdersError> {
        Ok(late_list(self.waiting_lines()?, query))
    }

    /// Sends `command` to the writer as `actor`.
    ///
    /// # Errors
    /// [`LateOrdersError::Refused`] with the writer's reason, or a storage failure.
    fn change_late_orders(
        &self,
        actor: StaffId,
        command: LateOrderCommand,
    ) -> Result<LateOrderOutput, LateOrdersError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_domain::acquisitions::order_line::LineStatus;
    use jiff::ToSpan;
    use jiff::civil::date;

    const TODAY: Date = date(2027, 3, 10);

    fn waiting(line: i64, vendor: i64, name: &str, closed: i64, own: Option<i64>) -> WaitingLine {
        WaitingLine {
            line: LineId(line),
            row_version: 1,
            basket: BasketId(vendor),
            basket_name: "Cesta".to_owned(),
            vendor: VendorId(vendor),
            vendor_name: name.to_owned(),
            title: Some("Romance fictício".to_owned()),
            wait: LineWait {
                closed_on: TODAY.checked_sub(closed.days()).ok(),
                status: LineStatus::Ordered,
                quantity: 1,
                received: 0,
                delivery_on: own.and_then(|days| TODAY.checked_sub(days.days()).ok()),
                delivery_days: None,
            },
            claims: Vec::new(),
            details: LineDetails {
                author: None,
                publisher: None,
                published: None,
                isbn: None,
                basket_created_on: TODAY,
                branch: None,
                budget: "Livros 2027".to_owned(),
                fund: "Livros".to_owned(),
                note: String::new(),
                vendor_note: String::new(),
                retail: Amount::default(),
                list_price: Amount::default(),
                currency: None,
            },
        }
    }

    fn query(delay: u16, vendor: Option<i64>) -> LateQuery {
        LateQuery {
            delay: Delay::days(delay).unwrap(),
            window: Window::default(),
            vendor: vendor.map(VendorId),
            today: TODAY,
        }
    }

    #[test]
    fn the_list_sorts_by_expected_date_and_offers_vendors_by_name() {
        let lines = vec![
            waiting(1, 2, "livraria Beta", 2, None),
            waiting(2, 1, "Agência Alfa", 5, Some(1)),
            waiting(3, 1, "Agência Alfa", 9, None),
            waiting(4, 3, "Zeta", 0, None),
        ];
        let list = late_list(lines.clone(), &query(1, None));
        let ids: Vec<i64> = list.lines.iter().map(|line| line.line.0).collect();
        assert_eq!(ids, [3, 1, 2], "closed today is not late for a delay of 1");
        let names: Vec<&str> = list.vendors.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["Agência Alfa", "livraria Beta"]);

        let alfa = late_list(lines, &query(1, Some(1)));
        assert_eq!(alfa.lines.len(), 2, "only the chosen vendor's lines");
        assert_eq!(alfa.vendors.len(), 2, "the vendors stay offered");
    }

    #[test]
    fn a_claim_names_each_line_once() {
        let claim = |lines: Vec<i64>| OrderClaim {
            vendor: VendorId(1),
            lines: lines.into_iter().map(LineId).collect(),
            today: TODAY,
        };
        assert_eq!(claim(vec![]).checked(), Err(LateOrderRefusal::Empty));
        assert_eq!(
            claim(vec![1, 2, 1]).checked(),
            Err(LateOrderRefusal::Repeated(LineId(1)))
        );
        let too_many = (0..=i64::try_from(MAX_CLAIMED).unwrap()).collect();
        assert_eq!(claim(too_many).checked(), Err(LateOrderRefusal::TooMany));
        assert!(claim(vec![2, 1]).checked().is_ok());
    }

    fn stored_vendor(id: i64, contacts: Vec<Contact>) -> StoredVendor {
        StoredVendor {
            id: VendorId(id),
            row_version: 1,
            vendor: elzevir_domain::acquisitions::vendor::Vendor {
                name: "Agência Alfa".to_owned(),
                active: true,
                notes: String::new(),
                contacts,
                purchasing: elzevir_domain::acquisitions::purchasing::Purchasing::new_vendor(),
            },
        }
    }

    #[test]
    fn a_claim_names_one_vendor_s_waiting_lines_and_its_claims_contacts() {
        let waiting = vec![
            waiting(1, 1, "Agência Alfa", 5, None),
            waiting(2, 1, "Agência Alfa", 3, None),
            waiting(3, 2, "Livraria Beta", 3, None),
        ];
        let contact = |name: &str, email: &str, primary: bool| Contact {
            name: name.to_owned(),
            email: email.to_owned(),
            acquisitions_claims: true,
            acquisitions_primary: primary,
            ..Contact::default()
        };
        let alfa = stored_vendor(
            1,
            vec![
                contact("Ana", "ana@example.org", false),
                contact("Bruno", "bruno@example.org", true),
            ],
        );
        let prepared = prepare_claim(&alfa, &[LineId(2), LineId(1)], &waiting).unwrap();
        assert_eq!(prepared.to.email, "bruno@example.org");
        assert_eq!(prepared.copies.len(), 1);
        let named: Vec<LineId> = prepared.lines.iter().map(|line| line.line).collect();
        assert_eq!(named, [LineId(2), LineId(1)]);
        let text = NoticeText {
            subject: "Reclamação {vendor}".to_owned(),
            body: "Prezado {contact}:\n{lines}".to_owned(),
        };
        let message = prepared.message(&text, &["um {vendor}".to_owned(), "dois".to_owned()]);
        assert_eq!(message.subject, "Reclamação Agência Alfa");
        assert_eq!(message.body, "Prezado Bruno:\num {vendor}\ndois");

        let refused = |ticked: &[i64], vendor: &StoredVendor| {
            let ticked: Vec<LineId> = ticked.iter().copied().map(LineId).collect();
            prepare_claim(vendor, &ticked, &waiting).unwrap_err()
        };
        assert_eq!(refused(&[], &alfa), LateOrderRefusal::Empty);
        assert_eq!(
            refused(&[1, 1], &alfa),
            LateOrderRefusal::Repeated(LineId(1))
        );
        assert_eq!(
            refused(&[1, 3], &alfa),
            LateOrderRefusal::OtherVendor(LineId(3))
        );
        assert_eq!(
            refused(&[9], &alfa),
            LateOrderRefusal::UnknownLine(LineId(9))
        );
        let silent = stored_vendor(1, vec![Contact::default()]);
        assert_eq!(refused(&[1], &silent), LateOrderRefusal::NoClaimsContact);
    }
}
