// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.set_rules` and the rule book (docs/specs/circulation/rules.md).

use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal, NoticeChange,
    NoticeRules, RuleBook, RuleChange, RuleKind, checked_rules,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loan_simulator::{NothingToSimulate, Simulated, SimulatedLoan};
use elzevir_app::loans::{CheckoutRequest, RenewRequest};
use elzevir_app::loss_charges::{LossCharge, LossChargeChange};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::policy::HoldPlacer;
use rusqlite::{Connection, params};

use crate::cash::lines::demand;
use crate::catalog::exists;
use crate::hold_cancellation_requests::request as ask_to_cancel;
use crate::hold_pickup::change as move_pickup;
use crate::hold_requests::{hold_any_edition, take_edition_out};
use crate::hold_requests_follow::follow as follow_requests;
use crate::hold_suspension::{resume_suspended_holds, suspend_hold};
use crate::item_status::set_status;
use crate::manual_restrictions::apply as restrict;
use crate::notices::migrate_koha_texts;
use crate::overdue_fines::charge_overdues;
use crate::patron_payment_methods::change as change_method;
use crate::renewal_rehearsal::rehearse;
use crate::undo_checkout::undo;
use crate::{
    CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx, account_messages,
    account_reductions, accounts, due_notices, hold_reasons, holds, item_status, loan_notes, loans,
    notice_center, notices, renewals, return_claims, returns, starting_rules, transfers,
    waiting_holds,
};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

const fn refused(refusal: CirculationRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(refusal))
}

/// Lifts the restriction of `kind`, refused when the patron has none.
fn lift_restriction(
    connection: &Connection,
    patron: elzevir_domain::patron::PatronId,
    kind: elzevir_domain::suspension::RestrictionKind,
) -> Applied {
    if crate::restrictions::lift(connection, patron, kind).map_err(StoreError::from)? {
        Ok(WriteOutput::Circulation(
            CirculationOutput::RestrictionLifted,
        ))
    } else {
        Err(refused(CirculationRefusal::NoRestriction))
    }
}

/// Saves the rules the staff sent, refusing the hidden kinds.
///
/// Only the command refuses them: the Koha migration calls `set_rules` directly and keeps
/// their values (docs/specs/circulation/rules.md, item 19).
fn set_rules_by_staff(connection: &Connection, change: &RuleChange) -> Applied {
    elzevir_app::circulation_rules::refuse_hidden(change).map_err(refused)?;
    write_rules(
        connection,
        &change.scope,
        checked_rules(change).map_err(refused)?,
    )
}

/// Applies one circulation command inside the writer's transaction, and sees to the bookings of
/// the Item it lent, took back or changed (docs/specs/circulation/bookings.md, item 9).
pub(crate) fn apply(tx: &WriteTx<'_>, command: &CirculationCommand) -> Applied {
    let done = decide(tx, command)?;
    crate::bookings::after(tx.connection(), command, &tx.circulation_policy()?)
        .map_err(StoreError::from)?;
    Ok(done)
}

/// Lends as [`apply`] does, on the patron's own device
/// (docs/specs/circulation/self-service.md, items 18 to 20).
pub(crate) fn lend_on_own_device(
    tx: &WriteTx<'_>,
    command: &CirculationCommand,
    request: &CheckoutRequest,
) -> Applied {
    let (connection, policy) = (tx.connection(), tx.circulation_policy()?);
    let done = loans::checkout_on_own_device(connection, (request, tx.actor()), &policy)?;
    crate::bookings::after(connection, command, &policy).map_err(StoreError::from)?;
    Ok(done)
}

/// Renews as [`apply`] does, without looking at what the patron owes: at a self-service station
/// that renews for who owes (docs/specs/circulation/self-service.md, item 11).
///
/// Koha: `opac/sco/sco-main.pl` with `FineNoRenewalsBlockSelfCheckRenew` off.
pub(crate) fn renew_whatever_is_owed(tx: &WriteTx<'_>, request: &RenewRequest) -> Applied {
    let (connection, policy) = (tx.connection(), tx.circulation_policy()?);
    let mut settings = policy.renewal();
    settings.fine_limit.value = None;
    renewals::renew(connection, (request, tx.actor()), (&policy, &settings))
}

/// Applies the command itself.
#[expect(clippy::too_many_lines, reason = "one arm for each command")]
fn decide(tx: &WriteTx<'_>, command: &CirculationCommand) -> Applied {
    let (connection, policy) = (tx.connection(), tx.circulation_policy()?);
    match command {
        CirculationCommand::SetRules(change) => set_rules_by_staff(connection, change),
        CirculationCommand::SetStartingRules { values } => starting_rules::set(connection, values),
        CirculationCommand::ChangeCalendar(change) => crate::calendar::change(connection, change),
        CirculationCommand::PostponeDues(asked) => {
            crate::postponed_dues::apply(connection, asked, &policy)
        }
        CirculationCommand::GiveDueDate(asked) => crate::unread_loans::apply(connection, asked),
        CirculationCommand::Checkout(request) => {
            loans::checkout(connection, (request, tx.actor()), &policy)
        }
        CirculationCommand::CheckoutAtTerminal(request) => {
            loans::checkout_at_terminal(connection, (request, tx.actor()), &policy)
        }
        CirculationCommand::UndoCheckout(request) => undo(connection, (request, tx.actor())),
        CirculationCommand::Checkin(request) => returns::checkin(connection, request, &policy),
        CirculationCommand::Renew(request) => renewals::renew(
            connection,
            (request, tx.actor()),
            (&policy, &policy.renewal()),
        ),
        CirculationCommand::RehearseRenewals(asked) => rehearse(connection, asked, &policy),
        CirculationCommand::Pay(request) => {
            accounts::pay(connection, request, &policy, demand(tx.modules(), &policy))
        }
        CirculationCommand::VoidCredit(request) => {
            accounts::void(connection, request, demand(tx.modules(), &policy))
        }
        CirculationCommand::PostManual(entry) => accounts::post_manual(connection, entry, &policy),
        CirculationCommand::ChargeRequest(charge) => {
            accounts::charge_request(connection, charge, &policy)
        }
        CirculationCommand::ReduceCharge(change) => {
            account_reductions::reduce(connection, change, &policy, demand(tx.modules(), &policy))
        }
        CirculationCommand::UseCredits(request) => {
            accounts::use_credits(connection, request, &policy)
        }
        CirculationCommand::ChangePaymentMethod(change) => change_method(connection, change),
        CirculationCommand::SetItemStatus(change) => set_status(connection, change, &policy),
        CirculationCommand::CountPieces(asked) => crate::kit_pieces::count(connection, asked),
        CirculationCommand::Kit(command) => crate::kit_pieces::change(connection, command),
        CirculationCommand::NotOnShelf(asked) => {
            crate::holds_to_pull::not_on_shelf(connection, (asked, tx.actor()), &policy)
        }
        CirculationCommand::ReturnClaim(command) => return_claims::apply(tx, command),
        CirculationCommand::Discharge(command) => crate::discharges::apply(tx, command),
        CirculationCommand::DischargeClass(command) => crate::discharges::class::apply(tx, command),
        CirculationCommand::ChangeStatusName(name) => item_status::change_name(connection, name),
        CirculationCommand::Transfer(request) => transfers::transfer(connection, request, &policy),
        CirculationCommand::CancelTransfer(transfer) => {
            transfers::cancel(connection, *transfer, &policy)
        }
        CirculationCommand::SetTransferLimits(change) => transfers::set_limits(connection, change),
        CirculationCommand::SetItemLimits(change) => {
            crate::rotations::limits::set(connection, change)
        }
        CirculationCommand::SetLossCharge(change) => crate::loss_charges::set(connection, change),
        CirculationCommand::ChangeDeskStatus(change) => {
            crate::desk_statuses::change(connection, change)
        }
        CirculationCommand::ChangeNoRenewal(change) => {
            crate::no_renewal::change(connection, change)
        }
        CirculationCommand::ChangeShelfRule(change) => {
            crate::shelf_rules::change(connection, change)
        }
        CirculationCommand::PlaceHold(request) => {
            holds::sent_before(tx, command, (request.patron, request.send.as_ref()))?;
            let placer = if request.by_patron {
                HoldPlacer::Patron
            } else {
                HoldPlacer::Staff
            };
            holds::place_hold(connection, (request, tx.actor(), placer), &policy)
        }
        CirculationCommand::PlaceHoldAtTerminal(request) => {
            let asked = (request, tx.actor(), HoldPlacer::Terminal);
            holds::place_hold(connection, asked, &policy)
        }
        CirculationCommand::HoldAnyEdition(asked) => {
            holds::sent_before(tx, command, (asked.patron, asked.send.as_ref()))?;
            hold_any_edition(connection, asked, &policy)
        }
        CirculationCommand::TakeEditionOut(removal) => take_edition_out(connection, removal),
        CirculationCommand::FollowRequests { at } => follow_requests(connection, at, &policy),
        CirculationCommand::CancelHold(request) => holds::cancel_hold(connection, request),
        CirculationCommand::RequestHoldCancellation(asked) => {
            ask_to_cancel(connection, asked, &policy)
        }
        CirculationCommand::ChangeCancellationReason(change) => {
            hold_reasons::change(connection, change)
        }
        CirculationCommand::SetHoldAside(request) => {
            holds::set_hold_aside(connection, request, &policy)
        }
        CirculationCommand::ActOnWaitingHolds(change) => {
            waiting_holds::act(connection, change, &policy)
        }
        CirculationCommand::MoveHold(change) => crate::hold_queue::move_hold(connection, change),
        CirculationCommand::Recall(command) => crate::recalls::apply(connection, command, &policy),
        CirculationCommand::Booking(command) => {
            crate::bookings::apply(connection, command, &policy)
        }
        CirculationCommand::CollectWaitingHold(read) => {
            waiting_holds::collect(connection, read, &policy)
        }
        CirculationCommand::ChargeOverdues { at } => charge_overdues(connection, at, &policy),
        CirculationCommand::ExpireHolds { at } => holds::expire_holds(connection, at, &policy),
        CirculationCommand::ForgetReturnClaims { at } => return_claims::forget(tx, at),
        CirculationCommand::SuspendHold(request) => suspend_hold(connection, request),
        CirculationCommand::ChangeHoldPickup(change) => move_pickup(connection, change, &policy),
        CirculationCommand::LoanNote(note) => loan_notes::apply(connection, note, &policy),
        CirculationCommand::Shipment(command) => {
            crate::shipments::apply(connection, command, tx.actor())
        }
        CirculationCommand::ItemFoundAgain(item) => {
            crate::items_not_found::found_again(connection, *item)
        }
        CirculationCommand::ChangeBranchGroup(change) => {
            crate::branch_groups::apply(connection, change)
        }
        CirculationCommand::ChangeBranchDesk(change) => {
            crate::branch_desks::apply(connection, change)
        }
        CirculationCommand::SetPullOrder(change) => {
            crate::hold_designations::set_order(connection, change)
        }
        CirculationCommand::DesignateHolds { instances, at } => {
            crate::hold_designations::apply(connection, instances, at, &policy)
                .map_err(CommandFailed::from)
        }
        CirculationCommand::ResumeSuspendedHolds { at } => resume_suspended_holds(connection, at),
        CirculationCommand::MarkLongOverdue { at, settings } => {
            crate::long_overdue::mark_long_overdue(connection, at, settings, &policy)
        }
        CirculationCommand::SetOverdueNoticeRule(rule) => {
            notices_unchanged(connection, rule.read.as_ref(), |stored| {
                ReadMark::of(&stored.levels_at(rule.branch, rule.category))
            })?;
            notices::set_rule(connection, rule)
        }
        CirculationCommand::SetNoticeText {
            kind,
            branch,
            language,
            text,
            read,
        } => {
            notices_unchanged(connection, read.as_ref(), |stored| {
                ReadMark::of(&stored.text_at(*branch, *language, *kind))
            })?;
            let scope = (*kind, *branch, *language);
            crate::branch_notice_texts::set_text(connection, scope, text.as_ref())
        }
        CirculationCommand::MigrateKohaNoticeTexts(texts) => migrate_koha_texts(connection, texts),
        CirculationCommand::ReadTelegram {
            changes,
            next_update,
            at,
        } => crate::telegram::read_telegram(connection, changes, *next_update, at),
        CirculationCommand::SetShortNoticeText {
            kind,
            branch,
            language,
            text,
            read,
        } => {
            notices_unchanged(connection, read.as_ref(), |stored| {
                ReadMark::of(&stored.short_text_at(*branch, *language, *kind))
            })?;
            let scope = (*kind, *branch, *language);
            crate::branch_notice_texts::set_short_text(connection, scope, text.as_deref())
        }
        CirculationCommand::MarkNotice {
            notice,
            outcome,
            at,
        } => notices::mark(connection, *notice, *outcome, at),
        CirculationCommand::ResendNotice { notice } => notice_center::resend(connection, *notice),
        CirculationCommand::LiftRestriction { patron, kind } => {
            lift_restriction(connection, *patron, *kind)
        }
        CirculationCommand::StaffRestriction(command) => restrict(tx, command),
        CirculationCommand::QueueOverdueNotices { at } => {
            notices::queue_overdue_notices(connection, at, &policy)
        }
        CirculationCommand::SetDueNotices {
            category,
            notices,
            read,
        } => due_notices::set_category(connection, *category, *notices, read.as_ref()),
        CirculationCommand::QueueDueNotices { at } => due_notices::queue(connection, at),
        CirculationCommand::QueueExpiryNotices { at, phone } => {
            crate::expiry_notices::queue_expiry_notices(connection, at, (&policy, *phone))
        }
        CirculationCommand::QueueAccountMessage {
            patron,
            message,
            at,
        } => account_messages::queue_message(connection, (*patron, *message), at, &policy),
        CirculationCommand::QueueHoldReminders { at } => {
            crate::hold_reminders::queue_hold_reminders(connection, at, &policy)
        }
        CirculationCommand::MarkOverdueReport { branch, day } => {
            crate::overdue_reports::mark(connection, *branch, *day)
        }
        CirculationCommand::MarkPassedOnReport { branch, day } => {
            waiting_holds::mark_told(connection, *branch, *day)
        }
        CirculationCommand::AutoRenew { at } => renewals::auto_renew(connection, at, &policy),
    }
}

/// Refuses a change of the notices when what its form had `read`, by its `mark`, is another
/// now.
fn notices_unchanged(
    connection: &Connection,
    read: Option<&ReadMark>,
    mark: impl FnOnce(&NoticeRules) -> ReadMark,
) -> Result<(), CommandFailed<WriteRefusal>> {
    crate::read_marks::unchanged(
        read,
        || notices::notice_rules(connection).map(|stored| Some(mark(&stored))),
        CirculationRefusal::Stale,
    )
}

/// Confirms that every id of the scope exists.
pub(crate) fn scope_exists(
    connection: &Connection,
    scope: &RuleScopeKey,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let checks = [
        (
            scope.branch.map(|id| id.0),
            "SELECT 1 FROM branches WHERE id = ?1",
            CirculationRefusal::UnknownBranch,
        ),
        (
            scope.category.map(|id| id.0),
            "SELECT 1 FROM patron_categories WHERE id = ?1",
            CirculationRefusal::UnknownCategory,
        ),
        (
            scope.policy.map(|id| id.0),
            "SELECT 1 FROM circulation_policies WHERE id = ?1",
            CirculationRefusal::UnknownPolicy,
        ),
    ];
    for (id, sql, refusal) in checks {
        if let Some(id) = id
            && !exists(connection, sql, id)?
        {
            return Err(refused(refusal));
        }
    }
    Ok(())
}

pub(crate) fn set_rules(connection: &Connection, change: &RuleChange) -> Applied {
    let rules = elzevir_app::circulation_rules::checked_imported_rules(change).map_err(refused)?;
    write_rules(connection, &change.scope, rules)
}

fn write_rules(
    connection: &Connection,
    scope: &RuleScopeKey,
    rules: Vec<(RuleKind, Option<String>)>,
) -> Applied {
    scope_exists(connection, scope)?;
    let (branch, category, policy) = (
        scope.branch.map(|id| id.0),
        scope.category.map(|id| id.0),
        scope.policy.map(|id| id.0),
    );
    let (mut stored, mut removed) = (0, 0);
    for (kind, value) in rules {
        // `IS` matches "any" (NULL) as well as an id.
        let deleted = connection
            .execute(
                "DELETE FROM circulation_rules
                 WHERE kind = ?1 AND branch_id IS ?2 AND category_id IS ?3 AND policy_id IS ?4",
                params![kind.koha_name(), branch, category, policy],
            )
            .map_err(StoreError::from)?;
        match value {
            Some(value) => {
                connection
                    .execute(
                        "INSERT INTO circulation_rules (kind, branch_id, category_id, policy_id, value)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![kind.koha_name(), branch, category, policy, value],
                    )
                    .map_err(StoreError::from)?;
                stored += 1;
            }
            None => removed += deleted,
        }
    }
    Ok(WriteOutput::Circulation(CirculationOutput::RulesSet {
        stored,
        removed,
    }))
}

/// Every stored rule, for the rule book and for the writer's own decisions.
pub(crate) fn read_rules(connection: &Connection) -> rusqlite::Result<Vec<CirculationRule>> {
    let mut statement = connection.prepare_cached(
        "SELECT kind, branch_id, category_id, policy_id, value FROM circulation_rules
         ORDER BY kind, branch_id, category_id, policy_id",
    )?;
    let rows = statement.query_map([], |row| {
        let name: String = row.get(0)?;
        let kind = RuleKind::from_koha_name(&name).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                format!("unknown stored rule `{name}`").into(),
            )
        })?;
        Ok(CirculationRule {
            kind,
            scope: RuleScopeKey {
                branch: row.get::<_, Option<i64>>(1)?.map(BranchId),
                category: row.get::<_, Option<i64>>(2)?.map(PatronCategoryId),
                policy: row.get::<_, Option<i64>>(3)?.map(PolicyId),
            },
            value: row.get(4)?,
        })
    })?;
    rows.collect()
}

impl RuleBook for ElzevirStore {
    fn rules(&self) -> Result<Vec<CirculationRule>, CirculationDeskError> {
        self.readers()
            .read(read_rules)
            .map_err(|error| CirculationDeskError::Unavailable(error.to_string()))
    }

    fn simulate(
        &self,
        loan: &SimulatedLoan,
    ) -> Result<Result<Simulated, NothingToSimulate>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::loan_simulator::read(c, loan, &policy)
            })
            .map_err(|error| CirculationDeskError::Unavailable(error.to_string()))
    }

    fn set_rules(
        &self,
        actor: StaffId,
        change: RuleChange,
    ) -> Result<CirculationOutput, CirculationDeskError> {
        self.run_circulation(actor, CirculationCommand::SetRules(change))
    }

    fn loss_charge(&self, policy: PolicyId) -> Result<LossCharge, CirculationDeskError> {
        self.readers()
            .read(|c| crate::loss_charges::read(c, policy))
            .map_err(|error| CirculationDeskError::Unavailable(error.to_string()))
    }

    fn set_loss_charge(
        &self,
        actor: StaffId,
        change: LossChargeChange,
    ) -> Result<CirculationOutput, CirculationDeskError> {
        self.run_circulation(actor, CirculationCommand::SetLossCharge(change))
    }

    fn notice_rules(&self) -> Result<NoticeRules, CirculationDeskError> {
        self.readers()
            .read(notices::notice_rules)
            .map_err(|error| CirculationDeskError::Unavailable(error.to_string()))
    }

    fn set_notice_rule(
        &self,
        actor: StaffId,
        change: NoticeChange,
    ) -> Result<CirculationOutput, CirculationDeskError> {
        self.run_circulation(actor, change.command())
    }
}

impl ElzevirStore {
    /// Runs one circulation command as `actor` and waits for its answer.
    fn run_circulation(
        &self,
        actor: StaffId,
        command: CirculationCommand,
    ) -> Result<CirculationOutput, CirculationDeskError> {
        let unavailable =
            |error: &dyn std::fmt::Display| CirculationDeskError::Unavailable(error.to_string());
        let pending = self
            .submit_as(actor.0, WriteCommand::Circulation(command))
            .map_err(|error| match error {
                SubmitError::Busy => CirculationDeskError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Circulation(output)) => Ok(output),
            Ok(_) => Err(unavailable(&"the writer answered with another result")),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => {
                Err(CirculationDeskError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
