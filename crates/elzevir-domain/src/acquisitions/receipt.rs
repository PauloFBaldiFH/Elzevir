// SPDX-License-Identifier: GPL-3.0-or-later
//! Which order lines wait to be received, what a receipt does to one (receive it in full
//! or split it), and what undoing it does (docs/specs/acquisitions/receiving.md, items
//! 11, 12, 15 and 20). The prices of the receipt are in [`super::receiving_price`].

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::order_line::{LineStatus, MAX_QUANTITY};

/// Most copies one receipt of a standing line takes (item 12).
pub const MAX_STANDING_COPIES: u16 = MAX_QUANTITY;

/// What a receipt needs to know of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receivable {
    /// The line's status.
    pub status: LineStatus,
    /// Copies ordered.
    pub quantity: u16,
    /// Copies received.
    pub received: u16,
    /// Whether its basket is a standing one.
    pub standing: bool,
}

/// What a receipt does to the line (item 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptShape {
    /// The line itself is received: every copy it still orders came.
    InFull,
    /// The line keeps `left` copies, still awaited, and a new line split from it takes
    /// the copies received, with `quantity` copies ordered.
    Split {
        /// The copies the line keeps.
        left: u16,
        /// The quantity of the new line: the copies received, or 1 in a standing basket.
        quantity: u16,
    },
}

/// Why a receipt was refused (items 11 and 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ReceiptRefusal {
    /// The line does not wait to be received.
    #[error("the line does not wait to be received")]
    NotAwaited,
    /// No copies received.
    #[error("a receipt takes at least one copy")]
    NoCopies,
    /// More copies than the line still awaits, or than a standing receipt takes.
    #[error("the line awaits at most {most} copies")]
    TooMany {
        /// The most copies the receipt may take.
        most: u16,
    },
    /// The day typed has not come yet.
    #[error("the day received has not come yet")]
    NotYet,
    /// The day typed is before the line was entered in its basket, and nobody said it is right.
    #[error("the day received is before the line was entered, on {entered}")]
    BeforeOrder {
        /// The day the line was entered.
        entered: Date,
    },
}

/// Checks the day staff typed for a receipt (receiving.md, item 12): `today` or earlier, and
/// not before the line was `entered` in its basket unless staff said it is right (`early`), as
/// when a book that is here is ordered afterwards.
///
/// # Errors
/// [`ReceiptRefusal::NotYet`] and [`ReceiptRefusal::BeforeOrder`].
pub fn check_day(
    received: Date,
    today: Date,
    entered: Date,
    early: bool,
) -> Result<(), ReceiptRefusal> {
    if received > today {
        return Err(ReceiptRefusal::NotYet);
    }
    if received < entered && !early {
        return Err(ReceiptRefusal::BeforeOrder { entered });
    }
    Ok(())
}

impl ReceiptRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NotAwaited => "receipt-error-not-awaited",
            Self::NoCopies => "receipt-error-no-copies",
            Self::TooMany { .. } => "receipt-error-too-many",
            Self::NotYet => "receipt-error-not-yet",
            Self::BeforeOrder { .. } => "receipt-error-before-order",
        }
    }
}

impl Receivable {
    /// Whether the line waits to be received: ordered or partly received (its basket
    /// closed), or new too in a standing basket, with fewer copies received than ordered.
    ///
    /// Koha: `Koha::Acquisition::Orders::filter_by_active`.
    #[must_use]
    pub fn awaits(&self) -> bool {
        let status = match self.status {
            LineStatus::Ordered | LineStatus::PartlyReceived => true,
            LineStatus::New => self.standing,
            LineStatus::Complete | LineStatus::Cancelled => false,
        };
        status && self.received < self.quantity
    }

    /// The most copies one receipt takes: those still awaited, or up to
    /// [`MAX_STANDING_COPIES`] for a standing line, which is received again and again.
    #[must_use]
    pub const fn most_copies(&self) -> u16 {
        if self.standing {
            MAX_STANDING_COPIES
        } else {
            self.quantity.saturating_sub(self.received)
        }
    }

    /// What receiving `copies` does to the line. A standing line is always split and
    /// keeps one copy; any other line is received in full when `copies` are all it still
    /// awaits, and split otherwise.
    ///
    /// Koha: `C4::Acquisition::ModReceiveOrder`, and `Koha::Acquisition::Order::store`,
    /// which sets the quantity of a standing basket's line to 1.
    ///
    /// # Errors
    /// [`ReceiptRefusal::NotAwaited`] for a line that does not wait,
    /// [`ReceiptRefusal::NoCopies`] for none, and [`ReceiptRefusal::TooMany`] above
    /// [`Self::most_copies`].
    pub fn receive(&self, copies: u16) -> Result<ReceiptShape, ReceiptRefusal> {
        if !self.awaits() {
            return Err(ReceiptRefusal::NotAwaited);
        }
        if copies == 0 {
            return Err(ReceiptRefusal::NoCopies);
        }
        let most = self.most_copies();
        if copies > most {
            return Err(ReceiptRefusal::TooMany { most });
        }
        Ok(if self.standing {
            ReceiptShape::Split {
                left: 1,
                quantity: 1,
            }
        } else if copies == most {
            ReceiptShape::InFull
        } else {
            ReceiptShape::Split {
                left: most - copies,
                quantity: copies,
            }
        })
    }
}

/// What undoing a receipt needs to know of the line (item 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Undoable {
    /// Whether the line has a day received.
    pub received: bool,
    /// Whether its basket is a standing one.
    pub standing: bool,
    /// The line it was split from, if any.
    pub parent: Option<Parent>,
}

/// The line a received line was split from, as undoing a receipt sees it (item 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parent {
    /// It still awaits copies: the receipt's copies go back to it.
    Awaiting,
    /// It was received in full since: its receipt is undone first.
    Received,
    /// What was left of it was cancelled, and stays so.
    Cancelled,
    /// It no longer exists.
    Gone,
}

/// What undoing a receipt does to the line (item 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoShape {
    /// The line was received in full, or what was left of the one it was split from was
    /// cancelled: it is ordered again, with nothing received.
    Itself,
    /// The line was split from another: its copies go back to that line, which is
    /// ordered again, unless `grows` is false (a standing line keeps quantity 1 and its
    /// status), and the line is deleted.
    IntoParent {
        /// Whether the parent's quantity grows by the line's.
        grows: bool,
    },
}

/// Why undoing a receipt was refused (item 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum UndoRefusal {
    /// The line is not received.
    #[error("the line is not received")]
    NotReceived,
    /// The line it was split from was received in full since.
    #[error("the line it was split from was received since")]
    ParentReceived,
    /// The line it was split from no longer exists.
    #[error("the line it was split from no longer exists")]
    ParentGone,
}

impl Undoable {
    /// What undoing the line's receipt does to it.
    ///
    /// Koha: `C4::Acquisition::CancelReceipt`, which looks at the parent only outside a
    /// standing basket; Elzevir refuses a missing parent in a standing basket too, since
    /// the line's Items go back to it. Koha orders a cancelled parent again and keeps the day
    /// it was cancelled, by which its funds leave it out; Elzevir leaves it cancelled, and the
    /// copies of the undone receipt wait on their own line.
    ///
    /// # Errors
    /// [`UndoRefusal::NotReceived`] for a line without a day received,
    /// [`UndoRefusal::ParentGone`] when its parent no longer exists, and
    /// [`UndoRefusal::ParentReceived`] when, outside a standing basket, its parent was
    /// received in full.
    pub const fn undo(&self) -> Result<UndoShape, UndoRefusal> {
        if !self.received {
            return Err(UndoRefusal::NotReceived);
        }
        match self.parent {
            None => Ok(UndoShape::Itself),
            Some(Parent::Gone) => Err(UndoRefusal::ParentGone),
            Some(_) if self.standing => Ok(UndoShape::IntoParent { grows: false }),
            Some(Parent::Cancelled) => Ok(UndoShape::Itself),
            Some(Parent::Received) => Err(UndoRefusal::ParentReceived),
            Some(Parent::Awaiting) => Ok(UndoShape::IntoParent { grows: true }),
        }
    }
}

/// What a receipt, or undoing one, does to the not-for-loan number of the Items it moves
/// (items 16 and 20; Koha: `AcqItemSetSubfieldsWhenReceived`,
/// `AcqItemSetSubfieldsWhenReceiptIsCancelled`). In `elzevir.toml` it is `"unchanged"`,
/// `"available"` or a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "StatusText", into = "StatusText")]
pub enum ItemStatusChange {
    /// The number stays as it is.
    Unchanged,
    /// An Item still on order becomes available: its number becomes 0.
    Available,
    /// The number becomes this one.
    NotForLoan(i64),
}

impl ItemStatusChange {
    /// The not-for-loan number of an Item whose number is `current`, where `on_order` is
    /// the number of Items still on order.
    #[must_use]
    pub const fn status_after(self, current: i64, on_order: i64) -> i64 {
        match self {
            Self::Available if current == on_order => 0,
            Self::Unchanged | Self::Available => current,
            Self::NotForLoan(number) => number,
        }
    }
}

/// The library's two status changes (items 16 and 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceiptItemStatuses {
    /// On receiving; `available` unless the library says otherwise.
    pub received: ItemStatusChange,
    /// On undoing a receipt; `unchanged` unless the library says otherwise.
    pub undone: ItemStatusChange,
}

impl Default for ReceiptItemStatuses {
    fn default() -> Self {
        Self {
            received: ItemStatusChange::Available,
            undone: ItemStatusChange::Unchanged,
        }
    }
}

/// [`ItemStatusChange`] as `elzevir.toml` writes it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum StatusText {
    Number(i64),
    Name(String),
}

impl TryFrom<StatusText> for ItemStatusChange {
    type Error = String;

    fn try_from(text: StatusText) -> Result<Self, Self::Error> {
        match text {
            StatusText::Number(number) => Ok(Self::NotForLoan(number)),
            StatusText::Name(name) => match name.as_str() {
                "unchanged" => Ok(Self::Unchanged),
                "available" => Ok(Self::Available),
                _ => Err(format!(
                    "expected \"unchanged\", \"available\" or a number, found \"{name}\""
                )),
            },
        }
    }
}

impl From<ItemStatusChange> for StatusText {
    fn from(change: ItemStatusChange) -> Self {
        match change {
            ItemStatusChange::Unchanged => Self::Name("unchanged".to_owned()),
            ItemStatusChange::Available => Self::Name("available".to_owned()),
            ItemStatusChange::NotForLoan(number) => Self::Number(number),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(status: LineStatus, quantity: u16, received: u16, standing: bool) -> Receivable {
        Receivable {
            status,
            quantity,
            received,
            standing,
        }
    }

    #[test]
    fn ordered_and_partly_received_lines_wait_and_new_ones_only_when_standing() {
        assert!(line(LineStatus::Ordered, 3, 0, false).awaits());
        assert!(line(LineStatus::PartlyReceived, 3, 0, false).awaits());
        assert!(!line(LineStatus::New, 3, 0, false).awaits());
        assert!(line(LineStatus::New, 1, 0, true).awaits());
        assert!(!line(LineStatus::Complete, 3, 3, false).awaits());
        assert!(!line(LineStatus::Cancelled, 3, 0, false).awaits());
        // Every copy received, whatever the status says.
        assert!(!line(LineStatus::Ordered, 3, 3, false).awaits());
    }

    #[test]
    fn receiving_some_copies_splits_the_line_and_the_rest_receives_it() {
        let ordered = line(LineStatus::Ordered, 5, 0, false);
        assert_eq!(
            ordered.receive(2),
            Ok(ReceiptShape::Split {
                left: 3,
                quantity: 2
            })
        );
        let rest = line(LineStatus::PartlyReceived, 3, 0, false);
        assert_eq!(rest.receive(3), Ok(ReceiptShape::InFull));
    }

    #[test]
    fn a_standing_line_is_always_split_and_keeps_one_copy() {
        let standing = line(LineStatus::New, 1, 0, true);
        let split = Ok(ReceiptShape::Split {
            left: 1,
            quantity: 1,
        });
        assert_eq!(standing.receive(1), split);
        assert_eq!(standing.receive(MAX_STANDING_COPIES), split);
    }

    #[test]
    fn a_receipt_takes_from_one_copy_to_those_awaited() {
        let ordered = line(LineStatus::Ordered, 4, 0, false);
        assert_eq!(ordered.receive(0), Err(ReceiptRefusal::NoCopies));
        assert_eq!(ordered.receive(5), Err(ReceiptRefusal::TooMany { most: 4 }));
        let standing = line(LineStatus::Ordered, 1, 0, true);
        assert_eq!(
            standing.receive(MAX_STANDING_COPIES + 1),
            Err(ReceiptRefusal::TooMany {
                most: MAX_STANDING_COPIES
            })
        );
        let done = line(LineStatus::Complete, 4, 4, false);
        assert_eq!(done.receive(1), Err(ReceiptRefusal::NotAwaited));
        assert_eq!(
            ReceiptRefusal::TooMany { most: 4 }.message_key(),
            "receipt-error-too-many"
        );
    }

    #[test]
    fn a_status_change_keeps_clears_or_sets_the_not_for_loan_number() {
        assert_eq!(ItemStatusChange::Unchanged.status_after(-1, -1), -1);
        assert_eq!(ItemStatusChange::Available.status_after(-1, -1), 0);
        // An Item staff took off order meanwhile keeps its number.
        assert_eq!(ItemStatusChange::Available.status_after(2, -1), 2);
        assert_eq!(ItemStatusChange::NotForLoan(3).status_after(-1, -1), 3);
    }

    #[test]
    fn a_status_change_reads_a_name_or_a_number() {
        let read = |text: &str| serde_json::from_str::<ItemStatusChange>(text);
        assert_eq!(read("\"unchanged\"").unwrap(), ItemStatusChange::Unchanged);
        assert_eq!(read("\"available\"").unwrap(), ItemStatusChange::Available);
        assert_eq!(read("-1").unwrap(), ItemStatusChange::NotForLoan(-1));
        assert!(read("\"lendable\"").is_err());
        assert_eq!(
            serde_json::to_string(&ItemStatusChange::NotForLoan(4)).unwrap(),
            "4"
        );
    }

    #[test]
    fn undoing_a_receipt_reopens_the_line_or_gives_its_copies_back() {
        let undo = |received, standing, parent| {
            Undoable {
                received,
                standing,
                parent,
            }
            .undo()
        };
        assert_eq!(undo(false, false, None), Err(UndoRefusal::NotReceived));
        assert_eq!(undo(true, false, None), Ok(UndoShape::Itself));
        assert_eq!(
            undo(true, false, Some(Parent::Awaiting)),
            Ok(UndoShape::IntoParent { grows: true })
        );
        assert_eq!(
            undo(true, false, Some(Parent::Received)),
            Err(UndoRefusal::ParentReceived)
        );
        assert_eq!(
            undo(true, false, Some(Parent::Cancelled)),
            Ok(UndoShape::Itself)
        );
        assert_eq!(
            undo(true, true, Some(Parent::Cancelled)),
            Ok(UndoShape::IntoParent { grows: false })
        );
        assert_eq!(
            undo(true, true, Some(Parent::Received)),
            Ok(UndoShape::IntoParent { grows: false })
        );
        assert_eq!(
            undo(true, true, Some(Parent::Gone)),
            Err(UndoRefusal::ParentGone)
        );
    }
}
