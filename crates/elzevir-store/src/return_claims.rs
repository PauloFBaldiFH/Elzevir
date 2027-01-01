// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.claim_returned` and `circ.settle_return_claim`: what patrons say they already
//! returned, and how each claim ends (docs/specs/circulation/return-claims.md).
//!
//! Whatever finds a lost Item goes through [`crate::lost_found::found`], and whatever gives
//! one up through [`crate::item_status`]; both settle the open claim here, so a claim never
//! stays open on an Item in hand.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_rules::{CirculationDeskError, CirculationOutput, CirculationRefusal};
use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::item_status::{ItemStatusRefusal, LostFound, MAX_STATUS_NUMBER};
use elzevir_app::loans::LoanId;
use elzevir_app::return_claims::{
    ClaimChoices, ClaimDone, ClaimSettlement, ClaimableLoan, ClaimedBook, ClaimsDue,
    LOOKED_FOR_PER_PAGE, LookedFor, LookedForPage, MakeClaim, ReturnClaim, ReturnClaimCommand,
    ReturnClaimId, ReturnClaimReader, ReturnClaimRefusal, SettleClaim, TERM_LOST_STATUS,
};
use elzevir_domain::account::OverdueStatus;
use elzevir_domain::catalog::{BranchId, ItemId, Money, PolicyId};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::return_claim::{
    ClaimOutcome, ClaimRefusal, ClaimedLoan, claim, past_keeping, term_over,
};
use elzevir_domain::shelf_order::{ShelfMark, ShelfScheme};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::accounts::{LoanOfFine, OverdueLoan, close_overdue};
use crate::circulation_rules::read_rules;
use crate::long_overdue::{charged_for_loss, not_yet_charged, post_charges, processing_fee};
use crate::lost_credits::{forgive_growing_fine, take_back_forgiven};
use crate::lost_found::{FoundAt, give_back, lost_on, undo_charges};
use crate::returns::{LoanEnd, close_loan};
use crate::writer::WriteTx;
use crate::{CommandFailed, ElzevirStore, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

const fn refused(refusal: ReturnClaimRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::ReturnClaim(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

fn done(claim: ReturnClaimId) -> ClaimDone {
    ClaimDone {
        claim,
        charged: Vec::new(),
        forgiven: None,
        given_back: LostFound::default(),
    }
}

fn answer(done: ClaimDone) -> WriteOutput {
    WriteOutput::Circulation(CirculationOutput::ReturnClaim(Box::new(done)))
}

const fn outcome_code(outcome: ClaimOutcome) -> &'static str {
    match outcome {
        ClaimOutcome::FoundHere => "found",
        ClaimOutcome::BroughtByPatron => "brought",
        ClaimOutcome::Lost => "lost",
        ClaimOutcome::Withdrawn => "withdrawn",
    }
}

fn outcome(code: &str) -> Option<ClaimOutcome> {
    [
        ClaimOutcome::FoundHere,
        ClaimOutcome::BroughtByPatron,
        ClaimOutcome::Lost,
        ClaimOutcome::Withdrawn,
    ]
    .into_iter()
    .find(|outcome| outcome_code(*outcome) == code)
}

/// Applies one command on claims inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &ReturnClaimCommand) -> Applied {
    let connection = tx.connection();
    match command {
        ReturnClaimCommand::Make(asked) => {
            make(connection, asked, (tx.actor(), &tx.circulation_policy()?))
        }
        ReturnClaimCommand::Settle(asked) => settle(connection, asked, &tx.circulation_policy()?),
    }
}

/// The loan to claim and its Item.
struct Loan {
    lost: i64,
    policy: PolicyId,
    replacement_price: Option<Money>,
}

fn open_loan(connection: &Connection, asked: &MakeClaim) -> rusqlite::Result<Option<Loan>> {
    connection
        .query_row(
            "SELECT i.lost, i.policy_id, i.replacement_price_cents
             FROM loans l JOIN items i ON i.id = l.item_id
             WHERE l.id = ?1 AND l.patron_id = ?2 AND l.item_id = ?3",
            params![asked.loan.0, asked.patron.0, asked.item.0],
            |row| {
                Ok(Loan {
                    lost: row.get(0)?,
                    policy: PolicyId(row.get(1)?),
                    replacement_price: row.get::<_, Option<i64>>(2)?.map(Money),
                })
            },
        )
        .optional()
}

/// Opens a claim (items 1 to 7).
///
/// Koha: `Koha::Checkout::claim_returned`.
fn make(
    connection: &Connection,
    asked: &MakeClaim,
    (actor, policy): (Option<i64>, &CirculationPolicy),
) -> Applied {
    let note = asked.checked_note().map_err(refused)?;
    let loan = open_loan(connection, asked)
        .map_err(storage)?
        .ok_or(refused(ReturnClaimRefusal::NotOnLoan))?;
    let earlier = claim_of_loan(connection, asked.loan).map_err(storage)?;
    let rules = read_rules(connection).map_err(storage)?;
    let of = (asked.item.0, asked.patron);
    let desk = Some(asked.desk);
    let branch = crate::loan_branch::of_loss(connection, of, desk, policy).map_err(storage)?;
    let facts = ClaimedLoan {
        lost: loan.lost,
        claimed: earlier.is_some(),
        charged: charged_for_loss(connection, asked.loan.0).map_err(storage)?,
        processing_fee: processing_fee(&rules, branch, loan.policy),
        replacement_price: crate::loss_charges::price(
            connection,
            loan.policy,
            loan.replacement_price,
        )
        .map_err(storage)?,
    };
    let charge = policy.return_claim_charge().value.charges(asked.charge);
    let made = claim(&facts, policy.return_claim_status(), charge).map_err(
        |ClaimRefusal::AlreadyClaimed| {
            refused(ReturnClaimRefusal::AlreadyClaimed {
                on: earlier.map_or_else(|| asked.at.date(), |made| made.date()),
            })
        },
    )?;
    let at = asked.at.to_string();
    let about = OverdueLoan {
        loan: asked.loan.0,
        patron: asked.patron,
        item: asked.item.0,
        branch,
    };
    // The library's choices about a lost Item hold for a claim that charges (item 5).
    let choices = policy.lost_items();
    let mut forgiven = None;
    if made.fine_lost {
        if choices.forgives_fine {
            forgiven = forgive_growing_fine(connection, &about, desk, &at).map_err(storage)?;
        }
        close_overdue(connection, (&about).into(), OverdueStatus::Lost, &at).map_err(storage)?;
    }
    let charged = if choices.charges {
        not_yet_charged(connection, asked.loan.0, made.charges).map_err(storage)?
    } else {
        Vec::new()
    };
    post_charges(connection, &about, loan.policy, &charged, &at).map_err(storage)?;
    if made.lost != loan.lost {
        set_lost(connection, asked.item, made.lost, &at).map_err(storage)?;
    }
    let given_back = if asked.give_back {
        // The day is read with the claim's own status written: an Item not lost before is lost
        // since today, as Koha counts it.
        let since = lost_on(connection, asked.item.0, &asked.at).map_err(storage)?;
        let place = FoundAt::desk(asked.desk, since);
        give_back(connection, &rules, asked.item.0, place, (&asked.at, policy)).map_err(storage)?
    } else {
        LostFound::default()
    };
    connection
        .execute(
            "INSERT INTO return_claims (patron_id, loan_id, item_id, made_at, made_by, note,
                                        status_given, charged)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                asked.patron.0,
                asked.loan.0,
                asked.item.0,
                at,
                actor,
                note,
                Some(made.lost).filter(|lost| *lost != loan.lost),
                !charged.is_empty()
            ],
        )
        .map_err(storage)?;
    Ok(answer(ClaimDone {
        charged,
        forgiven,
        given_back,
        ..done(ReturnClaimId(connection.last_insert_rowid()))
    }))
}

/// When the loan was claimed, if it was and the claim was not a mistake (item 1).
pub(crate) fn claim_of_loan(
    connection: &Connection,
    loan: LoanId,
) -> rusqlite::Result<Option<Zoned>> {
    connection
        .query_row(
            "SELECT made_at FROM return_claims
             WHERE loan_id = ?1 AND outcome IS NOT 'withdrawn'",
            [loan.0],
            |row| crate::returns::moment(row, 0),
        )
        .optional()
}

/// Gives the Item the lost status `to`, keeping the moment it was first lost.
pub(crate) fn set_lost(
    connection: &Connection,
    item: ItemId,
    to: i64,
    at: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE items SET lost = ?2,
                lost_on = CASE WHEN ?2 = 0 THEN NULL ELSE coalesce(lost_on, ?3) END,
                row_version = row_version + 1
         WHERE id = ?1",
        params![item.0, to, at],
    )?;
    Ok(())
}

/// A claim as settling it needs it.
struct Claim {
    id: ReturnClaimId,
    patron: PatronId,
    loan: i64,
    status_given: Option<i64>,
    charged: bool,
    outcome: Option<ClaimOutcome>,
}

const CLAIM: &str = "SELECT id, patron_id, loan_id, status_given, charged, outcome
                     FROM return_claims";

fn read_claim(row: &rusqlite::Row<'_>) -> rusqlite::Result<Claim> {
    Ok(Claim {
        id: ReturnClaimId(row.get(0)?),
        patron: PatronId(row.get(1)?),
        loan: row.get(2)?,
        status_given: row.get(3)?,
        charged: row.get(4)?,
        outcome: read_outcome(row, 5)?,
    })
}

fn read_outcome(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Option<ClaimOutcome>> {
    let code: Option<String> = row.get(column)?;
    code.map(|code| {
        outcome(&code).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(column, Type::Text, code.into())
        })
    })
    .transpose()
}

/// The open claim of an Item. It is about one loan, and an Item has one loan at a time.
fn open_claim(connection: &Connection, item: i64) -> rusqlite::Result<Option<Claim>> {
    connection
        .query_row(
            &format!("{CLAIM} WHERE item_id = ?1 AND outcome IS NULL ORDER BY id DESC LIMIT 1"),
            [item],
            read_claim,
        )
        .optional()
}

/// Where the Item is, while the loan is open.
pub(crate) fn still_out(connection: &Connection, loan: i64) -> rusqlite::Result<Option<BranchId>> {
    connection
        .query_row(
            "SELECT i.holding_branch FROM loans l JOIN items i ON i.id = l.item_id
             WHERE l.id = ?1",
            [loan],
            |row| row.get(0).map(BranchId),
        )
        .optional()
}

fn close(
    connection: &Connection,
    claim: ReturnClaimId,
    outcome: ClaimOutcome,
    at: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE return_claims SET outcome = ?2, settled_at = ?3,
                found_at = CASE WHEN ?2 = 'found' THEN ?3 END
         WHERE id = ?1",
        params![claim.0, outcome_code(outcome), at],
    )?;
    Ok(())
}

/// Settles a claim by hand (items 10, 11 and 14).
fn settle(connection: &Connection, asked: &SettleClaim, policy: &CirculationPolicy) -> Applied {
    let claim = connection
        .query_row(
            &format!("{CLAIM} WHERE id = ?1 AND patron_id = ?2 AND item_id = ?3"),
            params![asked.claim.0, asked.patron.0, asked.item.0],
            read_claim,
        )
        .optional()
        .map_err(storage)?
        .ok_or(refused(ReturnClaimRefusal::UnknownClaim))?;
    let expected = match asked.how {
        ClaimSettlement::BroughtByPatron => Some(ClaimOutcome::FoundHere),
        ClaimSettlement::Lost { .. } | ClaimSettlement::Withdrawn => None,
    };
    if claim.outcome != expected {
        return Err(refused(ReturnClaimRefusal::Stale {
            outcome: claim.outcome,
        }));
    }
    match asked.how {
        ClaimSettlement::BroughtByPatron => {
            connection
                .execute(
                    "UPDATE return_claims SET outcome = 'brought' WHERE id = ?1",
                    [claim.id.0],
                )
                .map_err(storage)?;
            Ok(answer(done(claim.id)))
        }
        ClaimSettlement::Lost { status } => give_up(connection, asked, &claim, (status, policy)),
        ClaimSettlement::Withdrawn => withdraw(connection, asked, &claim),
    }
}

/// The Item is given up: it gets the lost status the staff chose, and the patron is charged
/// and the loan ends as at the Item's page (item 11).
///
/// Koha: `C4::Circulation::LostItem`.
fn give_up(
    connection: &Connection,
    asked: &SettleClaim,
    claim: &Claim,
    (status, policy): (i64, &CirculationPolicy),
) -> Applied {
    if !(1..=MAX_STATUS_NUMBER).contains(&status) {
        return Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::ItemStatus(ItemStatusRefusal::BadNumber),
        )));
    }
    let at = asked.at.to_string();
    set_lost(connection, asked.item, status, &at).map_err(storage)?;
    let moment = (&asked.at, policy);
    let desk = Some(asked.desk);
    let changed =
        crate::item_status::declare_lost(connection, asked.item, desk, moment).map_err(storage)?;
    // An Item deleted since the claim has nothing to declare; its claim ends all the same.
    item_given_up(connection, asked.item, &at).map_err(storage)?;
    Ok(answer(ClaimDone {
        charged: changed.charged,
        forgiven: changed.forgiven,
        ..done(claim.id)
    }))
}

/// The claim was a mistake: what it did is undone, and the loan goes on with its fine
/// counted from the due date (item 14).
fn withdraw(connection: &Connection, asked: &SettleClaim, claim: &Claim) -> Applied {
    if still_out(connection, claim.loan)
        .map_err(storage)?
        .is_none()
    {
        return Err(refused(ReturnClaimRefusal::NotOnLoan));
    }
    let at = asked.at.to_string();
    let given_back = if claim.charged {
        undo_charges(connection, (asked.item.0, claim.loan), asked.desk, &at).map_err(storage)?
    } else {
        LostFound::default()
    };
    let fines: Vec<i64> = connection
        .prepare_cached(
            "SELECT id FROM account_lines
             WHERE loan_id = ?1 AND debit_type = 'OVERDUE' AND status = ?2",
        )
        .and_then(|mut fines| {
            fines
                .query_map(params![claim.loan, OverdueStatus::Lost.code()], |row| {
                    row.get(0)
                })?
                .collect()
        })
        .map_err(storage)?;
    for fine in fines {
        take_back_forgiven(connection, (fine, asked.item.0), Some(asked.desk), &at)
            .map_err(storage)?;
    }
    connection
        .execute(
            "UPDATE account_lines SET status = ?2, updated_at = ?3
             WHERE loan_id = ?1 AND debit_type = 'OVERDUE' AND status = ?4",
            params![
                claim.loan,
                OverdueStatus::Unreturned.code(),
                at,
                OverdueStatus::Lost.code()
            ],
        )
        .map_err(storage)?;
    if let Some(given) = claim.status_given {
        // Another status, set at the Item's page meanwhile, is the staff's and stays.
        connection
            .execute(
                "UPDATE items SET lost = 0, lost_on = NULL, row_version = row_version + 1
                 WHERE id = ?1 AND lost = ?2",
                params![asked.item.0, given],
            )
            .map_err(storage)?;
    }
    close(connection, claim.id, ClaimOutcome::Withdrawn, &at).map_err(storage)?;
    Ok(answer(ClaimDone {
        given_back,
        ..done(claim.id)
    }))
}

/// The claim that finding the Item would settle or date, and whether it is open.
pub(crate) fn met_by_finding(
    connection: &Connection,
    item: i64,
) -> rusqlite::Result<Option<(ReturnClaimId, bool)>> {
    if let Some(claim) = open_claim(connection, item)? {
        return Ok(Some((claim.id, true)));
    }
    connection
        .query_row(
            "SELECT id FROM return_claims
             WHERE id = (SELECT id FROM return_claims WHERE item_id = ?1 ORDER BY id DESC LIMIT 1)
               AND outcome = 'lost' AND found_at IS NULL",
            [item],
            |row| Ok((ReturnClaimId(row.get(0)?), false)),
        )
        .optional()
}

/// The checkout that found the Item was undone, so its claim is as [`met_by_finding`] read it.
pub(crate) fn not_found_after_all(
    connection: &Connection,
    (claim, open): (ReturnClaimId, bool),
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE return_claims
         SET found_at = NULL, outcome = CASE WHEN ?2 THEN NULL ELSE outcome END,
             settled_at = CASE WHEN ?2 THEN NULL ELSE settled_at END
         WHERE id = ?1",
        params![claim.0, open],
    )?;
    Ok(())
}

/// The Item turned up at `place`: its open claim is settled in the patron's favor and the
/// loan ends, if a check-in has not ended it already (items 8 and 9). An Item given up before
/// gets the day in its claim (item 13).
///
/// Koha: `C4::Circulation::AddReturn` with `AutoClaimReturnStatusOnCheckin`, and
/// `circ/circulation.pl` with `AutoClaimReturnStatusOnCheckout`.
pub(crate) fn item_found(
    connection: &Connection,
    item: i64,
    place: FoundAt,
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<ReturnClaimId>> {
    let at = now.to_string();
    let Some(claim) = open_claim(connection, item)? else {
        connection.execute(
            "UPDATE return_claims SET found_at = ?2
             WHERE id = (SELECT id FROM return_claims WHERE item_id = ?1
                         ORDER BY id DESC LIMIT 1)
               AND outcome = 'lost' AND found_at IS NULL",
            params![item, at],
        )?;
        return Ok(None);
    };
    close(connection, claim.id, ClaimOutcome::FoundHere, &at)?;
    if let Some(holding) = still_out(connection, claim.loan)? {
        let of = LoanOfFine {
            loan: claim.loan,
            patron: claim.patron,
            item,
        };
        close_overdue(connection, of, OverdueStatus::Returned, &at)?;
        let end = LoanEnd {
            returned: now,
            now,
            branch: place.desk.unwrap_or(holding),
            policy,
        };
        close_loan(connection, claim.loan, &end)?;
    }
    Ok(Some(claim.id))
}

/// The Item is lost for good: its open claim, if any, is settled so (item 11).
pub(crate) fn item_given_up(
    connection: &Connection,
    item: ItemId,
    at: &str,
) -> rusqlite::Result<()> {
    if let Some(claim) = open_claim(connection, item.0)? {
        close(connection, claim.id, ClaimOutcome::Lost, at)?;
    }
    Ok(())
}

/// The open claims whose term of `days` is over on `today`, the oldest first, with where
/// each Item is (item 12). A claim of an Item deleted since is settled at no branch, so it
/// waits for the staff.
fn terms_over(
    connection: &Connection,
    days: u32,
    today: Date,
) -> rusqlite::Result<Vec<(ReturnClaimId, PatronId, ItemId, BranchId)>> {
    if days == 0 {
        return Ok(Vec::new());
    }
    let mut statement = connection.prepare_cached(
        "SELECT r.id, r.patron_id, r.item_id, i.holding_branch, r.made_at
         FROM return_claims r JOIN items i ON i.id = r.item_id
         WHERE r.outcome IS NULL ORDER BY r.id",
    )?;
    let mut rows = statement.query([])?;
    let mut over = Vec::new();
    while let Some(row) = rows.next()? {
        if term_over(crate::returns::moment(row, 4)?.date(), days, today) {
            over.push((
                ReturnClaimId(row.get(0)?),
                PatronId(row.get(1)?),
                ItemId(row.get(2)?),
                BranchId(row.get(3)?),
            ));
        }
    }
    Ok(over)
}

/// The settled claims kept for more than `days` on `today` (item 16).
fn past_their_days(connection: &Connection, days: u32, today: Date) -> rusqlite::Result<Vec<i64>> {
    if days == 0 {
        return Ok(Vec::new());
    }
    let mut statement = connection.prepare_cached(
        "SELECT id, settled_at FROM return_claims WHERE settled_at IS NOT NULL ORDER BY id",
    )?;
    let mut rows = statement.query([])?;
    let mut old = Vec::new();
    while let Some(row) = rows.next()? {
        if past_keeping(crate::returns::moment(row, 1)?.date(), days, today) {
            old.push(row.get(0)?);
        }
    }
    Ok(old)
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// The preview of the term: the open claims the next run gives up with `days`.
pub(crate) fn term_impact(
    connection: &Connection,
    days: u32,
    today: Date,
) -> rusqlite::Result<Option<Impact>> {
    let claims = number(terms_over(connection, days, today)?.len());
    Ok((days > 0).then_some(Impact::ClaimsToGiveUp { claims }))
}

/// The preview of the days a settled claim is kept: those the next run erases with `days`.
pub(crate) fn keeping_impact(
    connection: &Connection,
    days: u32,
    today: Date,
) -> rusqlite::Result<Option<Impact>> {
    let claims = number(past_their_days(connection, days, today)?.len());
    Ok((days > 0).then_some(Impact::ClaimsToForget { claims }))
}

/// Erases the settled claims past the days the library keeps them (item 16).
///
/// Koha: `misc/cronjobs/cleanup_database.pl --return-claims`.
pub(crate) fn forget(tx: &WriteTx<'_>, at: &Zoned) -> Applied {
    let connection = tx.connection();
    let days = tx.circulation_policy()?.clean_up_return_claims_days().value;
    let old = past_their_days(connection, days, at.date()).map_err(storage)?;
    for claim in &old {
        connection
            .execute("DELETE FROM return_claims WHERE id = ?1", [claim])
            .map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::ReturnClaimsForgotten { removed: old.len() },
    ))
}

impl ElzevirStore {
    /// What the hourly run has to do about claims at `at`, by the library's choices.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when they cannot be read.
    pub fn claims_due(&self, at: &Zoned) -> Result<ClaimsDue, StoreError> {
        let due = self.readers().read(|connection| -> rusqlite::Result<_> {
            let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
            let (term, keep) = (
                policy.claim_returned_term_days().value,
                policy.clean_up_return_claims_days().value,
            );
            let lost = terms_over(connection, term, at.date())?
                .into_iter()
                .map(|(claim, patron, item, desk)| SettleClaim {
                    patron,
                    claim,
                    item,
                    how: ClaimSettlement::Lost {
                        status: TERM_LOST_STATUS,
                    },
                    desk,
                    at: at.clone(),
                })
                .collect();
            let old = past_their_days(connection, keep, at.date())?.len();
            Ok(ClaimsDue { lost, old })
        })?;
        Ok(due)
    }
}

/// Anonymizing the patron takes the notes of their claims out of the audit log, whose
/// commands name the patron by id (docs/specs/circulation/lgpd.md, item 5).
pub(crate) fn scrub_history(connection: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE audit_log
         SET command = json_remove(command, '$.Circulation.ReturnClaim.Make.note')
         WHERE kind = 'circ.claim_returned'
           AND seq IN (SELECT audit_seq FROM audit_entities
                       WHERE entity_kind = ?2 AND entity_id = ?1)",
        params![patron.0, AuditEntity::Patron.number()],
    )?;
    Ok(())
}

fn unavailable(error: &dyn std::fmt::Display) -> CirculationDeskError {
    CirculationDeskError::Unavailable(error.to_string())
}

/// The book of a row whose title, barcode and call number start at `column`.
fn book(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<ClaimedBook> {
    Ok(ClaimedBook {
        title: row.get(column)?,
        barcode: row.get(column + 1)?,
        call_number: row.get(column + 2)?,
    })
}

/// The open claims whose Item should be at branch `?1`, or at any.
const LOOKED_FOR: &str = "FROM return_claims r JOIN items i ON i.id = r.item_id
     WHERE r.outcome IS NULL AND (?1 IS NULL OR i.holding_branch = ?1)";

/// How many Items are looked for at `branch` or anywhere (item 27).
pub(crate) fn looked_for_count(
    connection: &Connection,
    branch: Option<BranchId>,
) -> rusqlite::Result<u64> {
    let found: i64 = connection
        .prepare_cached(&format!("SELECT count(*) {LOOKED_FOR}"))?
        .query_row([branch.map(|branch| branch.0)], |row| row.get(0))?;
    Ok(u64::try_from(found).unwrap_or(0))
}

/// A page of the Items looked for. The order is of call numbers, which only the domain
/// knows, so every open claim is read, and each has few fields; they are as many as the
/// books being looked for by hand.
fn looked_for_page(
    connection: &Connection,
    branch: Option<BranchId>,
    page: usize,
) -> rusqlite::Result<LookedForPage> {
    let mut rows = connection
        .prepare_cached(&format!(
            "SELECT r.id, r.made_at, n.title, i.barcode, i.call_number, s.name
             FROM (SELECT r.id, r.made_at, r.item_id {LOOKED_FOR}) r
             JOIN items i ON i.id = r.item_id
             JOIN instances n ON n.id = i.instance_id
             LEFT JOIN sublocations s ON s.id = i.sublocation_id"
        ))?
        .query_map([branch.map(|branch| branch.0)], |row| {
            let looked = LookedFor {
                claim: ReturnClaimId(row.get(0)?),
                made: crate::returns::moment(row, 1)?,
                book: book(row, 2)?,
                location: row.get(5)?,
            };
            let mark = looked
                .book
                .call_number
                .as_deref()
                .and_then(|text| ShelfMark::read(text, ShelfScheme::Dewey));
            Ok((mark, looked))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // An Item with no location goes last, as one with no call number does.
    rows.sort_by(|(a, first), (b, second)| {
        let place = |looked: &LookedFor| (looked.location.is_none(), looked.location.clone());
        place(first)
            .cmp(&place(second))
            .then_with(|| ShelfMark::walk(a.as_ref(), b.as_ref()))
            .then_with(|| first.claim.cmp(&second.claim))
    });
    Ok(LookedForPage {
        total: number(rows.len()),
        rows: rows
            .into_iter()
            .skip(page.saturating_sub(1).saturating_mul(LOOKED_FOR_PER_PAGE))
            .take(LOOKED_FOR_PER_PAGE)
            .map(|(_, looked)| looked)
            .collect(),
    })
}

impl ReturnClaimReader for ElzevirStore {
    fn return_claims(&self, patron: PatronId) -> Result<Vec<ReturnClaim>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let mut statement = c.prepare_cached(
                    "SELECT r.id, r.item_id, r.loan_id, r.made_at, r.note, r.outcome,
                            r.settled_at, r.found_at, r.charged, l.id IS NOT NULL,
                            i.id IS NOT NULL, n.title, i.barcode, i.call_number
                     FROM return_claims r
                     LEFT JOIN loans l ON l.id = r.loan_id AND l.patron_id = r.patron_id
                     LEFT JOIN items i ON i.id = r.item_id
                     LEFT JOIN instances n ON n.id = i.instance_id
                     WHERE r.patron_id = ?1 ORDER BY r.id DESC",
                )?;
                let optional = |row: &rusqlite::Row<'_>, column: usize| {
                    row.get_ref(column)?
                        .as_str_or_null()?
                        .map(|_| crate::returns::moment(row, column))
                        .transpose()
                };
                statement
                    .query_map([patron.0], |row| {
                        Ok(ReturnClaim {
                            id: ReturnClaimId(row.get(0)?),
                            patron,
                            item: ItemId(row.get(1)?),
                            book: row.get::<_, bool>(10)?.then(|| book(row, 11)).transpose()?,
                            loan: LoanId(row.get(2)?),
                            on_loan: row.get(9)?,
                            charged: row.get(8)?,
                            made: crate::returns::moment(row, 3)?,
                            note: row.get(4)?,
                            settled: read_outcome(row, 5)?.zip(optional(row, 6)?),
                            found: optional(row, 7)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|error| unavailable(&error))
    }

    fn claimable_loans(
        &self,
        patron: PatronId,
    ) -> Result<Vec<ClaimableLoan>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let mut statement = c.prepare_cached(
                    "SELECT l.id, l.item_id, l.due, n.title, i.barcode, i.call_number
                     FROM loans l
                     JOIN items i ON i.id = l.item_id
                     JOIN instances n ON n.id = i.instance_id
                     WHERE l.patron_id = ?1
                       AND NOT EXISTS (SELECT 1 FROM return_claims r
                                       WHERE r.loan_id = l.id
                                         AND r.outcome IS NOT 'withdrawn')
                     ORDER BY l.id",
                )?;
                statement
                    .query_map([patron.0], |row| {
                        let loan: i64 = row.get(0)?;
                        Ok(ClaimableLoan {
                            loan: LoanId(loan),
                            item: ItemId(row.get(1)?),
                            book: book(row, 3)?,
                            due: crate::returns::moment(row, 2)?,
                            charged: charged_for_loss(c, loan)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|error| unavailable(&error))
    }

    fn looked_for(
        &self,
        branch: Option<BranchId>,
        page: usize,
    ) -> Result<LookedForPage, CirculationDeskError> {
        self.readers()
            .read(|c| looked_for_page(c, branch, page))
            .map_err(|error| unavailable(&error))
    }

    fn claim_choices(&self) -> Result<ClaimChoices, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                Ok::<_, rusqlite::Error>(ClaimChoices {
                    charge: policy.return_claim_charge().value,
                    charges_losses: policy.charge_lost_items().value,
                    status: policy.return_claim_status(),
                    warning_threshold: policy.claim_returned_warning_threshold().value,
                    term_days: policy.claim_returned_term_days().value,
                })
            })
            .map_err(|error| unavailable(&error))
    }
}
