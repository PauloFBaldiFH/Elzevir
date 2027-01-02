// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation desk port: a patron's loans and restrictions, and the circulation
//! commands (interface §18.3).

use std::collections::BTreeMap;

use elzevir_app::accounts::{AccountLine, AccountLineId, CreditReceipt};
use elzevir_app::bookings::BookingCommand;
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::hold_reasons::CancellationReason;
use elzevir_app::hold_requests::{AnyEditionOffer, AnyEditionRefusal};
use elzevir_app::holds::{HoldHistory, PatronHold, PickupChoices};
use elzevir_app::loans::{
    CheckoutRequest, DuePreview, LoanDesk, PatronLoan, RecentLoan, RenewRefusal, RenewRequest,
    Renewed, ScheduledRenewal,
};
use elzevir_app::restrictions::{HeldRestriction, RestrictionType};
use elzevir_app::staff::StaffId;
use elzevir_domain::auto_renewal::AutoRenewal;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money, PolicyId, WorkId};
use elzevir_domain::checkout::loan_rule;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::due_date::return_box_day;
use elzevir_domain::hold::HoldChoices;
use elzevir_domain::hold_fee::HoldFees;
use elzevir_domain::hold_volume::HoldVolume;
use elzevir_domain::loan_counts::{LoanCounts, count_loans};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::renewal::{renewable_from, renewals_allowed};
use elzevir_domain::situation::SituationLine;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::OptionalExtension;

use crate::calendar::read_calendar;
use crate::circulation_rules::read_rules;
use crate::loans::USE_DAYS_MODE;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError};

fn unavailable(error: &dyn std::fmt::Display) -> CirculationDeskError {
    CirculationDeskError::Unavailable(error.to_string())
}

/// The automatic renewal of a loan as the lists show it: only while the loan and its
/// patron have it on, with the result the last run stored.
fn scheduled(on: bool, stored: Option<String>) -> rusqlite::Result<Option<ScheduledRenewal>> {
    if !on {
        return Ok(None);
    }
    let last = stored
        .map(|code| {
            AutoRenewal::from_code(&code).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(
                    14,
                    rusqlite::types::Type::Text,
                    format!("no such renewal result: {code}").into(),
                )
            })
        })
        .transpose()?;
    Ok(Some(ScheduledRenewal { last }))
}

impl LoanDesk for ElzevirStore {
    fn loans_held_by_others(
        &self,
        patron: PatronId,
        now: &Zoned,
    ) -> Result<Vec<ItemId>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::renewals::held_by_others(c, &read_rules(c)?, patron, (now, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn renewal_fees(
        &self,
        patron: PatronId,
        desk: Option<BranchId>,
        now: &Zoned,
    ) -> Result<Vec<(ItemId, Money)>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::renewals::fees(c, &read_rules(c)?, (patron, desk), (now, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn lent_moments_ago(
        &self,
        patron: PatronId,
        barcode: &str,
        now: &Zoned,
    ) -> Result<Option<RecentLoan>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::loans::lent_moments_ago(c, (patron, barcode), now))
            .map_err(|error| unavailable(&error))
    }

    fn loans(
        &self,
        patron: PatronId,
        desk: Option<BranchId>,
        today: Date,
    ) -> Result<Vec<PatronLoan>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let rules = read_rules(c)?;
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                let precision = policy.renewal().precision;
                let mut statement = c.prepare_cached(
                    "SELECT coalesce(i.barcode, ''), n.title, l.due, l.renewals, l.on_site,
                            l.issued_at, l.renewed_at, p.category_id,
                            i.policy_id, i.id, i.call_number, b.name,
                            l.auto_renew = 1 AND p.auto_renew = 1, l.auto_renew_result,
                            i.home_branch, i.holding_branch, p.branch_id, l.branch_id,
                            i.instance_id, l.id
                     FROM loans l
                     JOIN items i ON i.id = l.item_id
                     JOIN branches b ON b.id = i.holding_branch
                     JOIN instances n ON n.id = i.instance_id
                     JOIN patrons p ON p.id = l.patron_id
                     WHERE l.patron_id = ?1",
                )?;
                let rows = statement.query_map([patron.0], |row| {
                    let moment = |index: usize, text: String| {
                        elzevir_domain::moment::stored(&text).map_err(|error| {
                            rusqlite::Error::FromSqlConversionFailure(
                                index,
                                rusqlite::types::Type::Text,
                                error.into(),
                            )
                        })
                    };
                    let renewals: u32 = row.get(3)?;
                    // The same rules as the renewal (Koha: `GetRenewCount`).
                    let places = crate::loan_branch::places(row, 14)?;
                    let there = places.at(Some(desk.unwrap_or(places.patron)));
                    let at = RuleScopeKey {
                        branch: Some(policy.loan_branches().now(&there)),
                        category: Some(PatronCategoryId(row.get(7)?)),
                        policy: Some(crate::course_rules::current_policy(
                            c,
                            ItemId(row.get(9)?),
                            PolicyId(row.get(8)?),
                            today,
                        )?),
                    };
                    let allowed = renewals_allowed(&rules, &at);
                    let due = moment(2, row.get(2)?)?;
                    Ok(PatronLoan {
                        item: ItemId(row.get(9)?),
                        instance: InstanceId(row.get(18)?),
                        barcode: row.get(0)?,
                        call_number: row.get(10)?,
                        branch_name: row.get(11)?,
                        title: row.get(1)?,
                        renewable_from: renewable_from(&rules, &at, &due, precision),
                        due,
                        issued: moment(5, row.get(5)?)?,
                        renewed: row
                            .get::<_, Option<String>>(6)?
                            .map(|text| moment(6, text))
                            .transpose()?,
                        renewals,
                        renewals_left: u32::try_from(allowed.saturating_sub(u64::from(renewals)))
                            .unwrap_or(u32::MAX),
                        renewal_fee: None,
                        on_site: row.get(4)?,
                        recalled_from: crate::recalls::due_before(c, row.get(19)?)?,
                        auto_renewal: scheduled(row.get(12)?, row.get(13)?)?,
                    })
                })?;
                let mut loans = rows.collect::<rusqlite::Result<Vec<_>>>()?;
                // The text sorts wrongly across time-zone offsets; the instants do not.
                loans.sort_by(|a, b| {
                    a.due
                        .timestamp()
                        .cmp(&b.due.timestamp())
                        .then_with(|| a.barcode.cmp(&b.barcode))
                });
                Ok::<_, rusqlite::Error>(loans)
            })
            .map_err(|error| unavailable(&error))
    }

    fn situation(
        &self,
        patron: PatronId,
        branch: BranchId,
        now: &Zoned,
    ) -> Result<Option<Vec<SituationLine>>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::situation::read(c, patron, branch, (now, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn due_preview(
        &self,
        patron: PatronId,
        branch: BranchId,
        barcode: Option<&str>,
        now: &Zoned,
    ) -> Result<Option<DuePreview>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::due_preview::read(c, (patron, branch), barcode, (now, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn restrictions(
        &self,
        patron: PatronId,
        today: Date,
    ) -> Result<Vec<HeldRestriction>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::restrictions::restrictions(c, patron, today))
            .map_err(|error| unavailable(&error))
    }

    fn restriction_types(&self) -> Result<Vec<RestrictionType>, CirculationDeskError> {
        self.readers()
            .read(crate::manual_restrictions::types)
            .map_err(|error| unavailable(&error))
    }

    fn payment_methods(
        &self,
    ) -> Result<Vec<elzevir_app::patron_payment_methods::PaymentMethod>, CirculationDeskError> {
        self.readers()
            .read(crate::patron_payment_methods::methods)
            .map_err(|error| unavailable(&error))
    }

    fn owed(&self, patron: PatronId) -> Result<Money, CirculationDeskError> {
        self.readers()
            .read(|c| crate::accounts::owed(c, patron))
            .map_err(|error| unavailable(&error))
    }

    fn owed_for_loans(&self, patron: PatronId) -> Result<Money, CirculationDeskError> {
        self.readers()
            .read(|c| -> rusqlite::Result<Money> {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::accounts::owed_for_loans(c, patron, policy.debts_not_counted().value)
            })
            .map_err(|error| unavailable(&error))
    }

    fn family_debt(
        &self,
        patron: PatronId,
    ) -> Result<elzevir_domain::checkout::FamilyDebt, CirculationDeskError> {
        self.readers()
            .read(|c| -> rusqlite::Result<_> {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::guarantors::family_debt(c, patron, policy.debts_not_counted().value)
            })
            .map_err(|error| unavailable(&error))
    }

    fn return_box(
        &self,
        branch: BranchId,
        now: &Zoned,
    ) -> Result<Option<Zoned>, CirculationDeskError> {
        let at = RuleScopeKey {
            branch: Some(branch),
            category: None,
            policy: None,
        };
        let (mode, calendar) = self
            .readers()
            .read(|c| -> rusqlite::Result<_> {
                let mode = loan_rule(&read_rules(c)?, &at, USE_DAYS_MODE).days_mode;
                Ok((mode, read_calendar(c, branch.0)?))
            })
            .map_err(|error| unavailable(&error))?;
        // A calendar without an open day behind it is said as such, not as a failure.
        let Ok(day) = return_box_day(now.date(), mode, &calendar) else {
            return Ok(None);
        };
        day.at(now.hour(), now.minute(), now.second(), 0)
            .to_zoned(now.time_zone().clone())
            .map(Some)
            .map_err(|error| unavailable(&error))
    }

    fn account(&self, patron: PatronId) -> Result<Vec<AccountLine>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::accounts::lines(c, patron))
            .map_err(|error| unavailable(&error))
    }

    fn cancellation_reasons(&self) -> Result<Vec<CancellationReason>, CirculationDeskError> {
        self.readers()
            .read(crate::hold_reasons::reasons)
            .map_err(|error| unavailable(&error))
    }

    fn receipt(
        &self,
        patron: PatronId,
        line: AccountLineId,
    ) -> Result<Option<CreditReceipt>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::receipts::receipt(c, patron, line))
            .map_err(|error| unavailable(&error))
    }

    fn holds(
        &self,
        patron: PatronId,
        today: Date,
    ) -> Result<Vec<PatronHold>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::holds::patron_holds(c, patron, (today, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn pickup_choices(
        &self,
        patron: PatronId,
        hold: elzevir_app::holds::HoldId,
        today: Date,
    ) -> Result<
        Option<Result<PickupChoices, elzevir_app::holds::PickupChangeRefusal>>,
        CirculationDeskError,
    > {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::hold_pickup::choices(c, (patron, hold), today, &policy)
            })
            .map_err(|error| unavailable(&error))
    }

    fn hold_fees(
        &self,
        patron: PatronId,
        instance: InstanceId,
        today: Date,
    ) -> Result<Option<HoldFees>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::hold_fees::preview(c, patron, instance, (today, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn hold_volumes(
        &self,
        instance: InstanceId,
        patron: Option<(PatronId, Date)>,
    ) -> Result<Vec<HoldVolume>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::hold_volumes::offered(c, instance, patron, &policy)
            })
            .map_err(|error| unavailable(&error))
    }

    fn hold_choices(
        &self,
        patron: PatronId,
        instance: InstanceId,
        today: Date,
    ) -> Result<Option<HoldChoices>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::holds::hold_choices(c, patron, instance, (today, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn work_of(&self, barcode: &str) -> Result<Option<WorkId>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(
                    "SELECT n.work_id FROM items i JOIN instances n ON n.id = i.instance_id
                     WHERE i.barcode = ?1",
                )?
                .query_row([crate::policy::scanned_barcode(c, barcode)?], |row| {
                    row.get(0).map(WorkId)
                })
                .optional()
            })
            .map_err(|error| unavailable(&error))
    }

    fn any_edition_offer(
        &self,
        patron: PatronId,
        instance: InstanceId,
        at: &Zoned,
    ) -> Result<Result<AnyEditionOffer, AnyEditionRefusal>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                Ok(crate::hold_requests::offer(
                    c,
                    (patron, instance),
                    at,
                    &policy,
                ))
            })
            .map_err(|error: StoreError| unavailable(&error))?
            .map_err(|error| unavailable(&error))
    }

    fn hold_history(&self, patron: PatronId) -> Result<HoldHistory, CirculationDeskError> {
        self.readers()
            .read(|c| crate::hold_history::hold_history(c, patron))
            .map_err(|error| unavailable(&error))
    }

    fn loan_counts(
        &self,
        patron: PatronId,
        today: Date,
    ) -> Result<LoanCounts, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let fields = crate::policy::circulation_policy(c, &self.circulation)?
                    .loan_count_fields()
                    .value;
                let loans = crate::loan_counts::counted_loans(c, patron, today)?;
                Ok::<_, rusqlite::Error>(count_loans(&loans, fields, today))
            })
            .map_err(|error| unavailable(&error))
    }

    fn pull_opens_since(&self) -> Result<Option<Date>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::holds_to_pull::opens_since(c, &policy)
            })
            .map_err(|error| unavailable(&error))
    }

    fn holds_to_pull(
        &self,
        filter: elzevir_app::holds_to_pull::PullFilter,
        today: Date,
        order: elzevir_app::holds_to_pull::PullOrder,
        part: elzevir_app::holds_to_pull::PullPart,
    ) -> Result<elzevir_app::holds_to_pull::PullPage, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::holds_to_pull::pull_list(c, filter, (today, &policy), order, part)
            })
            .map_err(|error| unavailable(&error))
    }

    fn pull_loss(&self) -> Result<elzevir_app::holds_to_pull::PullLoss, CirculationDeskError> {
        self.readers()
            .read(|c| crate::policy::circulation_policy(c, &self.circulation))
            .map(|policy| policy.can_mark_holds_to_pull_as_lost().value)
            .map_err(|error| unavailable(&error))
    }

    fn waiting_holds(
        &self,
        branch: Option<BranchId>,
    ) -> Result<Vec<elzevir_app::waiting_holds::WaitingHold>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::waiting_holds::waiting_holds(c, branch))
            .map_err(|error| unavailable(&error))
    }

    fn passed_on_holds(
        &self,
        branch: Option<BranchId>,
    ) -> Result<Vec<elzevir_app::waiting_holds::PassedOnHold>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::waiting_holds::passed_on_holds(c, branch))
            .map_err(|error| unavailable(&error))
    }

    fn left_on_hold_shelf(
        &self,
        branch: Option<BranchId>,
    ) -> Result<Vec<elzevir_app::waiting_holds::LeftOnShelf>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::waiting_holds::left_on_shelf(c, branch))
            .map_err(|error| unavailable(&error))
    }

    fn queued_requests(
        &self,
        branch: Option<BranchId>,
    ) -> Result<Vec<elzevir_app::waiting_holds::QueuedRequest>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::waiting_holds::queued_requests(c, branch))
            .map_err(|error| unavailable(&error))
    }

    fn queued_titles(&self) -> Result<elzevir_app::hold_queue::QueuedTitles, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::hold_queue::queued_titles(c, policy.long_queue())
            })
            .map_err(|error| unavailable(&error))
    }

    fn title_queue(
        &self,
        instance: InstanceId,
    ) -> Result<Option<elzevir_app::hold_queue::TitleQueue>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::hold_queue::title_queue(c, instance, &policy)
            })
            .map_err(|error| unavailable(&error))
    }

    fn queue_recalls(
        &self,
        instance: InstanceId,
        today: Date,
    ) -> Result<
        BTreeMap<elzevir_domain::hold::HoldId, elzevir_app::recalls::RowRecall>,
        CirculationDeskError,
    > {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::recalls::of_queue(c, instance, (today, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn recall_of(
        &self,
        hold: elzevir_domain::hold::HoldId,
        now: &Zoned,
    ) -> Result<Option<elzevir_app::recalls::RecallOfHold>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::recalls::of_hold(c, hold, (now, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn patron_recalls(
        &self,
        patron: PatronId,
        now: &Zoned,
    ) -> Result<
        BTreeMap<elzevir_domain::hold::HoldId, elzevir_app::recalls::RowRecall>,
        CirculationDeskError,
    > {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::recalls::of_patron(c, patron, (now, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn patron_recall(
        &self,
        patron: PatronId,
        hold: elzevir_domain::hold::HoldId,
        now: &Zoned,
    ) -> Result<Option<elzevir_app::recalls::RecallOfHold>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                if !crate::recalls::is_of(c, hold, patron)? {
                    return Ok(None);
                }
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::recalls::of_hold(c, hold, (now, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn open_recalls(&self) -> Result<Vec<elzevir_app::recalls::OpenRecall>, CirculationDeskError> {
        self.readers()
            .read(crate::recalls::open)
            .map_err(|error| unavailable(&error))
    }

    fn bookings(
        &self,
        filter: &elzevir_app::bookings::BookingFilter,
    ) -> Result<Vec<elzevir_app::bookings::BookingLine>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::bookings::lists::open(c, filter))
            .map_err(|error| unavailable(&error))
    }

    fn title_bookings(
        &self,
        instance: InstanceId,
        now: &Zoned,
    ) -> Result<Option<elzevir_app::bookings::TitleBookings>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::bookings::lists::of_title(c, instance, (now, &policy))
            })
            .map_err(|error| unavailable(&error))
    }

    fn bookable(&self) -> Result<elzevir_app::bookings::Bookable, CirculationDeskError> {
        self.readers()
            .read(crate::bookings::lists::bookable)
            .map_err(|error| unavailable(&error))
    }

    fn hold_slip(
        &self,
        hold: elzevir_app::holds::HoldId,
    ) -> Result<Option<elzevir_app::holds::HoldSlip>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::hold_slip::hold_slip(c, hold))
            .map_err(|error| unavailable(&error))
    }

    fn transfers_to_receive(
        &self,
        branch: BranchId,
    ) -> Result<Vec<elzevir_app::transfers::IncomingTransfer>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::transfers::to_receive(c, branch))
            .map_err(|error| unavailable(&error))
    }

    fn network_work(
        &self,
    ) -> Result<Vec<elzevir_app::transfers::BranchWork>, CirculationDeskError> {
        self.readers()
            .read(crate::transfers::network_work)
            .map_err(|error| unavailable(&error))
    }

    fn shipments(
        &self,
        branch: BranchId,
    ) -> Result<elzevir_app::shipments::Shipments, CirculationDeskError> {
        self.readers()
            .read(|c| crate::shipments::of_branch(c, branch))
            .map_err(|error| unavailable(&error))
    }

    fn shipment(
        &self,
        shipment: elzevir_app::shipments::ShipmentId,
    ) -> Result<Option<elzevir_app::shipments::Shipment>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::shipments::one(c, shipment))
            .map_err(|error| unavailable(&error))
    }

    fn items_not_found(
        &self,
        branch: Option<BranchId>,
    ) -> Result<elzevir_app::holds_to_pull::NotFoundList, CirculationDeskError> {
        self.readers()
            .read(|c| crate::items_not_found::list(c, branch))
            .map_err(|error| unavailable(&error))
    }

    fn branch_groups(
        &self,
    ) -> Result<Vec<elzevir_app::branch_groups::StoredGroup>, CirculationDeskError> {
        self.readers()
            .read(crate::branch_groups::stored)
            .map_err(|error| unavailable(&error))
    }

    fn branch_desks(
        &self,
    ) -> Result<Vec<elzevir_app::branch_desks::BranchDesk>, CirculationDeskError> {
        self.readers()
            .read(crate::branch_desks::all)
            .map_err(|error| unavailable(&error))
    }

    fn pull_order(&self) -> Result<Vec<BranchId>, CirculationDeskError> {
        self.readers()
            .read(crate::hold_designations::order)
            .map_err(|error| unavailable(&error))
    }

    fn transfer_limits(
        &self,
        policy: PolicyId,
    ) -> Result<Vec<(BranchId, BranchId)>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::transfers::limits(c, policy))
            .map_err(|error| unavailable(&error))
    }

    fn item_limits(&self, policy: PolicyId) -> Result<Vec<(BranchId, u32)>, CirculationDeskError> {
        self.readers()
            .read(|c| crate::rotations::limits::of_policy(c, policy))
            .map_err(|error| unavailable(&error))
    }

    fn holding_branch(&self, item: ItemId) -> Result<Option<BranchId>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT holding_branch FROM items WHERE id = ?1",
                    [item.0],
                    |row| row.get(0).map(BranchId),
                )
                .optional()
            })
            .map_err(|error| unavailable(&error))
    }

    fn borrower(&self, item: ItemId) -> Result<Option<PatronId>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT patron_id FROM loans WHERE item_id = ?1",
                    [item.0],
                    |row| row.get(0).map(PatronId),
                )
                .optional()
            })
            .map_err(|error| unavailable(&error))
    }

    fn circulate(
        &self,
        actor: StaffId,
        command: CirculationCommand,
    ) -> Result<CirculationOutput, CirculationDeskError> {
        wait(self.submit_as(actor.0, WriteCommand::Circulation(command)))
    }

    fn would_lend(
        &self,
        actor: StaffId,
        request: &CheckoutRequest,
    ) -> Result<(), CirculationDeskError> {
        self.checkout_at_terminal(request, Some(actor))
    }

    fn would_renew(
        &self,
        item: ItemId,
        desk: BranchId,
        now: &Zoned,
    ) -> Result<(), CirculationDeskError> {
        let checked = self
            .readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::renewals::desk_renewal(
                    c,
                    &read_rules(c)?,
                    (item.0, Some(desk)),
                    (now, &policy),
                )
            })
            .map_err(|error| unavailable(&error))?;
        let refusal = match checked {
            Some(Ok(())) => return Ok(()),
            Some(Err(refusal)) => refusal,
            None => RenewRefusal::NotOnLoan,
        };
        Err(CirculationDeskError::Refused(CirculationRefusal::Renew(
            refusal,
        )))
    }

    fn renew_own(
        &self,
        patron: PatronId,
        request: RenewRequest,
    ) -> Result<Renewed, CirculationDeskError> {
        let request = RenewRequest {
            by_patron: Some(patron),
            ..request
        };
        // No staff member acts: the audit log keeps the patron inside the command.
        match self.patron_command(CirculationCommand::Renew(request))? {
            CirculationOutput::Renewed(renewed) => Ok(renewed),
            _ => Err(unavailable(&"the writer answered with another result")),
        }
    }

    fn patron_hold(
        &self,
        command: CirculationCommand,
    ) -> Result<CirculationOutput, CirculationDeskError> {
        // Only what a patron may ask for passes without a staff member behind it.
        match command {
            CirculationCommand::PlaceHold(_)
            | CirculationCommand::HoldAnyEdition(_)
            | CirculationCommand::TakeEditionOut(_)
            | CirculationCommand::CancelHold(_)
            | CirculationCommand::RequestHoldCancellation(_)
            | CirculationCommand::SuspendHold(_)
            | CirculationCommand::ChangeHoldPickup(_)
            | CirculationCommand::Booking(BookingCommand::OwnCancel {
                patron: Some(_), ..
            }) => self.patron_command(command),
            CirculationCommand::Recall(ref recall) if recall.by_patron().is_some() => {
                self.patron_command(command)
            }
            _ => Err(unavailable(&"not a hold command")),
        }
    }
}

impl ElzevirStore {
    /// Whether the checkout would happen at a self-check terminal, or at a station with no
    /// staff account.
    pub(crate) fn checkout_at_terminal(
        &self,
        request: &CheckoutRequest,
        actor: Option<StaffId>,
    ) -> Result<(), CirculationDeskError> {
        let checked = self
            .readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                Ok::<_, rusqlite::Error>(crate::loans::would_lend(
                    c,
                    (request, actor.map(|actor| actor.0)),
                    &policy.at_terminal(),
                ))
            })
            .map_err(|error| unavailable(&error))?;
        checked.map_err(failed)
    }

    pub(crate) fn patron_command(
        &self,
        command: CirculationCommand,
    ) -> Result<CirculationOutput, CirculationDeskError> {
        wait(self.submit(WriteCommand::Circulation(command)))
    }
}

pub(crate) fn wait(
    pending: Result<crate::Pending<crate::ElzevirHandler>, SubmitError>,
) -> Result<CirculationOutput, CirculationDeskError> {
    let pending = pending.map_err(|error| match error {
        SubmitError::Busy => CirculationDeskError::Busy,
        SubmitError::Closed => unavailable(&error),
    })?;
    match pending.wait() {
        Ok(WriteOutput::Circulation(output)) => Ok(output),
        Ok(_) => Err(unavailable(&"the writer answered with another result")),
        Err(failure) => Err(failed(failure)),
    }
}

/// The refusal of a command of the desk, or why storage failed.
fn failed(failure: CommandFailed<WriteRefusal>) -> CirculationDeskError {
    match failure {
        CommandFailed::Rejected(WriteRefusal::Circulation(refusal)) => {
            CirculationDeskError::Refused(refusal)
        }
        failure => unavailable(&failure),
    }
}
