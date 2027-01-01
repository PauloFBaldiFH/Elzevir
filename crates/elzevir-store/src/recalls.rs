// SPDX-License-Identifier: GPL-3.0-or-later
//! The hold that asks for a loan to be returned sooner (docs/specs/circulation/recall.md).
//!
//! The request is three columns of the hold: the loan, the moment, and the due date the loan
//! had. It is open while the hold is in the queue and the loan is out, so nothing closes it.

use std::collections::BTreeMap;

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::recalls::{
    AskRecall, LoanId, OpenRecall, RecallCommand, RecallDone, RecallOfHold, RecallPreview,
    RecallRefused, RowRecall,
};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::hold::{HoldId, HoldShelf, QueueState, QueuedHold, ShelvedItem, serves};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::recall::{
    HoldStands, RecallFacts, RecallOrder, RecallRefusal, can_recall, interval, sooner_due,
};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::branch_groups::Joined;
use crate::circulation_rules::read_rules;
use crate::desk_notices::{DeskItem, DeskNotice, queue_desk_notice};
use crate::holds::{hold_patron, instance_items, instance_queue};
use crate::renewals::{Loan, loan_of_item, zoned};
use crate::{CommandFailed, StoreError};

/// Whether the hold `h` has an open recall of the loan `l` (recall.md, item 6).
const OPEN: &str = "h.recall_loan_id = l.id AND h.found IS NULL";

/// SQL that says whether an open recall names the loan `l`.
pub(crate) const ASKED_BACK: &str =
    "EXISTS (SELECT 1 FROM holds h WHERE h.recall_loan_id = l.id AND h.found IS NULL)";

/// Adds the request of a hold (migration 495), when it is not there yet.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    let there = connection
        .prepare("SELECT 1 FROM pragma_table_info('holds') WHERE name = 'recall_loan_id'")?
        .exists([])?;
    if there {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE holds ADD COLUMN recall_loan_id INTEGER;
         ALTER TABLE holds ADD COLUMN recall_asked_at TEXT;
         ALTER TABLE holds ADD COLUMN recall_due_before TEXT;
         CREATE INDEX holds_by_recall ON holds (recall_loan_id)
             WHERE recall_loan_id IS NOT NULL;",
    )
}

/// How many recalls are open.
pub(crate) fn count(connection: &Connection) -> rusqlite::Result<u64> {
    connection.query_row(
        &format!("SELECT count(*) FROM holds h JOIN loans l ON {OPEN}"),
        [],
        |row| Ok(row.get::<_, i64>(0)?.unsigned_abs()),
    )
}

/// Whether an open recall names the loan, so it is not renewed (item 16).
pub(crate) fn recalled(connection: &Connection, loan: i64) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(&format!(
            "SELECT 1 FROM holds h JOIN loans l ON l.id = ?1 WHERE {OPEN}"
        ))?
        .exists([loan])
}

/// Whether a hold in the queue asked for the loan to be returned sooner, so that a late day is
/// charged by the fine of the recalls (item 17a). It holds for the return itself, which ends the
/// loan before the queue answers, and for a loan the loss of its Item ended.
///
/// Koha: `C4::Overdues::CalcFine`, by the recall its nightly run marked `overdue`.
pub(crate) fn asked_back(connection: &Connection, loan: i64) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT 1 FROM holds WHERE recall_loan_id = ?1 AND found IS NULL")?
        .exists([loan])
}

/// What the rules decide, with the loan they decide about.
struct Asked {
    /// Whose hold it is.
    patron: PatronId,
    instance: InstanceId,
    /// Where the hold is picked up.
    pickup: BranchId,
    /// The loan to ask for.
    loan: Loan,
    /// Its sooner due date, when it is sooner.
    sooner: Option<Zoned>,
    /// The holds the one that recalls passes.
    passes: Vec<HoldId>,
}

/// The open recalls of `patron`: all of them, and those on `instance`.
fn open_of(
    connection: &Connection,
    patron: PatronId,
    instance: InstanceId,
) -> rusqlite::Result<(u32, u32)> {
    connection
        .prepare_cached(&format!(
            "SELECT count(*), coalesce(sum(h.instance_id = ?2), 0)
             FROM holds h JOIN loans l ON {OPEN} WHERE h.patron_id = ?1"
        ))?
        .query_row([patron.0, instance.0], |row| Ok((row.get(0)?, row.get(1)?)))
}

/// The Items of the record that the hold could take: whether one is on the shelf, and the loans
/// of the others, but those of the patron who holds and those inside the library.
fn takes(
    connection: &Connection,
    rules: &[CirculationRule],
    (hold, patron): (&QueuedHold, PatronId),
    items: &[ShelvedItem],
    today: Date,
) -> rusqlite::Result<(bool, Vec<Loan>)> {
    let joined = Joined::read(connection, items.iter().map(|shelved| &shelved.item))?;
    let network = joined.network();
    let mut on_shelf = false;
    let mut loans = Vec::new();
    let could = items.iter().filter(|shelved| {
        !shelved.kept_damaged
            && hold.item.is_none_or(|item| item == shelved.item.id)
            && serves(rules, &network, hold, &shelved.item)
    });
    for shelved in could {
        match shelved.shelf {
            HoldShelf::OnShelf => on_shelf = true,
            HoldShelf::OutOfCirculation => {}
            HoldShelf::Out => loans.extend(
                loan_of_item(connection, shelved.item.id.0, today)?
                    .filter(|loan| loan.patron != patron && !loan.on_site),
            ),
        }
    }
    Ok((on_shelf, loans))
}

/// The loan to ask for: the one due first among those no other hold asked for, or among all of
/// them when every one was (item 5).
///
/// Koha: `Koha::Recall::checkout`, which takes the one due first each time.
pub(crate) fn first_due(
    connection: &Connection,
    loans: Vec<Loan>,
) -> rusqlite::Result<Option<Loan>> {
    let mut best: Option<((bool, Zoned, i64), Loan)> = None;
    for loan in loans {
        let key = (recalled(connection, loan.id)?, loan.due.clone(), loan.id);
        if best.as_ref().is_none_or(|(first, _)| key < *first) {
            best = Some((key, loan));
        }
    }
    Ok(best.map(|(_, loan)| loan))
}

/// The holds before `hold` in the queue.
fn before<'a>(
    queue: &'a [QueuedHold],
    hold: &'a QueuedHold,
) -> impl Iterator<Item = &'a QueuedHold> {
    queue.iter().filter(|other| {
        !matches!(other.state, QueueState::Found(_))
            && (other.priority, other.id) < (hold.priority, hold.id)
    })
}

/// How many holds before `hold` want the book now and asked for no loan (item 8).
fn ahead(
    connection: &Connection,
    queue: &[QueuedHold],
    hold: &QueuedHold,
) -> rusqlite::Result<u32> {
    let mut asked = connection.prepare_cached(&format!(
        "SELECT 1 FROM holds h JOIN loans l ON {OPEN} WHERE h.id = ?1"
    ))?;
    let mut waiting = 0;
    for other in before(queue, hold).filter(|other| other.state == QueueState::Queued) {
        waiting += u32::from(!asked.exists([other.id.0])?);
    }
    Ok(waiting)
}

/// Decides the recall of `hold` at `now`.
fn decide(
    connection: &Connection,
    hold: HoldId,
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Result<Asked, RecallRefusal>> {
    let Some((patron, instance)) = connection
        .query_row(
            "SELECT patron_id, instance_id FROM holds WHERE id = ?1 AND found IS NULL",
            [hold.0],
            |row| Ok((PatronId(row.get(0)?), InstanceId(row.get(1)?))),
        )
        .optional()?
    else {
        return Ok(Err(RecallRefusal::NotInQueue));
    };
    let today = now.date();
    let queue = instance_queue(connection, instance.0, (today, policy))?;
    let (Some(waiting), Some(who)) = (
        queue.iter().find(|queued| queued.id == hold),
        hold_patron(connection, patron, (today, policy))?,
    ) else {
        return Ok(Err(RecallRefusal::NotInQueue));
    };
    let rules = read_rules(connection)?;
    let mut items = instance_items(connection, instance.0, (today, policy))?;
    crate::hold_volumes::keep_answering(connection, hold, &mut items)?;
    let (on_shelf, loans) = takes(connection, &rules, (waiting, patron), &items, today)?;
    let loan = first_due(connection, loans)?;
    let (open, open_on_record) = open_of(connection, patron, instance)?;
    let ahead = ahead(connection, &queue, waiting)?;
    // With nothing on loan the rules are those of the first Item: only the reason depends on
    // them.
    let of = loan
        .as_ref()
        .and_then(|loan| items.iter().find(|shelved| shelved.item.id == loan.item))
        .or(items.first());
    let Some(of) = of else {
        return Ok(Err(RecallRefusal::NothingOnLoan));
    };
    let facts = RecallFacts {
        rules: &rules,
        at: RuleScopeKey {
            branch: Some(waiting.rules_of.branch(of.item.home, who.branch)),
            category: Some(who.category),
            policy: Some(of.item.policy),
        },
        hold: match waiting.state {
            QueueState::Queued => HoldStands::Behind(ahead),
            _ => HoldStands::NotNow,
        },
        open,
        open_on_record,
        on_shelf,
        on_loan: loan.is_some(),
        recalled: loan
            .as_ref()
            .map_or(Ok(false), |loan| asked_by(connection, hold, loan.id))?,
    };
    if let Err(refusal) = can_recall(&facts, order(policy)) {
        return Ok(Err(refusal));
    }
    let Some(loan) = loan else {
        return Ok(Err(RecallRefusal::NothingOnLoan));
    };
    // The interval is read where the hold is picked up, for who has the Item (item 13).
    let Some(borrower) = hold_patron(connection, loan.patron, (today, policy))? else {
        return Ok(Err(RecallRefusal::NothingOnLoan));
    };
    let days = interval(
        &rules,
        &RuleScopeKey {
            branch: Some(waiting.pickup),
            category: Some(borrower.category),
            policy: Some(of.item.policy),
        },
    );
    Ok(Ok(Asked {
        patron,
        instance,
        pickup: waiting.pickup,
        sooner: sooner_due(now, &loan.due, days),
        loan,
        passes: match order(policy) {
            RecallOrder::FirstRecalls => Vec::new(),
            RecallOrder::RecallGoesFirst => before(&queue, waiting).map(|other| other.id).collect(),
        },
    }))
}

const fn order(policy: &CirculationPolicy) -> RecallOrder {
    if policy.recall_goes_first().value {
        RecallOrder::RecallGoesFirst
    } else {
        RecallOrder::FirstRecalls
    }
}

/// Whether this hold asked for this loan.
fn asked_by(connection: &Connection, hold: HoldId, loan: i64) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT 1 FROM holds WHERE id = ?1 AND recall_loan_id = ?2 AND found IS NULL",
        )?
        .exists([hold.0, loan])
}

/// What a recall of `hold` would do at `now` (item 19).
fn preview(
    connection: &Connection,
    hold: HoldId,
    at: (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Result<RecallPreview, RecallRefusal>> {
    let asked = match decide(connection, hold, at)? {
        Ok(asked) => asked,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let (title, barcode) = connection.query_row(
        "SELECT n.title, coalesce(i.barcode, '') FROM items i
         JOIN instances n ON n.id = i.instance_id WHERE i.id = ?1",
        [asked.loan.item.0],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(Ok(RecallPreview {
        hold,
        title,
        instance: asked.instance,
        barcode,
        loan: LoanId(asked.loan.id),
        due: asked.loan.due,
        sooner: asked.sooner,
        passes: asked.passes.len(),
    }))
}

/// The open recalls, or the one of `hold`.
fn read_open(connection: &Connection, hold: Option<HoldId>) -> rusqlite::Result<Vec<OpenRecall>> {
    connection
        .prepare_cached(&format!(
            "SELECT h.id, l.id, n.title, n.id, coalesce(i.barcode, ''), l.due,
                    h.recall_due_before, h.recall_asked_at
             FROM holds h JOIN loans l ON {OPEN}
                          JOIN items i ON i.id = l.item_id
                          JOIN instances n ON n.id = i.instance_id
             WHERE ?1 IS NULL OR h.id = ?1"
        ))?
        .query_map([hold.map(|hold| hold.0)], |row| {
            let moment = |column| zoned(&row.get::<_, String>(column)?, column);
            Ok(OpenRecall {
                hold: HoldId(row.get(0)?),
                loan: LoanId(row.get(1)?),
                title: row.get(2)?,
                instance: InstanceId(row.get(3)?),
                barcode: row.get(4)?,
                due: moment(5)?,
                before: moment(6)?,
                asked_at: moment(7)?,
            })
        })?
        .collect()
}

/// Every open recall, by the due date of the loan (item 22).
pub(crate) fn open(connection: &Connection) -> rusqlite::Result<Vec<OpenRecall>> {
    let mut found = read_open(connection, None)?;
    // The texts of two moments compare only at one offset.
    found.sort_by(|a, b| (&a.due, a.hold).cmp(&(&b.due, b.hold)));
    Ok(found)
}

/// What the page of a hold says of its recall; `None` when there is no such hold.
pub(crate) fn of_hold(
    connection: &Connection,
    hold: HoldId,
    at: (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<RecallOfHold>> {
    if let Some(open) = read_open(connection, Some(hold))?.pop() {
        return Ok(Some(RecallOfHold::Open(open)));
    }
    let Some((title, instance)) = connection
        .query_row(
            "SELECT n.title, n.id FROM holds h JOIN instances n ON n.id = h.instance_id
             WHERE h.id = ?1",
            [hold.0],
            |row| Ok((row.get(0)?, InstanceId(row.get(1)?))),
        )
        .optional()?
    else {
        return Ok(None);
    };
    Ok(Some(match preview(connection, hold, at)? {
        Ok(possible) => RecallOfHold::Possible(possible),
        Err(refusal) => RecallOfHold::Refused {
            title,
            instance,
            refusal,
        },
    }))
}

/// The holds of the queue of `instance` that asked for a loan, and those whose turn to ask came
/// while an Item is out.
pub(crate) fn of_queue(
    connection: &Connection,
    instance: InstanceId,
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<BTreeMap<HoldId, RowRecall>> {
    let out = instance_items(connection, instance.0, (today, policy))?
        .iter()
        .any(|shelved| shelved.shelf == HoldShelf::Out);
    let mut queue = instance_queue(connection, instance.0, (today, policy))?;
    queue.sort_by_key(|hold| (hold.priority, hold.id));
    let mut found = BTreeMap::new();
    let mut turn = true;
    for hold in queue {
        if let Some(open) = read_open(connection, Some(hold.id))?.pop() {
            found.insert(hold.id, RowRecall::Asked(open.due));
        } else if hold.state == QueueState::Queued {
            if out && turn {
                found.insert(hold.id, RowRecall::Offered);
            }
            turn = policy.recall_goes_first().value;
        }
    }
    Ok(found)
}

/// Whether `hold` is of `patron`.
pub(crate) fn is_of(
    connection: &Connection,
    hold: HoldId,
    patron: PatronId,
) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT 1 FROM holds WHERE id = ?1 AND patron_id = ?2")?
        .exists([hold.0, patron.0])
}

/// The holds of `patron` that asked for a loan back, or that the rules let ask (item 32).
pub(crate) fn of_patron(
    connection: &Connection,
    patron: PatronId,
    at: (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<BTreeMap<HoldId, RowRecall>> {
    let holds = connection
        .prepare_cached("SELECT id FROM holds WHERE patron_id = ?1 AND found IS NULL")?
        .query_map([patron.0], |row| Ok(HoldId(row.get(0)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut found = BTreeMap::new();
    for hold in holds {
        if let Some(open) = read_open(connection, Some(hold))?.pop() {
            found.insert(hold, RowRecall::Asked(open.due));
        } else if decide(connection, hold, at)?.is_ok() {
            found.insert(hold, RowRecall::Offered);
        }
    }
    Ok(found)
}

/// The due date the loan had before the first open recall that names it.
pub(crate) fn due_before(connection: &Connection, loan: i64) -> rusqlite::Result<Option<Zoned>> {
    connection
        .prepare_cached(&format!(
            "SELECT h.recall_due_before FROM holds h JOIN loans l ON {OPEN}
             WHERE l.id = ?1 ORDER BY julianday(h.recall_asked_at), h.id LIMIT 1"
        ))?
        .query_row([loan], |row| zoned(&row.get::<_, String>(0)?, 0))
        .optional()
}

fn refused(refusal: impl Into<RecallRefused>) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Recall(
        refusal.into(),
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies a write about recalls inside the writer's transaction.
pub(crate) fn apply(
    connection: &Connection,
    command: &RecallCommand,
    policy: &CirculationPolicy,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    // A patron asks only for their own hold.
    if let Some(patron) = command.by_patron()
        && !is_of(connection, command.hold(), patron).map_err(storage)?
    {
        return Err(refused(RecallRefusal::NotInQueue));
    }
    let done = match command {
        RecallCommand::Ask(asked) => ask(connection, asked, policy)?,
        RecallCommand::Withdraw(hold) | RecallCommand::OwnWithdraw { hold, .. } => {
            withdraw(connection, *hold)
                .map_err(storage)?
                .ok_or_else(|| refused(RecallRefused::NoRecall))?
        }
    };
    Ok(WriteOutput::Circulation(CirculationOutput::Recalled(
        Box::new(done),
    )))
}

/// Koha: `Koha::Recalls::add_recall`.
fn ask(
    connection: &Connection,
    request: &AskRecall,
    policy: &CirculationPolicy,
) -> Result<RecallDone, CommandFailed<WriteRefusal>> {
    let asked = decide(connection, request.hold, (&request.at, policy))
        .map_err(storage)?
        .map_err(refused)?;
    if request.loan != LoanId(asked.loan.id) || request.due != asked.loan.due {
        return Err(refused(RecallRefused::Changed));
    }
    connection
        .execute(
            "UPDATE holds SET recall_loan_id = ?2, recall_asked_at = ?3, recall_due_before = ?4
             WHERE id = ?1",
            params![
                request.hold.0,
                asked.loan.id,
                request.at.to_string(),
                asked.loan.due.to_string()
            ],
        )
        .map_err(storage)?;
    if let Some(sooner) = &asked.sooner {
        connection
            .execute(
                "UPDATE loans SET due = ?2 WHERE id = ?1",
                params![asked.loan.id, sooner.to_string()],
            )
            .map_err(storage)?;
    }
    if !asked.passes.is_empty() {
        to_front(connection, asked.instance, request.hold).map_err(storage)?;
    }
    let due = asked
        .sooner
        .clone()
        .unwrap_or_else(|| asked.loan.due.clone());
    let told = tell_borrower(connection, &asked, &due, &request.at).map_err(storage)?;
    Ok(RecallDone {
        patron: asked.patron,
        borrower: asked.loan.patron,
        item: asked.loan.item,
        before: asked.loan.due,
        due,
        passed: asked.passes,
        told,
    })
}

/// Queues the message to whoever has the Item, from the pickup branch of the hold, with the
/// date the loan has now, also when it did not change (item 28). Says whether one will go.
///
/// Koha: `Koha::Recalls::add_recall`, letter `RETURN_RECALLED_ITEM`.
fn tell_borrower(
    connection: &Connection,
    asked: &Asked,
    due: &Zoned,
    at: &Zoned,
) -> rusqlite::Result<bool> {
    let due = due.to_string();
    let item = DeskItem {
        item: asked.loan.item.0,
        due: Some(&due),
    };
    queue_desk_notice(
        connection,
        DeskNotice::AskedBack,
        asked.loan.patron,
        asked.pickup,
        &item,
        at,
    )
}

/// Puts the hold before every other of its queue, which keep their order (item 9).
fn to_front(connection: &Connection, instance: InstanceId, hold: HoldId) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE holds SET priority = 0 WHERE id = ?1 AND found IS NULL",
        [hold.0],
    )?;
    crate::holds::fix_priority(connection, instance.0)
}

/// Takes the open recall of the hold back; `None` when it has none.
///
/// Koha: `Koha::Recall::set_cancelled`, which gives no day back.
fn withdraw(connection: &Connection, hold: HoldId) -> rusqlite::Result<Option<RecallDone>> {
    let done = connection
        .query_row(
            &format!(
                "SELECT h.patron_id, l.patron_id, l.item_id, h.recall_due_before, l.due
                 FROM holds h JOIN loans l ON {OPEN} WHERE h.id = ?1"
            ),
            [hold.0],
            |row| {
                Ok(RecallDone {
                    patron: PatronId(row.get(0)?),
                    borrower: PatronId(row.get(1)?),
                    item: ItemId(row.get(2)?),
                    before: zoned(&row.get::<_, String>(3)?, 3)?,
                    due: zoned(&row.get::<_, String>(4)?, 4)?,
                    passed: Vec::new(),
                    told: false,
                })
            },
        )
        .optional()?;
    if done.is_some() {
        connection.execute(
            "UPDATE holds SET recall_loan_id = NULL, recall_asked_at = NULL,
                              recall_due_before = NULL WHERE id = ?1",
            [hold.0],
        )?;
    }
    Ok(done)
}
