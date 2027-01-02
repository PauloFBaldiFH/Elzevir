// SPDX-License-Identifier: GPL-3.0-or-later
//! Setting and reading circulation rules (docs/specs/circulation/rules.md).

pub use elzevir_data::RuleKind;
use elzevir_domain::account::{ManualKind, Reduction};
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::circulation_rules::{
    CirculationRule, RuleEffect, RuleScopeKey, RuleValueError, charges_or_blocks,
    checked_staff_value, checked_value, rule_effect,
};
use elzevir_domain::due_notice::{DueNotices, DueNoticesError};
use elzevir_domain::language::Language;
use elzevir_domain::long_overdue::LongOverdueSettings;
use elzevir_domain::notice::{LevelsError, OverdueLevel};
use elzevir_domain::notice_text::{NoticeText, NoticeTextError, NoticeTextKind};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::starting_rules::StartingRules;
use elzevir_domain::suspension::RestrictionKind;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::account_messages::AccountMessage;
use crate::accounts::{
    CreditsUsed, ManualEntry, ManualEntryRefusal, ManualPosted, Paid, PayRefusal, PaymentRequest,
    ReduceCharge, ReduceRefusal, Reduced, RequestCharge, UseCredits, UseCreditsRefusal,
    VoidRefusal, VoidRequest, Voided,
};
use crate::calendar::CalendarChange;
use crate::holds::{
    HoldAside, HoldCancellation, HoldPlaced, HoldRefused, HoldRequest, HoldSuspensionRequest,
    SetAside,
};
use crate::loan_notes::LoanNoteCommand;
use crate::loans::{
    CheckedIn, CheckedOut, CheckinRefusal, CheckinRequest, CheckoutRefusal, CheckoutRequest,
    RenewRefusal, RenewRequest, Renewed,
};
use crate::notices::{NoticeId, NoticeOutcome};
use crate::read_mark::ReadMark;
use crate::staff::{Permission, StaffId};
use crate::tasks::Unread;
use crate::undo_checkout::{CheckoutUndone, UndoCheckout, UndoRefusal};

/// Most rules one change may set.
pub const MAX_RULES_PER_CHANGE: usize = RuleKind::ALL.len();

/// Circulation commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CirculationCommand {
    /// Sets or removes rules at one scope.
    SetRules(RuleChange),
    /// Writes the rules a new library starts with, for any branch, category and policy; a
    /// library that already has a rule keeps what it has. Only the installation sends it
    /// (docs/specs/circulation/rules.md, items 20 to 24).
    SetStartingRules {
        /// Each rule by its name (Koha's `rule_name`) with its value.
        values: Vec<(String, String)>,
    },
    /// Changes one branch's calendar (docs/specs/circulation/calendar.md).
    ChangeCalendar(CalendarChange),
    /// Postpones the loans due on days the branch closed after lending
    /// (docs/specs/circulation/calendar.md, items 21 to 24).
    PostponeDues(crate::calendar::PostponeDues),
    /// Gives a new due date to a loan whose stored one cannot be read
    /// (docs/specs/operations/tasks.md, item 19a).
    GiveDueDate(crate::unread_loans::GiveDueDate),
    /// Lends an Item to a patron (docs/specs/circulation/checkout.md).
    Checkout(CheckoutRequest),
    /// The same checkout asked by a self-service terminal, whose own choices say what happens
    /// with an Item held for or lent to someone else (docs/specs/circulation/sip2.md, items
    /// 44 and 45).
    CheckoutAtTerminal(CheckoutRequest),
    /// Undoes a checkout made by mistake (docs/specs/circulation/checkout.md, items 38 to
    /// 43).
    UndoCheckout(Box<UndoCheckout>),
    /// Takes an Item back (docs/specs/circulation/check-in.md).
    Checkin(CheckinRequest),
    /// Renews a loan (docs/specs/circulation/renewal.md).
    Renew(RenewRequest),
    /// Says what the renewal of a patron's loans would give, and renews none
    /// (docs/specs/circulation/renewal.md, item 23).
    RehearseRenewals(crate::renewal_rehearsal::RenewalRehearsal),
    /// Pays or writes off what a patron owes (docs/specs/circulation/account.md).
    Pay(PaymentRequest),
    /// Voids a credit (docs/specs/circulation/account.md, items 28 to 33).
    VoidCredit(VoidRequest),
    /// Posts a manual charge or credit (docs/specs/circulation/account.md, items 38 to 42).
    PostManual(ManualEntry),
    /// Posts a manual charge about a request to another library
    /// (docs/specs/circulation/interlibrary-loan.md, item 81).
    ChargeRequest(RequestCharge),
    /// Discounts a charge or refunds what was paid of it
    /// (docs/specs/circulation/account.md, items 45 to 49).
    ReduceCharge(ReduceCharge),
    /// Pays debts with the credits waiting (docs/specs/circulation/account.md, item 40).
    UseCredits(UseCredits),
    /// Adds, renames or removes a method the library receives payments in
    /// (docs/specs/circulation/account.md, item 50).
    ChangePaymentMethod(crate::patron_payment_methods::PaymentMethodChange),
    /// Changes the lost, damaged or withdrawn status of an Item
    /// (docs/specs/circulation/lost-items.md).
    SetItemStatus(crate::item_status::ItemStatusChange),
    /// Counts the pieces of a kit (docs/specs/circulation/kits.md, item 6).
    CountPieces(crate::kit_pieces::CountPieces),
    /// Puts an Item in a kit, or takes it out (docs/specs/circulation/kits.md, items 14 to 16).
    Kit(crate::kit_pieces::KitCommand),
    /// Names a status number, or removes its name (docs/specs/circulation/lost-items.md).
    ChangeStatusName(crate::item_status::StatusNameChange),
    /// Records what a patron says they already returned, or how that ended
    /// (docs/specs/circulation/return-claims.md).
    ReturnClaim(crate::return_claims::ReturnClaimCommand),
    /// States that a patron owes nothing (docs/specs/circulation/discharge.md).
    Discharge(crate::discharges::DischargeCommand),
    /// States it of many patrons at once (docs/specs/circulation/discharge.md, items 24 to
    /// 24d).
    DischargeClass(crate::discharge_classes::DischargeClassCommand),
    /// Says that an Item of the list of holds to pull is not on the shelf
    /// (docs/specs/circulation/holds-to-pull.md, item 10).
    NotOnShelf(crate::holds_to_pull::NotOnShelf),
    /// Sends an Item to another branch by hand (docs/specs/circulation/transfers.md).
    Transfer(crate::transfers::TransferRequest),
    /// Cancels an open transfer (docs/specs/circulation/transfers.md, item 7).
    CancelTransfer(crate::transfers::TransferId),
    /// Replaces the branch transfer limits of a policy (docs/specs/circulation/transfers.md,
    /// item 10).
    SetTransferLimits(crate::transfers::TransferLimitsChange),
    /// Replaces a policy's limits of Items by branch
    /// (docs/specs/circulation/rotation.md, item 20).
    SetItemLimits(crate::rotations::ItemLimitsChange),
    /// Replaces what a policy says of its lost Items (docs/specs/circulation/lost-items.md,
    /// item 4a).
    SetLossCharge(crate::loss_charges::LossChargeChange),
    /// Changes a rule of the status an Item gets when it passes the desk
    /// (docs/specs/circulation/lost-items.md, item 2a).
    ChangeDeskStatus(crate::desk_statuses::DeskStatusChange),
    /// Changes a rule of where an Item is kept once it passes the desk
    /// (docs/specs/circulation/lost-items.md, item 2b).
    ChangeShelfRule(crate::shelf_rules::ShelfRuleChange),
    /// Changes the list of what an Item has when its loan is not renewed
    /// (docs/specs/circulation/renewal.md, item 9b).
    ChangeNoRenewal(crate::no_renewal::NoRenewalChange),
    /// Places a hold (docs/specs/circulation/holds.md).
    PlaceHold(HoldRequest),
    /// The same hold asked by the patron at a self-service terminal, which follows what the
    /// library decided for the patron's own holds (docs/specs/circulation/sip2.md, item 33b).
    PlaceHoldAtTerminal(HoldRequest),
    /// Holds any edition of a Work (docs/specs/circulation/any-edition.md).
    HoldAnyEdition(crate::hold_requests::AnyEditionHold),
    /// Takes one edition out of such a request (any-edition.md, item 14).
    TakeEditionOut(crate::hold_requests::EditionRemoval),
    /// Cancels a hold (docs/specs/circulation/holds.md).
    CancelHold(HoldCancellation),
    /// Records that a patron asks to cancel their hold waiting for pickup
    /// (docs/specs/circulation/holds.md, items 41 to 43).
    RequestHoldCancellation(crate::holds::HoldCancellationRequest),
    /// Adds, renames or removes a reason for cancelling holds
    /// (docs/specs/circulation/holds.md, items 20 to 24).
    ChangeCancellationReason(crate::hold_reasons::ReasonChange),
    /// Sets a checked-in Item aside for the hold it answers (docs/specs/circulation/holds.md).
    SetHoldAside(HoldAside),
    /// Notifies again, moves the last day of, or cancels holds waiting for pickup, from
    /// the list (docs/specs/circulation/holds.md, items 32 to 35).
    ActOnWaitingHolds(crate::waiting_holds::WaitingHoldsChange),
    /// Cancels the hold past its last day of the Item read and says where the Item goes
    /// (holds.md, items 37 to 40).
    CollectWaitingHold(crate::waiting_holds::CollectWaitingHold),
    /// Moves a hold in the queue of its title, with a reason
    /// (docs/specs/circulation/holds.md, items 55 to 58).
    MoveHold(crate::hold_queue::HoldMove),
    /// Asks for a loan to be returned sooner for a hold, or takes the request back
    /// (docs/specs/circulation/recall.md).
    Recall(crate::recalls::RecallCommand),
    /// Keeps an Item for a patron between two days (docs/specs/circulation/bookings.md).
    Booking(crate::bookings::BookingCommand),
    /// Suspends or resumes a hold (docs/specs/circulation/holds.md, item 19).
    SuspendHold(HoldSuspensionRequest),
    /// Moves a patron's own hold to another pickup branch
    /// (docs/specs/opac/patron-account.md, item 25b).
    ChangeHoldPickup(crate::holds::HoldPickupChange),
    /// A patron's note about a loan: written, removed or marked by the staff
    /// (docs/specs/circulation/loan-notes.md).
    LoanNote(LoanNoteCommand),
    /// Brings the requests for any edition to the editions their Works have now
    /// (docs/specs/circulation/any-edition.md, item 10): the hourly run.
    FollowRequests {
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// Resumes the holds suspended until a day that has come
    /// (docs/specs/circulation/holds.md, item 19).
    ResumeSuspendedHolds {
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// Items leave for another branch together, or arrive
    /// (docs/specs/circulation/transfers.md, items 18 to 24).
    Shipment(crate::shipments::ShipmentCommand),
    /// An Item that was not found is on the shelf after all
    /// (docs/specs/circulation/holds-to-pull.md, item 26).
    ItemFoundAgain(elzevir_domain::catalog::ItemId),
    /// Sets the order in which the branches are asked for the copy of a hold
    /// (docs/specs/circulation/holds-to-pull.md, item 21).
    SetPullOrder(crate::holds_to_pull::PullOrderChange),
    /// Creates, changes or deletes a group of branches
    /// (docs/specs/operations/branch-groups.md, item 2).
    ChangeBranchGroup(crate::branch_groups::BranchGroupChange),
    /// Creates, renames or deletes a desk of a branch
    /// (docs/specs/circulation/branch-desks.md, items 1 to 3).
    ChangeBranchDesk(crate::branch_desks::BranchDeskChange),
    /// Chooses again the branch that pulls for each hold of some titles
    /// (docs/specs/circulation/holds-to-pull.md, item 18).
    DesignateHolds {
        /// The titles.
        instances: Vec<elzevir_domain::catalog::InstanceId>,
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// Brings the fine of every overdue loan to what it is worth at `at`: the daily run
    /// (docs/specs/circulation/account.md).
    ChargeOverdues {
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// Declares lost the Items on loan long past their due date, and charges for them when
    /// the settings say so (docs/specs/circulation/account.md).
    MarkLongOverdue {
        /// When, in the library's time zone.
        at: Zoned,
        /// The library's settings.
        settings: LongOverdueSettings,
    },
    /// Erases the settled claims of returned Items past the days the library keeps them
    /// (docs/specs/circulation/return-claims.md, item 16).
    ForgetReturnClaims {
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// Cancels the holds waiting past their last day to pick up
    /// (docs/specs/circulation/holds.md).
    ExpireHolds {
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// Replaces the overdue notice levels of one scope (docs/specs/circulation/notices.md).
    SetOverdueNoticeRule(OverdueNoticeRule),
    /// Lifts a patron's restriction of one kind (docs/specs/circulation/suspension.md).
    LiftRestriction {
        /// The patron.
        patron: PatronId,
        /// Which restriction.
        kind: RestrictionKind,
    },
    /// The restrictions the staff place by their own decision, and their types
    /// (docs/specs/circulation/suspension.md, items 14 to 21).
    StaffRestriction(crate::restrictions::StaffRestrictionCommand),
    /// Sets the library's text of a notice, or goes back to the built-in one
    /// (docs/specs/circulation/notices.md).
    SetNoticeText {
        /// Which notice.
        kind: NoticeTextKind,
        /// The branch whose notices say it; `None` is every branch without a text of its own
        /// (docs/specs/circulation/notices.md, item 56).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<BranchId>,
        /// The language it is written in; `None` is the library's
        /// (docs/specs/circulation/notice-language.md, item 5).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<Language>,
        /// The text; `None` is the built-in one.
        text: Option<NoticeText>,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// Sets, from Koha's letters, the library's text of each notice that has none yet
    /// (docs/specs/migration/koha-cutover.md, item 9d).
    MigrateKohaNoticeTexts(Vec<(NoticeTextKind, NoticeText)>),
    /// Sets the library's short text of a notice for the phone, or goes back to the built-in
    /// one (docs/specs/circulation/message-preferences.md, item 23).
    SetShortNoticeText {
        /// Which notice.
        kind: NoticeTextKind,
        /// The branch whose notices say it; `None` is every branch without a text of its own
        /// (docs/specs/circulation/notices.md, item 56).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<BranchId>,
        /// The language it is written in; `None` is the library's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<Language>,
        /// The text; `None` is the built-in one.
        text: Option<String>,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// Applies what the Telegram bot read: chats linked to the patrons with a number, or
    /// unlinked, and the next message to read
    /// (docs/specs/circulation/message-preferences.md, item 26).
    ReadTelegram {
        /// The changes, in the order the bot read them.
        changes: Vec<crate::notices::TelegramChange>,
        /// The first message the next reading asks for.
        next_update: i64,
        /// When.
        at: Zoned,
    },
    /// Records what became of a notice the sender tried (docs/specs/circulation/notices.md).
    MarkNotice {
        /// The notice.
        notice: NoticeId,
        /// Sent or failed.
        outcome: NoticeOutcome,
        /// When.
        at: Zoned,
    },
    /// Puts a sent or failed notice to go out again, to the patron's address of now
    /// (docs/specs/circulation/notices.md, items 45 and 46).
    ResendNotice {
        /// The notice.
        notice: NoticeId,
    },
    /// Queues the overdue notices due today: the daily run
    /// (docs/specs/circulation/notices.md).
    QueueOverdueNotices {
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// Replaces the notices before and on the due date a category's new patrons start from
    /// (docs/specs/circulation/due-notices.md).
    SetDueNotices {
        /// The patron category.
        category: PatronCategoryId,
        /// The preferences; none is no notice.
        notices: DueNotices,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// Queues the notices before and on the due date: the daily run
    /// (docs/specs/circulation/due-notices.md).
    QueueDueNotices {
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// Queues the notices of the enrolments about to end: the daily run
    /// (docs/specs/circulation/expiry-notices.md). How many days before is the policy's.
    QueueExpiryNotices {
        /// When, in the library's time zone.
        at: Zoned,
        /// Whether the library has a channel to phones.
        phone: bool,
    },
    /// Queues the reminders of holds still waiting for pickup: the daily run
    /// (docs/specs/circulation/hold-reminder.md). How many days before is the policy's.
    QueueHoldReminders {
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// The branch was told today of its overdue notices that wait on paper, or its mail
    /// server refused the message for good: not told again today
    /// (docs/specs/circulation/notices.md, item 33e).
    MarkOverdueReport {
        /// The branch.
        branch: BranchId,
        /// The day, in the library's time zone.
        day: Date,
    },
    /// The branch was told of the Items on its hold shelf that passed to the next hold by
    /// themselves, or its mail server refused the message for good: not told again of those
    /// passed on up to this day (docs/specs/circulation/holds.md, item 18b.6).
    MarkPassedOnReport {
        /// The branch.
        branch: BranchId,
        /// The day, in the library's time zone.
        day: Date,
    },
    /// Queues the welcome of a new patron or the warning of a new password
    /// (docs/specs/circulation/account-messages.md). Whether it goes is the policy's.
    QueueAccountMessage {
        /// The patron.
        patron: PatronId,
        /// What to tell.
        message: AccountMessage,
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// Renews the loans marked for automatic renewal: the daily run
    /// (docs/specs/circulation/automatic-renewal.md). Where the new period starts and
    /// whether notices go out are the policy's (`AutomaticRenewalPeriodBase`,
    /// `AutoRenewalNotices`).
    AutoRenew {
        /// When, in the library's time zone.
        at: Zoned,
    },
}

impl CirculationCommand {
    /// The branch of the desk that sends the command: where a loan, a return, a renewal, a
    /// payment, a hold set aside or a transfer happens. `None` for work of no desk, and for
    /// a renewal the patron makes.
    #[must_use]
    pub const fn desk(&self) -> Option<BranchId> {
        match self {
            Self::Checkout(request) | Self::CheckoutAtTerminal(request) => Some(request.desk),
            Self::UndoCheckout(undo) => Some(undo.desk),
            Self::Checkin(request) => Some(request.desk),
            Self::Renew(request) => request.desk,
            Self::RehearseRenewals(asked) => asked.desk,
            Self::Pay(request) => Some(request.desk),
            Self::VoidCredit(request) => Some(request.desk),
            Self::PostManual(entry) => Some(entry.desk),
            Self::ChargeRequest(charge) => Some(charge.entry.desk),
            Self::ReduceCharge(request) => Some(request.desk),
            Self::UseCredits(request) => Some(request.desk),
            Self::SetHoldAside(aside) => Some(aside.desk),
            Self::Transfer(request) => Some(request.from),
            Self::ReturnClaim(command) => Some(command.desk()),
            Self::Discharge(command) => command.desk(),
            Self::DischargeClass(command) => Some(command.desk()),
            _ => None,
        }
    }

    /// The command that writes `rules` in a new library.
    #[must_use]
    pub fn starting(rules: StartingRules) -> Self {
        Self::SetStartingRules {
            values: rules
                .values()
                .iter()
                .map(|(kind, value)| (kind.koha_name().to_owned(), (*value).to_owned()))
                .collect(),
        }
    }

    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::SetRules(_) => "circ.set_rules",
            Self::SetStartingRules { .. } => "circ.set_starting_rules",
            Self::ChangeCalendar(_) => "circ.change_calendar",
            Self::PostponeDues(_) => "circ.postpone_dues",
            Self::GiveDueDate(_) => "circ.give_due_date",
            Self::Checkout(_) | Self::CheckoutAtTerminal(_) => "circ.checkout",
            Self::UndoCheckout(_) => "circ.undo_checkout",
            Self::Checkin(_) => "circ.checkin",
            Self::Renew(_) => "circ.renew",
            Self::RehearseRenewals(_) => "circ.rehearse_renewals",
            Self::Pay(_) => "circ.pay",
            Self::VoidCredit(_) => "circ.void",
            Self::PostManual(ManualEntry {
                kind: ManualKind::Charge,
                ..
            }) => "circ.manual_charge",
            Self::PostManual(_) => "circ.manual_credit",
            Self::ChargeRequest(_) => "circ.charge_request",
            Self::ReduceCharge(ReduceCharge {
                reduction: Reduction::Discount,
                ..
            }) => "circ.discount",
            Self::ReduceCharge(_) => "circ.refund",
            Self::UseCredits(_) => "circ.use_credits",
            Self::ChangePaymentMethod(_) => "circ.change_payment_method",
            Self::SetItemStatus(_) => "circ.set_item_status",
            Self::CountPieces(_) => "circ.count_pieces",
            Self::Kit(command) => command.kind(),
            Self::ReturnClaim(command) => command.kind(),
            Self::Discharge(command) => command.kind(),
            Self::DischargeClass(command) => command.kind(),
            Self::NotOnShelf(_) => "circ.not_on_shelf",
            Self::Transfer(_) => "circ.transfer",
            Self::CancelTransfer(_) => "circ.cancel_transfer",
            Self::SetTransferLimits(_) => "circ.set_transfer_limits",
            Self::SetItemLimits(_) => "circ.set_item_limits",
            Self::SetLossCharge(_) => "circ.set_loss_charge",
            Self::ChangeDeskStatus(_) => "circ.change_desk_status",
            Self::ChangeShelfRule(_) => "circ.change_shelf_rule",
            Self::ChangeNoRenewal(_) => "circ.change_no_renewal",
            Self::ChangeStatusName(_) => "circ.change_status_name",
            Self::PlaceHold(_) | Self::PlaceHoldAtTerminal(_) => "circ.place_hold",
            Self::HoldAnyEdition(_) => "circ.hold_any_edition",
            Self::TakeEditionOut(_) => "circ.take_edition_out",
            Self::CancelHold(_) => "circ.cancel_hold",
            Self::RequestHoldCancellation(_) => "circ.request_hold_cancellation",
            Self::ChangeCancellationReason(_) => "circ.change_cancellation_reason",
            Self::SetHoldAside(_) => "circ.set_hold_aside",
            Self::ActOnWaitingHolds(_) => "circ.act_on_waiting_holds",
            Self::CollectWaitingHold(_) => "circ.collect_waiting_hold",
            Self::ChargeOverdues { .. } => "circ.charge_overdues",
            Self::MarkLongOverdue { .. } => "circ.mark_long_overdue",
            Self::ExpireHolds { .. } => "circ.expire_holds",
            Self::ForgetReturnClaims { .. } => "circ.forget_return_claims",
            Self::MoveHold(_) => "circ.move_hold",
            Self::Recall(command) => command.kind(),
            Self::Booking(command) => command.kind(),
            Self::SuspendHold(_) => "circ.suspend_hold",
            Self::ChangeHoldPickup(_) => "circ.change_hold_pickup",
            Self::LoanNote(command) => command.kind(),
            Self::FollowRequests { .. } => "circ.follow_requests",
            Self::Shipment(_) => "circ.shipment",
            Self::ItemFoundAgain(_) => "circ.item_found_again",
            Self::SetPullOrder(_) => "circ.set_pull_order",
            Self::ChangeBranchGroup(_) => "circ.change_branch_group",
            Self::ChangeBranchDesk(_) => "circ.change_branch_desk",
            Self::DesignateHolds { .. } => "circ.designate_holds",
            Self::ResumeSuspendedHolds { .. } => "circ.resume_suspended_holds",
            Self::SetOverdueNoticeRule(_) => "circ.set_overdue_notice_rules",
            Self::MarkNotice { .. } => "circ.mark_notice",
            Self::ResendNotice { .. } => "circ.resend_notice",
            Self::SetNoticeText { .. } => "circ.set_notice_text",
            Self::MigrateKohaNoticeTexts(_) => "circ.migrate_koha_notice_texts",
            Self::SetShortNoticeText { .. } => "circ.set_short_notice_text",
            Self::ReadTelegram { .. } => "circ.read_telegram",
            Self::LiftRestriction { .. } => "circ.lift_restriction",
            Self::StaffRestriction(command) => command.kind(),
            Self::QueueOverdueNotices { .. } => "circ.queue_overdue_notices",
            Self::SetDueNotices { .. } => "circ.set_due_notices",
            Self::QueueDueNotices { .. } => "circ.queue_due_notices",
            Self::QueueExpiryNotices { .. } => "circ.queue_expiry_notices",
            Self::QueueHoldReminders { .. } => "circ.queue_hold_reminders",
            Self::MarkOverdueReport { .. } => "circ.mark_overdue_report",
            Self::MarkPassedOnReport { .. } => "circ.mark_passed_on_report",
            Self::QueueAccountMessage { .. } => "circ.queue_account_message",
            Self::AutoRenew { .. } => "circ.auto_renew",
        }
    }
}

/// Whose notices before and on the due date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DueNoticeOwner {
    /// A patron's own.
    Patron(PatronId),
    /// A category's, which its new patrons start from.
    Category(PatronCategoryId),
}

/// The overdue notice levels of a branch, or of any branch, for a patron category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverdueNoticeRule {
    /// The branch, `None` for any branch.
    pub branch: Option<BranchId>,
    /// The patron category.
    pub category: PatronCategoryId,
    /// The levels; none removes the rule.
    pub levels: Vec<OverdueLevel>,
    /// What the form had read, so that someone else's change is not undone.
    #[serde(default)]
    pub read: Option<ReadMark>,
}

/// The overdue notice rules, texts and message preferences, for the notices screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoticeRules {
    /// Every overdue notice rule, levels in order.
    pub overdue: Vec<OverdueNoticeRule>,
    /// The texts the library wrote, in place of the built-in ones.
    pub texts: Vec<(NoticeTextKind, NoticeText)>,
    /// The short texts for the phone the library wrote.
    pub short_texts: Vec<(NoticeTextKind, String)>,
    /// The texts the library wrote in other languages than its own
    /// (docs/specs/circulation/notice-language.md, item 5).
    pub other_texts: Vec<(Language, NoticeTextKind, NoticeText)>,
    /// The short texts for the phone the library wrote in other languages.
    pub other_short_texts: Vec<(Language, NoticeTextKind, String)>,
    /// The texts a branch has of its own, in the library's language or in another
    /// (docs/specs/circulation/notices.md, item 56).
    pub branch_texts: Vec<(BranchId, Option<Language>, NoticeTextKind, NoticeText)>,
    /// The short texts for the phone a branch has of its own.
    pub branch_short_texts: Vec<(BranchId, Option<Language>, NoticeTextKind, String)>,
    /// The message preferences of each category with any.
    pub due: Vec<(PatronCategoryId, DueNotices)>,
}

impl NoticeRules {
    /// The text of `kind` written for every branch (`None`) or for one, in the library's
    /// language (`None`) or in another; `None` while there is none there.
    #[must_use]
    pub fn text_at(
        &self,
        branch: Option<BranchId>,
        language: Option<Language>,
        kind: NoticeTextKind,
    ) -> Option<&NoticeText> {
        match (branch, language) {
            (None, None) => written(&self.texts, |(of, text)| (*of == kind).then_some(text)),
            (None, Some(language)) => written(&self.other_texts, |(tongue, of, text)| {
                (*tongue == language && *of == kind).then_some(text)
            }),
            (Some(branch), language) => written(&self.branch_texts, |(at, tongue, of, text)| {
                (*at == branch && *tongue == language && *of == kind).then_some(text)
            }),
        }
    }

    /// The short text of `kind` for the phone, as [`Self::text_at`].
    #[must_use]
    pub fn short_text_at(
        &self,
        branch: Option<BranchId>,
        language: Option<Language>,
        kind: NoticeTextKind,
    ) -> Option<&String> {
        match (branch, language) {
            (None, None) => written(&self.short_texts, |(of, text)| {
                (*of == kind).then_some(text)
            }),
            (None, Some(language)) => written(&self.other_short_texts, |(tongue, of, text)| {
                (*tongue == language && *of == kind).then_some(text)
            }),
            (Some(branch), language) => {
                written(&self.branch_short_texts, |(at, tongue, of, text)| {
                    (*at == branch && *tongue == language && *of == kind).then_some(text)
                })
            }
        }
    }

    /// The levels of the rule of `branch` for `category`; none without a rule there.
    #[must_use]
    pub fn levels_at(
        &self,
        branch: Option<BranchId>,
        category: PatronCategoryId,
    ) -> &[OverdueLevel] {
        self.overdue
            .iter()
            .find(|rule| rule.branch == branch && rule.category == category)
            .map_or(&[], |rule| rule.levels.as_slice())
    }

    /// The message preferences of `category`.
    #[must_use]
    pub fn due_of(&self, category: PatronCategoryId) -> DueNotices {
        self.due
            .iter()
            .find(|(id, _)| *id == category)
            .map(|(_, notices)| *notices)
            .unwrap_or_default()
    }

    /// For each branch with a gap, the categories with no delivery method at any level
    /// of the saved rules (notices.md, items 7, 12 and 28a).
    #[must_use]
    pub fn overdue_gaps<'a>(
        &self,
        branches: &'a [crate::catalog::Named<BranchId>],
        categories: &'a [(PatronCategoryId, String)],
    ) -> Vec<(&'a str, Vec<&'a str>)> {
        use std::collections::{BTreeMap, BTreeSet};

        // The screen already explains the case where nobody receives a notice.
        if self.overdue.is_empty() {
            return Vec::new();
        }
        // Even a restriction alone gives the branch its own set of rules.
        let mut coverage = BTreeMap::new();
        for rule in &self.overdue {
            let covered = coverage.entry(rule.branch).or_insert_with(BTreeSet::new);
            if rule
                .levels
                .iter()
                .any(|level| level.transports.email || level.transports.print)
            {
                covered.insert(rule.category);
            }
        }
        branches
            .iter()
            .filter_map(|branch| {
                let covered = coverage
                    .get(&Some(branch.id))
                    .or_else(|| coverage.get(&None));
                let missing: Vec<_> = categories
                    .iter()
                    .filter(|(id, _)| covered.is_none_or(|set| !set.contains(id)))
                    .map(|(_, name)| name.as_str())
                    .collect();
                (!missing.is_empty()).then_some((branch.name.as_str(), missing))
            })
            .collect()
    }
}

/// A change the notices screen makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeChange {
    /// `circ.set_overdue_notice_rules`.
    Overdue(OverdueNoticeRule),
    /// `circ.set_due_notices`.
    Due {
        /// The patron category.
        category: PatronCategoryId,
        /// The preferences its new patrons start from.
        notices: DueNotices,
        /// What the form had read, so that someone else's change is not undone.
        read: Option<ReadMark>,
    },
    /// `circ.set_notice_text`.
    Text {
        /// Which notice.
        kind: NoticeTextKind,
        /// The branch whose notices say it; `None` is every branch without its own.
        branch: Option<BranchId>,
        /// The language it is written in; `None` is the library's.
        language: Option<Language>,
        /// The text; `None` is the built-in one.
        text: Option<NoticeText>,
        /// What the form had read, so that someone else's change is not undone.
        read: Option<ReadMark>,
    },
    /// `circ.set_short_notice_text`.
    ShortText {
        /// Which notice.
        kind: NoticeTextKind,
        /// The branch whose notices say it; `None` is every branch without its own.
        branch: Option<BranchId>,
        /// The language it is written in; `None` is the library's.
        language: Option<Language>,
        /// The text; `None` is the built-in one.
        text: Option<String>,
        /// What the form had read, so that someone else's change is not undone.
        read: Option<ReadMark>,
    },
}

impl NoticeChange {
    /// The command that makes the change.
    #[must_use]
    pub fn command(self) -> CirculationCommand {
        match self {
            Self::Overdue(rule) => CirculationCommand::SetOverdueNoticeRule(rule),
            Self::Text {
                kind,
                branch,
                language,
                text,
                read,
            } => CirculationCommand::SetNoticeText {
                kind,
                branch,
                language,
                text,
                read,
            },
            Self::ShortText {
                kind,
                branch,
                language,
                text,
                read,
            } => CirculationCommand::SetShortNoticeText {
                kind,
                branch,
                language,
                text,
                read,
            },
            Self::Due {
                category,
                notices,
                read,
            } => CirculationCommand::SetDueNotices {
                category,
                notices,
                read,
            },
        }
    }
}

/// The first of `stored` that `at` finds.
fn written<'a, S, T>(stored: &'a [S], at: impl FnMut(&'a S) -> Option<&'a T>) -> Option<&'a T> {
    stored.iter().find_map(at)
}

/// New values for some rules at one scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleChange {
    /// Where the rules apply.
    pub scope: RuleScopeKey,
    /// Each rule by its name (Koha's `rule_name`) with its value; `None` removes it.
    pub values: Vec<(String, Option<String>)>,
}

impl RuleChange {
    /// The permissions the change needs: the circulation policy, and the policy of money
    /// and patron blocks for a rule that charges or suspends
    /// (docs/specs/operations/staff-profiles.md, item 43d).
    pub fn needs(&self) -> impl Iterator<Item = Permission> {
        let charges = |(name, _): &(String, Option<String>)| {
            RuleKind::from_koha_name(name).is_some_and(charges_or_blocks)
        };
        let money = self.values.iter().any(charges);
        // A change of nothing, or of a rule that does not exist, is refused later; until
        // then it asks for the broader of the two.
        let circulation = self.values.is_empty() || !self.values.iter().all(charges);
        [
            circulation.then_some(Permission::CirculationPolicy),
            money.then_some(Permission::MoneyPolicy),
        ]
        .into_iter()
        .flatten()
    }
}

/// What a circulation command returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CirculationOutput {
    /// How many rules were stored and how many removed.
    RulesSet {
        /// Stored or changed.
        stored: usize,
        /// Removed.
        removed: usize,
    },
    /// How many calendar entries were stored or removed.
    CalendarChanged {
        /// Entries stored, replaced or removed.
        entries: usize,
    },
    /// The Items whose loans were postponed.
    DuesPostponed(Vec<elzevir_domain::catalog::ItemId>),
    /// A loan whose due date could not be read is now due then.
    DueDateGiven(Zoned),
    /// An Item was lent.
    CheckedOut(CheckedOut),
    /// A checkout was undone.
    CheckoutUndone(CheckoutUndone),
    /// An Item was checked in.
    CheckedIn(CheckedIn),
    /// A loan was renewed.
    Renewed(Renewed),
    /// What the renewal of each loan would give; none was renewed.
    RenewalsRehearsed(Vec<crate::renewal_rehearsal::RehearsedRenewal>),
    /// A payment or write-off was made.
    Paid(Paid),
    /// A credit was voided.
    Voided(Voided),
    /// A manual charge or credit was posted.
    ManualPosted(ManualPosted),
    /// A charge was discounted or refunded.
    Reduced(Reduced),
    /// Credits paid debts.
    CreditsUsed(CreditsUsed),
    /// The daily run went through the overdue loans.
    OverduesCharged(OverduesCharged),
    /// What the run of long overdue Items did.
    LongOverdueMarked(LongOverdueMarked),
    /// An Item was sent to another branch, or held back by a hold.
    Transferred(crate::transfers::Transferred),
    /// An open transfer was cancelled.
    TransferCancelled {
        /// Whether the hold the Item travelled for went back to the head of the queue
        /// (docs/specs/circulation/holds.md, item 16b).
        hold_back: bool,
    },
    /// A policy's branch transfer limits were replaced.
    TransferLimitsSet,
    /// A policy's limits of Items by branch were replaced.
    ItemLimitsSet,
    /// What a policy says of its lost Items was replaced.
    LossChargeSet,
    /// A rule of the status an Item gets at the desk was changed.
    DeskStatusChanged,
    /// A rule of where an Item is kept was changed.
    ShelfRuleChanged,
    /// The list of the Items whose loans are not renewed was changed.
    NoRenewalChanged,
    /// A hold was placed.
    HoldPlaced(HoldPlaced),
    /// A hold was cancelled.
    HoldCancelled,
    /// The patron's request to cancel a waiting hold is kept.
    HoldCancellationRequested,
    /// The list's action went through for some holds and left the others.
    WaitingHoldsActed(crate::waiting_holds::WaitingHoldsActed),
    /// The hold of the Item read was cancelled.
    WaitingHoldCollected(crate::waiting_holds::WaitingHoldCollected),
    /// A hold was moved in the queue of its title.
    HoldMoved(crate::hold_queue::HoldMoved),
    /// A loan was asked to be returned sooner, or the request was taken back.
    Recalled(Box<crate::recalls::RecallDone>),
    /// A booking was made, changed or ended, or what may be booked changed.
    Booking(crate::bookings::BookingOutput),
    /// A cancellation reason was added, renamed or removed.
    CancellationReasonChanged,
    /// The staff restricted a patron.
    Restricted(crate::restrictions::RestrictionId),
    /// A restriction type was added, renamed or removed.
    RestrictionTypeChanged,
    /// A payment method was added, renamed or removed.
    PaymentMethodChanged,
    /// An Item was set aside for a hold.
    HoldSetAside(SetAside),
    /// The holds past their last day were cancelled.
    HoldsExpired {
        /// How many.
        cancelled: usize,
        /// The holds that took the Item of a waiting one at once (holds.md, item 18b).
        passed_on: Vec<crate::holds::PassedOn>,
        /// The Items of the waiting ones that no hold took: they are still on the hold shelf,
        /// to collect (holds.md, item 26a).
        left: Vec<elzevir_domain::catalog::ItemId>,
    },
    /// An Item's status changed.
    ItemStatusChanged(crate::item_status::ItemStatusChanged),
    /// The pieces of a kit were counted.
    PiecesCounted {
        /// What is missing.
        missing: Vec<elzevir_domain::pieces::MissingPiece>,
    },
    /// An Item went into a kit, or left it.
    KitChanged(elzevir_domain::catalog::ItemId),
    /// A claim was made or settled.
    ReturnClaim(Box<crate::return_claims::ClaimDone>),
    /// The statement issued.
    Discharge(crate::discharges::DischargeId),
    /// Statements of a class were issued or reversed.
    DischargeClass(crate::discharge_classes::ClassSlice),
    /// What saying that an Item is not on the shelf did.
    NotOnShelf(crate::holds_to_pull::NotOnShelfDone),
    /// Settled claims were erased.
    ReturnClaimsForgotten {
        /// How many.
        removed: usize,
    },
    /// A status name was set or removed.
    StatusNameChanged,
    /// Any edition of a Work was held.
    AnyEditionHeld(crate::hold_requests::AnyEditionHeld),
    /// An edition left its request.
    EditionTakenOut,
    /// The requests follow their Works.
    RequestsFollowed {
        /// Holds placed on editions that serve now.
        joined: usize,
        /// Holds that left their request.
        left: usize,
    },
    /// A hold was suspended or resumed.
    HoldSuspensionChanged,
    /// A hold is picked up at the branch its patron asked for.
    HoldPickupChanged,
    /// Whether the loan has a note after the patron's change.
    LoanNoteWritten {
        /// A note stays.
        kept: bool,
    },
    /// Notes were marked as seen or not seen.
    LoanNotesMarked {
        /// The Item of each note marked.
        items: Vec<elzevir_domain::catalog::ItemId>,
    },
    /// A shipment was formed, undone or closed.
    Shipment {
        /// What was done.
        done: crate::shipments::ShipmentDone,
        /// The Items it touched: those of the shipment, or the missing ones when it closed.
        items: Vec<elzevir_domain::catalog::ItemId>,
    },
    /// The mark of an Item not found was taken off.
    ItemFoundAgain,
    /// The order of the branches that pull was stored.
    PullOrderSet,
    /// A group of branches was created, changed or deleted.
    BranchGroupChanged(crate::branch_groups::BranchGroupId),
    /// A desk of a branch was created, renamed or deleted.
    BranchDeskChanged(crate::branch_desks::BranchDeskChanged),
    /// The branches that pull were chosen again.
    HoldsDesignated {
        /// The holds whose branch, or the reason of having none, is another now.
        moved: Vec<elzevir_domain::hold::HoldId>,
    },
    /// How many suspended holds came back to the queue because their day came.
    SuspendedHoldsResumed {
        /// Holds resumed.
        resumed: usize,
    },
    /// An overdue notice rule was stored or removed.
    OverdueNoticeRuleSet,
    /// A patron's restriction was lifted.
    RestrictionLifted,
    /// A notice was marked sent or failed.
    NoticeMarked {
        /// The patron a failed notice was for; `None` for one that went out.
        undelivered: Option<PatronId>,
    },
    /// A notice waits to go out again.
    NoticeResent {
        /// The patron it is for.
        patron: PatronId,
    },
    /// A notice's text was set or went back to the built-in one.
    NoticeTextSet,
    /// Koha's letters were written as notice texts.
    NoticeTextsSwitched {
        /// The notices whose text was set.
        set: Vec<NoticeTextKind>,
        /// The notices that had library text already, which stays.
        kept: Vec<NoticeTextKind>,
    },
    /// What the Telegram bot read was applied: for each change, how many patrons its chat
    /// is now linked to (0 for an unlink, or a number no patron has).
    TelegramRead {
        /// Patrons linked, by change.
        linked: Vec<usize>,
    },
    /// How many overdue notices the daily run queued.
    OverdueNoticesQueued {
        /// Notices queued.
        queued: usize,
        /// The loans it could not read.
        unread: Vec<Unread>,
    },
    /// A category's notices before and on the due date were set.
    DueNoticesSet,
    /// How many notices before and on the due date the daily run queued.
    DueNoticesQueued {
        /// Notices queued.
        queued: usize,
        /// The loans it could not read.
        unread: Vec<Unread>,
    },
    /// How many notices of enrolments about to end the daily run queued.
    ExpiryNoticesQueued {
        /// Notices queued.
        queued: usize,
    },
    /// The branch is not told again today of its overdue notices that wait on paper.
    OverdueReportMarked,
    /// [`CirculationCommand::MarkPassedOnReport`].
    PassedOnReportMarked,
    /// What the daily run of the hold reminders did.
    HoldRemindersQueued {
        /// Reminders queued.
        queued: usize,
        /// Reminders not yet sent that no hold waited for any more, taken away.
        dropped: usize,
        /// The holds it could not read.
        unread: Vec<Unread>,
    },
    /// Whether the message about an account was queued.
    AccountMessageQueued {
        /// `false` when the library does not send it or the patron has no address.
        queued: bool,
    },
    /// What the daily run of automatic renewals did.
    AutoRenewed {
        /// Loans renewed.
        renewed: usize,
        /// Loans looked at and not renewed.
        refused: usize,
        /// The loans it could not read.
        unread: Vec<Unread>,
    },
}

/// What the run of long overdue Items did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LongOverdueMarked {
    /// Items declared lost.
    pub lost: usize,
    /// Of those, the ones charged for.
    pub charged: usize,
    /// The loans it could not read.
    pub unread: Vec<Unread>,
}

/// What the daily run of overdue fines did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverduesCharged {
    /// Loans overdue.
    pub overdue: usize,
    /// Loans whose fine is charged now.
    pub charged: usize,
    /// The loans it could not read.
    pub unread: Vec<Unread>,
}

/// Why a circulation command was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CirculationRefusal {
    /// Someone else changed it since the form was opened.
    #[error("someone else changed it since it was read")]
    Stale,
    /// No rule has this name.
    #[error("no rule is named `{0}`")]
    UnknownRule(String),
    /// The value does not fit the rule.
    #[error("rule `{rule}`: {error}")]
    BadValue {
        /// The rule's name.
        rule: String,
        /// What is wrong.
        error: RuleValueError,
    },
    /// The same rule twice, or more rules than there are kinds.
    #[error("each rule may appear once")]
    Repeated,
    /// A rule of a module this version does not have: its value is kept and cannot be
    /// changed (docs/specs/circulation/rules.md, item 19).
    #[error("rule `{0}` belongs to a module this version does not have")]
    HiddenRule(String),
    /// The scope names a branch that does not exist.
    #[error("no such branch")]
    UnknownBranch,
    /// The scope names a patron category that does not exist.
    #[error("no such patron category")]
    UnknownCategory,
    /// The scope names a circulation policy that does not exist.
    #[error("no such circulation policy")]
    UnknownPolicy,
    /// A closing without a title, or with a title or description too long.
    #[error("a closing needs a title of at most 50 characters")]
    BadHolidayTitle,
    /// A weekday past Saturday.
    #[error("no such weekday")]
    BadWeekday,
    /// The opening hours of a weekday are not times, or close before they open.
    #[error("the hours of weekday {weekday} do not open and then close")]
    BadHours {
        /// The weekday, `0` for Sunday.
        weekday: u8,
    },
    /// A day that does not exist, or a range that runs backwards or is too long.
    #[error("these dates do not make a range")]
    BadDates,
    /// A checkout was refused.
    #[error(transparent)]
    Checkout(#[from] CheckoutRefusal),
    /// A checkout was not undone.
    #[error(transparent)]
    UndoCheckout(#[from] UndoRefusal),
    /// A checkin was refused.
    #[error(transparent)]
    Checkin(#[from] CheckinRefusal),
    /// A renewal was refused.
    #[error(transparent)]
    Renew(#[from] RenewRefusal),
    /// A rehearsal of renewals was refused.
    #[error(transparent)]
    Rehearsal(#[from] crate::renewal_rehearsal::RehearsalRefusal),
    /// A payment or write-off was refused.
    #[error(transparent)]
    Pay(#[from] PayRefusal),
    /// A void was refused.
    #[error(transparent)]
    Void(#[from] VoidRefusal),
    /// A manual charge or credit was refused.
    #[error(transparent)]
    Manual(#[from] ManualEntryRefusal),
    /// A discount or a refund was refused.
    #[error(transparent)]
    Reduce(#[from] ReduceRefusal),
    /// The credits were not used.
    #[error(transparent)]
    UseCredits(#[from] UseCreditsRefusal),
    /// What a policy says of its lost Items was refused.
    #[error(transparent)]
    LossCharge(#[from] crate::loss_charges::LossChargeRefusal),
    /// A rule of the status an Item gets at the desk was refused.
    #[error(transparent)]
    DeskStatus(#[from] crate::desk_statuses::DeskStatusRefusal),
    /// A rule of where an Item is kept was refused.
    #[error(transparent)]
    ShelfRule(#[from] crate::shelf_rules::ShelfRuleRefusal),
    /// A change of the list of the Items whose loans are not renewed was refused.
    #[error(transparent)]
    NoRenewal(#[from] crate::no_renewal::NoRenewalRefusal),
    /// The register of payment methods was not changed.
    #[error(transparent)]
    PaymentMethod(#[from] crate::patron_payment_methods::PaymentMethodRefusal),
    /// A hold was refused, or could not be cancelled.
    #[error(transparent)]
    Hold(#[from] HoldRefused),
    /// A transfer, or its cancelling, was refused.
    #[error(transparent)]
    Transfer(#[from] crate::transfers::TransferRefusal),
    /// A change to the cancellation reasons was refused.
    #[error(transparent)]
    Reason(#[from] crate::hold_reasons::ReasonRefusal),
    /// The patron has no restriction of that kind.
    #[error("the patron has no such restriction")]
    NoRestriction,
    /// A restriction by the staff, its lifting or a restriction type was refused.
    #[error(transparent)]
    Restriction(#[from] crate::restrictions::RestrictionRefusal),
    /// An Item's status or a status name was refused.
    #[error(transparent)]
    ItemStatus(#[from] crate::item_status::ItemStatusRefusal),
    /// A count of the pieces of a kit was refused.
    #[error(transparent)]
    Pieces(#[from] crate::kit_pieces::CountPiecesRefusal),
    /// An Item did not go into a kit, or did not leave it.
    #[error(transparent)]
    Kit(#[from] crate::kit_pieces::KitRefusal),
    /// A claim was not made or not settled.
    #[error(transparent)]
    ReturnClaim(#[from] crate::return_claims::ReturnClaimRefusal),
    /// The statement that a patron owes nothing was refused.
    #[error(transparent)]
    Discharge(#[from] crate::discharges::DischargeRefusal),
    /// Saying that an Item is not on the shelf was refused.
    #[error(transparent)]
    NotOnShelf(#[from] crate::holds_to_pull::NotOnShelfRefusal),
    /// A shipment was refused.
    #[error(transparent)]
    Shipment(#[from] crate::shipments::ShipmentRefusal),
    /// The order of the branches that pull was refused.
    #[error(transparent)]
    PullOrder(#[from] crate::holds_to_pull::PullOrderRefusal),
    /// A change to a group of branches was refused.
    #[error(transparent)]
    BranchGroup(#[from] crate::branch_groups::BranchGroupRefusal),
    /// A change to a desk of a branch was refused.
    #[error(transparent)]
    BranchDesk(#[from] crate::branch_desks::BranchDeskRefusal),
    /// A recall was refused.
    #[error(transparent)]
    Recall(#[from] crate::recalls::RecallRefused),
    /// A write about bookings was refused.
    #[error(transparent)]
    Booking(#[from] crate::bookings::BookingRefused),
    /// The levels of an overdue notice rule do not fit together.
    #[error(transparent)]
    NoticeLevels(#[from] LevelsError),
    /// A notice text was refused.
    #[error(transparent)]
    NoticeText(#[from] NoticeTextError),
    /// The notices before and on the due date were refused.
    #[error(transparent)]
    DueNotices(#[from] DueNoticesError),
    /// A notice was not put to go out again.
    #[error(transparent)]
    Resend(#[from] crate::notice_center::ResendRefusal),
    /// A patron's note about a loan was not saved or marked.
    #[error(transparent)]
    LoanNote(#[from] crate::loan_notes::LoanNoteRefusal),
    /// A loan did not get a new due date.
    #[error(transparent)]
    GiveDueDate(#[from] crate::unread_loans::GiveDueDateRefusal),
}

impl CirculationRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::Stale => "form-stale",
            Self::UnknownRule(_) => "rules-error-unknown-rule",
            Self::BadValue { error, .. } => match error {
                RuleValueError::OutOfScope(_) => "rules-error-out-of-scope",
                RuleValueError::NotDecimal => "rules-error-not-decimal",
                RuleValueError::AmountOutOfRange => "rules-error-amount-too-large",
                RuleValueError::WholeNumber => "rules-error-whole-number",
                RuleValueError::PeriodOutOfRange => "rules-error-period",
                RuleValueError::Discount => "rules-error-discount",
                RuleValueError::Date => "rules-error-date",
                RuleValueError::Choice(_) => "rules-error-choice",
                RuleValueError::TooLong => "rules-error-too-long",
            },
            Self::Repeated => "rules-error-repeated",
            Self::HiddenRule(_) => "rules-error-hidden",
            Self::UnknownBranch => "rules-error-unknown-branch",
            Self::UnknownCategory => "rules-error-unknown-category",
            Self::UnknownPolicy => "rules-error-unknown-policy",
            Self::BadHolidayTitle => "calendar-error-title",
            Self::BadHours { .. } => "calendar-error-hours",
            Self::BadWeekday | Self::BadDates => "calendar-error-dates",
            Self::Checkout(refusal) => refusal.message_key(),
            Self::UndoCheckout(refusal) => refusal.message_key(),
            Self::Checkin(refusal) => refusal.message_key(),
            Self::Renew(refusal) => refusal.message_key(),
            Self::Rehearsal(refusal) => refusal.message_key(),
            Self::Pay(refusal) => refusal.message_key(),
            Self::Void(refusal) => refusal.message_key(),
            Self::Manual(refusal) => refusal.message_key(),
            Self::Reduce(refusal) => refusal.message_key(),
            Self::UseCredits(refusal) => refusal.message_key(),
            Self::LossCharge(refusal) => refusal.message_key(),
            Self::DeskStatus(refusal) => refusal.message_key(),
            Self::ShelfRule(refusal) => refusal.message_key(),
            Self::NoRenewal(refusal) => refusal.message_key(),
            Self::PaymentMethod(refusal) => refusal.message_key(),
            Self::Hold(refusal) => refusal.message_key(),
            Self::Transfer(refusal) => refusal.message_key(),
            Self::Reason(refusal) => refusal.message_key(),
            Self::NoticeLevels(_) => "notices-error-levels",
            Self::NoticeText(NoticeTextError::Empty) => "notices-error-text-empty",
            Self::NoticeText(NoticeTextError::TooLong) => "notices-error-text-long",
            Self::NoticeText(NoticeTextError::SubjectLines) => "notices-error-text-subject",
            Self::NoticeText(NoticeTextError::ShortLines) => "notices-error-text-short-lines",
            Self::NoticeText(NoticeTextError::UnknownPlaceholder(_)) => {
                "notices-error-text-placeholder"
            }
            Self::DueNotices(DueNoticesError::Days) => "due-notices-error-days",
            Self::DueNotices(DueNoticesError::Digest) => "due-notices-error-digest",
            Self::NoRestriction => "restriction-error-none",
            Self::Restriction(refusal) => refusal.message_key(),
            Self::ItemStatus(refusal) => refusal.message_key(),
            Self::Pieces(refusal) => refusal.message_key(),
            Self::Kit(refusal) => refusal.message_key(),
            Self::ReturnClaim(refusal) => refusal.message_key(),
            Self::Discharge(refusal) => refusal.message_key(),
            Self::NotOnShelf(refusal) => refusal.message_key(),
            Self::PullOrder(refusal) => refusal.message_key(),
            Self::BranchGroup(refusal) => refusal.message_key(),
            Self::BranchDesk(refusal) => refusal.message_key(),
            Self::Recall(refusal) => refusal.message_key(),
            Self::Booking(refusal) => refusal.message_key(),
            Self::Shipment(refusal) => refusal.message_key(),
            Self::Resend(refusal) => refusal.message_key(),
            Self::LoanNote(refusal) => refusal.message_key(),
            Self::GiveDueDate(refusal) => refusal.message_key(),
        }
    }
}

/// The change as stored: each rule with its kind and the value to keep (`None` removes).
///
/// # Errors
///
/// [`CirculationRefusal`] for an unknown or repeated rule or a value that does not fit.
pub fn checked_rules(
    change: &RuleChange,
) -> Result<Vec<(RuleKind, Option<String>)>, CirculationRefusal> {
    check_values(change, checked_staff_value)
}

/// Rules from the switch and installation keep the original text conventions.
///
/// # Errors
///
/// [`CirculationRefusal`] for an unknown or repeated rule or a value that cannot be stored.
pub fn checked_imported_rules(
    change: &RuleChange,
) -> Result<Vec<(RuleKind, Option<String>)>, CirculationRefusal> {
    check_values(change, checked_value)
}

fn check_values(
    change: &RuleChange,
    check: impl Fn(RuleKind, &RuleScopeKey, Option<&str>) -> Result<Option<String>, RuleValueError>,
) -> Result<Vec<(RuleKind, Option<String>)>, CirculationRefusal> {
    if change.values.len() > MAX_RULES_PER_CHANGE {
        return Err(CirculationRefusal::Repeated);
    }
    let mut checked: Vec<(RuleKind, Option<String>)> = Vec::with_capacity(change.values.len());
    for (name, value) in &change.values {
        let kind = RuleKind::from_koha_name(name)
            .ok_or_else(|| CirculationRefusal::UnknownRule(name.clone()))?;
        if checked.iter().any(|(seen, _)| *seen == kind) {
            return Err(CirculationRefusal::Repeated);
        }
        let value = check(kind, &change.scope, value.as_deref()).map_err(|error| {
            CirculationRefusal::BadValue {
                rule: name.clone(),
                error,
            }
        })?;
        checked.push((kind, value));
    }
    Ok(checked)
}

/// Refuses a change that names a hidden kind (docs/specs/circulation/rules.md, item 19).
/// Only `circ.set_rules` asks: the Koha migration keeps writing hidden kinds, so their
/// values are kept (decision D3).
///
/// # Errors
///
/// [`CirculationRefusal::HiddenRule`] with the first hidden rule named.
pub fn refuse_hidden(change: &RuleChange) -> Result<(), CirculationRefusal> {
    match change.values.iter().find(|(name, _)| {
        RuleKind::from_koha_name(name)
            .is_some_and(|kind| matches!(rule_effect(kind), RuleEffect::Hidden(_)))
    }) {
        Some((name, _)) => Err(CirculationRefusal::HiddenRule(name.clone())),
        None => Ok(()),
    }
}

/// Why the rule book or the calendar could not answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CirculationDeskError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] CirculationRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("circulation storage unavailable: {0}")]
    Unavailable(String),
}

/// The stored circulation rules, for the one function that resolves them and for the
/// screen that changes them.
pub trait RuleBook: Send + Sync {
    /// Every rule.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn rules(&self) -> Result<Vec<CirculationRule>, CirculationDeskError>;

    /// What a checkout would give, writing nothing
    /// (docs/specs/circulation/loan-simulator.md, items 4 to 8).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn simulate(
        &self,
        loan: &crate::loan_simulator::SimulatedLoan,
    ) -> Result<
        Result<crate::loan_simulator::Simulated, crate::loan_simulator::NothingToSimulate>,
        CirculationDeskError,
    >;

    /// Runs `circ.set_rules` as `actor`.
    ///
    /// # Errors
    ///
    /// [`CirculationDeskError::Refused`] with the refusal, or why storage failed.
    fn set_rules(
        &self,
        actor: StaffId,
        change: RuleChange,
    ) -> Result<CirculationOutput, CirculationDeskError>;

    /// What `policy` says of its lost Items (docs/specs/circulation/lost-items.md, item 4a).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn loss_charge(
        &self,
        policy: PolicyId,
    ) -> Result<crate::loss_charges::LossCharge, CirculationDeskError>;

    /// Runs `circ.set_loss_charge` as `actor`.
    ///
    /// # Errors
    ///
    /// [`CirculationDeskError::Refused`] with the refusal, or why storage failed.
    fn set_loss_charge(
        &self,
        actor: StaffId,
        change: crate::loss_charges::LossChargeChange,
    ) -> Result<CirculationOutput, CirculationDeskError>;

    /// The overdue notice rules and the hold notice preferences.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn notice_rules(&self) -> Result<NoticeRules, CirculationDeskError>;

    /// Makes `change` as `actor`.
    ///
    /// # Errors
    ///
    /// [`CirculationDeskError::Refused`] with the refusal, or why storage failed.
    fn set_notice_rule(
        &self,
        actor: StaffId,
        change: NoticeChange,
    ) -> Result<CirculationOutput, CirculationDeskError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(values: &[(&str, Option<&str>)]) -> RuleChange {
        RuleChange {
            scope: RuleScopeKey::default(),
            values: values
                .iter()
                .map(|(name, value)| ((*name).to_owned(), value.map(str::to_owned)))
                .collect(),
        }
    }

    #[test]
    fn staff_rules_reject_unusable_values() {
        for (kind, value) in [
            ("issuelength", "two"),
            ("issuelength", "2 weeks"),
            ("maxissueqty", "five"),
            ("lengthunit", "Hours"),
            ("hardduedate", "2026-02-29"),
            ("auto_renew", "no"),
            ("rentaldiscount", "-10"),
            ("lost_item_processing_fee", "4,5.0"),
            ("expire_reserves_charge", "0,"),
            ("fine", "92233720368547758.075"),
            ("hold_fee", "9223372036854775808"),
        ] {
            assert!(
                matches!(
                    checked_rules(&change(&[(kind, Some(value))])),
                    Err(CirculationRefusal::BadValue { .. })
                ),
                "{kind}: {value}"
            );
        }
    }

    #[test]
    fn staff_rules_keep_cents_and_supported_discounts() {
        for kind in [
            RuleKind::Fine,
            RuleKind::LostItemProcessingFee,
            RuleKind::ExpireReservesCharge,
        ] {
            assert_eq!(
                checked_rules(&change(&[(kind.koha_name(), Some("4,50"))])),
                Ok(vec![(kind, Some("4.50".to_owned()))])
            );
        }
        for discount in ["12.5", "100", "110"] {
            assert!(checked_rules(&change(&[("rentaldiscount", Some(discount))])).is_ok());
        }
    }

    #[test]
    fn rules_are_known_once_and_fit_their_kind() {
        assert_eq!(
            checked_rules(&change(&[("issuelength", Some("14")), ("fine", None)])),
            Ok(vec![
                (RuleKind::Issuelength, Some("14".to_owned())),
                (RuleKind::Fine, None)
            ])
        );
        assert_eq!(
            checked_rules(&change(&[("itemtype", Some("BK"))])),
            Err(CirculationRefusal::UnknownRule("itemtype".to_owned()))
        );
        assert_eq!(
            checked_rules(&change(&[("fine", Some("1")), ("fine", Some("2"))])),
            Err(CirculationRefusal::Repeated)
        );
        let mut per_policy = change(&[("max_holds", Some("2"))]);
        per_policy.scope.policy = Some(PolicyId(1));
        assert!(matches!(
            checked_rules(&per_policy),
            Err(CirculationRefusal::BadValue { .. })
        ));
    }
}
