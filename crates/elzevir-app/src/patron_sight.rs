// SPDX-License-Identifier: GPL-3.0-or-later
//! Which patrons a command is about, so that the writer can ask whether the staff account
//! that sent it sees them (docs/specs/operations/staff-profiles.md, item 42b).
//!
//! The `match` of each command has no wildcard: a new command says whom it names here, or it
//! does not compile.

#![deny(clippy::wildcard_enum_match_arm)]

use elzevir_domain::catalog::BranchId;
use elzevir_domain::guarantor::Guarantor;
use elzevir_domain::patron::PatronId;

use crate::card_batches::CardBatchCommand;
use crate::circulation_rules::CirculationCommand;
use crate::commands::WriteCommand;
use crate::discharge_classes::DischargeClassCommand;
use crate::notices::NoticeId;
use crate::password_recovery::RecoveryCommand;
use crate::patron_batches::{BatchId, PatronBatchCommand, PatronChange};
use crate::patron_enrolment::EnrolmentCommand;
use crate::patrons::PatronCommand;
use crate::purchase_suggestions::SuggestionCommand;
use crate::restrictions::StaffRestrictionCommand;
use crate::routing_lists::{RoutingChange, RoutingListCommand};

/// The patrons a command names before it runs.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Named<'a> {
    /// By id.
    pub patrons: Vec<PatronId>,
    /// Other patrons a link to the first one names. A link that already exists stays: only a
    /// new one asks whether the account sees the other patron.
    pub linked: Vec<PatronId>,
    /// By a card number, current or former. Nobody the account sees with this number is
    /// answered as nobody with this number.
    pub card: Option<&'a str>,
    /// The patron a notice is to.
    pub notice: Option<NoticeId>,
    /// Every patron of a batch, or of a class of discharges.
    pub batch: Option<BatchId>,
    /// The home branch the command gives a patron.
    pub placed_at: Option<BranchId>,
}

impl Named<'_> {
    fn patron(patron: PatronId) -> Self {
        Self::every(&[patron])
    }

    /// Somebody who is placed at `branch`.
    fn placed(branch: BranchId) -> Self {
        Self {
            placed_at: Some(branch),
            ..Self::default()
        }
    }

    fn every(patrons: &[PatronId]) -> Self {
        Self {
            patrons: patrons.to_vec(),
            ..Self::default()
        }
    }

    fn batch(batch: BatchId) -> Self {
        Self {
            batch: Some(batch),
            ..Self::default()
        }
    }
}

/// The patrons `command` names. A command read by an Item's barcode, such as a check-in,
/// names nobody: the Item is at the desk whoever had it, and the desk is asked instead.
#[must_use]
pub fn named(command: &WriteCommand) -> Named<'_> {
    let command = command.inner();
    if let WriteCommand::Patrons(command) = command {
        patrons(command)
    } else if let WriteCommand::Circulation(command) = command {
        circulation(command)
    } else if let WriteCommand::HomeDelivery(command) = command {
        Named::patron(command.patron())
    } else if let WriteCommand::CardBatches(
        CardBatchCommand::Create { patrons, .. } | CardBatchCommand::Add { patrons, .. },
    ) = command
    {
        Named::every(patrons)
    } else if let WriteCommand::RoutingLists(RoutingListCommand {
        change: RoutingChange::Add(patrons),
        ..
    }) = command
    {
        Named::every(patrons)
    } else if let WriteCommand::PurchaseSuggestions(SuggestionCommand::Create(new)) = command {
        new.patron.map_or_else(Named::default, Named::patron)
    } else {
        // A donor by card number asks where the number is read (docs/specs/acquisitions).
        Named::default()
    }
}

fn recovery(command: &RecoveryCommand) -> Named<'_> {
    match command {
        RecoveryCommand::Start { patron, .. } => Named::patron(*patron),
        RecoveryCommand::Finish { .. } | RecoveryCommand::Withdraw { .. } => Named::default(),
    }
}

fn batch(command: &PatronBatchCommand) -> Named<'_> {
    match command {
        PatronBatchCommand::Open { change, .. } => match change {
            PatronChange::Branch(branch) => Named {
                placed_at: Some(*branch),
                ..Named::default()
            },
            PatronChange::Expires(_) | PatronChange::Category(_) | PatronChange::Field(_) => {
                Named::default()
            }
        },
        PatronBatchCommand::Change { patrons, .. } => Named::every(patrons),
        PatronBatchCommand::Undo { batch, .. } => Named::batch(*batch),
    }
}

fn patrons(command: &PatronCommand) -> Named<'_> {
    match command {
        PatronCommand::Add(fields) => Named::placed(fields.branch),
        PatronCommand::AddAlike(new) => Named::placed(new.fields.branch),
        PatronCommand::AddDependent(new) => Named {
            placed_at: Some(new.fields.branch),
            ..Named::patron(new.guarantor)
        },
        PatronCommand::Update(update) => Named {
            placed_at: Some(update.fields.branch),
            ..Named::patron(update.patron)
        },
        PatronCommand::SetGuarantors { patron, guarantors, .. } => Named {
            linked: guarantors
                .iter()
                .filter_map(|guarantor| match guarantor {
                    Guarantor::Patron { patron, .. } => Some(*patron),
                    Guarantor::Outside { .. } => None,
                })
                .collect(),
            ..Named::patron(*patron)
        },
        PatronCommand::View(patron)
        | PatronCommand::Consult(patron)
        | PatronCommand::RevealCpf(patron)
        | PatronCommand::RevealContacts(patron)
        | PatronCommand::RevealSensitive { patron, .. }
        | PatronCommand::ViewReadingHistory(patron)
        | PatronCommand::Anonymize(patron)
        | PatronCommand::Delete(patron)
        | PatronCommand::Export(patron)
        | PatronCommand::SetPassword { patron, .. }
        | PatronCommand::ChangeOwnPassword { patron, .. }
        | PatronCommand::SetReadingHistory { patron, .. }
        | PatronCommand::ForgetOwnHistory { patron, .. }
        | PatronCommand::SetDueNotices { patron, .. }
        | PatronCommand::SetAutoRenew { patron, .. }
        | PatronCommand::SetNoticeLanguage { patron, .. }
        | PatronCommand::SetGuarantorView { patron, .. } => Named::patron(*patron),
        PatronCommand::Recovery(command) => recovery(command),
        PatronCommand::SignInLink(command) => {
            command.patron().map_or_else(Named::default, Named::patron)
        }
        PatronCommand::Enrolment(command) => match command {
            EnrolmentCommand::Renew { patron, .. }
            | EnrolmentCommand::RenewOwn { patron, .. }
            | EnrolmentCommand::ReplaceCard { patron, .. }
            | EnrolmentCommand::AcceptRegistration { patron, .. } => Named::patron(*patron),
            EnrolmentCommand::Merge {
                keeper, cardnumber, ..
            } => Named {
                card: Some(cardnumber),
                ..Named::patron(*keeper)
            },
        },
        PatronCommand::Details(command) => Named::patron(command.audited().0),
        PatronCommand::Message(command) => Named::patron(command.patron()),
        PatronCommand::Erasure(command) => Named::patron(command.patron()),
        PatronCommand::AnswerPolicy(answer) => Named::patron(answer.patron),
        PatronCommand::KeptSearches(command) => Named::patron(command.patron()),
        PatronCommand::CloseAccount(close) => Named::patron(close.patron),
        // These record whom a list of the branch's work named: only patrons the account sees.
        PatronCommand::ViewWaitingHolds { patrons, .. }
        | PatronCommand::ViewHoldQueue { patrons, .. }
        | PatronCommand::ViewListed { patrons }
        | PatronCommand::ViewNotices { patrons } => Named::every(patrons),
        PatronCommand::Batch(command) => batch(command),
        // Whoever is serving a patron who moved to another branch may still end the service.
        PatronCommand::EndService(_)
        // Each line asks on its own, and one refused does not stop the others.
        | PatronCommand::ImportSheet(_)
        // Not a patron yet.
        | PatronCommand::SelfRegister(_)
        | PatronCommand::RegistrationRequest(_)
        | PatronCommand::RegistrationsTold { .. }
        // Settings of the institution, and what the server or the Koha switch does.
        | PatronCommand::ChangeCategory(_)
        | PatronCommand::ChangeField(_)
        | PatronCommand::ChangeTemplate(_)
        | PatronCommand::SetRelationships { .. }
        | PatronCommand::CountSignIn { .. }
        | PatronCommand::NoteActivity { .. }
        | PatronCommand::ApplyRetention { .. }
        | PatronCommand::MigrateKoha(_)
        | PatronCommand::MigrateKohaCirculation(_)
        | PatronCommand::MigrateKohaAccounts(_)
        | PatronCommand::MigrateKohaHistory(_)
        | PatronCommand::MigrateKohaRules(_)
        | PatronCommand::MigrateKohaCalendar(_)
        | PatronCommand::MigrateKohaAttributes(_)
        | PatronCommand::MigrateKohaStatuses(_)
        | PatronCommand::MigrateKohaGuarantors(_) => Named::default(),
    }
}

fn circulation(command: &CirculationCommand) -> Named<'_> {
    let one = |patron: PatronId| Named::patron(patron);
    match command {
        CirculationCommand::Checkout(request)
        | CirculationCommand::CheckoutAtTerminal(request) => one(request.patron),
        CirculationCommand::UndoCheckout(request) => one(request.patron),
        CirculationCommand::RehearseRenewals(asked) => one(asked.patron),
        CirculationCommand::Pay(payment) => one(payment.patron),
        CirculationCommand::VoidCredit(void) => one(void.patron),
        CirculationCommand::PostManual(entry) => one(entry.patron),
        CirculationCommand::ChargeRequest(charge) => one(charge.entry.patron),
        CirculationCommand::ReduceCharge(request) => one(request.patron),
        CirculationCommand::UseCredits(request) => one(request.patron),
        CirculationCommand::ReturnClaim(command) => one(command.about().0),
        CirculationCommand::Discharge(command) => one(command.patron()),
        CirculationCommand::PlaceHold(request)
        | CirculationCommand::PlaceHoldAtTerminal(request) => one(request.patron),
        CirculationCommand::HoldAnyEdition(asked) => one(asked.patron),
        CirculationCommand::TakeEditionOut(removal) => one(removal.patron),
        CirculationCommand::CancelHold(cancel) => one(cancel.patron),
        CirculationCommand::RequestHoldCancellation(request) => one(request.patron),
        CirculationCommand::SuspendHold(request) => one(request.patron),
        CirculationCommand::ChangeHoldPickup(change) => one(change.patron),
        CirculationCommand::Recall(command) => {
            command.by_patron().map_or_else(Named::default, one)
        }
        CirculationCommand::Booking(command) => {
            command.patron().map_or_else(Named::default, one)
        }
        CirculationCommand::LoanNote(command) => command
            .audited()
            .map_or_else(Named::default, |(patron, _)| one(patron)),
        CirculationCommand::LiftRestriction { patron, .. } => one(*patron),
        CirculationCommand::StaffRestriction(command) => match command {
            StaffRestrictionCommand::Place(asked) => one(asked.patron),
            StaffRestrictionCommand::Lift(lift) => one(lift.patron),
            StaffRestrictionCommand::ChangeType(_) => Named::default(),
        },
        CirculationCommand::DischargeClass(command) => match command {
            DischargeClassCommand::Open { .. } => Named::default(),
            DischargeClassCommand::Issue { patrons, .. } => Named::every(patrons),
            DischargeClassCommand::Reverse { class, .. } => Named::batch(*class),
        },
        CirculationCommand::MarkNotice { notice, .. }
        | CirculationCommand::ResendNotice { notice } => Named {
            notice: Some(*notice),
            ..Named::default()
        },
        // The work of a branch on the Items it has at hand, whoever they are for.
        CirculationCommand::Checkin(_)
        | CirculationCommand::Renew(_)
        | CirculationCommand::SetItemStatus(_)
        | CirculationCommand::CountPieces(_)
        | CirculationCommand::Kit(_)
        | CirculationCommand::NotOnShelf(_)
        | CirculationCommand::Transfer(_)
        | CirculationCommand::CancelTransfer(_)
        | CirculationCommand::Shipment(_)
        | CirculationCommand::SetHoldAside(_)
        | CirculationCommand::ActOnWaitingHolds(_)
        | CirculationCommand::CollectWaitingHold(_)
        | CirculationCommand::MoveHold(_)
        // Settings of the institution, and what the server or the Koha switch does.
        | CirculationCommand::SetRules(_)
        | CirculationCommand::SetStartingRules { .. }
        | CirculationCommand::ChangeCalendar(_)
        | CirculationCommand::PostponeDues(_)
        | CirculationCommand::GiveDueDate(_)
        | CirculationCommand::ChangePaymentMethod(_)
        | CirculationCommand::ChangeStatusName(_)
        | CirculationCommand::SetTransferLimits(_)
        | CirculationCommand::SetItemLimits(_)
        | CirculationCommand::SetPullOrder(_)
        | CirculationCommand::ChangeBranchGroup(_)
        | CirculationCommand::ChangeBranchDesk(_)
        | CirculationCommand::ItemFoundAgain(_)
        | CirculationCommand::ChangeShelfRule(_)
        | CirculationCommand::ChangeNoRenewal(_)
        | CirculationCommand::SetLossCharge(_)
        | CirculationCommand::ChangeDeskStatus(_)
        | CirculationCommand::ChangeCancellationReason(_)
        | CirculationCommand::DesignateHolds { .. }
        | CirculationCommand::ResumeSuspendedHolds { .. }
        | CirculationCommand::ChargeOverdues { .. }
        | CirculationCommand::MarkLongOverdue { .. }
        | CirculationCommand::ForgetReturnClaims { .. }
        | CirculationCommand::ExpireHolds { .. }
        | CirculationCommand::FollowRequests { .. }
        | CirculationCommand::SetOverdueNoticeRule(_)
        | CirculationCommand::SetNoticeText { .. }
        | CirculationCommand::SetShortNoticeText { .. }
        | CirculationCommand::MigrateKohaNoticeTexts(_)
        | CirculationCommand::SetDueNotices { .. }
        | CirculationCommand::ReadTelegram { .. }
        | CirculationCommand::QueueOverdueNotices { .. }
        | CirculationCommand::QueueDueNotices { .. }
        | CirculationCommand::QueueExpiryNotices { .. }
        | CirculationCommand::QueueHoldReminders { .. }
        | CirculationCommand::MarkOverdueReport { .. }
        | CirculationCommand::MarkPassedOnReport { .. }
        | CirculationCommand::QueueAccountMessage { .. }
        | CirculationCommand::AutoRenew { .. } => Named::default(),
    }
}
