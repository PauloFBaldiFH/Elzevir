// SPDX-License-Identifier: GPL-3.0-or-later
//! What the desks did while the server was out, on SQLite
//! (docs/specs/circulation/offline.md, items 17 to 26).

mod evidence;
mod pages;
mod port;

use elzevir_app::accounts::PaymentRequest;
use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, ReturnDate};
use elzevir_app::offline::{
    ActKind, ApplyLine, IDENTITY_DAYS, LineResult, LineState, MAX_DISCARD_CHARS, OfflineCommand,
    OfflineFileId, OfflineLineId, OfflineOutput, OfflineRefusal, PassedRule, ReceivedFile,
    SentFile, WaitReason, act_kind, fingerprint, joined,
};
use elzevir_domain::account::PaymentKind;
use elzevir_domain::catalog::{ItemId, Money};
use elzevir_domain::hold::HoldMatch;
use elzevir_domain::offline::OfflineAct;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::{CirculationPolicy, Resolved};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: OfflineRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Offline(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

fn savepoint(connection: &Connection, sql: &str) -> Result<(), Failed> {
    connection.execute_batch(sql).map_err(storage)
}

/// Applies one command inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &OfflineCommand) -> Result<WriteOutput, Failed> {
    let output = match command {
        OfflineCommand::Receive(file) => OfflineOutput::Received(receive(tx, file)?),
        OfflineCommand::Apply(asked) => OfflineOutput::Line(settle(tx, asked)?),
        OfflineCommand::Discard {
            line, reason, at, ..
        } => {
            discard(tx, *line, (reason, at))?;
            OfflineOutput::Discarded
        }
    };
    Ok(WriteOutput::Offline(output))
}

/// Keeps the lines the library does not have. The unique key on the identity is what makes a
/// file sent again harmless (item 17).
fn receive(tx: &WriteTx<'_>, file: &SentFile) -> Result<ReceivedFile, Failed> {
    let connection = tx.connection();
    let known = connection
        .prepare_cached("SELECT 1 FROM branches WHERE id = ?1")
        .and_then(|mut query| query.exists([file.branch.0]))
        .map_err(storage)?;
    if !known {
        return Err(refused(OfflineRefusal::UnknownBranch));
    }
    keep(tx, file).map_err(storage)
}

fn keep(tx: &WriteTx<'_>, file: &SentFile) -> rusqlite::Result<ReceivedFile> {
    let connection = tx.connection();
    let sent_before = connection
        .prepare_cached("SELECT sent_at FROM offline_files WHERE digest = ?1 ORDER BY id DESC")?
        .query_row([&file.digest], |row| row.get(0))
        .optional()?;
    let count = |lines: usize| i64::try_from(lines).unwrap_or(i64::MAX);
    connection.execute_cached(
        "INSERT INTO offline_files (branch_id, sent_by, sent_at, digest, lines_read, lines_new,
                                    unread)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
        params![
            file.branch.0,
            tx.actor(),
            file.at.to_string(),
            file.digest,
            count(file.lines.len()),
            count(file.unread)
        ],
    )?;
    let id = connection.last_insert_rowid();
    let mut new = 0;
    for identity in &file.lines {
        let (card, barcode, amount) = match &identity.line.act {
            OfflineAct::Checkout { card, barcode } => (card.as_str(), barcode.as_str(), None),
            OfflineAct::Return { barcode } => ("", barcode.as_str(), None),
            OfflineAct::Payment { card, amount } => (card.as_str(), "", Some(amount.0)),
        };
        new += connection.execute_cached(
            "INSERT INTO offline_lines (file_id, identity, branch_id, made_at, act, card, barcode,
                                        amount, is_repeat)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (identity) DO NOTHING",
            params![
                id,
                fingerprint(identity),
                identity.branch.0,
                identity.line.at.to_string(),
                act_kind(&identity.line.act).as_str(),
                card,
                barcode,
                amount,
                identity.is_repeat()
            ],
        )?;
    }
    connection.execute_cached(
        "UPDATE offline_files SET lines_new = ?2 WHERE id = ?1",
        params![id, count(new)],
    )?;
    Ok(ReceivedFile {
        file: OfflineFileId(id),
        new,
        known: file.lines.len() - new,
        sent_before,
    })
}

/// A line as it is kept.
struct Kept {
    card: String,
    is_repeat: bool,
    state: LineState,
}

fn kept(connection: &Connection, line: OfflineLineId) -> Result<Kept, Failed> {
    connection
        .prepare_cached(
            "SELECT coalesce(card, ''), is_repeat, state FROM offline_lines WHERE id = ?1",
        )
        .and_then(|mut query| {
            query
                .query_row([line.0], |row| {
                    let state: String = row.get(2)?;
                    Ok(Kept {
                        card: row.get(0)?,
                        is_repeat: row.get(1)?,
                        state: LineState::parse(&state).unwrap_or(LineState::Discarded),
                    })
                })
                .optional()
        })
        .map_err(storage)?
        .ok_or_else(|| refused(OfflineRefusal::UnknownLine))
}

fn discard(
    tx: &WriteTx<'_>,
    line: OfflineLineId,
    (reason, at): (&str, &Zoned),
) -> Result<(), Failed> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > MAX_DISCARD_CHARS {
        return Err(refused(OfflineRefusal::Reason));
    }
    if kept(tx.connection(), line)?.state != LineState::Waiting {
        return Err(refused(OfflineRefusal::Settled));
    }
    tx.connection()
        .execute_cached(
            "UPDATE offline_lines SET state = 'discarded', reason = ?2, settled_by = ?3,
                                      settled_at = ?4 WHERE id = ?1",
            params![line.0, reason, tx.actor(), at.to_string()],
        )
        .map_err(storage)?;
    Ok(())
}

/// What a line comes to.
enum Verdict {
    /// It waits for a person.
    Waits(Vec<WaitReason>),
    /// The library already had it.
    Known(LineResult),
    /// It was applied.
    Applied(LineResult),
}

/// Settles one line and marks it in the same transaction, so that a stop halfway leaves it
/// either whole or untouched (item 18).
fn settle(tx: &WriteTx<'_>, asked: &ApplyLine) -> Result<LineResult, Failed> {
    let connection = tx.connection();
    let line = kept(connection, asked.line)?;
    let by_a_person = asked.card.is_some() || !asked.accepted.is_empty();
    match line.state {
        LineState::Received | LineState::Waiting => {}
        // Two people sent the same file at once, or it was decided meanwhile.
        _ if by_a_person => return Err(refused(OfflineRefusal::Settled)),
        _ => return Ok(LineResult::default()),
    }
    let policy = tx.circulation_policy()?;
    let card = asked.card.as_deref().unwrap_or(&line.card);
    savepoint(connection, "SAVEPOINT offline_line")?;
    let verdict = match act(tx, asked, (card, line.is_repeat), &policy) {
        Ok(verdict) => {
            savepoint(connection, "RELEASE offline_line")?;
            verdict
        }
        // The desk's own command refused it. What it wrote before goes back, and a person
        // sees the line.
        Err(CommandFailed::Rejected(_)) => {
            savepoint(connection, "ROLLBACK TO offline_line; RELEASE offline_line")?;
            Verdict::Waits(vec![WaitReason::Refused])
        }
        Err(failed) => return Err(failed),
    };
    let result = match verdict {
        Verdict::Waits(waits) => LineResult {
            state: Some(LineState::Waiting),
            waits,
            ..LineResult::default()
        },
        Verdict::Known(result) => LineResult {
            state: Some(LineState::Known),
            ..result
        },
        Verdict::Applied(result) => LineResult {
            state: Some(LineState::Applied),
            ..result
        },
    };
    mark(tx, asked, card, &result).map_err(storage)?;
    Ok(result)
}

/// Writes what became of the line. Once it is settled the card goes: the patron's number says
/// who it was for as long as the library keeps that (item 26).
fn mark(
    tx: &WriteTx<'_>,
    asked: &ApplyLine,
    card: &str,
    result: &LineResult,
) -> rusqlite::Result<()> {
    let waits = result.state == Some(LineState::Waiting);
    tx.connection().execute_cached(
        "UPDATE offline_lines
         SET state = ?2, waits = ?3, passed = ?4, patron_id = ?5, item_id = ?6, loan_id = ?7,
             credit_id = ?8, card = ?9, barcode = ?10, settled_by = ?11, settled_at = ?12
         WHERE id = ?1",
        params![
            asked.line.0,
            result.state.map(LineState::as_str),
            joined(&result.waits, WaitReason::as_str),
            joined(&result.passed, PassedRule::as_str),
            result.patron.map(|patron| patron.0),
            result.item.map(|item| item.0),
            result.loan.map(|loan| loan.0),
            result.credit.map(|credit| credit.0),
            waits.then_some(card),
            asked.barcode,
            tx.actor().filter(|_| !waits),
            (!waits).then(|| asked.at.to_string())
        ],
    )?;
    Ok(())
}

fn act(
    tx: &WriteTx<'_>,
    asked: &ApplyLine,
    (card, is_repeat): (&str, bool),
    policy: &CirculationPolicy,
) -> Result<Verdict, Failed> {
    let connection = tx.connection();
    let mut waits = Vec::new();
    let age = asked
        .at
        .date()
        .since(asked.moment.date())
        .map_or(0, |span| span.get_days());
    if asked.moment > asked.at {
        waits.push(WaitReason::Future);
    } else if i64::from(age) > oldest(policy) {
        waits.push(WaitReason::TooOld);
    }
    // The same checkout or return written twice is done once (item 4).
    if is_repeat && asked.act != ActKind::Payment {
        return Ok(Verdict::Known(LineResult::default()));
    }
    match asked.act {
        ActKind::Checkout => {
            let patron = evidence::patron(connection, card).map_err(storage)?;
            checkout(tx, asked, patron, (waits, policy))
        }
        ActKind::Return => take_back(connection, asked, (waits, policy)),
        ActKind::Payment => {
            if is_repeat {
                waits.push(WaitReason::Repeat);
            }
            if !policy.offline_payments().value {
                waits.push(WaitReason::PaymentsOff);
            }
            let patron = evidence::patron(connection, card).map_err(storage)?;
            pay(connection, asked, patron, (waits, policy))
        }
    }
}

/// How many days old a line may be without waiting (item 36): never past the time its
/// identity is kept, or the same line sent again would be a new one.
fn oldest(policy: &CirculationPolicy) -> i64 {
    i64::from(policy.offline_oldest_days().value.min(IDENTITY_DAYS))
}

/// The reasons that nobody accepted.
fn still(waits: Vec<WaitReason>, asked: &ApplyLine) -> Vec<WaitReason> {
    waits
        .into_iter()
        .filter(|why| !(why.can_be_accepted() && asked.accepted.contains(why)))
        .collect()
}

/// Records a checkout that already happened (items 19 to 23).
///
/// Koha: `C4::Circulation::ProcessOfflineIssue`, which renews, takes a newer loan back, and
/// takes away what was set aside for somebody else.
fn checkout(
    tx: &WriteTx<'_>,
    asked: &ApplyLine,
    patron: Option<PatronId>,
    (mut waits, policy): (Vec<WaitReason>, &CirculationPolicy),
) -> Result<Verdict, Failed> {
    let connection = tx.connection();
    let day = asked.moment.date();
    let item = crate::loans::find_item(connection, &asked.barcode, day).map_err(storage)?;
    if patron.is_none() {
        waits.push(WaitReason::UnknownCard);
    }
    if item.is_none() {
        waits.push(WaitReason::UnknownBarcode);
    }
    let (Some(patron), Some(item)) = (patron, item) else {
        return Ok(Verdict::Waits(waits));
    };
    let loan = evidence::loan(connection, item.id).map_err(storage)?;
    if let Some(loan) = &loan
        && loan.patron == patron
    {
        if loan.issued.datetime() == asked.moment.datetime() {
            return Ok(Verdict::Known(LineResult {
                patron: Some(patron),
                item: Some(ItemId(item.id)),
                loan: Some(loan.id),
                ..LineResult::default()
            }));
        }
        waits.push(WaitReason::SamePatron);
    } else if loan.is_some_and(|loan| loan.after(&asked.moment)) {
        waits.push(WaitReason::LentSince);
    } else if evidence::seen_since(connection, item.id, &asked.moment).map_err(storage)? {
        waits.push(WaitReason::SeenSince);
    }
    let rules = crate::circulation_rules::read_rules(connection).map_err(storage)?;
    let (_, answered) =
        crate::loans::item_hold(connection, (&rules, asked.moment.date(), policy), &item)
            .map_err(storage)?;
    let aside = answered
        .filter(|hold| hold.patron != patron && !matches!(hold.found, HoldMatch::Reserved(_)));
    if aside.is_some() {
        waits.push(WaitReason::SetAside);
    }
    let waits = still(waits, asked);
    if !waits.is_empty() {
        return Ok(Verdict::Waits(waits));
    }
    if let Some(hold) = aside {
        // Whoever it was set aside for goes back to the queue, as in Koha.
        let hold = (hold.found.hold(), item.instance);
        crate::holds::back_to_queue(connection, hold, policy).map_err(storage)?;
    }
    let request = CheckoutRequest {
        patron,
        barcode: asked.barcode.clone(),
        desk: asked.desk,
        on_site: false,
        confirmed: true,
        exception: None,
        // The patron left knowing the ordinary period.
        keep_loan_period: true,
        chosen_due: None,
        automatic_renewal: false,
        later_in_list: false,
        at: asked.moment.clone(),
    };
    let mut passed = Vec::new();
    let lent = crate::loans::lend(
        connection,
        (&request, tx.actor()),
        policy,
        crate::loans::Asked::Past(&mut passed),
    )?;
    let WriteOutput::Circulation(CirculationOutput::CheckedOut(lent)) = lent else {
        return Ok(Verdict::Waits(vec![WaitReason::Refused]));
    };
    Ok(Verdict::Applied(LineResult {
        passed,
        patron: Some(patron),
        item: Some(ItemId(item.id)),
        loan: Some(lent.loan),
        returned_from: lent.returned_from,
        hold: lent.before.hold.map(|hold| hold.id),
        ..LineResult::default()
    }))
}

/// Takes an Item back at the line's moment. The loan ends and its fine counts then; what the
/// Item does next, such as waiting on the hold shelf, begins now (item 24).
fn take_back(
    connection: &Connection,
    asked: &ApplyLine,
    (mut waits, policy): (Vec<WaitReason>, &CirculationPolicy),
) -> Result<Verdict, Failed> {
    let day = asked.moment.date();
    let Some(item) = crate::loans::find_item(connection, &asked.barcode, day).map_err(storage)?
    else {
        waits.push(WaitReason::UnknownBarcode);
        return Ok(Verdict::Waits(waits));
    };
    let loan = evidence::loan(connection, item.id).map_err(storage)?;
    if loan.as_ref().is_some_and(|loan| loan.after(&asked.moment)) {
        waits.push(WaitReason::LentSince);
    }
    let waits = still(waits, asked);
    if !waits.is_empty() {
        return Ok(Verdict::Waits(waits));
    }
    let seen = LineResult {
        item: Some(ItemId(item.id)),
        ..LineResult::default()
    };
    if loan.is_none()
        && evidence::seen_since(connection, item.id, &asked.moment).map_err(storage)?
    {
        // It came back, and the library has seen it since: nothing is left to do.
        return Ok(Verdict::Known(seen));
    }
    let request = CheckinRequest {
        barcode: asked.barcode.clone(),
        desk: asked.desk,
        at: asked.at.clone(),
        returned: Some(ReturnDate::Given(asked.moment.clone())),
        at_desk: false,
        parts_checked: true,
        fill_hold: true,
        branch_desk: None,
    };
    let elsewhere = policy.return_at().value.refused(item.places(), asked.desk);
    // The Item is back whatever the library blocks at the desk.
    let settings = policy.checkin().of_the_past();
    let back = crate::returns::checkin_with(connection, &request, (policy, settings))?;
    let WriteOutput::Circulation(CirculationOutput::CheckedIn(back)) = back else {
        return Ok(Verdict::Waits(vec![WaitReason::Refused]));
    };
    Ok(Verdict::Applied(LineResult {
        passed: [
            (back.withdrawn && policy.checkin().block_withdrawn).then_some(PassedRule::Withdrawn),
            elsewhere.map(|_| PassedRule::ReturnElsewhere),
        ]
        .into_iter()
        .flatten()
        .collect(),
        patron: back.patron,
        loan: loan.map(|loan| loan.id),
        hold: back.hold.map(|hold| hold.found.hold()),
        ..seen
    }))
}

/// Pays what the patron owed (item 21e). Once a person accepts it, a payment of more than is
/// owed pays all that is.
///
/// Koha: `C4::Circulation::ProcessOfflinePayment`.
fn pay(
    connection: &Connection,
    asked: &ApplyLine,
    patron: Option<PatronId>,
    (mut waits, policy): (Vec<WaitReason>, &CirculationPolicy),
) -> Result<Verdict, Failed> {
    let Some(patron) = patron else {
        waits.push(WaitReason::UnknownCard);
        return Ok(Verdict::Waits(waits));
    };
    let owed: i64 = crate::accounts::owing(connection, patron, &[])
        .map_err(storage)?
        .unwrap_or_default()
        .iter()
        .map(|(_, owed)| owed.0)
        .sum();
    let amount = asked.amount.unwrap_or(Money(0));
    if amount.0 > owed {
        waits.push(WaitReason::OverDebt);
    }
    let mut waits = still(waits, asked);
    if waits.is_empty() && owed == 0 {
        waits.push(WaitReason::OverDebt);
    }
    if !waits.is_empty() {
        return Ok(Verdict::Waits(waits));
    }
    let request = PaymentRequest {
        patron,
        kind: PaymentKind::Payment,
        amount: Money(amount.0.min(owed)),
        lines: Vec::new(),
        desk: asked.desk,
        at: asked.moment.clone(),
        method: None,
        send: None,
        register: None,
        terminal: None,
    };
    let required = policy.require_payment_method();
    let not_required = Resolved {
        value: false,
        source: required.source,
    };
    let paid = crate::accounts::receive_payment(
        connection,
        &request,
        policy,
        (not_required, crate::cash::lines::Demand::Nothing),
    )?;
    let WriteOutput::Circulation(CirculationOutput::Paid(paid)) = paid else {
        return Ok(Verdict::Waits(vec![WaitReason::Refused]));
    };
    Ok(Verdict::Applied(LineResult {
        passed: if required.value {
            vec![PassedRule::PaymentMethod]
        } else {
            Vec::new()
        },
        patron: Some(patron),
        credit: Some(paid.credit),
        ..LineResult::default()
    }))
}

/// Takes the patron off the lines whose loan has ended, of one patron who asked for it or, in
/// the daily run, of those who keep no reading history and of any loan ended before `cutoff`
/// (item 26). How many lines.
pub(crate) fn forget(
    connection: &Connection,
    patron: Option<PatronId>,
    cutoff: Option<&str>,
) -> rusqlite::Result<usize> {
    connection.execute_cached(
        "UPDATE offline_lines SET patron_id = NULL
         WHERE patron_id IS NOT NULL AND act <> 'payment'
           AND NOT EXISTS (SELECT 1 FROM loans l WHERE l.id = offline_lines.loan_id)
           AND CASE WHEN ?1 IS NOT NULL THEN patron_id = ?1
               ELSE NOT EXISTS (SELECT 1 FROM patrons p WHERE p.id = offline_lines.patron_id
                                AND p.reading_history = 1 AND p.anonymized_at IS NULL)
                    OR (?2 IS NOT NULL AND substr(made_at, 1, 10) < ?2) END",
        params![patron.map(|patron| patron.0), cutoff],
    )
}

/// Takes the identity, and the card of a discarded line, off the lines too old to be applied
/// without a person (item 26).
pub(crate) fn forget_identities(connection: &Connection, today: Date) -> rusqlite::Result<()> {
    if let Some(cutoff) = crate::patron_retention::before(today, IDENTITY_DAYS) {
        connection.execute_cached(
            "UPDATE offline_lines SET identity = NULL, card = NULL
             WHERE identity IS NOT NULL AND state IN ('applied', 'known', 'discarded')
               AND substr(made_at, 1, 10) < ?1",
            [cutoff],
        )?;
    }
    Ok(())
}

/// Takes the cards of a patron who is erased off the lines that nobody applied, which name no
/// patron: one that waits becomes a line without a card (item 26).
pub(crate) fn forget_cards<'a>(
    connection: &Connection,
    cards: impl Iterator<Item = &'a String>,
) -> rusqlite::Result<()> {
    for card in cards {
        connection.execute_cached(
            "UPDATE offline_lines SET card = NULL WHERE card = ?1",
            [card],
        )?;
    }
    Ok(())
}
