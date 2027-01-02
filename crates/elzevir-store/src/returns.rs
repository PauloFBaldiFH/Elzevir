// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.checkin`: taking an Item back (docs/specs/circulation/check-in.md).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal, RuleKind};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::courses::CourseReturn;
use elzevir_app::desk_statuses::{DeskMoment, StatusMove};
use elzevir_app::holds::{CheckinHold, HoldAside, SetAside};
use elzevir_app::item_status::LostFound;
use elzevir_app::loans::{
    CheckedIn, CheckinRefusal, CheckinRequest, NoSuspensionDay, PatronHas, ReturnDate,
    checked_barcode,
};
use elzevir_app::shelf_rules::ShelfMove;
use elzevir_app::temporary_places::PlaceReturn;
use elzevir_app::transfers::TransferWhy;
use elzevir_domain::account::OverdueStatus;
use elzevir_domain::branch_group::{BranchGroup, share_returns};
use elzevir_domain::catalog::{BranchId, ItemId, Money, PolicyId};
use elzevir_domain::checkin::{
    Checkin, CheckinFacts, CheckinRefusal as DomainRefusal, CheckinSettings, Destination,
    LoanOutcome, LostOutcome, OpenTransfer, ReturnPolicy, TransferReason, checkin as decide,
    return_branch,
};
use elzevir_domain::circulation_rules::CirculationRule;
use elzevir_domain::circulation_rules::{RuleScopeKey, effective_rule};
use elzevir_domain::hold::{HoldItem, HoldMatch};
use elzevir_domain::patron::PatronId;
use elzevir_domain::patron_activity::Activity;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::repeated_reading::repeats;
use elzevir_domain::rule_branch::{ItemPlaces, LoanPlaces, ReturnRules};
use elzevir_domain::suspension::{LateReturn, late_suspension};
use jiff::Zoned;
use jiff::civil::{Date, DateTime};
use rusqlite::{Connection, OptionalExtension, params};

use crate::accounts::{FineNow, LoanOfFine, close_overdue};
use crate::calendar::read_calendar;
use crate::circulation_rules::read_rules;
use crate::course_rules::current_policy;
use crate::desk_notices::{DeskItem, DeskNotice, queue_desk_notice};
use crate::holds::{CheckinItem, hold_at_checkin, revert_waiting};
use crate::loans::find_patron;
use crate::lost_found::FoundAt;
use crate::notices::end_overdue_restriction;
use crate::overdue_fines::{FineMoment, LateLoan, update_overdue_fine};
use crate::restrictions::{suspend, suspension};
use crate::rotations::{AtDesk, Planned};
use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: CheckinRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Checkin(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

pub(crate) struct Item {
    pub(crate) id: i64,
    pub(crate) home: BranchId,
    pub(crate) holding: BranchId,
    pub(crate) policy: PolicyId,
    withdrawn: i64,
    pub(crate) lost: i64,
    replacement_price: Option<i64>,
    pub(crate) instance: i64,
}

struct Loan {
    id: i64,
    patron: PatronId,
    due: Zoned,
    issued: Zoned,
    places: LoanPlaces,
}

/// The Item with `barcode`, with the policy it is lent by on `today`.
pub(crate) fn find_item(
    connection: &Connection,
    barcode: &str,
    today: Date,
) -> rusqlite::Result<Option<Item>> {
    let found = connection
        .query_row(
            "SELECT id, home_branch, holding_branch, policy_id, withdrawn, lost,
                    replacement_price_cents, instance_id
             FROM items WHERE barcode = ?1",
            [crate::policy::scanned_barcode(connection, barcode)?],
            read_item,
        )
        .optional()?;
    found
        .map(|item| lent_today(connection, item, today))
        .transpose()
}

/// The Item `id`, with the policy it is lent by on `today`.
pub(crate) fn item_with_id(
    connection: &Connection,
    id: i64,
    today: Date,
) -> rusqlite::Result<Item> {
    let found = connection.query_row(
        "SELECT id, home_branch, holding_branch, policy_id, withdrawn, lost,
                replacement_price_cents, instance_id
         FROM items WHERE id = ?1",
        [id],
        read_item,
    )?;
    lent_today(connection, found, today)
}

/// `item`, read with its own policy, with the one of `today`.
fn lent_today(connection: &Connection, mut item: Item, today: Date) -> rusqlite::Result<Item> {
    item.policy = current_policy(connection, ItemId(item.id), item.policy, today)?;
    Ok(item)
}

fn read_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    Ok(Item {
        id: row.get(0)?,
        home: BranchId(row.get(1)?),
        holding: BranchId(row.get(2)?),
        policy: PolicyId(row.get(3)?),
        withdrawn: row.get(4)?,
        lost: row.get(5)?,
        replacement_price: row.get(6)?,
        instance: row.get(7)?,
    })
}

fn find_loan(connection: &Connection, item: i64) -> rusqlite::Result<Option<Loan>> {
    connection
        .query_row(
            "SELECT l.id, l.patron_id, l.due, l.issued_at,
                    i.home_branch, i.holding_branch, p.branch_id, l.branch_id
             FROM loans l JOIN items i ON i.id = l.item_id JOIN patrons p ON p.id = l.patron_id
             WHERE l.item_id = ?1",
            [item],
            |row| {
                Ok(Loan {
                    id: row.get(0)?,
                    patron: PatronId(row.get(1)?),
                    due: moment(row, 2)?,
                    issued: moment(row, 3)?,
                    places: crate::loan_branch::places(row, 4)?,
                })
            },
        )
        .optional()
}

pub(crate) fn moment(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Zoned> {
    crate::renewals::zoned(&row.get::<_, String>(column)?, column)
}

/// When the Item had come back to `request`'s desk, when this reading of an Item not on
/// loan only repeats that check-in (docs/specs/catalog/barcode-scan.md, item 30).
/// `returned` is the moment this reading gives, so one from the return box repeats the
/// one before it.
fn repeated(
    connection: &Connection,
    item: i64,
    (returned, request): (&Zoned, &CheckinRequest),
) -> rusqlite::Result<Option<Zoned>> {
    if !request.at_desk {
        return Ok(None);
    }
    let last = connection
        .query_row(
            "SELECT returned_at, return_branch_id FROM returned_loans
             WHERE item_id = ?1 ORDER BY id DESC LIMIT 1",
            [item],
            |row| Ok((moment(row, 0)?, BranchId(row.get(1)?))),
        )
        .optional()?;
    let from_partner = crate::interlibrary::last_back(connection, ItemId(item))?;
    Ok([last, from_partner]
        .into_iter()
        .flatten()
        .find(|(done, desk)| *desk == request.desk && repeats(done, returned))
        .map(|(done, _)| done))
}

/// When the loan ends: the return date given with the check-in, or the time of the
/// check-in.
///
/// # Errors
///
/// [`CheckinRefusal::ReturnedInFuture`] for a return date after the check-in, and
/// [`CheckinRefusal::ReturnedBeforeCheckout`] for one before the loan began; Koha takes
/// both (DEV-0009).
fn returned_at<'a>(
    request: &'a CheckinRequest,
    loan: Option<&Loan>,
) -> Result<&'a Zoned, CheckinRefusal> {
    let Some(given) = &request.returned else {
        return Ok(&request.at);
    };
    let returned = given.moment();
    let before_checkout = loan.filter(|loan| returned < loan.issued);
    match (given, before_checkout) {
        // A terminal's clock can be ahead, and nobody is there to answer a refusal.
        (ReturnDate::Terminal(_), _) if returned > request.at => Ok(&request.at),
        _ if returned > request.at => Err(CheckinRefusal::ReturnedInFuture(returned.datetime())),
        // The Item was lent after the box's day, so the box cannot have had it since then.
        (ReturnDate::ReturnBox(_) | ReturnDate::Terminal(_), Some(_)) => Ok(&request.at),
        (ReturnDate::Given(_), Some(loan)) => {
            Err(CheckinRefusal::ReturnedBeforeCheckout(loan.issued.date()))
        }
        (_, None) => Ok(returned),
    }
}

/// When the loan ended and whether the desk gave that moment, and the library's policy.
type Late<'a> = (&'a Zoned, &'a CheckinRequest, &'a CirculationPolicy);

pub(crate) fn open_transfer(
    connection: &Connection,
    item: i64,
) -> rusqlite::Result<Option<(i64, OpenTransfer)>> {
    connection
        .query_row(
            "SELECT id, from_branch, to_branch, reason = 'Reserve' FROM transfers
             WHERE item_id = ?1 AND arrived_at IS NULL",
            [item],
            |row| {
                Ok((
                    row.get(0)?,
                    OpenTransfer {
                        from: BranchId(row.get(1)?),
                        to: BranchId(row.get(2)?),
                        for_hold: row.get(3)?,
                    },
                ))
            },
        )
        .optional()
}

/// The hold the Item answers once it is at `at`: `days` are today and the last first day of the
/// holds that count. None when it is withdrawn.
pub(crate) fn hold_answered(
    connection: &Connection,
    rules: &[CirculationRule],
    item: &Item,
    (at, days, policy): (BranchId, (Date, Date), &CirculationPolicy),
) -> rusqlite::Result<Option<CheckinHold>> {
    // The book of a partner goes back to it, whoever waits (interlibrary-loan.md, item 38).
    if item.withdrawn != 0 || crate::interlibrary::lent(connection, ItemId(item.id))?.is_some() {
        return Ok(None);
    }
    let there = CheckinItem {
        item: HoldItem {
            id: ItemId(item.id),
            home: item.home,
            holding: at,
            policy: item.policy,
        },
        instance: item.instance,
    };
    hold_at_checkin(connection, rules, &there, (days, policy))
}

/// The hold an Item nobody read answers at the branch where it is; none when it is lent, lost
/// or withdrawn.
pub(crate) fn hold_answered_unread(
    connection: &Connection,
    rules: &[CirculationRule],
    item: ItemId,
    there: (BranchId, (Date, Date), &CirculationPolicy),
) -> rusqlite::Result<Option<CheckinHold>> {
    let item = connection
        .query_row(
            "SELECT id, home_branch, holding_branch, policy_id, withdrawn, lost,
                    replacement_price_cents, instance_id
             FROM items
             WHERE id = ?1 AND lost = 0
               AND NOT EXISTS (SELECT 1 FROM items_out WHERE item_id = items.id)",
            [item.0],
            read_item,
        )
        .optional()?;
    match item {
        Some(item) => {
            let item = lent_today(connection, item, there.1.0)?;
            hold_answered(connection, rules, &item, there)
        }
        None => Ok(None),
    }
}

/// The `returnbranch` rule for the Item's policy at the branch the network chose, for a
/// return at `desk`.
///
/// Koha: `Koha::CirculationRules::get_return_branch_policy`.
fn return_policy(
    (rules, rules_of, groups): (&[CirculationRule], ReturnRules, &[BranchGroup]),
    item: &Item,
    desk: BranchId,
) -> (ReturnPolicy, bool) {
    let places = ItemPlaces {
        home: item.home,
        holding: item.holding,
    };
    let at = RuleScopeKey {
        branch: Some(rules_of.branch(places, Some(desk))),
        category: None,
        policy: Some(item.policy),
    };
    let rule = effective_rule(rules, RuleKind::Returnbranch, &at);
    let value = rule.map(|rule| rule.value.as_str());
    (
        ReturnPolicy::from_rule(value, share_returns(groups, item.home, desk)),
        value == Some("returnbylibrarygroup"),
    )
}

/// Where the Item returned at the desk goes: where its rotation says, else where the return rule
/// does, and from there to the emptiest branch when the library limits the Items of each
/// (docs/specs/circulation/rotation.md, items 12 and 21).
///
/// Koha: `C4::Circulation::AddReturn` (`UseLibraryFloatLimits`)
fn goes_by(
    connection: &Connection,
    (rules, circulation): (&[CirculationRule], &CirculationPolicy),
    item: &Item,
    request: &CheckinRequest,
) -> rusqlite::Result<(ReturnPolicy, Option<Planned>)> {
    let desk = request.desk;
    let may_go =
        |to| crate::transfers::blocked(connection, item.policy, desk, to).map(|blocked| !blocked);
    // One that was withdrawn stands on no shelf, and its plan waits.
    if item.withdrawn == 0
        && let Some((policy, planned)) =
            crate::rotations::at_desk(connection, &at_desk(item, request), may_go)?
    {
        return Ok((policy, Some(planned)));
    }
    let rules_of = circulation.return_rules_of().value;
    let groups = crate::branch_groups::groups(connection)?;
    let (policy, in_group) = return_policy((rules, rules_of, &groups), item, desk);
    let stays = return_branch(policy, desk, item.home, item.holding) == desk;
    if !stays || !circulation.item_limits().value {
        return Ok((policy, None));
    }
    let emptiest =
        crate::rotations::limits::elsewhere(connection, (item.id, item.policy), desk, |to| {
            Ok(may_go(to)? && (!in_group || share_returns(&groups, to, desk)))
        })?;
    Ok((emptiest.map_or(policy, ReturnPolicy::Emptiest), None))
}

/// The Item at the desk, as its plan needs it.
fn at_desk(item: &Item, request: &CheckinRequest) -> AtDesk {
    AtDesk {
        item: item.id,
        home: item.home,
        desk: request.desk,
        today: request.at.date(),
    }
}

/// What the plan of the Item did becomes what is stored. A hold and a journey to another branch
/// make it wait, and so does a lost Item that stays lost.
fn follow_plan(
    connection: &Connection,
    planned: Option<&Planned>,
    (item, request): (&Item, &CheckinRequest),
    (done, held): (&Checkin, bool),
) -> rusqlite::Result<()> {
    let Some(planned) = planned else {
        return Ok(());
    };
    let elsewhere = matches!(done.destination, Destination::WrongBranch { .. });
    if elsewhere || done.lost == LostOutcome::StaysLost || held && !planned.arrives() {
        return Ok(());
    }
    let left = matches!(done.destination, Destination::Sent { .. });
    crate::rotations::follow(connection, &at_desk(item, request), planned, left)
}

/// Suspends the patron of a late return, and returns when their suspension ends.
///
/// The control branch is the desk's: the Item is already there when Koha suspends. The days
/// after a claim that the Item was already returned do not count (DEV-0025). A date in doubt
/// suspends nobody (docs/specs/operations/clock.md, item 5).
///
/// Koha: `C4::Circulation::_debar_user_on_return`.
fn suspend_late(
    connection: &Connection,
    rules: &[CirculationRule],
    item: &Item,
    loan: &Loan,
    (returned, request, policy): Late<'_>,
) -> rusqlite::Result<Result<Option<Date>, NoSuspensionDay>> {
    if crate::clock_hold::is_held(connection)? {
        return Ok(Ok(None));
    }
    let Some((category, _)) = find_patron(connection, loan.patron)? else {
        return Ok(Ok(None));
    };
    // The Item is at the desk by now, so "where it is" is the desk's branch.
    let mut places = loan.places.at(Some(request.desk));
    places.item.holding = request.desk;
    let branch = policy.loan_branches().now(&places);
    let calendar = read_calendar(connection, branch.0)?;
    // Koha asks whether the patron is suspended today, whatever the return date.
    let today = request.at.date();
    let current = suspension(connection, loan.patron)?
        .filter(|current| current.holds_on(today))
        .and_then(|current| current.expires);
    let claimed =
        crate::return_claims::claim_of_loan(connection, elzevir_app::loans::LoanId(loan.id))?;
    let late = LateReturn {
        rules,
        at: RuleScopeKey {
            branch: Some(branch),
            category: Some(category),
            policy: Some(item.policy),
        },
        due: &loan.due,
        returned,
        late_until: claimed
            .as_ref()
            .filter(|made| *made < returned)
            .unwrap_or(returned),
        calendar: &calendar,
        suspended_until: current,
    };
    let policy = crate::policy_exceptions::at(connection, policy, Some(branch), Some(category))?;
    Ok(match late_suspension(&late, &policy.suspension()) {
        Ok(Some(made)) => Ok(Some(suspend(connection, loan.patron, made, &request.at)?)),
        Ok(None) => Ok(None),
        Err(why) => Err(NoSuspensionDay {
            branch,
            from: why.from,
        }),
    })
}

/// Charges the fine of a late return and stops it growing, and returns the fine. A lost
/// Item is not fined. A fine the daily run had grown is brought to the fine on the return
/// date, down to nothing when it is worth nothing, and what was paid over it goes back to
/// the patron.
///
/// Koha: `C4::Circulation::_CalculateAndUpdateFine`, `C4::Circulation::_FixOverduesOnReturn`.
fn fine_late(
    connection: &Connection,
    rules: &[CirculationRule],
    item: &Item,
    loan: &Loan,
    (returned, request, policy): Late<'_>,
) -> rusqlite::Result<Option<FineNow>> {
    let mut fine = None;
    if policy.fine().on_return && item.lost == 0 {
        let late = LateLoan {
            loan: loan.id,
            patron: loan.patron,
            item: item.id,
            branch: policy.loan_branches().of_loan(&loan.places),
            policy: item.policy,
            replacement_price: item.replacement_price,
            due: loan.due.clone(),
        };
        let of = (FineMoment::Return, policy);
        fine = update_overdue_fine(connection, rules, &late, returned, of)?;
    }
    close_overdue(
        connection,
        LoanOfFine {
            loan: loan.id,
            patron: loan.patron,
            item: item.id,
        },
        OverdueStatus::Returned,
        &request.at.to_string(),
    )?;
    Ok(fine)
}

/// Moves the loan to the returned loans, without its patron unless the patron keeps a
/// reading history, and queues the check-in notice from the desk's branch.
///
/// Koha: `C4::Circulation::MarkIssueReturned` (`privacy` 2 anonymizes at once) and
/// `SendCirculationAlert`.
fn end_loan(
    connection: &Connection,
    loan: &Loan,
    item: i64,
    (returned, request, policy): (&Zoned, &CheckinRequest, &CirculationPolicy),
) -> rusqlite::Result<()> {
    let end = LoanEnd {
        returned,
        now: &request.at,
        branch: request.desk,
        policy,
    };
    close_loan(connection, loan.id, &end)?;
    let active = (loan.patron, Activity::CheckIn, request.at.date());
    crate::patron_activity::note(connection, policy, active)?;
    let returned = DeskItem { item, due: None };
    queue_desk_notice(
        connection,
        DeskNotice::Checkin,
        loan.patron,
        request.desk,
        &returned,
        &request.at,
    )
    .map(drop)
}

/// How a loan ends.
pub(crate) struct LoanEnd<'a> {
    /// When the Item came back, which a return box or the desk may date back.
    pub returned: &'a Zoned,
    /// The moment of the operation, which the patron's other loans are compared with.
    pub now: &'a Zoned,
    /// Where it came back.
    pub branch: BranchId,
    /// The choices in force.
    pub policy: &'a CirculationPolicy,
}

/// Moves a loan to the returned loans, without its patron unless the patron keeps a reading
/// history, and ends the restriction an overdue notice made when the library's choice says
/// so.
///
/// Koha: `C4::Circulation::MarkIssueReturned` (`privacy` 2 anonymizes at once).
pub(crate) fn close_loan(
    connection: &Connection,
    loan: i64,
    end: &LoanEnd<'_>,
) -> rusqlite::Result<()> {
    let (ended, item): ((i64, i64), i64) = connection.query_row(
        "SELECT l.patron_id, p.category_id, l.item_id
         FROM loans l JOIN patrons p ON p.id = l.patron_id WHERE l.id = ?1",
        [loan],
        |row| Ok(((row.get(0)?, row.get(1)?), row.get(2)?)),
    )?;
    connection.execute(
        "INSERT INTO returned_loans (item_id, patron_id, branch_id, issued_at, due, on_site,
                                     returned_at, return_branch_id, renewals, category_id,
                                     loan_id, renewed_at)
         SELECT l.item_id,
                CASE WHEN p.reading_history = 1 THEN l.patron_id END,
                l.branch_id, l.issued_at, l.due, l.on_site, ?2, ?3, l.renewals, p.category_id,
                l.id, l.renewed_at
         FROM loans l JOIN patrons p ON p.id = l.patron_id
         WHERE l.id = ?1",
        params![loan, end.returned.to_string(), end.branch.0],
    )?;
    crate::last_borrowers::note(connection, (item, ended.0), end.returned, end.policy)?;
    crate::loan_notes::close(connection, loan)?;
    connection.execute("DELETE FROM loans WHERE id = ?1", [loan])?;
    end_overdue_restriction(connection, ended, end.now, end.policy)
}

fn reason_name(reason: TransferReason) -> &'static str {
    match reason {
        TransferReason::ReturnToHome => "ReturnToHome",
        TransferReason::ReturnToHolding => "ReturnToHolding",
        TransferReason::Rotation(why) => crate::rotations::reason(why),
        TransferReason::ItemLimit => TransferWhy::ItemLimit.stored(),
    }
}

fn domain_refused(refusal: DomainRefusal) -> CommandFailed<WriteRefusal> {
    refused(match refusal {
        DomainRefusal::Withdrawn => CheckinRefusal::Withdrawn,
        DomainRefusal::ReturnElsewhere { return_to } => CheckinRefusal::ReturnElsewhere(return_to),
        DomainRefusal::TransferLimit { return_to } => CheckinRefusal::TransferLimit(return_to),
    })
}

/// The Item is at the desk's branch and, when it was lost, `found` there, with what finding
/// it does to the account.
fn received(
    connection: &Connection,
    rules: &[CirculationRule],
    (item, found): (i64, bool),
    request: &CheckinRequest,
    circulation: &CirculationPolicy,
) -> rusqlite::Result<LostFound> {
    let lost_on = crate::lost_found::lost_on(connection, item, &request.at)?;
    connection.execute(
        "UPDATE items SET holding_branch = ?2, lost = CASE WHEN ?3 THEN 0 ELSE lost END,
                          lost_on = CASE WHEN ?3 THEN NULL ELSE lost_on END,
                          row_version = row_version + 1
         WHERE id = ?1",
        params![item, request.desk.0, found],
    )?;
    if !found {
        return Ok(LostFound::default());
    }
    let place = FoundAt {
        desk: Some(request.desk),
        checkin: true,
        lost_on,
    };
    crate::lost_found::found(connection, rules, item, place, (&request.at, circulation))
}

/// Applies `circ.checkin` inside the writer's transaction.
///
/// Koha: `C4::Circulation::AddReturn`.
pub(crate) fn checkin(
    connection: &Connection,
    request: &CheckinRequest,
    circulation: &CirculationPolicy,
) -> Applied {
    checkin_with(connection, request, (circulation, circulation.checkin()))
}

/// [`checkin`] with the desk's `settings`, for a return another operation makes.
pub(crate) fn checkin_with(
    connection: &Connection,
    request: &CheckinRequest,
    (circulation, settings): (&CirculationPolicy, CheckinSettings),
) -> Applied {
    let barcode =
        checked_barcode(&request.barcode).ok_or_else(|| refused(CheckinRefusal::UnknownBarcode))?;
    let item = find_item(connection, barcode, request.at.date())
        .map_err(storage)?
        .ok_or_else(|| refused(CheckinRefusal::UnknownBarcode))?;
    let parts = parts_seen(connection, ItemId(item.id), request, circulation)?;
    let loan = find_loan(connection, item.id).map_err(storage)?;
    let returned = returned_at(request, loan.as_ref()).map_err(refused)?;
    let transfer = open_transfer(connection, item.id).map_err(storage)?;
    let rules = read_rules(connection).map_err(storage)?;
    let cancelled_on_request =
        crate::hold_cancellation_requests::cancel_at_checkin(connection, item.id, &request.at)
            .map_err(storage)?;
    let (place, status) = pass_the_desk(connection, item.id, request.at.date()).map_err(storage)?;
    let hold = hold_here(connection, &rules, &item, (request, circulation)).map_err(storage)?;
    let (policy, planned) =
        goes_by(connection, (&rules, circulation), &item, request).map_err(storage)?;
    let to = return_branch(policy, request.desk, item.home, item.holding);
    let return_blocked =
        crate::transfers::blocked(connection, item.policy, request.desk, to).map_err(storage)?;
    let facts = CheckinFacts {
        desk: request.desk,
        home: item.home,
        holding: item.holding,
        withdrawn: item.withdrawn,
        lost: item.lost,
        due: loan.as_ref().map(|loan| loan.due.clone()),
        transfer: transfer.map(|(_, transfer)| transfer),
        policy,
        held: hold.is_some(),
        return_blocked,
        at: returned.clone(),
    };
    let done = decide(&facts, &settings).map_err(domain_refused)?;
    let (mut patron, mut suspended_until) = (None, Ok(None));
    let (mut fine, mut note) = (None, None);
    let late = (returned, request, circulation);
    if let (LoanOutcome::Ended { overdue }, Some(loan)) = (done.loan, &loan) {
        note = crate::loan_notes::of_loan(connection, loan.id).map_err(storage)?;
        end_loan(connection, loan, item.id, late).map_err(storage)?;
        patron = Some(loan.patron);
        fine = fine_late(connection, &rules, &item, loan, late).map_err(storage)?;
        if overdue {
            suspended_until =
                suspend_late(connection, &rules, &item, loan, late).map_err(storage)?;
        }
    }
    let found = done.lost == LostOutcome::Found;
    let lost_found =
        received(connection, &rules, (item.id, found), request, circulation).map_err(storage)?;
    record_transfer(connection, done.destination, transfer, item.id, request).map_err(storage)?;
    let went = (&done, hold.is_some());
    follow_plan(connection, planned.as_ref(), (&item, request), went).map_err(storage)?;
    let from_partner = back_from_partner(connection, item.id, late).map_err(storage)?;
    let in_house = done.loan == LoanOutcome::NotOnLoan && from_partner.is_none();
    let (repeats, local_use) =
        not_on_loan(connection, (item.id, in_house), late).map_err(storage)?;
    let hold = hold
        .map(|found| revert_waiting(connection, found, request.desk, item.instance, circulation))
        .transpose()
        .map_err(storage)?;
    let patron_has = told_of(connection, patron, request, circulation).map_err(storage)?;
    let set_aside = fill_hold(connection, hold.as_ref(), request, circulation)?;
    let (course, taken, partner_book, booked, in_kit) =
        wanted_elsewhere(connection, item.id, request).map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(
        CheckedIn {
            patron,
            loan: done.loan,
            returned: Some(returned)
                .filter(|returned| patron.is_some() && **returned != request.at)
                .map(Zoned::datetime),
            lost: done.lost,
            found: lost_found,
            destination: done.destination,
            suspension: suspended_until.transpose().map(Box::new),
            fine: fine.map(|fine| fine.amount).filter(|fine| fine.0 > 0),
            fine_owed: fine.map_or(Money(0), |fine| fine.owed),
            overpaid: fine.and_then(|fine| fine.overpaid),
            hold,
            set_aside,
            withdrawn: item.withdrawn != 0,
            cancelled_on_request: cancelled_on_request.map(Box::new),
            local_use,
            note: note.map(Box::new),
            repeats: repeats.map(|done| done.datetime()),
            status,
            place,
            course: course.map(Box::new),
            taken: taken.map(Box::new),
            partner_book: partner_book.map(Box::new),
            from_partner: from_partner.map(Box::new),
            patron_has,
            parts: parts.map(Box::new),
            in_kit: in_kit.map(Box::new),
            booked,
        },
    )))
}

/// The hold the Item answers. Koha looks for it once the Item is at the desk's branch.
fn hold_here(
    connection: &Connection,
    rules: &[CirculationRule],
    item: &Item,
    (request, circulation): (&CheckinRequest, &CirculationPolicy),
) -> rusqlite::Result<Option<CheckinHold>> {
    let today = request.at.date();
    let days = (today, circulation.holds_counted_until(today));
    hold_answered(connection, rules, item, (request.desk, days, circulation))
}

/// The loan of a partner's book that ends with this check-in.
fn back_from_partner(
    connection: &Connection,
    item: i64,
    (returned, request, _): (&Zoned, &CheckinRequest, &CirculationPolicy),
) -> rusqlite::Result<Option<elzevir_app::interlibrary::requests::CameBack>> {
    crate::interlibrary::came_back(connection, ItemId(item), (request.desk, returned))
}

/// Where else the Item is wanted: the reading list of a course, the partner it came from, the
/// booking to set it aside for, and the kit it is in.
fn wanted_elsewhere(
    connection: &Connection,
    item: i64,
    request: &CheckinRequest,
) -> rusqlite::Result<WantedElsewhere> {
    let (course, taken) = places_told(connection, item, request)?;
    Ok((
        course,
        taken,
        crate::interlibrary::at_the_desk(connection, ItemId(item))?,
        crate::bookings::set_aside_for(connection, ItemId(item), &request.at)?,
        crate::kit_pieces::seen(connection, ItemId(item))?,
    ))
}

/// What [`wanted_elsewhere`] answers.
type WantedElsewhere = (
    Option<CourseReturn>,
    Option<PlaceReturn>,
    Option<elzevir_app::interlibrary::requests::PartnerBook>,
    Option<(DateTime, BranchId)>,
    Option<elzevir_app::kit_pieces::InKit>,
);

/// The parts of `item`, once the desk has looked at them where the library asks for it.
///
/// Koha: `circ/returns.pl` (`CircConfirmItemParts`).
fn parts_seen(
    connection: &Connection,
    item: ItemId,
    request: &CheckinRequest,
    circulation: &CirculationPolicy,
) -> Result<Option<elzevir_domain::pieces::PartsTold>, CommandFailed<WriteRefusal>> {
    let parts = crate::kit_pieces::desk_parts(connection, item)?;
    match &parts {
        Some(told) if circulation.confirm_parts().value && !request.parts_checked => {
            Err(refused(CheckinRefusal::PartsToCheck(told.parts.clone())))
        }
        _ => Ok(parts),
    }
}

/// What the library wants the desk told of `patron`, who had the Item: the holds that wait for
/// them at this branch, and what they owe. A terminal has nobody to tell.
///
/// Koha: `circ/returns.pl` (`WaitingNotifyAtCheckin`, `FineNotifyAtCheckin`).
fn told_of(
    connection: &Connection,
    patron: Option<PatronId>,
    request: &CheckinRequest,
    circulation: &CirculationPolicy,
) -> rusqlite::Result<PatronHas> {
    let mut has = PatronHas::default();
    let Some(patron) = patron.filter(|_| request.at_desk) else {
        return Ok(has);
    };
    if circulation.tell_waiting_holds_at_checkin().value {
        has.waiting = connection.query_row(
            "SELECT count(*) FROM holds
              WHERE patron_id = ?1 AND found = 'W' AND pickup_id = ?2",
            [patron.0, request.desk.0],
            |row| row.get(0),
        )?;
    }
    if circulation.tell_debt_at_checkin().value {
        // An unused credit leaves nothing to tell.
        has.owes = Money(crate::renewals::balance(connection, patron)?.0.max(0));
    }
    Ok(has)
}

/// The return this reading repeats, or whether it counts as a use inside the library; neither
/// unless the Item was `in_house`, with no loan nor partner to come back from.
fn not_on_loan(
    connection: &Connection,
    (item, in_house): (i64, bool),
    (returned, request, circulation): (&Zoned, &CheckinRequest, &CirculationPolicy),
) -> rusqlite::Result<(Option<Zoned>, bool)> {
    if !in_house {
        return Ok((None, false));
    }
    let repeats = repeated(connection, item, (returned, request))?;
    let local_use = repeats.is_none() && circulation.record_local_use().value;
    if local_use {
        note_local_use(connection, item, request)?;
    }
    Ok((repeats, local_use))
}

/// Where a course or a temporary place says the Item goes, told to the staff only: a terminal
/// has nobody to shelve it, and then the Item goes on in the list of those to put back. While
/// the staff have it somewhere, only that is said: it comes before the course
/// (docs/specs/catalog/temporary-places.md, item 3).
fn places_told(
    connection: &Connection,
    item: i64,
    request: &CheckinRequest,
) -> rusqlite::Result<(Option<CourseReturn>, Option<PlaceReturn>)> {
    if !request.at_desk {
        return Ok((None, None));
    }
    let (item, today) = (ItemId(item), request.at.date());
    let course = crate::courses::end::at_return(connection, item, today)?;
    let taken = crate::temporary_places::at_return(connection, item, today)?;
    let away = taken.as_ref().is_some_and(|taken| !taken.went_back);
    Ok((course.filter(|_| !away), taken))
}

/// The staff read the Item, so the hold it passed to by itself leaves the list of those to see
/// to (docs/specs/circulation/holds.md, item 18b).
fn seen_since_passed_on(connection: &Connection, item: i64) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE holds SET passed_on = NULL WHERE item_id = ?1 AND passed_on IS NOT NULL",
        [item],
    )?;
    Ok(())
}

/// The Item was seen, so nobody looks for it any more, and the location and the status the
/// rules of the desk give it. Koha changes the status
/// before it looks for the hold, which the Item may now fill.
fn pass_the_desk(
    connection: &Connection,
    item: i64,
    today: Date,
) -> rusqlite::Result<(Option<ShelfMove>, Option<StatusMove>)> {
    seen_since_passed_on(connection, item)?;
    crate::items_not_found::read_again(connection, item)?;
    let place = crate::shelf_rules::pass(connection, DeskMoment::CheckIn, item)?;
    let status = crate::desk_statuses::pass(connection, DeskMoment::CheckIn, (item, today))?;
    Ok((place, status))
}

/// Sets the Item aside for the hold it answers, when the desk asks and the library chose so;
/// a hold already waiting here needs nothing more.
///
/// Koha: `circ/returns.pl`, `HoldsAutoFill`.
fn fill_hold(
    connection: &Connection,
    hold: Option<&CheckinHold>,
    request: &CheckinRequest,
    circulation: &CirculationPolicy,
) -> Result<Option<SetAside>, CommandFailed<WriteRefusal>> {
    let asked = request.fill_hold && circulation.fill_holds_at_checkin().value;
    // A hold that waited here is now at the desk that read its Item (branch-desks.md, item 9).
    if let Some(HoldMatch::Waiting(waits)) = hold.map(|hold| hold.found)
        && request.fill_hold
        && request.branch_desk.is_some()
    {
        crate::branch_desks::wait_at(connection, waits, request.branch_desk, request.desk)
            .map_err(StoreError::from)?;
    }
    hold.filter(|hold| asked && !matches!(hold.found, HoldMatch::Waiting(_)))
        .map(|hold| {
            let aside = HoldAside {
                hold: hold.found.hold(),
                barcode: request.barcode.clone(),
                desk: request.desk,
                branch_desk: request.branch_desk,
                at: request.at.clone(),
            };
            crate::holds::set_aside(connection, &aside, circulation)
        })
        .transpose()
}

/// Counts a use in the library, of an Item read at the desk without a loan.
fn note_local_use(
    connection: &Connection,
    item: i64,
    request: &CheckinRequest,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO local_uses (item_id, branch_id, used_at) VALUES (?1, ?2, ?3)",
        params![item, request.desk.0, request.at.to_string()],
    )?;
    Ok(())
}

/// Ends the transfer the Item arrives by, and starts the one it is sent on.
fn record_transfer(
    connection: &Connection,
    destination: Destination,
    transfer: Option<(i64, OpenTransfer)>,
    item: i64,
    request: &CheckinRequest,
) -> rusqlite::Result<()> {
    if let Some((id, _)) = transfer.filter(|(_, transfer)| transfer.to == request.desk) {
        connection.execute(
            "UPDATE transfers SET arrived_at = ?2 WHERE id = ?1",
            params![id, request.at.to_string()],
        )?;
    }
    if let Destination::Sent { to, reason } = destination {
        connection.execute(
            "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                item,
                request.desk.0,
                to.0,
                reason_name(reason),
                request.at.to_string()
            ],
        )?;
    }
    Ok(())
}

/// Keeps the day of the patron's latest checkout, from the moment it was issued
/// (docs/specs/operations/reports.md, item 9).
pub(crate) fn note_checkout(
    connection: &Connection,
    patron: i64,
    issued_at: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE patrons SET last_issued_on = substr(?2, 1, 10)
         WHERE id = ?1 AND (last_issued_on IS NULL OR last_issued_on < substr(?2, 1, 10))",
        params![patron, issued_at],
    )?;
    Ok(())
}
