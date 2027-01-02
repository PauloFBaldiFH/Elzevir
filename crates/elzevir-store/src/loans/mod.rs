// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.checkout`: lending an Item (docs/specs/circulation/checkout.md).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal, RuleKind};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::desk_statuses::DeskMoment;
use elzevir_app::item_status::LostFound;
use elzevir_app::loans::{
    CheckedOut, CheckinRequest, CheckoutRefusal, CheckoutRequest, LoanId, MovementKind, RecentLoan,
    checked_barcode,
};
use elzevir_app::offline::PassedRule;
use elzevir_app::staff::Permission;
use elzevir_app::undo_checkout::BeforeCheckout;
use elzevir_domain::audience::YoungerThanAudience;
use elzevir_domain::booking::BookingId;
use elzevir_domain::calendar::Calendar;
use elzevir_domain::catalog::{BranchId, ItemId, Money, PolicyId};
use elzevir_domain::checkout::{
    Alert, BranchesApart, CheckoutCheck, CheckoutFacts, Confirm, CurrentLoan, FamilyDebt, HeldFor,
    Impossible, ItemFacts, LimitQuery, LoanHolder, check_checkout, loan_rule, too_many,
};
use elzevir_domain::circulation::{checkout_due, chosen_due, on_site_due};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use elzevir_domain::due_date::DaysMode;
use elzevir_domain::high_holds::{HighHolds, HighHoldsFacts, high_holds};
use elzevir_domain::hold::{HoldItem, HoldMatch};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::patron_activity::Activity;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::previous_loan::{AskPreviousLoan, PreviousLoan, returned_after};
use elzevir_domain::rental_fee::RentalFees;
use elzevir_domain::repeated_reading::repeats;
use elzevir_domain::rule_branch::{ItemPlaces, LoanBranches, Places};
use elzevir_domain::suspension::SuspensionEnd;
use jiff::Zoned;
use jiff::civil::{Date, DateTime};
use rusqlite::{Connection, OptionalExtension, params};

use crate::accounts::owed_for_loans;
use crate::calendar::{read_calendar, read_hours};
use crate::catalog::exists;
use crate::circulation_rules::read_rules;
use crate::course_rules::current_policy;
use crate::desk_notices::{DeskItem, DeskNotice, queue_desk_notice};
use crate::guarantors::family_debt;
use crate::holds::{ItemHold, fill_at_checkout, high_holds_record, hold_for_checkout};
use crate::patron_desk::optional_day;
use crate::patron_reading_history::consents;
use crate::rental_fees::LentBy;
use crate::restrictions::restricted;
use crate::{CommandFailed, StoreError};

mod partners;

pub(crate) use partners::{ToPartner, send};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

/// Koha's default `useDaysMode`.
pub(crate) const USE_DAYS_MODE: &str = "Calendar";

fn refused(refusal: CheckoutRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Checkout(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

pub(crate) struct Item {
    pub(crate) id: i64,
    home_branch: BranchId,
    pub(crate) holding_branch: BranchId,
    pub(crate) policy: PolicyId,
    pub(crate) instance: i64,
    facts: ItemFacts,
}

impl Item {
    /// The rules of `branch` that lend the Item to a patron of `category`.
    const fn rules_at(&self, branch: BranchId, category: PatronCategoryId) -> RuleScopeKey {
        RuleScopeKey {
            branch: Some(branch),
            category: Some(category),
            policy: Some(self.policy),
        }
    }

    /// Which limits the loan asked for has to fit in, by a patron of `category`.
    fn limits(
        &self,
        (branch, category): (BranchId, PatronCategoryId),
        request: &CheckoutRequest,
        policy: &CirculationPolicy,
    ) -> LimitQuery {
        LimitQuery {
            branch,
            category,
            policy: self.policy,
            on_site: request.on_site,
            switching_on_site: self.facts.on_loan == Some(LoanHolder::ThisPatronOnSite),
            on_site_counts_as_normal: policy.on_site_counts_in_limit().value,
        }
    }

    /// The branch it belongs to and the one it is at.
    pub(crate) const fn places(&self) -> ItemPlaces {
        ItemPlaces {
            home: self.home_branch,
            holding: self.holding_branch,
        }
    }

    /// The branch whose rules lend the Item at `desk` to a patron of the branch `patron`
    /// (docs/specs/circulation/branch-rules.md, item 3).
    pub(crate) const fn rules_branch(
        &self,
        branches: LoanBranches,
        patron: BranchId,
        desk: BranchId,
    ) -> BranchId {
        branches.now(&Places {
            item: self.places(),
            patron,
            desk: Some(desk),
        })
    }
}

/// The Item with `barcode`, with the policy it is lent by on `today`.
pub(crate) fn find_item(
    connection: &Connection,
    barcode: &str,
    today: Date,
) -> rusqlite::Result<Option<Item>> {
    let found = connection
        .query_row(
            "SELECT id, holding_branch, policy_id, not_for_loan, withdrawn, restricted, lost,
                    home_branch, instance_id
             FROM items WHERE barcode = ?1",
            [crate::policy::scanned_barcode(connection, barcode)?],
            |row| {
                Ok(Item {
                    id: row.get(0)?,
                    home_branch: BranchId(row.get(7)?),
                    holding_branch: BranchId(row.get(1)?),
                    policy: PolicyId(row.get(2)?),
                    instance: row.get(8)?,
                    facts: ItemFacts {
                        not_for_loan: row.get(3)?,
                        withdrawn: row.get(4)?,
                        restricted: row.get(5)?,
                        lost: row.get(6)?,
                        on_loan: None,
                    },
                })
            },
        )
        .optional()?;
    found
        .map(|item: Item| {
            let policy = current_policy(connection, ItemId(item.id), item.policy, today)?;
            Ok(Item { policy, ..item })
        })
        .transpose()
}

pub(crate) fn find_patron(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<Option<(PatronCategoryId, Date)>> {
    connection
        .query_row(
            "SELECT category_id, expires FROM patrons WHERE id = ?1",
            [patron.0],
            |row| {
                let expires: String = row.get(1)?;
                let expires = expires.parse().map_err(|error: jiff::Error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        1,
                        rusqlite::types::Type::Text,
                        error.into(),
                    )
                })?;
                Ok((PatronCategoryId(row.get(0)?), expires))
            },
        )
        .optional()
}

/// The patron's loan of the Item with `barcode`, when a reading at `now` repeats the
/// checkout that made it (docs/specs/catalog/barcode-scan.md, item 30).
pub(crate) fn lent_moments_ago(
    connection: &Connection,
    (patron, barcode): (PatronId, &str),
    now: &Zoned,
) -> rusqlite::Result<Option<RecentLoan>> {
    let Some(barcode) = checked_barcode(barcode) else {
        return Ok(None);
    };
    let Some(item) = find_item(connection, barcode, now.date())? else {
        return Ok(None);
    };
    let loan = connection
        .query_row(
            "SELECT issued_at, due FROM loans WHERE item_id = ?1 AND patron_id = ?2",
            params![item.id, patron.0],
            |row| {
                Ok(RecentLoan {
                    issued: crate::returns::moment(row, 0)?,
                    due: crate::returns::moment(row, 1)?,
                })
            },
        )
        .optional()?;
    Ok(loan.filter(|loan| repeats(&loan.issued, now)))
}

/// The branch whose rules decide the checkout that `request` asks for.
fn lending_branch(
    connection: &Connection,
    item: &Item,
    request: &CheckoutRequest,
    policy: &CirculationPolicy,
) -> rusqlite::Result<BranchId> {
    let patron = crate::loan_branch::of_patron(connection, request.patron)?;
    Ok(item.rules_branch(policy.loan_branches(), patron, request.desk))
}

/// The patron's loans as the limits count them, each at the branch it belongs to
/// (docs/specs/circulation/branch-rules.md, item 5), by the policy of its Item on `today`.
pub(crate) fn current_loans(
    connection: &Connection,
    patron: PatronId,
    (branches, today): (LoanBranches, Date),
) -> rusqlite::Result<Vec<CurrentLoan>> {
    let mut statement = connection.prepare_cached(
        "SELECT i.policy_id, l.on_site, i.home_branch, i.holding_branch, p.branch_id, l.branch_id,
                l.item_id
         FROM loans l JOIN items i ON i.id = l.item_id JOIN patrons p ON p.id = l.patron_id
         WHERE l.patron_id = ?1",
    )?;
    let rows = statement.query_map([patron.0], |row| {
        Ok(CurrentLoan {
            branch: branches.of_loan(&crate::loan_branch::places(row, 2)?),
            policy: current_policy(
                connection,
                ItemId(row.get(6)?),
                PolicyId(row.get(0)?),
                today,
            )?,
            on_site: row.get(1)?,
        })
    })?;
    rows.collect()
}

/// Who the Item is for: a patron, or a partner library, which has none of the loans.
#[derive(Clone, Copy)]
struct Borrower {
    patron: Option<PatronId>,
    on_site: bool,
}

impl Borrower {
    const fn of(request: &CheckoutRequest) -> Self {
        Self {
            patron: Some(request.patron),
            on_site: request.on_site,
        }
    }
}

/// Who has the Item, as whoever asks for it at the desk sees it.
fn holder(
    connection: &Connection,
    item: &Item,
    who: Borrower,
    (desk, at): (BranchId, &Zoned),
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<LoanHolder>> {
    let places = item.places();
    let return_at = policy.return_at();
    let lent = connection
        .query_row(
            "SELECT patron_id, on_site, issued_at FROM loans WHERE item_id = ?1",
            [item.id],
            |row| {
                if who.patron != Some(PatronId(row.get(0)?)) {
                    let elsewhere = return_at.value.refused(places, desk);
                    return Ok(elsewhere.map_or(LoanHolder::AnotherPatron, |return_to| {
                        LoanHolder::AnotherPatronElsewhere {
                            return_to,
                            origin: return_at.source,
                        }
                    }));
                }
                let issued = crate::returns::moment(row, 2)?;
                Ok(LoanHolder::this_patron(
                    row.get::<_, bool>(1)?.then_some(&issued),
                    (at, who.on_site),
                    policy.switch_on_site().value,
                ))
            },
        )
        .optional()?;
    if lent.is_some() {
        return Ok(lent);
    }
    let away = crate::interlibrary::is_away(connection, ItemId(item.id))?;
    Ok(away.then_some(LoanHolder::Partner))
}

/// Whether the patron has another Item of the Item's Instance on loan. An Instance the
/// library subscribes to never counts: each issue is an Item of it.
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`BIBLIO_ALREADY_ISSUED`) and
/// `C4::Serials::CountSubscriptionFromBiblionumber`.
fn title_on_loan(connection: &Connection, item: &Item, patron: PatronId) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM loans l JOIN items i ON i.id = l.item_id
                         WHERE l.patron_id = ?1 AND i.instance_id = ?2 AND i.id <> ?3)
                AND NOT EXISTS (SELECT 1 FROM subscriptions WHERE instance_id = ?2)",
        params![patron.0, item.instance, item.id],
        |row| row.get(0),
    )
}

/// Refuses an Item that goes with the kit it is in (docs/specs/circulation/kits.md, item 17).
fn not_in_kit(connection: &Connection, item: ItemId) -> Result<(), CommandFailed<WriteRefusal>> {
    match crate::kit_pieces::kit_of(connection, item).map_err(storage)? {
        Some(kit) => Err(refused(CheckoutRefusal::InKit(kit))),
        None => Ok(()),
    }
}

/// The loan of the same title the patron has or had, when the library asks about it and the
/// patron keeps a reading history: without that agreement nothing is read
/// (docs/specs/circulation/checkout.md, items 23g to 23i). A copy no longer in the
/// collection is a loan of the title too. Of a title subscribed to, only the same Item
/// counts: each issue is an Item of it.
///
/// Koha: `Koha::Patron::do_check_for_previous_checkout`.
fn previous_loan(
    connection: &Connection,
    item: &Item,
    request: &CheckoutRequest,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<PreviousLoan>> {
    if policy.ask_previous_loan().value == AskPreviousLoan::Never
        || !consents(connection, request.patron)?
    {
        return Ok(None);
    }
    if title_on_loan(connection, item, request.patron)? {
        return Ok(Some(PreviousLoan::OnLoan));
    }
    let after = returned_after(&request.at, policy.previous_loan_days().value);
    let returned = connection
        .prepare_cached(
            "SELECT EXISTS (
                 SELECT 1 FROM returned_loans r
                 LEFT JOIN items i ON i.id = r.item_id
                 LEFT JOIN deleted_items d ON d.id = r.item_id
                 WHERE r.patron_id = ?1
                   AND (r.item_id = ?3
                        OR coalesce(i.instance_id, d.instance_id) = ?2
                           AND NOT EXISTS (SELECT 1 FROM subscriptions WHERE instance_id = ?2))
                   AND (?4 IS NULL OR substr(r.returned_at, 1, 19) > ?4))",
        )?
        .query_row(
            params![
                request.patron.0,
                item.instance,
                item.id,
                after.map(|moment| moment.to_string())
            ],
            |row| row.get(0),
        )?;
    Ok(if returned {
        Some(PreviousLoan::Returned)
    } else {
        None
    })
}

/// The Item as the holds see it, and the hold it answers where it is now.
pub(crate) fn item_hold(
    connection: &Connection,
    (rules, today, policy): (&[CirculationRule], Date, &CirculationPolicy),
    item: &Item,
) -> rusqlite::Result<(HoldItem, Option<ItemHold>)> {
    let hold_item = HoldItem {
        id: ItemId(item.id),
        home: item.home_branch,
        holding: item.holding_branch,
        policy: item.policy,
    };
    let answered = hold_for_checkout(
        connection,
        rules,
        &hold_item,
        item.instance,
        (today, policy),
    )?;
    Ok((hold_item, answered))
}

/// How the Item answers a hold of someone else than `patron`.
fn held_for_another(answered: Option<ItemHold>, patron: PatronId) -> Option<HeldFor> {
    answered
        .filter(|found| found.patron != patron)
        .map(held_for)
}

/// How the Item answers the hold.
const fn held_for(found: ItemHold) -> HeldFor {
    match found.found {
        HoldMatch::Waiting(_) => HeldFor::Waiting,
        HoldMatch::InTransit(_) => HeldFor::InTransit,
        HoldMatch::Reserved(_) => HeldFor::Reserved,
    }
}

/// Stores the loan with the exception it was made through, queues the checkout notice from
/// `rules_branch`, the branch whose rules the loan follows (Koha's `CircControl`), and moves
/// the Item to the desk's branch and finds it if it was lost (Koha: `AddIssue` and
/// `SendCirculationAlert`). Returns with the loan what it found, to undo it.
fn record_loan(
    connection: &Connection,
    (item, rules_branch): (i64, BranchId),
    request: &CheckoutRequest,
    due: &impl std::fmt::Display,
    (auto_renew, policy, actor): (bool, &CirculationPolicy, Option<i64>),
) -> rusqlite::Result<(LoanId, BeforeCheckout)> {
    let mut before = crate::undo_checkout::before(connection, item, request.patron)?;
    connection.execute(
        "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site, auto_renew)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            item,
            request.patron.0,
            request.desk.0,
            request.at.to_string(),
            due.to_string(),
            request.on_site,
            auto_renew
        ],
    )?;
    let loan = LoanId(connection.last_insert_rowid());
    let used = (MovementKind::Checkout, item, request.desk.0);
    let at = request.at.to_string();
    crate::desk_exceptions::note(connection, request.exception.as_ref(), used, &at, actor)?;
    let due = due.to_string();
    let lent = DeskItem {
        item,
        due: Some(&due),
    };
    queue_desk_notice(
        connection,
        DeskNotice::Checkout,
        request.patron,
        rules_branch,
        &lent,
        &request.at,
    )?;
    crate::returns::note_checkout(connection, request.patron.0, &request.at.to_string())?;
    let active = (request.patron, Activity::CheckOut, request.at.date());
    crate::patron_activity::note(connection, policy, active)?;
    let from = (request.desk, &request.at);
    if before.lost > 0 {
        before.loss = Some(Box::new(crate::undo_checkout::open_loss(connection, item)?));
    }
    if let Some(found) = leaves(connection, (item, before.lost), from, policy)? {
        before.settled = crate::undo_checkout::settled(&found);
    }
    before.transfer = crate::transfers::end_at_checkout(connection, item, &at)?;
    Ok((loan, before))
}

/// The Item goes out by `desk`: it is of that branch now, found there when it was `lost`, and
/// passes by the rules of the desk. Says what finding it did.
fn leaves(
    connection: &Connection,
    (item, lost): (i64, i64),
    (desk, at): (BranchId, &Zoned),
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<LostFound>> {
    let lost_on = crate::lost_found::lost_on(connection, item, at)?;
    connection.execute(
        "UPDATE items SET holding_branch = ?2, lost = 0, lost_on = NULL,
                          row_version = row_version + 1
         WHERE id = ?1",
        params![item, desk.0],
    )?;
    // Koha: `AddIssue` sets `itemlost` to 0, and `Koha::Item::store` runs the finding.
    let found = if lost == 0 {
        None
    } else {
        let place = crate::lost_found::FoundAt::desk(desk, lost_on);
        let rules = read_rules(connection)?;
        Some(crate::lost_found::found(
            connection,
            &rules,
            item,
            place,
            (at, policy),
        )?)
    };
    crate::desk_statuses::pass(connection, DeskMoment::CheckOut, (item, at.date()))?;
    crate::shelf_rules::pass(connection, DeskMoment::CheckOut, item)?;
    Ok(found)
}

/// Returns an Item on loan to another patron before it is lent, and says who had it. An
/// Item the patron already has is not lent again, the desk renews it, unless it is an
/// on-site loan that becomes a regular one: that one ends first
/// (docs/specs/circulation/checkout.md, item 23).
///
/// Koha: `C4::Circulation::AddIssue`, which calls `AddReturn` at the desk's branch.
fn return_first(
    connection: &Connection,
    (barcode, patron): (&str, Option<PatronId>),
    (desk, at): (BranchId, &Zoned),
    holder: Option<LoanHolder>,
    policy: &CirculationPolicy,
) -> Result<Option<PatronId>, CommandFailed<WriteRefusal>> {
    match holder {
        None => return Ok(None),
        Some(LoanHolder::ThisPatron) => return Err(refused(CheckoutRefusal::OnLoan)),
        Some(
            LoanHolder::AnotherPatron
            | LoanHolder::AnotherPatronElsewhere { .. }
            | LoanHolder::Partner
            | LoanHolder::ThisPatronOnSite,
        ) => {}
    }
    let checkin = CheckinRequest {
        barcode: barcode.to_owned(),
        desk,
        at: at.clone(),
        returned: None,
        at_desk: false,
        parts_checked: true,
        fill_hold: false,
        branch_desk: None,
    };
    let settings = policy.checkin().at_checkout();
    match crate::returns::checkin_with(connection, &checkin, (policy, settings))? {
        WriteOutput::Circulation(CirculationOutput::CheckedIn(back)) => {
            Ok(back.patron.filter(|had| Some(*had) != patron))
        }
        _ => Err(refused(CheckoutRefusal::OnLoan)),
    }
}

/// What the desk said of what a checkout asks to confirm, where, and by which account; no
/// account is the code itself (tests, the command line), as for every command.
#[derive(Clone, Copy)]
pub(crate) struct Confirmation<'a> {
    pub(crate) confirmed: bool,
    pub(crate) exception: Option<&'a DeskException>,
    pub(crate) desk: BranchId,
    pub(crate) actor: Option<i64>,
    /// The patron said yes to what they owe, where the library lets them
    /// (docs/specs/circulation/self-service.md, item 20), so it needs no desk exception.
    pub(crate) own_debt: bool,
}

impl<'a> Confirmation<'a> {
    const fn of(request: &'a CheckoutRequest, actor: Option<i64>, own_debt: bool) -> Self {
        Self {
            confirmed: request.confirmed,
            exception: request.exception.as_ref(),
            desk: request.desk,
            actor,
            own_debt,
        }
    }

    /// Whether `asked` needs a desk exception that nobody gave.
    const fn needs_exception(&self, asked: &Confirm) -> bool {
        let debt = matches!(
            asked,
            Confirm::Debt(_) | Confirm::GuaranteesDebt(_) | Confirm::FamilyDebt(_)
        );
        asked.needs_exception() && !(debt && self.own_debt)
    }
}

/// Refuses a confirmed checkout that the block matrix sends to a desk exception, unless it
/// carries one with a reason the register accepts, from an account with the permission
/// (docs/specs/circulation/desk-exceptions.md, items 11 to 13). No account is the code
/// itself (tests, the command line), as for every command.
fn check_exception(
    connection: &Connection,
    agreed: Confirmation<'_>,
    confirm: &[Confirm],
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(exception) = agreed.exception else {
        return Err(refused(CheckoutRefusal::NeedsException(confirm.to_vec())));
    };
    let who = (agreed.actor, Some(agreed.desk));
    if !crate::desk_exceptions::allowed(connection, who, Some(exception))? {
        return Err(refused(CheckoutRefusal::ExceptionNotPermitted(
            confirm.to_vec(),
        )));
    }
    let offered = crate::desk_exceptions::all(connection).map_err(storage)?;
    exception
        .check(&offered)
        .map_err(|refusal| refused(CheckoutRefusal::ExceptionReason(refusal)))
}

/// The three branches of the checkout, when the network keeps its branches apart and the
/// account does not work at every one (docs/specs/circulation/branch-rules.md, item 11). No
/// account is the code itself.
fn kept_apart(
    connection: &Connection,
    (request, actor): (&CheckoutRequest, Option<i64>),
    item: ItemPlaces,
    policy: &CirculationPolicy,
) -> Result<Option<BranchesApart>, CommandFailed<WriteRefusal>> {
    let Some(actor) = actor else { return Ok(None) };
    let Some(origin) = crate::items_apart::limits(connection, actor)? else {
        return Ok(None);
    };
    Ok(Some(BranchesApart {
        desk: request.desk,
        item: item.branch(policy.item_branch().value),
        patron: crate::loan_branch::of_patron(connection, request.patron).map_err(storage)?,
        origin,
    }))
}

/// Whether `actor` may choose a due date; the command line, which has no account, may.
pub(crate) fn chooses_due_date(
    connection: &Connection,
    actor: Option<i64>,
) -> Result<bool, CommandFailed<WriteRefusal>> {
    let Some(actor) = actor else { return Ok(true) };
    let standing = crate::staff_profiles::standing(connection, actor)?;
    Ok(match standing {
        crate::staff_profiles::Standing::Active(granted) => {
            granted.contains(&Permission::ChooseDueDate)
        }
        _ => true,
    })
}

/// The due date the desk chose, from an account that may choose it. An on-site loan ends
/// today whatever the form says (docs/specs/circulation/checkout.md, items 20 and 33).
fn chosen_date(
    connection: &Connection,
    (request, actor): (&CheckoutRequest, Option<i64>),
) -> Result<Option<Zoned>, CommandFailed<WriteRefusal>> {
    let Some(day) = request.chosen_due.filter(|_| !request.on_site) else {
        return Ok(None);
    };
    if !chooses_due_date(connection, actor)? {
        return Err(refused(CheckoutRefusal::DueDateNotPermitted));
    }
    chosen_due(day, &request.at)
        .map(Some)
        .map_err(|_| refused(CheckoutRefusal::NoDueDate))
}

/// A loan due before the day of the checkout asks to be confirmed, whether the desk chose the
/// date or the rules give it.
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`INVALID_DATE`).
fn ask_past_due(
    check: &mut CheckoutCheck,
    (chosen, regular): (Option<&Zoned>, Option<&Zoned>),
    at: &Zoned,
) {
    let past = |due: &&Zoned| due.date() < at.date();
    let asked = match chosen {
        Some(chosen) => Some(chosen).filter(past).cloned().map(Confirm::DuePast),
        None => regular.filter(past).cloned().map(Confirm::RulesDuePast),
    };
    check.confirm.extend(asked);
}

/// A chosen date after the one the loan period gives asks for a desk exception.
fn ask_beyond_the_period(
    check: &mut CheckoutCheck,
    chosen: Option<&Zoned>,
    period: Option<&Zoned>,
) {
    if let (Some(chosen), Some(period)) = (chosen, period)
        && chosen > period
    {
        check.confirm.push(Confirm::DueBeyond {
            chosen: chosen.clone(),
            period: period.clone(),
        });
    }
}

/// The shorter loan the waiting holds call for, if the library turned the check on.
///
/// Koha: `C4::Circulation::checkHighHolds`, called by `CanBookBeIssued` when
/// `decreaseLoanHighHolds` is on.
fn shortened_loan(
    connection: &Connection,
    (rules, scope, policy): (&[CirculationRule], &RuleScopeKey, &CirculationPolicy),
    (request, instance): (&CheckoutRequest, i64),
    (regular, days_mode, calendar): (Option<&Zoned>, DaysMode, &Calendar),
) -> Result<Option<HighHolds>, CommandFailed<WriteRefusal>> {
    let settings = policy.high_holds();
    // Without a due date the checkout is refused later (`NoDueDate`).
    let Some(regular) = regular.filter(|_| settings.enabled) else {
        return Ok(None);
    };
    let (other_holds, items) = high_holds_record(
        connection,
        (rules, policy),
        (request.patron, instance),
        request.at.date(),
    )
    .map_err(storage)?;
    let rule = effective_rule(rules, RuleKind::Decreaseloanholds, scope);
    high_holds(
        &HighHoldsFacts {
            other_holds,
            items: &items,
            rule: rule.map(|rule| rule.value.as_str()),
            issued_at: &request.at,
            due: regular,
            days_mode,
            calendar,
        },
        &settings,
    )
    .map_err(|_| refused(CheckoutRefusal::NoDueDate))
}

/// The check, once what it asks to confirm was confirmed, and through a desk exception
/// when one is needed or given.
fn confirmed(
    connection: &Connection,
    agreed: Confirmation<'_>,
    check: CheckoutCheck,
) -> Result<CheckoutCheck, CommandFailed<WriteRefusal>> {
    if !check.confirm.is_empty() && !agreed.confirmed {
        return Err(refused(CheckoutRefusal::NeedsConfirmation(check.confirm)));
    }
    let needs = |asked| agreed.needs_exception(asked);
    if check.confirm.iter().any(needs) || agreed.exception.is_some() {
        check_exception(connection, agreed, &check.confirm)?;
    }
    Ok(check)
}

/// Asks to confirm the shorter loan, or, when the desk keeps the loan period, says what
/// it would have been (Koha: `needsconfirmation{HIGHHOLDS}` or `alerts{HIGHHOLDS}`).
fn ask_for_shorter_loan(
    check: &mut CheckoutCheck,
    shortened: Option<&HighHolds>,
    request: &CheckoutRequest,
    policy: &CirculationPolicy,
) {
    let Some(shortened) = shortened else {
        return;
    };
    if request.keep_loan_period {
        check
            .alerts
            .push(Alert::LoanNotShortened(shortened.clone()));
    } else {
        check.confirm.push(Confirm::HighHolds {
            shortened: shortened.clone(),
            origin: policy.decrease_loan_high_holds().source,
        });
    }
}

/// The due date once the confirmed shorter loan applies, and the alert that says so. An
/// on-site loan already ends sooner and stays so (high-holds.md, item 15; DEV-0008).
fn shorten(
    due: Zoned,
    shortened: Option<HighHolds>,
    request: &CheckoutRequest,
    alerts: &mut Vec<Alert>,
) -> Zoned {
    let Some(shortened) = shortened.filter(|_| !request.keep_loan_period) else {
        return due;
    };
    let due = if shortened.due < due {
        shortened.due.clone()
    } else {
        due
    };
    alerts.push(Alert::LoanShortened(shortened));
    due
}

/// Refuses a desk at a branch that does not exist.
fn known_branch(
    connection: &Connection,
    desk: BranchId,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if exists(connection, "SELECT 1 FROM branches WHERE id = ?1", desk.0)? {
        Ok(())
    } else {
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::UnknownBranch,
        )))
    }
}

/// What the check asks of the patron's and the family's debts. After the first loan of a list
/// the family's is not asked again, nor the patron's own where the library says so
/// (docs/specs/circulation/rental-fees.md, item 12).
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`$inprocess` and `IssuingInProcess`).
fn debts_asked(
    connection: &Connection,
    request: &CheckoutRequest,
    owed: Money,
    policy: &CirculationPolicy,
) -> rusqlite::Result<(Money, FamilyDebt)> {
    if !request.later_in_list {
        let spared = policy.debts_not_counted().value;
        return Ok((owed, family_debt(connection, request.patron, spared)?));
    }
    let owed = if policy.list_asks_debt_once().value {
        Money(0)
    } else {
        owed
    };
    Ok((owed, FamilyDebt::default()))
}

/// What the bookings of the Item say of the loan (docs/specs/circulation/bookings.md, items 11 to
/// 14).
#[derive(Default)]
struct Bookings {
    /// The patron's own booking, which the checkout collects.
    own: Option<BookingId>,
    /// The end of the loan the bookings ask for: that of the patron's own, or the day before
    /// the days somebody else booked.
    due: Option<Zoned>,
}

/// The dates that take the place of the one of the rules: the day the partner of the book, or
/// the desk, chose, and the shorter loan of a title with many holds.
fn other_dates(
    connection: &Connection,
    of: (&[CirculationRule], &RuleScopeKey, &CirculationPolicy),
    (request, actor, instance): (&CheckoutRequest, Option<i64>, i64),
    regular: (Option<&Zoned>, DaysMode, &Calendar),
    of_partner: Option<&Zoned>,
) -> Result<(Option<Zoned>, Option<HighHolds>), CommandFailed<WriteRefusal>> {
    let chosen = match of_partner {
        Some(day) => Some(day.clone()),
        None => chosen_date(connection, (request, actor))?,
    };
    let shortened = shortened_loan(connection, of, (request, instance), regular)?
        // A date chosen sooner than the shorter loan already frees the Item in time.
        .filter(|_| of_partner.is_none())
        .filter(|shortened| chosen.as_ref().is_none_or(|chosen| *chosen > shortened.due));
    Ok((chosen, shortened))
}

/// Asks about the bookings the loan would reach, and says when it ends for them. A line of a
/// desk without a server already happened, so the booking it went over goes to `past`.
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`BOOKED_TO_ANOTHER`, `BOOKED_EARLY`, `BOOKED`) and
/// `circ/circulation.pl`, which gives the loan the end of the booking.
fn ask_bookings(
    connection: &Connection,
    check: &mut CheckoutCheck,
    (item, request): (ItemId, &CheckoutRequest),
    until: Option<&Zoned>,
    past: Option<&mut Vec<PassedRule>>,
) -> Result<Bookings, CommandFailed<WriteRefusal>> {
    let Some(until) = until else {
        return Ok(Bookings::default());
    };
    let zone = request.at.time_zone();
    let end_of = |moment: DateTime| moment.to_zoned(zone.clone()).ok();
    let whose = (item, request.patron);
    let mut found = Bookings::default();
    let own = crate::bookings::beside(connection, whose, (&request.at, until))
        .map_err(storage)?
        .own;
    if let Some((booking, period, began)) = own {
        found.own = Some(booking);
        if began || past.is_some() {
            check.alerts.push(Alert::BookingCollected);
        } else {
            let from = period.from;
            check.confirm.push(Confirm::OwnBookingLater { from });
        }
        if !request.on_site && !request.keep_loan_period && request.chosen_due.is_none() {
            found.due = end_of(period.to);
        }
    }
    let ends = found.due.as_ref().unwrap_or(until);
    let another = crate::bookings::beside(connection, whose, (&request.at, ends))
        .map_err(storage)?
        .another;
    let Some((from, last)) = another else {
        return Ok(found);
    };
    if let Some(past) = past {
        past.push(PassedRule::Booked);
        return Ok(found);
    }
    let until = last.filter(|_| !request.keep_loan_period);
    check.confirm.push(Confirm::Booked { from, until });
    if let Some(due) = until.and_then(end_of) {
        check.alerts.push(Alert::LoanBeforeBooking(from));
        found.due = Some(due);
    }
    Ok(found)
}

/// When the loan is due once confirmed: the date chosen or the one of the period, or sooner
/// when the queue shortens it.
fn agreed_due(
    due: &Zoned,
    (chosen, shortened): (Option<&Zoned>, Option<&HighHolds>),
    request: &CheckoutRequest,
) -> Zoned {
    let due = chosen.unwrap_or(due);
    match shortened.filter(|_| !request.keep_loan_period) {
        Some(shortened) if shortened.due < *due => shortened.due.clone(),
        _ => due.clone(),
    }
}

/// What the loan costs in the `period`, which the check asks to confirm where the library
/// wants it.
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`RENTALCHARGE`).
fn ask_rental_fee(
    check: &mut CheckoutCheck,
    lent: &LentBy<'_>,
    period: Option<(&Zoned, &Zoned)>,
    policy: &CirculationPolicy,
) -> RentalFees {
    let fees = period.map_or_else(RentalFees::default, |period| lent.fees(period, policy));
    let asks = policy.confirm_rental_fee();
    if let Some(amount) = fees.total().filter(|_| asks.value) {
        check.confirm.push(Confirm::RentalFee {
            amount,
            origin: asks.source,
        });
    }
    fees
}

/// What the patron owes that counts to the limit, the suspension that holds and how many loans
/// are overdue, when the checkout is asked for.
fn standing(
    connection: &Connection,
    request: &CheckoutRequest,
    policy: &CirculationPolicy,
) -> rusqlite::Result<(Money, Option<SuspensionEnd>, usize)> {
    Ok((
        owed_for_loans(connection, request.patron, policy.debts_not_counted().value)?,
        restricted(connection, request.patron, request.at.date())?,
        crate::situation::overdue_loans(connection, request.patron, &request.at)?,
    ))
}

/// Whether the checkout marks the loan to renew itself: by the desk's box, where the library
/// offers it, or by the rule (docs/specs/circulation/automatic-renewal.md, item 1).
///
/// Koha: `C4::Circulation::AddIssue`.
fn renews_itself(
    request: &CheckoutRequest,
    policy: &CirculationPolicy,
    rules: &[CirculationRule],
    scope: &RuleScopeKey,
) -> bool {
    (request.automatic_renewal && policy.staff_set_automatic_renewal().value)
        || elzevir_domain::auto_renewal::marks_loan(rules, scope)
}

/// A loan that passed every check, ready to be written.
struct Agreed<'a> {
    rules: &'a [CirculationRule],
    item: &'a Item,
    /// The branch whose rules count for the loan.
    branch: BranchId,
    /// The Item for its queue, and the hold that answered for it.
    hold: (&'a HoldItem, Option<ItemHold>),
    due: &'a Zoned,
    /// What the loan costs.
    rental: RentalFees,
    auto_renew: bool,
    /// Whether the hold of someone else that has the Item keeps it, as at a terminal.
    keeps_hold: bool,
}

/// Writes the loan and charges its fees, fills the hold it answers and charges that hold's
/// fee; the hold of someone else that had the Item goes back to the queue, unless a terminal
/// lent it.
fn write_loan(
    connection: &Connection,
    (request, actor): (&CheckoutRequest, Option<i64>),
    agreed: &Agreed<'_>,
    policy: &CirculationPolicy,
) -> rusqlite::Result<(LoanId, BeforeCheckout, Option<Money>)> {
    let item = agreed.item;
    let (loan, mut before) = record_loan(
        connection,
        (item.id, agreed.branch),
        request,
        agreed.due,
        (agreed.auto_renew, policy, actor),
    )?;
    let until = policy.holds_counted_until(request.at.date());
    let at = request.at.to_string();
    let whose = (request.patron, item.id, Some(request.desk));
    crate::rental_fees::charge_loan(connection, agreed.rental, whose, &at)?;
    let (hold_item, answered) = agreed.hold;
    before.hold = fill_at_checkout(
        connection,
        (agreed.rules, policy),
        (hold_item, item.instance),
        request.patron,
        answered,
        (&at, until),
    )?;
    if !agreed.keeps_hold {
        before.put_back =
            crate::holds::put_back(connection, item.id, Some(request.patron), policy)?;
    }
    if before.hold.is_none() {
        return Ok((loan, before, None));
    }
    let hold_fee = crate::hold_fees::at_checkout(
        connection,
        agreed.rules,
        (request.patron, hold_item),
        policy,
        (request.desk, request.at.date(), &at),
    )?;
    Ok((loan, before, hold_fee))
}

/// What a checkout read and decided before it writes anything.
struct Checked {
    rules: Vec<CirculationRule>,
    item: Item,
    scope: RuleScopeKey,
    hold: (HoldItem, Option<ItemHold>),
    check: CheckoutCheck,
    due: Zoned,
    shortened: Option<HighHolds>,
    rental: RentalFees,
    /// The patron's own booking, which the checkout collects.
    booking: Option<BookingId>,
}

/// Whether `circ.checkout` would lend, writing nothing.
pub(crate) fn would_lend(
    connection: &Connection,
    asked: (&CheckoutRequest, Option<i64>),
    policy: &CirculationPolicy,
) -> Result<(), CommandFailed<WriteRefusal>> {
    checked(connection, asked, policy, Asked::AtDesk).map(|_| ())
}

/// The age the audience of the Instance's Work starts at, when the patron is younger on
/// `today` and the library minds it (docs/specs/circulation/checkout.md, item 23d).
///
/// Koha: `C4::Circulation::CanBookBeIssued` (`AGE_RESTRICTION`).
pub(crate) fn younger_than(
    connection: &Connection,
    (patron, instance): (PatronId, i64),
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Option<u8>> {
    if policy.younger_than_audience().value == YoungerThanAudience::Allow {
        return Ok(None);
    }
    let found: Option<(String, Option<Date>)> = connection
        .prepare_cached(
            "SELECT w.audience, p.date_of_birth
             FROM instances i JOIN works w ON w.id = i.work_id JOIN patrons p ON p.id = ?2
             WHERE i.id = ?1 AND w.audience IS NOT NULL AND p.date_of_birth IS NOT NULL",
        )?
        .query_row(params![instance, patron.0], |row| {
            let born: String = row.get(1)?;
            Ok((row.get(0)?, optional_day(Some(&born))?))
        })
        .optional()?;
    Ok(found.and_then(|(audience, born)| {
        elzevir_domain::audience::younger_than(&audience, born, today)
    }))
}

/// When the loan `circ.checkout` would make is due, writing nothing, or why it would not lend.
pub(crate) fn would_be_due(
    connection: &Connection,
    asked: (&CheckoutRequest, Option<i64>),
    policy: &CirculationPolicy,
) -> Result<Zoned, CommandFailed<WriteRefusal>> {
    let checked = checked(connection, asked, policy, Asked::AtDesk)?;
    Ok(shorten(
        checked.due,
        checked.shortened,
        asked.0,
        &mut Vec::new(),
    ))
}

/// Stops at the rules that refuse the checkout. When it already happened, at a desk without a
/// server, a rule stops nothing: `past` takes those it went past
/// (docs/specs/circulation/offline.md, item 20).
fn past_the_rules(
    check: &mut CheckoutCheck,
    past: Option<&mut Vec<PassedRule>>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(past) = past else {
        if check.impossible.is_empty() {
            return Ok(());
        }
        let impossible = std::mem::take(&mut check.impossible);
        return Err(refused(CheckoutRefusal::Impossible(impossible)));
    };
    past.extend(check.impossible.drain(..).map(|rule| match rule {
        Impossible::Suspended(_) => PassedRule::Suspended,
        Impossible::Overdue(_) => PassedRule::Overdue,
        Impossible::PatronExpired(_) => PassedRule::Expired,
        Impossible::GuaranteesDebt(_) => PassedRule::GuaranteesDebt,
        Impossible::FamilyDebt(_) => PassedRule::FamilyDebt,
        Impossible::Debt(_) => PassedRule::Debt,
        Impossible::TooMany(_) => PassedRule::TooMany,
        Impossible::NotForLoan(_) => PassedRule::NotForLoan,
        Impossible::Withdrawn => PassedRule::Withdrawn,
        Impossible::Restricted => PassedRule::Restricted,
        Impossible::ReturnElsewhere { .. } => PassedRule::ReturnElsewhere,
        Impossible::OtherBranchItem { .. } => PassedRule::OtherBranchItem,
        Impossible::Held { .. } => PassedRule::Queue,
        Impossible::TooYoung(_) => PassedRule::TooYoung,
        Impossible::CameForAnother => PassedRule::CameForAnother,
    }));
    past.extend(check.confirm.drain(..).filter_map(|rule| {
        Some(match rule {
            Confirm::Overdue(_) => PassedRule::Overdue,
            Confirm::GuaranteesDebt(_) => PassedRule::GuaranteesDebt,
            Confirm::FamilyDebt(_) => PassedRule::FamilyDebt,
            Confirm::Debt(_) => PassedRule::Debt,
            Confirm::PatronCannotBorrow => PassedRule::CannotBorrow,
            Confirm::TooMany(_) => PassedRule::TooMany,
            Confirm::NotForLoan(_) => PassedRule::NotForLoan,
            Confirm::Lost { .. } => PassedRule::Lost,
            Confirm::OtherBranchPatron { .. } => PassedRule::OtherBranchPatron,
            Confirm::Held(_) => PassedRule::Queue,
            Confirm::TitleOnLoan { .. } => PassedRule::TitleOnLoan,
            Confirm::TooYoung(_) => PassedRule::TooYoung,
            // Who had the Item is told apart before the line is applied, a title had before
            // is no rule and nobody else's to read, the fee of the loan is asked later and
            // charged, the bookings are read after this, with the due date, and the rest is
            // about dates that an offline line does not choose.
            Confirm::Renew
            | Confirm::Booked { .. }
            | Confirm::OwnBookingLater { .. }
            | Confirm::WithPartner
            | Confirm::RentalFee { .. }
            | Confirm::IssuedToAnother
            | Confirm::HighHolds { .. }
            | Confirm::PreviousLoan { .. }
            | Confirm::Parts { .. }
            | Confirm::DuePast(_)
            | Confirm::RulesDuePast(_)
            | Confirm::DueBeyond { .. } => return None,
        })
    }));
    Ok(())
}

/// The branch whose rules decide the loan, and `policy` with the exceptions of that branch
/// and of the patron's category. Only for this loan: the return of who had the Item follows
/// another patron and branch.
fn lent_by(
    connection: &Connection,
    item: &Item,
    (request, category): (&CheckoutRequest, PatronCategoryId),
    policy: &CirculationPolicy,
) -> Result<(BranchId, CirculationPolicy), CommandFailed<WriteRefusal>> {
    let branch = lending_branch(connection, item, request, policy).map_err(storage)?;
    crate::policy_exceptions::at(connection, policy, Some(branch), Some(category))
        .map(|excepted| (branch, excepted))
        .map_err(storage)
}

/// For the book of a partner library, the end of the day the partner wants it back, which is
/// when the loan is due whatever the rules and the desk say, and why it is not lent when it
/// came for another patron (docs/specs/circulation/interlibrary-loan.md, items 35 and 36).
///
/// Koha: `C4::Circulation::AddIssue`, which takes the due date of the request.
fn of_partner(
    connection: &Connection,
    item: &Item,
    request: &CheckoutRequest,
) -> rusqlite::Result<(Option<Zoned>, Option<Impossible>)> {
    let Some(lent) = crate::interlibrary::lent(connection, ItemId(item.id))? else {
        return Ok((None, None));
    };
    let day = (!request.on_site).then(|| lent.wanted_back(&request.at));
    let another = lent.asker != Some(request.patron);
    Ok((day.flatten(), another.then_some(Impossible::CameForAnother)))
}

/// The category and the last day of the enrolment of who borrows; an anonymized patron does not.
fn borrower(
    connection: &Connection,
    patron: PatronId,
) -> Result<(PatronCategoryId, Date), CommandFailed<WriteRefusal>> {
    if !crate::patrons::on_file(connection, patron).map_err(storage)? {
        return Err(refused(CheckoutRefusal::UnknownPatron));
    }
    find_patron(connection, patron)
        .map_err(storage)?
        .ok_or_else(|| refused(CheckoutRefusal::UnknownPatron))
}

/// The check of a checkout, which only reads. `asked` is the one of [`lend`].
///
/// The rules that apply are those of the branch the network chose (`lending_branch`), the
/// patron's category and the Item's policy; the calendar is that branch's.
///
/// Koha: `C4::Circulation::CanBookBeIssued`.
fn checked(
    connection: &Connection,
    (request, actor): (&CheckoutRequest, Option<i64>),
    policy: &CirculationPolicy,
    asked: Asked<'_>,
) -> Result<Checked, CommandFailed<WriteRefusal>> {
    let (own_debt, mut past) = asked.parts();
    let barcode = checked_barcode(&request.barcode)
        .ok_or_else(|| refused(CheckoutRefusal::UnknownBarcode))?;
    let mut item = find_item(connection, barcode, request.at.date())
        .map_err(storage)?
        .ok_or_else(|| refused(CheckoutRefusal::UnknownBarcode))?;
    not_in_kit(connection, ItemId(item.id))?;
    let (category, expires) = borrower(connection, request.patron)?;
    known_branch(connection, request.desk)?;
    let (who, place) = (Borrower::of(request), (request.desk, &request.at));
    item.facts.on_loan = holder(connection, &item, who, place, policy).map_err(storage)?;
    let rules = read_rules(connection).map_err(storage)?;
    let (rules_branch, excepted) = lent_by(connection, &item, (request, category), policy)?;
    let of = (policy.loan_branches(), request.at.date());
    let loans = current_loans(connection, request.patron, of).map_err(storage)?;
    let (owed, suspended, overdue) = standing(connection, request, policy).map_err(storage)?;
    let (owed, family) = debts_asked(connection, request, owed, policy).map_err(storage)?;
    let (hold_item, answered) =
        item_hold(connection, (&rules, request.at.date(), policy), &item).map_err(storage)?;
    let today = (request.at.date(), policy);
    let mut check = check_checkout(
        &CheckoutFacts {
            suspended,
            overdue,
            expired_on: (expires < request.at.date()).then_some(expires),
            owed,
            family,
            item: item.facts,
            too_many: too_many(
                &rules,
                &item.limits((rules_branch, category), request, policy),
                &loans,
            ),
            held_for_another: held_for_another(answered, request.patron),
            title_on_loan: title_on_loan(connection, &item, request.patron).map_err(storage)?,
            younger_than: younger_than(connection, (request.patron, item.instance), today)
                .map_err(storage)?,
            previous_loan: previous_loan(connection, &item, request, policy).map_err(storage)?,
            parts: crate::kit_pieces::desk_parts(connection, ItemId(item.id))?,
            apart: kept_apart(connection, (request, actor), item.places(), policy)?,
        },
        &excepted.checkout(),
    );
    if request.on_site && policy.on_site_when_blocked().value {
        check = check.on_site_anyway();
    }
    let (of_partner, another) = of_partner(connection, &item, request).map_err(storage)?;
    check.impossible.extend(another);
    past_the_rules(&mut check, past.as_deref_mut())?;
    let scope = item.rules_at(rules_branch, category);
    let calendar = read_calendar(connection, rules_branch.0).map_err(storage)?;
    let hours = read_hours(connection, rules_branch.0).map_err(storage)?;
    let rule = loan_rule(&rules, &scope, USE_DAYS_MODE);
    // The loan as the rules give it, on-site or not: what a shorter loan is measured
    // against (Koha: `checkHighHolds` calls `CalcDateDue` without the on-site flag).
    let dates = policy.due_date(&rule, (&calendar, &hours), Some(expires));
    let regular_due = checkout_due(&request.at, &dates);
    let (chosen, shortened) = other_dates(
        connection,
        (&rules, &scope, policy),
        (request, actor, item.instance),
        (regular_due.as_ref().ok(), rule.days_mode, &calendar),
        of_partner.as_ref(),
    )?;
    ask_for_shorter_loan(&mut check, shortened.as_ref(), request, policy);
    if of_partner.is_none() && (shortened.is_none() || request.keep_loan_period) {
        ask_beyond_the_period(&mut check, chosen.as_ref(), regular_due.as_ref().ok());
    }
    let due = if request.on_site {
        on_site_due(&request.at)
    } else {
        regular_due
    };
    // Without a due date the checkout is refused below.
    let dues = (chosen.as_ref(), due.as_ref().ok());
    ask_past_due(&mut check, dues, &request.at);
    let lent = LentBy {
        rules: &rules,
        at: scope,
        desk: Some(request.desk),
        calendar: &calendar,
    };
    let other = (chosen.as_ref(), shortened.as_ref());
    let until = due.as_ref().ok().map(|due| agreed_due(due, other, request));
    let whose = (ItemId(item.id), request);
    let booked = ask_bookings(connection, &mut check, whose, until.as_ref(), past)?;
    let until = booked.due.clone().or(until);
    let period = until.as_ref().map(|until| (&request.at, until));
    let rental = ask_rental_fee(&mut check, &lent, period, policy);
    let agreed = Confirmation::of(request, actor, own_debt);
    let check = confirmed(connection, agreed, check)?;
    let due = due.map_err(|_| refused(CheckoutRefusal::NoDueDate))?;
    Ok(Checked {
        due: booked.due.or(chosen).unwrap_or(due),
        booking: booked.own,
        rules,
        item,
        scope,
        hold: (hold_item, answered),
        check,
        shortened,
        rental,
    })
}

/// Applies `circ.checkout` inside the writer's transaction.
///
/// Koha: `C4::Circulation::CanBookBeIssued` and `C4::Circulation::AddIssue`.
pub(crate) fn checkout(
    connection: &Connection,
    (request, actor): (&CheckoutRequest, Option<i64>),
    policy: &CirculationPolicy,
) -> Applied {
    lend(connection, (request, actor), policy, Asked::AtDesk)
}

/// Applies the checkout a self-service terminal asked for: its own choices say what happens
/// with an Item held for or lent to someone else, and a hold that has the Item keeps it
/// (docs/specs/circulation/sip2.md, items 44 and 45).
///
/// Koha: `C4::SIP::ILS::Transaction::Checkout`, which calls `AddIssue` with `cancelreserve` 0.
pub(crate) fn checkout_at_terminal(
    connection: &Connection,
    (request, actor): (&CheckoutRequest, Option<i64>),
    policy: &CirculationPolicy,
) -> Applied {
    let policy = policy.at_terminal();
    lend(connection, (request, actor), &policy, Asked::AtTerminal)
}

/// Applies the checkout a patron asked for on their own device, with the choices of a terminal
/// and, where the library lets them, past a debt they confirmed
/// (docs/specs/circulation/self-service.md, items 18 to 20).
///
/// Koha: `Koha::REST::V1::Checkouts::add`, which lends once the patron confirms.
pub(crate) fn checkout_on_own_device(
    connection: &Connection,
    (request, actor): (&CheckoutRequest, Option<i64>),
    policy: &CirculationPolicy,
) -> Applied {
    let with_debt = policy.own_device_with_debt().value;
    let asked = Asked::OnOwnDevice { with_debt };
    lend(connection, (request, actor), &policy.at_terminal(), asked)
}

/// Where a checkout was asked for.
pub(crate) enum Asked<'a> {
    AtDesk,
    AtTerminal,
    /// On the patron's own device, and whether they may confirm a debt.
    OnOwnDevice {
        with_debt: bool,
    },
    /// It already happened, and is only written down, with the rules it passed over.
    Past(&'a mut Vec<PassedRule>),
}

impl<'a> Asked<'a> {
    /// Whether the patron may confirm a debt, and where the rules passed over go.
    const fn parts(self) -> (bool, Option<&'a mut Vec<PassedRule>>) {
        match self {
            Self::AtDesk | Self::AtTerminal => (false, None),
            Self::OnOwnDevice { with_debt } => (with_debt, None),
            Self::Past(passed) => (false, Some(passed)),
        }
    }
}

/// [`checkout`], or the record of one that already happened.
pub(crate) fn lend(
    connection: &Connection,
    (request, actor): (&CheckoutRequest, Option<i64>),
    policy: &CirculationPolicy,
    asked: Asked<'_>,
) -> Applied {
    let keeps_hold = matches!(asked, Asked::AtTerminal | Asked::OnOwnDevice { .. });
    let Checked {
        rules,
        item,
        scope,
        hold: (hold_item, answered),
        mut check,
        due,
        shortened,
        rental,
        booking,
    } = checked(connection, (request, actor), policy, asked)?;
    let on_site = if item.facts.on_loan == Some(LoanHolder::ThisPatronOnSite) {
        let on_site =
            crate::undo_checkout::on_site(connection, item.id, request.patron, &request.at);
        Some(on_site.map_err(storage)?)
    } else {
        None
    };
    let returned_from = return_first(
        connection,
        (&request.barcode, Some(request.patron)),
        (request.desk, &request.at),
        item.facts.on_loan,
        policy,
    )?;
    let due = shorten(due, shortened, request, &mut check.alerts);
    let agreed = Agreed {
        rules: &rules,
        item: &item,
        branch: scope.branch.unwrap_or(item.holding_branch),
        hold: (&hold_item, answered),
        due: &due,
        rental,
        auto_renew: renews_itself(request, policy, &rules, &scope),
        keeps_hold,
    };
    let (loan, mut before, hold_fee) =
        write_loan(connection, (request, actor), &agreed, policy).map_err(storage)?;
    if let Some((ended, then)) = on_site {
        before.on_site = Some(ended);
        before.holding_branch = then.holding_branch;
        before.stood = then.stood;
    }
    if let Some(booking) = booking {
        crate::bookings::collect(connection, booking, loan.0, &request.at).map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(
        CheckedOut {
            loan,
            barcode: crate::policy::scanned_barcode(connection, &request.barcode)
                .map_err(storage)?
                .into_owned(),
            due,
            alerts: check.alerts,
            before,
            returned_from,
            hold_fee,
            rental,
        },
    )))
}
