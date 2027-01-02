// SPDX-License-Identifier: GPL-3.0-or-later
//! Lending an Item to a patron and taking it back (docs/specs/circulation/checkout.md,
//! docs/specs/circulation/check-in.md).

use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_domain::checkin::{Destination, LoanOutcome, LostOutcome};
use elzevir_domain::checkout::{Alert, Confirm, Impossible};
use elzevir_domain::patron::PatronId;
use elzevir_domain::pieces::PartsTold;
use elzevir_domain::renewal::RenewalRefusal;
use elzevir_domain::rental_fee::RentalFees;
use jiff::Zoned;
use jiff::civil::{Date, DateTime};
use serde::{Deserialize, Serialize};

use crate::accounts::AccountLine;
use crate::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use crate::hold_requests::{AnyEditionOffer, AnyEditionRefusal};
use crate::holds::CheckinHold;
use crate::holds::PatronHold;
use crate::staff::StaffId;

/// Most characters of a barcode the checkout reads.
pub const MAX_BARCODE_LENGTH: usize = 64;

/// One loan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LoanId(pub i64);

/// A checkout asked for at the desk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one independent box or answer of the desk, as Koha's form sends them"
)]
pub struct CheckoutRequest {
    /// Who borrows.
    pub patron: PatronId,
    /// The Item's barcode, as typed or scanned.
    pub barcode: String,
    /// The branch of the desk, where the Item now is (Koha: the logged-in library).
    pub desk: BranchId,
    /// A loan to be used inside the library (Koha: `onsite_checkout`).
    pub on_site: bool,
    /// The staff confirmed what the check asked to confirm (Koha: `issueconfirmed`).
    pub confirmed: bool,
    /// The desk exception that goes past what the block matrix sends to one
    /// (docs/specs/circulation/desk-exceptions.md, item 11); SIP2 and the OPAC never
    /// send one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exception: Option<crate::desk_exceptions::DeskException>,
    /// The desk keeps the loan period although many patrons wait for the record (Koha:
    /// `override_high_holds`, "Don't decrease loan length based on holds"); SIP2 and the
    /// OPAC never send it (docs/specs/circulation/high-holds.md, item 13).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_loan_period: bool,
    /// The day the desk chose for the Item to come back (Koha: `duedatespec`); SIP2 and
    /// the OPAC never send it (docs/specs/circulation/checkout.md, item 33).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_due: Option<Date>,
    /// The desk marks this loan to renew itself, whatever the rule says (Koha: `auto_renew`
    /// of the checkout form); taken only where the library lets the desk choose. SIP2 and the
    /// OPAC never send it (docs/specs/circulation/automatic-renewal.md, item 1).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic_renewal: bool,
    /// A code of the same list was lent before this one, in the same request (Koha:
    /// `inprocess`; docs/specs/circulation/rental-fees.md, item 12).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub later_in_list: bool,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// A checkout that happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedOut {
    /// The new loan.
    pub loan: LoanId,
    /// The Item's barcode, as it is saved, which the filter may write another way than it
    /// was scanned (checkout.md, item 12a).
    pub barcode: String,
    /// When it is due.
    pub due: Zoned,
    /// What the staff should be told.
    pub alerts: Vec<Alert>,
    /// What the checkout found and changed, to undo it (checkout.md, item 40).
    pub before: crate::undo_checkout::BeforeCheckout,
    /// Who had the Item, when the checkout returned it first (Koha: `AddIssue` calls
    /// `AddReturn`).
    pub returned_from: Option<PatronId>,
    /// The fee of the hold this checkout answered, charged now (hold-fees.md, item 6).
    pub hold_fee: Option<Money>,
    /// The fees of the loan, charged now (rental-fees.md, item 6).
    pub rental: RentalFees,
}

/// Why a checkout did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CheckoutRefusal {
    /// No Item has this barcode (Koha: `UNKNOWN_BARCODE`).
    #[error("no item has this barcode")]
    UnknownBarcode,
    /// No such patron.
    #[error("no such patron")]
    UnknownPatron,
    /// The checkout cannot happen.
    #[error("the checkout cannot happen")]
    Impossible(Vec<Impossible>),
    /// The staff must confirm these first.
    #[error("the checkout needs confirmation")]
    NeedsConfirmation(Vec<Confirm>),
    /// The checkout was confirmed without the desk exception that some of these need
    /// (desk-exceptions.md, item 11).
    #[error("the checkout needs a desk exception")]
    NeedsException(Vec<Confirm>),
    /// The account that sent the exception lacks the desk exception permission: the
    /// server refuses it whatever the page showed (item 11).
    #[error("only an account with the desk exception permission opens an exception")]
    ExceptionNotPermitted(Vec<Confirm>),
    /// The exception's reason was refused (items 12 and 13).
    #[error(transparent)]
    ExceptionReason(crate::desk_exceptions::DeskExceptionRefusal),
    /// The account that chose the due date lacks the permission for it: the server refuses
    /// it whatever the page showed (checkout.md, item 36).
    #[error("only an account with the permission chooses the due date")]
    DueDateNotPermitted,
    /// The Item is on loan; returning and renewing come with task 3.5.
    #[error("the item is on loan")]
    OnLoan,
    /// The Item goes with the kit it is in (docs/specs/circulation/kits.md, item 17).
    #[error("the item is in a kit")]
    InKit(crate::kit_pieces::InKit),
    /// The rules give no due date (the calendar has no open day).
    #[error("no due date can be found")]
    NoDueDate,
}

impl CheckoutRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownBarcode => "checkout-error-unknown-barcode",
            Self::UnknownPatron => "checkout-error-unknown-patron",
            Self::Impossible(_) => "checkout-error-impossible",
            Self::NeedsConfirmation(_) => "checkout-error-needs-confirmation",
            Self::NeedsException(_) => "checkout-error-needs-exception",
            Self::ExceptionNotPermitted(_) => "checkout-error-exception-not-permitted",
            Self::ExceptionReason(refusal) => refusal.message_key(),
            Self::DueDateNotPermitted => "checkout-error-due-not-permitted",
            Self::OnLoan => "checkout-error-on-loan",
            Self::InKit(_) => "checkout-error-in-kit",
            Self::NoDueDate => "checkout-error-no-due-date",
        }
    }
}

/// The barcode as the checkout looks it up: without spaces at the ends.
///
/// Koha: `barcodedecode` (with `itemBarcodeInputFilter` off, it only trims).
#[must_use]
pub fn checked_barcode(barcode: &str) -> Option<&str> {
    let barcode = barcode.trim();
    (!barcode.is_empty() && barcode.chars().count() <= MAX_BARCODE_LENGTH).then_some(barcode)
}

/// A checkin at the desk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckinRequest {
    /// The Item's barcode, as typed or scanned.
    pub barcode: String,
    /// The branch of the desk (Koha: the logged-in library).
    pub desk: BranchId,
    /// When, in the library's time zone. Whether a check-in of an Item not on loan records
    /// an in-house use is the policy's (`RecordLocalUseOnReturn`), not the request's.
    pub at: Zoned,
    /// When the Item came back, when the desk gives a moment before `at`: the loan ends
    /// then, and its fine and suspension count the days late up to it; everything else
    /// happens at `at` (docs/specs/circulation/check-in.md, items 15 to 20). `None`: at
    /// `at`. Koha: the `$return_date` of `AddReturn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returned: Option<ReturnDate>,
    /// The Item was read at the staff's desk, where the same Item may be read twice by
    /// mistake: a reading that repeats a check-in made moments ago says so and is not
    /// counted as a use in the library (docs/specs/catalog/barcode-scan.md, item 30). A
    /// terminal and the runs do not ask, and keep Koha's answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub at_desk: bool,
    /// The desk said that every part of the Item came back, which the library may want
    /// confirmed (docs/specs/circulation/check-in.md, item 34). A return another operation
    /// makes says so too: nobody is there to look.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parts_checked: bool,
    /// The staff desk is there to put the Item on the hold shelf, so a hold it answers is
    /// set aside at once when the library chose so (docs/specs/circulation/holds.md, item
    /// 14a). A SIP2 terminal and the runs do not ask. Koha: only `circ/returns.pl` reads
    /// `HoldsAutoFill`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fill_hold: bool,
    /// The desk of the branch the computer is at, where a hold that waits is found
    /// (docs/specs/circulation/branch-desks.md, item 9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_desk: Option<crate::branch_desks::BranchDeskId>,
}

/// A return date given with a check-in, and who gives it
/// (docs/specs/circulation/check-in.md, items 15 and 23).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReturnDate {
    /// The return box's date: the last open day before the reading
    /// ([`LoanDesk::return_box`]). A loan that began after it ends at the check-in.
    ReturnBox(Zoned),
    /// The date a self-check terminal sent (docs/specs/circulation/sip2.md, item 27). A
    /// terminal has nobody to correct it, so a date after the check-in or before the loan
    /// began is not used and the loan ends at the check-in.
    Terminal(Zoned),
    /// A date the operator gave, refused when the loan had not begun. Recorded as the date
    /// alone.
    #[serde(untagged)]
    Given(Zoned),
}

impl ReturnDate {
    /// The date itself, whoever gave it.
    #[must_use]
    pub const fn moment(&self) -> &Zoned {
        match self {
            Self::ReturnBox(at) | Self::Terminal(at) | Self::Given(at) => at,
        }
    }
}

/// Where the calendar ran out of open days for a suspension at check-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("no open day for a suspension at {branch:?} after {from}")]
pub struct NoSuspensionDay {
    /// The branch supplying the calendar, which can differ from the desk.
    pub branch: BranchId,
    /// The day after which the next open day could not be found.
    pub from: Date,
}

/// A checkin that happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedIn {
    /// Who had the Item, when its loan ended.
    pub patron: Option<PatronId>,
    /// What happened to the loan.
    pub loan: LoanOutcome,
    /// The return date the loan ended with, when it is not the time of the check-in.
    pub returned: Option<DateTime>,
    /// What happened to a lost Item.
    pub lost: LostOutcome,
    /// What finding a lost Item did to its charges
    /// (docs/specs/circulation/lost-items.md, item 15).
    pub found: crate::item_status::LostFound,
    /// Where the Item goes next.
    pub destination: Destination,
    /// Only a return that calls for a suspension carries its date or warning. Keep
    /// these details off the common path of every writer response.
    pub suspension: Option<Box<Result<Date, NoSuspensionDay>>>,
    /// The overdue fine the late return charged, as it stands now.
    pub fine: Option<Money>,
    /// What is left to pay of that fine; zero when it was settled before the return
    /// (docs/specs/circulation/account.md, item 9).
    pub fine_owed: Money,
    /// What had been paid over that fine, which the return made a credit of the patron
    /// (docs/specs/circulation/account.md, item 5a).
    pub overpaid: Option<Money>,
    /// The hold the Item answers, if any (docs/specs/circulation/holds.md).
    pub hold: Option<CheckinHold>,
    /// The hold was set aside with the check-in, as the library chose, and where to.
    pub set_aside: Option<crate::holds::SetAside>,
    /// The Item is withdrawn and the library takes it back all the same (Koha:
    /// `BlockReturnOfWithdrawnItems` off), which the desk is told.
    pub withdrawn: bool,
    /// The hold that waited for the Item and was cancelled first, as its patron had asked
    /// (docs/specs/circulation/holds.md, item 44).
    pub cancelled_on_request: Option<Box<crate::holds::CancelledOnRequest>>,
    /// The check-in was recorded as an in-house use (Koha: `LocalUse`).
    pub local_use: bool,
    /// What the patron wrote about the loan that ended
    /// (docs/specs/circulation/loan-notes.md, item 7).
    pub note: Option<Box<crate::loan_notes::LoanNote>>,
    /// When the Item had come back, when this reading only repeats that check-in.
    pub repeats: Option<DateTime>,
    /// What the check-in did to the "not for loan" status
    /// (docs/specs/circulation/lost-items.md, item 2a).
    pub status: Option<crate::desk_statuses::StatusMove>,
    /// What it did to the location (docs/specs/circulation/lost-items.md, item 2b).
    pub place: Option<crate::shelf_rules::ShelfMove>,
    /// Where a course says the Item goes, read at the staff's desk
    /// (docs/specs/circulation/course-reserves.md, item 26d).
    pub course: Option<Box<crate::courses::CourseReturn>>,
    /// Where the staff took the Item for some days, read at their desk
    /// (docs/specs/catalog/temporary-places.md, item 11).
    pub taken: Option<Box<crate::temporary_places::PlaceReturn>>,
    /// The Item is of a partner library
    /// (docs/specs/circulation/interlibrary-loan.md, item 38).
    pub partner_book: Option<Box<crate::interlibrary::requests::PartnerBook>>,
    /// The partner library our book was with, until this reading.
    pub from_partner: Option<Box<crate::interlibrary::requests::CameBack>>,
    /// What the library wants the desk told of the patron who had the Item
    /// (docs/specs/circulation/check-in.md, item 33).
    pub patron_has: PatronHas,
    /// The parts the Item comes with, for the desk to look at (item 34).
    pub parts: Option<Box<PartsTold>>,
    /// The kit it is in (docs/specs/circulation/kits.md, item 17).
    pub in_kit: Option<Box<crate::kit_pieces::InKit>>,
    /// The beginning and the pickup branch of the booking the Item is to be set aside for
    /// (docs/specs/circulation/bookings.md, item 17).
    pub booked: Option<(DateTime, BranchId)>,
}

impl CheckedIn {
    /// When this return suspended the patron until, if a suspension was due.
    ///
    /// # Errors
    ///
    /// A missing open day warns staff without refusing the return (suspension.md, item 9a).
    pub fn suspended_until(&self) -> Result<Option<Date>, NoSuspensionDay> {
        self.suspension.as_deref().copied().transpose()
    }
}

/// What a return tells the desk of the patron who had the Item, each only when the library
/// chose so; zero is nothing to tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PatronHas {
    /// How many of their holds wait for them at the desk's branch.
    pub waiting: u32,
    /// What they owe, this return's fine included.
    pub owes: Money,
}

impl Default for PatronHas {
    fn default() -> Self {
        Self {
            waiting: 0,
            owes: Money(0),
        }
    }
}

/// Why a checkin did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CheckinRefusal {
    /// No Item has this barcode (Koha: `BadBarcode`).
    #[error("no item has this barcode")]
    UnknownBarcode,
    /// The Item is withdrawn (Koha: `withdrawn` with `BlockReturnOfWithdrawnItems`).
    #[error("the item is withdrawn")]
    Withdrawn,
    /// The network takes the Item back at the branch given, and not at the desk's (Koha:
    /// `Wrongbranch` under `AllowReturnToBranch`; docs/specs/circulation/branch-rules.md,
    /// item 7).
    #[error("the item is not returned at this branch")]
    ReturnElsewhere(BranchId),
    /// A branch transfer limit forbids the Item to go back from the desk's branch to the
    /// branch it returns to (Koha: `Wrongbranch`; docs/specs/circulation/transfers.md,
    /// item 12).
    #[error("a transfer limit keeps the item from going back from here")]
    TransferLimit(BranchId),
    /// The return date given is later than the check-in (docs/specs/circulation/check-in.md,
    /// item 20; Koha takes it, DEV-0009).
    #[error("the return date {0} is later than now")]
    ReturnedInFuture(DateTime),
    /// The return date given is before the loan began, on the day given
    /// (docs/specs/circulation/check-in.md, item 20; Koha takes it, DEV-0009).
    #[error("the return date is before the checkout on {0}")]
    ReturnedBeforeCheckout(Date),
    /// The Item comes with these parts, and the library wants the desk to say that they are
    /// all there first (Koha: `needs_confirm` under `CircConfirmItemParts`;
    /// docs/specs/circulation/check-in.md, item 34).
    #[error("the parts of the item are to be checked")]
    PartsToCheck(String),
}

impl CheckinRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownBarcode => "checkout-error-unknown-barcode",
            Self::Withdrawn => "checkin-error-withdrawn",
            Self::ReturnElsewhere(_) => "checkin-error-return-elsewhere",
            Self::TransferLimit(_) => "checkin-error-transfer-limit",
            Self::ReturnedInFuture(_) => "checkin-error-returned-in-future",
            Self::ReturnedBeforeCheckout(_) => "checkin-error-returned-before-checkout",
            Self::PartsToCheck(_) => "checkin-error-parts-to-check",
        }
    }
}

/// A renewal at the desk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one independent fact of where the renewal came from"
)]
pub struct RenewRequest {
    /// The Item's barcode, as typed or scanned.
    pub barcode: String,
    /// The staff override the renewal count, the overdue block and the earliest date
    /// (Koha: `override_limit`); only an account with the desk exception permission.
    pub override_limit: bool,
    /// The desk exception that renews past an overdue loan and past what else the library lets
    /// it, with its reason (docs/specs/circulation/desk-exceptions.md, items 17 and 46).
    /// Every other reason still refuses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exception: Option<crate::desk_exceptions::DeskException>,
    /// The day the desk chose for the renewed loan to end, in place of the loan period's: only
    /// with `exception`, from an account that may choose a due date
    /// (docs/specs/circulation/desk-exceptions.md, item 46b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_due: Option<Date>,
    /// The branch the renewal was made at: the session's active branch at a staff desk
    /// or the terminal's (Koha: the `branch` of `AddRenewal`, which its statistics keep). It
    /// records where the renewal happened, gives the discount of its fee
    /// (docs/specs/circulation/rental-fees.md, item 3) and, when the network chose the
    /// rules of the desk, supplies them (docs/specs/circulation/branch-rules.md, item 3).
    /// `None` on the OPAC and in the API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desk: Option<BranchId>,
    /// When, in the library's time zone.
    pub at: Zoned,
    /// The patron renewing their own loan on the OPAC: the loan must be theirs and no
    /// restriction may hold (docs/specs/opac/patron-account.md). `None` at the desk.
    #[serde(default)]
    pub by_patron: Option<PatronId>,
    /// What was shown to whoever confirms it: the renewal gives exactly that or is refused
    /// (docs/specs/circulation/renewal.md, item 25). `None` where the renewal is asked for
    /// directly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_shown: Option<crate::renewal_rehearsal::ShownRenewal>,
    /// Whether a self-check machine asks for it, at the branch in `desk` (item 6c there).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub self_check: bool,
    /// Whether the patron in `by_patron` asks for it through the API and not on the OPAC, which
    /// may count it for another branch (docs/specs/circulation/branch-rules.md, item 10).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub through_api: bool,
    /// Whether the staff read the Item's code to renew it, where a second reading within minutes
    /// repeats the first (docs/specs/catalog/barcode-scan.md, item 30). The button of a loan, a
    /// terminal and the runs do not say so, and renew each time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub at_desk: bool,
}

/// Who renewed a loan (docs/specs/circulation/renewal.md, item 6c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenewalChannel {
    /// The staff, at a desk.
    Staff,
    /// The patron, on the OPAC or through the API.
    Patron,
    /// The patron, at a self-check machine.
    SelfCheck,
    /// The automatic run.
    Automatic,
    /// It came from another system, which does not say.
    Imported,
}

impl RenewalChannel {
    /// Every channel.
    pub const ALL: &[Self] = &[
        Self::Staff,
        Self::Patron,
        Self::SelfCheck,
        Self::Automatic,
        Self::Imported,
    ];

    /// The number stored with the renewal.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Staff => 1,
            Self::Patron => 2,
            Self::SelfCheck => 3,
            Self::Automatic => 4,
            Self::Imported => 5,
        }
    }

    /// What a report in SQL has for it, whatever the language.
    #[must_use]
    pub const fn term(self) -> &'static str {
        match self {
            Self::Staff => "staff",
            Self::Patron => "patron",
            Self::SelfCheck => "self-check",
            Self::Automatic => "automatic",
            Self::Imported => "imported",
        }
    }
}

/// What happened to an Item at a desk, as a report counts it
/// (docs/specs/operations/reports.md, "Circulation movements in a report").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovementKind {
    /// It was lent.
    Checkout,
    /// It came back.
    Return,
    /// Its loan was renewed.
    Renewal,
    /// It was used without leaving the library.
    InHouseUse,
}

impl MovementKind {
    /// Every kind.
    pub const ALL: &[Self] = &[
        Self::Checkout,
        Self::Return,
        Self::Renewal,
        Self::InHouseUse,
    ];

    /// The number that stands for it.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Checkout => 1,
            Self::Return => 2,
            Self::Renewal => 3,
            Self::InHouseUse => 4,
        }
    }

    /// What a report in SQL has for it, whatever the language.
    #[must_use]
    pub const fn term(self) -> &'static str {
        match self {
            Self::Checkout => "checkout",
            Self::Return => "return",
            Self::Renewal => "renewal",
            Self::InHouseUse => "in-house-use",
        }
    }
}

/// A renewal that happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renewed {
    /// Who has the Item.
    pub patron: PatronId,
    /// When it is due now.
    pub due: Zoned,
    /// How many times the loan was renewed, this one included.
    pub renewals: u32,
    /// The overdue fine of the loan up to the renewal, when it was late.
    pub fine: Option<Money>,
    /// What is left to pay of that fine; zero when it was settled before the renewal.
    pub fine_owed: Money,
    /// What had been paid over that fine, which the renewal made a credit of the patron
    /// (docs/specs/circulation/account.md, item 5a).
    pub overpaid: Option<Money>,
    /// The fees of the renewal, charged now (rental-fees.md, item 7).
    pub rental: RentalFees,
}

/// Why a renewal did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenewRefusal {
    /// This reading repeats a renewal the staff made minutes ago: nothing is written again and
    /// the desk says so, not as an error (docs/specs/catalog/barcode-scan.md, item 30).
    #[error("the loan was renewed moments ago, at {at}")]
    MomentsAgo {
        /// When it was renewed.
        at: DateTime,
        /// Until when it goes since then.
        due: Box<Zoned>,
    },
    /// No Item has this barcode.
    #[error("no item has this barcode")]
    UnknownBarcode,
    /// The Item is not on loan (Koha: `no_checkout`).
    #[error("the item is not on loan")]
    NotOnLoan,
    /// The loan may not be renewed.
    #[error(transparent)]
    Refused(#[from] RenewalRefusal),
    /// The rules give no due date (the calendar has no open day).
    #[error("no due date can be found")]
    NoDueDate,
    /// The patron's enrolment ended, and such a patron renews only at the desk (Koha:
    /// `card_expired` of `opac-renew.pl`, `BlockExpiredPatronOpacActions`).
    #[error("the enrolment ended on {on}")]
    Expired {
        /// The last day of the enrolment.
        on: Date,
    },
    /// A patron with a restriction renews only at the desk (Koha: `opac-user.pl` hides the
    /// renewal from a debarred patron).
    #[error("a restricted patron renews at the desk")]
    Restricted,
    /// The account that asked to override or sent an exception lacks the desk exception
    /// permission (desk-exceptions.md, item 17).
    #[error("only an account with the desk exception permission overrides a renewal")]
    ExceptionNotPermitted,
    /// The exception's reason was refused.
    #[error(transparent)]
    ExceptionReason(crate::desk_exceptions::DeskExceptionRefusal),
    /// The account chose a due date and may not, or sent one without an exception
    /// (desk-exceptions.md, item 46b).
    #[error("only an exception from an account that chooses due dates renews until a day")]
    DueDateNotPermitted,
    /// The loan, or what its renewal gives, is no longer what was shown to whoever
    /// confirmed it (renewal.md, item 25).
    #[error("the loan changed since it was shown")]
    Changed,
}

impl RenewRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownBarcode => "checkout-error-unknown-barcode",
            Self::NotOnLoan => "renew-error-not-on-loan",
            Self::Refused(RenewalRefusal::OnSite) => "renew-error-on-site",
            Self::Refused(RenewalRefusal::LeftOut { .. }) => "renew-error-left-out",
            Self::Refused(RenewalRefusal::WantedBack { .. }) => "renew-error-wanted-back",
            Self::Refused(RenewalRefusal::NoMoreTime { .. }) => "renew-error-no-more-time",
            Self::Refused(RenewalRefusal::TooMany { .. }) => "renew-error-too-many",
            Self::Refused(RenewalRefusal::Restricted { .. }) => "renew-error-suspended",
            Self::Refused(RenewalRefusal::Overdue { .. }) => "renew-error-overdue",
            Self::Refused(RenewalRefusal::TooSoon { .. }) => "renew-error-too-soon",
            Self::Refused(RenewalRefusal::TooMuchOwing { .. }) => "renew-error-too-much-owing",
            Self::Refused(RenewalRefusal::Recalled) => "renew-error-recalled",
            Self::Refused(RenewalRefusal::Booked { .. }) => "renew-error-booked",
            Self::Refused(RenewalRefusal::OnHold) => "renew-error-on-hold",
            Self::Refused(RenewalRefusal::AutomaticExpired { .. }) => {
                "renew-error-automatic-expired"
            }
            Self::Refused(RenewalRefusal::AutomaticTooLate { .. }) => {
                "renew-error-automatic-too-late"
            }
            Self::Refused(RenewalRefusal::AutomaticDebt { .. }) => "renew-error-automatic-debt",
            Self::NoDueDate => "checkout-error-no-due-date",
            Self::DueDateNotPermitted => "checkout-error-due-not-permitted",
            Self::Restricted => "renew-error-restricted",
            Self::Expired { .. } => "renew-error-expired",
            Self::ExceptionNotPermitted => "renew-error-exception-not-permitted",
            Self::MomentsAgo { .. } => "renewal-desk-moments-ago",
            Self::Changed => "renew-error-changed",
            Self::ExceptionReason(refusal) => refusal.message_key(),
        }
    }
}

/// A loan as the patron's record lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronLoan {
    /// The Item.
    pub item: ItemId,
    /// The Item's Instance.
    pub instance: InstanceId,
    /// The Item's barcode.
    pub barcode: String,
    /// The Item's call number, when it has one.
    pub call_number: Option<String>,
    /// Name of the branch holding the Item.
    pub branch_name: String,
    /// The title of the Item's Instance.
    pub title: String,
    /// When it is due.
    pub due: Zoned,
    /// When it was lent.
    pub issued: Zoned,
    /// When it was last renewed, if ever.
    pub renewed: Option<Zoned>,
    /// How many times it was renewed.
    pub renewals: u32,
    /// How many more renewals the rules allow (Koha: `GetRenewCount`, `renewsleft`).
    pub renewals_left: u32,
    /// What the next renewal would cost, as [`LoanDesk::loans_with_fees`] fills it
    /// (docs/specs/circulation/rental-fees.md, item 10).
    pub renewal_fee: Option<Money>,
    /// The soonest it may be renewed, when a rule sets one (Koha: `GetSoonestRenewDate`).
    pub renewable_from: Option<Zoned>,
    /// A loan to be used inside the library.
    pub on_site: bool,
    /// The due date it had before somebody asked for it to be returned sooner, while they wait
    /// (docs/specs/circulation/recall.md, item 21).
    pub recalled_from: Option<Zoned>,
    /// The automatic renewal, while the loan and its patron have it on
    /// (docs/specs/circulation/automatic-renewal.md, item 17).
    pub auto_renewal: Option<ScheduledRenewal>,
}

/// A loan made moments ago.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentLoan {
    /// When it was made.
    pub issued: Zoned,
    /// When it is due.
    pub due: Zoned,
}

/// A loan the daily run renews automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledRenewal {
    /// What the last run stored (Koha: `issues.auto_renew_error`); `None` before a run or
    /// after a renewal that was not the last.
    pub last: Option<elzevir_domain::auto_renewal::AutoRenewal>,
}

/// How close a loan is to its due date, for the colour of its card (interface §24.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoanUrgency {
    /// The due moment has passed.
    Overdue,
    /// Due today or in the next [`DUE_SOON_DAYS`] days.
    DueSoon,
    /// Due later.
    OnTime,
}

/// Days ahead that still count as "due soon".
pub const DUE_SOON_DAYS: i64 = 2;

impl LoanUrgency {
    /// The urgency of a loan due at `due`, at `now`, counted in calendar days of the due
    /// date's time zone.
    #[must_use]
    pub fn of(due: &Zoned, now: &Zoned) -> Self {
        if due.timestamp() < now.timestamp() {
            return Self::Overdue;
        }
        let today = now.with_time_zone(due.time_zone().clone()).date();
        let days = (due.date() - today).get_days();
        if i64::from(days) <= DUE_SOON_DAYS {
            Self::DueSoon
        } else {
            Self::OnTime
        }
    }
}

impl PatronLoan {
    /// The loan's urgency at `now` ([`LoanUrgency::of`]).
    #[must_use]
    pub fn urgency(&self, now: &Zoned) -> LoanUrgency {
        LoanUrgency::of(&self.due, now)
    }

    /// From when it may be renewed, while a renewal is left and that moment is still ahead
    /// (docs/specs/circulation/renewal.md, item 20). An on-site loan is never renewed.
    #[must_use]
    pub fn opens_for_renewal(&self, now: &Zoned) -> Option<&Zoned> {
        self.renewable_from
            .as_ref()
            .filter(|from| !self.on_site && self.renewals_left > 0 && *from > now)
    }
}

/// The due date a checkout would give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuePreview {
    /// The name of the circulation policy it is for.
    pub policy: String,
    /// The due date.
    pub due: Zoned,
    /// What the loan would cost (rental-fees.md, item 9).
    pub rental: RentalFees,
}

/// The circulation desk: the patron's loans and suspension, and the circulation commands
/// (interface §18.3).
pub trait LoanDesk: Send + Sync {
    /// Which of the patron's loans a hold of someone else stops from being renewed, by the
    /// check the renewal itself makes (docs/specs/circulation/renewal.md, item 2).
    ///
    /// # Errors
    ///
    /// Returns [`CirculationDeskError::Unavailable`] when the store cannot be read.
    fn loans_held_by_others(
        &self,
        patron: PatronId,
        now: &Zoned,
    ) -> Result<Vec<ItemId>, CirculationDeskError>;

    /// What renewing each loan of the patron would cost at `now`, for the loans that cost
    /// something (docs/specs/circulation/rental-fees.md, item 10): at the `desk`, or in the
    /// portal, where the discount is the one of the patron's branch.
    ///
    /// # Errors
    ///
    /// Returns [`CirculationDeskError::Unavailable`] when the store cannot be read.
    fn renewal_fees(
        &self,
        patron: PatronId,
        desk: Option<BranchId>,
        now: &Zoned,
    ) -> Result<Vec<(ItemId, Money)>, CirculationDeskError>;

    /// The patron's loan of the Item with `barcode`, when it was made so shortly before
    /// `now` that reading the Item again repeats that checkout
    /// (docs/specs/catalog/barcode-scan.md, item 30).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn lent_moments_ago(
        &self,
        patron: PatronId,
        barcode: &str,
        now: &Zoned,
    ) -> Result<Option<RecentLoan>, CirculationDeskError>;

    /// The patron's loans, the first due first, with the renewals each one has left: at the
    /// `desk`, or in the portal without one.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn loans(
        &self,
        patron: PatronId,
        desk: Option<BranchId>,
        today: Date,
    ) -> Result<Vec<PatronLoan>, CirculationDeskError>;

    /// The same loans with what renewing each one would cost, while it has a renewal left:
    /// at the `desk`, or in the portal without one.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn loans_with_fees(
        &self,
        patron: PatronId,
        desk: Option<BranchId>,
        now: &Zoned,
    ) -> Result<Vec<PatronLoan>, CirculationDeskError> {
        let mut loans = self.loans(patron, desk, now.date())?;
        for (item, fee) in self.renewal_fees(patron, desk, now)? {
            for loan in &mut loans {
                if loan.item == item && loan.renewals_left > 0 {
                    loan.renewal_fee = Some(fee);
                }
            }
        }
        Ok(loans)
    }

    /// The patron's restrictions that hold on `today`: the ones of the rules by kind, then
    /// the staff's, oldest first.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn restrictions(
        &self,
        patron: PatronId,
        today: Date,
    ) -> Result<Vec<crate::restrictions::HeldRestriction>, CirculationDeskError>;

    /// The library's restriction types, by name (docs/specs/circulation/suspension.md,
    /// item 14).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn restriction_types(
        &self,
    ) -> Result<Vec<crate::restrictions::RestrictionType>, CirculationDeskError>;

    /// The methods the library receives payments in, by name
    /// (docs/specs/circulation/account.md, item 50).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn payment_methods(
        &self,
    ) -> Result<Vec<crate::patron_payment_methods::PaymentMethod>, CirculationDeskError>;

    /// What the patron owes: the outstanding debits.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn owed(&self, patron: PatronId) -> Result<Money, CirculationDeskError>;

    /// The part of it that counts to the limit of loans: the library lends in spite of some
    /// kinds of debt (docs/specs/circulation/account.md, item 8a).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn owed_for_loans(&self, patron: PatronId) -> Result<Money, CirculationDeskError>;

    /// What the patron's family owes, for each limit of the patron's category
    /// (docs/specs/circulation/guarantors.md, item 10).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn family_debt(
        &self,
        patron: PatronId,
    ) -> Result<elzevir_domain::checkout::FamilyDebt, CirculationDeskError>;

    /// The patron's situation at the desk's `branch` at `now`: what stops or conditions a
    /// checkout, a renewal or a hold, asked of the operations' own checks
    /// (docs/specs/circulation/patrons.md, items 37 to 44); `None` for an unknown patron.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn situation(
        &self,
        patron: PatronId,
        branch: BranchId,
        now: &Zoned,
    ) -> Result<Option<Vec<elzevir_domain::situation::SituationLine>>, CirculationDeskError>;

    /// The due date a checkout to `patron` at `now` would give, before it happens
    /// (docs/specs/circulation/checkout.md, item 30): of the Item with `barcode`, or of the
    /// policy lent most lately, at the desk's `branch`. `None` when there is nothing to say:
    /// an unknown patron or barcode, no Item yet, or a period that gives no date.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn due_preview(
        &self,
        patron: PatronId,
        branch: BranchId,
        barcode: Option<&str>,
        now: &Zoned,
    ) -> Result<Option<DuePreview>, CirculationDeskError>;

    /// The return date a reading of the return box takes at `branch` at `now`: the last
    /// open day before today, as the branch's day count (`daysmode`) reads the calendar, at
    /// the same time of day (docs/specs/circulation/check-in.md, item 23); `None` when the
    /// calendar has no open day behind it.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn return_box(
        &self,
        branch: BranchId,
        now: &Zoned,
    ) -> Result<Option<Zoned>, CirculationDeskError>;

    /// The patron's account, newest line first.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn account(&self, patron: PatronId) -> Result<Vec<AccountLine>, CirculationDeskError>;

    /// The reasons for cancelling a hold, by name (holds.md, item 20).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn cancellation_reasons(
        &self,
    ) -> Result<Vec<crate::hold_reasons::CancellationReason>, CirculationDeskError>;

    /// The receipt of the patron's credit `line`; `None` when the line is not a credit of
    /// that patron (docs/specs/circulation/receipts.md).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn receipt(
        &self,
        patron: PatronId,
        line: crate::accounts::AccountLineId,
    ) -> Result<Option<crate::accounts::CreditReceipt>, CirculationDeskError>;

    /// The patron's holds, oldest first.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn holds(&self, patron: PatronId, today: Date)
    -> Result<Vec<PatronHold>, CirculationDeskError>;

    /// The branches where the patron may have their own `hold` picked up instead, as the
    /// rules stand on `today` (docs/specs/opac/patron-account.md, item 25b); the refusal
    /// when the hold does not move now, and `None` when it is not a hold of the patron.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn pickup_choices(
        &self,
        patron: PatronId,
        hold: crate::holds::HoldId,
        today: Date,
    ) -> Result<
        Option<Result<crate::holds::PickupChoices, crate::holds::PickupChangeRefusal>>,
        CirculationDeskError,
    >;

    /// What the patron's hold form offers for `instance` on `today`: the next Item
    /// available and the Items the patron may choose (docs/specs/circulation/holds.md,
    /// item 4.9); `None` when the patron or the record is unknown.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn hold_choices(
        &self,
        patron: PatronId,
        instance: InstanceId,
        today: Date,
    ) -> Result<Option<elzevir_domain::hold::HoldChoices>, CirculationDeskError>;

    /// The volumes of `instance` a hold may ask for, those the patron may hold on that day when
    /// one is given; none where the library takes no hold by volume or the title has nothing to
    /// choose (docs/specs/circulation/volume-holds.md, items 2 and 4).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn hold_volumes(
        &self,
        instance: InstanceId,
        patron: Option<(PatronId, Date)>,
    ) -> Result<Vec<elzevir_domain::hold_volume::HoldVolume>, CirculationDeskError>;

    /// What a hold of the patron on the title would cost; `None` when nothing is charged,
    /// or when the patron or the record is unknown (hold-fees.md, item 5).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn hold_fees(
        &self,
        patron: PatronId,
        instance: InstanceId,
        today: Date,
    ) -> Result<Option<elzevir_domain::hold_fee::HoldFees>, CirculationDeskError>;

    /// The Work of the Item with this barcode.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn work_of(
        &self,
        barcode: &str,
    ) -> Result<Option<elzevir_domain::catalog::WorkId>, CirculationDeskError>;

    /// What the page of a request for any edition offers the patron, at `at`, for the Work of
    /// `instance` (docs/specs/circulation/any-edition.md, item 2), or why it is not offered.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn any_edition_offer(
        &self,
        patron: PatronId,
        instance: InstanceId,
        at: &Zoned,
    ) -> Result<Result<AnyEditionOffer, AnyEditionRefusal>, CirculationDeskError>;

    /// The patron's ended holds, the latest first (docs/specs/circulation/holds.md,
    /// item 25).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn hold_history(
        &self,
        patron: PatronId,
    ) -> Result<crate::holds::HoldHistory, CirculationDeskError>;

    /// How many loans the patron had, took, brought back and has `today`, by the fields the
    /// library chose (docs/specs/circulation/loan-counts.md).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn loan_counts(
        &self,
        patron: PatronId,
        today: Date,
    ) -> Result<elzevir_domain::loan_counts::LoanCounts, CirculationDeskError>;

    /// The day the list of holds to pull opens with where one branch pulls for each hold:
    /// that of the oldest hold in the queue (docs/specs/circulation/holds-to-pull.md,
    /// item 19a). `None` where every branch pulls.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn pull_opens_since(&self) -> Result<Option<Date>, CirculationDeskError>;

    /// The Items on the shelves that fill holds in the queue
    /// (docs/specs/circulation/holds-to-pull.md): `part` of the list in `order`, with the
    /// size of the whole list.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn holds_to_pull(
        &self,
        filter: crate::holds_to_pull::PullFilter,
        today: Date,
        order: crate::holds_to_pull::PullOrder,
        part: crate::holds_to_pull::PullPart,
    ) -> Result<crate::holds_to_pull::PullPage, CirculationDeskError>;

    /// The shipments from and to `branch`, and what is to leave from it
    /// (docs/specs/circulation/transfers.md, items 18 to 24).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn shipments(
        &self,
        branch: BranchId,
    ) -> Result<crate::shipments::Shipments, CirculationDeskError>;

    /// A shipment with its list; `None` when there is none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn shipment(
        &self,
        shipment: crate::shipments::ShipmentId,
    ) -> Result<Option<crate::shipments::Shipment>, CirculationDeskError>;

    /// The Items not found and the holds no branch can send, of `branch` or of all
    /// (docs/specs/circulation/holds-to-pull.md, items 24 to 28).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn items_not_found(
        &self,
        branch: Option<BranchId>,
    ) -> Result<crate::holds_to_pull::NotFoundList, CirculationDeskError>;

    /// Every branch, in the order in which they are asked for the copy of a hold (item 21).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn pull_order(&self) -> Result<Vec<BranchId>, CirculationDeskError>;

    /// The groups of branches, by name (docs/specs/operations/branch-groups.md).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn branch_groups(&self)
    -> Result<Vec<crate::branch_groups::StoredGroup>, CirculationDeskError>;

    /// The desks of every branch, by branch and name
    /// (docs/specs/circulation/branch-desks.md).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn branch_desks(&self) -> Result<Vec<crate::branch_desks::BranchDesk>, CirculationDeskError>;

    /// Whether that list marks an Item as lost, by the library's choice (item 10).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn pull_loss(&self) -> Result<crate::holds_to_pull::PullLoss, CirculationDeskError>;

    /// The holds set aside and waiting for pickup, at `branch` or at every branch
    /// (docs/specs/circulation/holds.md, items 26 to 30), in no particular order.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn waiting_holds(
        &self,
        branch: Option<BranchId>,
    ) -> Result<Vec<crate::waiting_holds::WaitingHold>, CirculationDeskError>;

    /// The holds that took the Item of an expired one by themselves and whose Item nobody
    /// read since, on the hold shelf of `branch` or of every branch, the oldest first
    /// (docs/specs/circulation/holds.md, item 18b).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn passed_on_holds(
        &self,
        branch: Option<BranchId>,
    ) -> Result<Vec<crate::waiting_holds::PassedOnHold>, CirculationDeskError>;

    /// The Items the hourly run left without a hold on the hold shelf of `branch`, or of every
    /// branch, that nobody read since, the oldest first (docs/specs/circulation/holds.md,
    /// item 26a).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn left_on_hold_shelf(
        &self,
        branch: Option<BranchId>,
    ) -> Result<Vec<crate::waiting_holds::LeftOnShelf>, CirculationDeskError>;

    /// The holds still in the queue whose patrons asked the staff to cancel them, for
    /// pickup at `branch` or at every branch, the first asked first
    /// (docs/specs/circulation/holds.md, item 46).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn queued_requests(
        &self,
        branch: Option<BranchId>,
    ) -> Result<Vec<crate::waiting_holds::QueuedRequest>, CirculationDeskError>;

    /// Every title with holds in its queue, in no particular order
    /// (docs/specs/circulation/holds.md, item 52).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn queued_titles(&self) -> Result<crate::hold_queue::QueuedTitles, CirculationDeskError>;

    /// The holds of a title and its Items; `None` when there is no such Instance
    /// (docs/specs/circulation/holds.md, items 53 and 54).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn title_queue(
        &self,
        instance: InstanceId,
    ) -> Result<Option<crate::hold_queue::TitleQueue>, CirculationDeskError>;

    /// The holds of the queue of `instance` that asked, or may ask on `today`, for a loan to be
    /// returned sooner (docs/specs/circulation/recall.md, items 19 and 20).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn queue_recalls(
        &self,
        instance: InstanceId,
        today: Date,
    ) -> Result<
        std::collections::BTreeMap<elzevir_domain::hold::HoldId, crate::recalls::RowRecall>,
        CirculationDeskError,
    >;

    /// The recall of `hold`, open or that could be asked for at `now`; `None` when there is no
    /// such hold (docs/specs/circulation/recall.md, items 19 and 20).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn recall_of(
        &self,
        hold: elzevir_domain::hold::HoldId,
        now: &Zoned,
    ) -> Result<Option<crate::recalls::RecallOfHold>, CirculationDeskError>;

    /// The holds of `patron` that asked, or may ask at `now`, for a loan to be returned
    /// sooner (docs/specs/circulation/recall.md, item 32).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn patron_recalls(
        &self,
        patron: PatronId,
        now: &Zoned,
    ) -> Result<
        std::collections::BTreeMap<elzevir_domain::hold::HoldId, crate::recalls::RowRecall>,
        CirculationDeskError,
    >;

    /// The recall of `hold`, as [`LoanDesk::recall_of`]; `None` when it is not of `patron`.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn patron_recall(
        &self,
        patron: PatronId,
        hold: elzevir_domain::hold::HoldId,
        now: &Zoned,
    ) -> Result<Option<crate::recalls::RecallOfHold>, CirculationDeskError>;

    /// The open recalls, by the due date of the loan
    /// (docs/specs/circulation/recall.md, item 22).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn open_recalls(&self) -> Result<Vec<crate::recalls::OpenRecall>, CirculationDeskError>;

    /// The open bookings the filter leaves (docs/specs/circulation/bookings.md, item 18).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn bookings(
        &self,
        filter: &crate::bookings::BookingFilter,
    ) -> Result<Vec<crate::bookings::BookingLine>, CirculationDeskError>;

    /// The copies of a title and its open bookings; `None` when there is no such title
    /// (docs/specs/circulation/bookings.md, item 19).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn title_bookings(
        &self,
        instance: InstanceId,
        now: &Zoned,
    ) -> Result<Option<crate::bookings::TitleBookings>, CirculationDeskError>;

    /// What may be booked (docs/specs/circulation/bookings.md, item 2).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn bookable(&self) -> Result<crate::bookings::Bookable, CirculationDeskError>;

    /// What the slip of a hold set aside says; `None` when the hold is not set aside
    /// (docs/specs/circulation/holds.md, items 47 to 49).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn hold_slip(
        &self,
        hold: crate::holds::HoldId,
    ) -> Result<Option<crate::holds::HoldSlip>, CirculationDeskError>;

    /// The transfers on their way to `branch`, the oldest first
    /// (docs/specs/circulation/transfers.md, item 6).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn transfers_to_receive(
        &self,
        branch: BranchId,
    ) -> Result<Vec<crate::transfers::IncomingTransfer>, CirculationDeskError>;

    /// What waits at each branch, by name (docs/specs/circulation/transfers.md, item 25).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn network_work(&self) -> Result<Vec<crate::transfers::BranchWork>, CirculationDeskError>;

    /// The pairs of branches, from and to, between which a policy's Items may not travel
    /// (docs/specs/circulation/transfers.md, item 10).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn transfer_limits(
        &self,
        policy: elzevir_domain::catalog::PolicyId,
    ) -> Result<Vec<(BranchId, BranchId)>, CirculationDeskError>;

    /// How many Items of a policy each branch is for; a branch without a limit is not there
    /// (docs/specs/circulation/rotation.md, item 20).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn item_limits(
        &self,
        policy: elzevir_domain::catalog::PolicyId,
    ) -> Result<Vec<(BranchId, u32)>, CirculationDeskError>;

    /// The branch an Item is at, as the desk of a checkout from its pill.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn holding_branch(&self, item: ItemId) -> Result<Option<BranchId>, CirculationDeskError>;

    /// Who has the Item, while it is on loan; only for the arrow across the wall.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn borrower(&self, item: ItemId) -> Result<Option<PatronId>, CirculationDeskError>;

    /// Runs one circulation command as `actor`.
    ///
    /// # Errors
    ///
    /// [`CirculationDeskError::Refused`] with the refusal, or why storage failed.
    fn circulate(
        &self,
        actor: StaffId,
        command: CirculationCommand,
    ) -> Result<CirculationOutput, CirculationDeskError>;

    /// Whether [`Self::circulate`] would take this checkout, writing nothing: a terminal has to
    /// know before it says what the loan costs (docs/specs/circulation/sip2.md, item 26a).
    ///
    /// # Errors
    ///
    /// [`CirculationDeskError::Refused`] with the refusal it would give, or why storage failed.
    fn would_lend(
        &self,
        actor: StaffId,
        request: &CheckoutRequest,
    ) -> Result<(), CirculationDeskError>;

    /// Whether the desk of the branch `desk` would renew the loan of the Item at `now`, writing
    /// nothing.
    ///
    /// # Errors
    ///
    /// [`CirculationDeskError::Refused`] with the refusal it would give, or why storage failed.
    fn would_renew(
        &self,
        item: ItemId,
        desk: BranchId,
        now: &Zoned,
    ) -> Result<(), CirculationDeskError>;

    /// The patron renews their own loan on the OPAC; no staff member acts
    /// (docs/specs/opac/patron-account.md).
    ///
    /// # Errors
    ///
    /// [`CirculationDeskError::Refused`] with the refusal, or why storage failed.
    fn renew_own(
        &self,
        patron: PatronId,
        request: RenewRequest,
    ) -> Result<Renewed, CirculationDeskError>;

    /// Places, cancels, suspends or resumes a hold the signed-in patron asks for on the OPAC
    /// or the API; no staff member
    /// acts. The caller puts that patron in the command, and only hold commands pass.
    ///
    /// # Errors
    ///
    /// [`CirculationDeskError::Refused`] with the refusal, or why storage failed.
    fn patron_hold(
        &self,
        command: CirculationCommand,
    ) -> Result<CirculationOutput, CirculationDeskError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn due(text: &str) -> PatronLoan {
        let at: Zoned = format!("{text}[America/Sao_Paulo]").parse().unwrap();
        PatronLoan {
            item: ItemId(1),
            instance: InstanceId(1),
            barcode: "0001".to_owned(),
            call_number: None,
            branch_name: "Central".to_owned(),
            title: "Dom Casmurro".to_owned(),
            due: at.clone(),
            issued: at,
            renewed: None,
            renewals: 0,
            renewals_left: 0,
            renewal_fee: None,
            renewable_from: None,
            on_site: false,
            recalled_from: None,
            auto_renewal: None,
        }
    }

    #[test]
    fn a_loan_is_overdue_due_soon_or_on_time_by_calendar_day() {
        let now: Zoned = "2026-11-20T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap();
        for (due_at, expected) in [
            ("2026-11-20T09:59:59-03:00", LoanUrgency::Overdue),
            ("2026-11-20T23:59:59-03:00", LoanUrgency::DueSoon),
            ("2026-11-22T23:59:59-03:00", LoanUrgency::DueSoon),
            ("2026-11-23T00:00:00-03:00", LoanUrgency::OnTime),
        ] {
            assert_eq!(due(due_at).urgency(&now), expected, "{due_at}");
        }
        // The day is the library's, whatever zone "now" is read in.
        let utc: Zoned = "2026-11-21T01:00:00+00:00[UTC]".parse().unwrap();
        assert_eq!(
            due("2026-11-22T23:59:59-03:00").urgency(&utc),
            LoanUrgency::DueSoon
        );
        assert_eq!(
            due("2026-11-23T12:00:00-03:00").urgency(&utc),
            LoanUrgency::OnTime
        );
    }
}
