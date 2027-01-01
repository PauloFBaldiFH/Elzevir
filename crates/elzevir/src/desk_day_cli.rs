// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir desk-day`: replays the day Koha did on a copy of the library on the same copy
//! after the switch, and compares each step (docs/specs/migration/desk-day.md).

use std::fmt::Write as _;
use std::path::PathBuf;

use clap::Args;
use elzevir_app::accounts::{LineKind, PaymentRequest, VoidRequest};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::desk_day::{
    DayCheck, DeskItem, KohaDay, KohaStep, MAX_STEPS, Step, StepAnswer, StepLevel, checkin_answer,
    checkout_answer, compare, hold_placed_answer, may_answer, renew_answer, transfer_answer,
    where_answer,
};
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::holds::{CheckinHold, HoldLevel, HoldRequest};
use elzevir_app::item_status::{ItemStatusChange, ItemStatusDesk, StatusKind};
use elzevir_app::koha_parity::{ReturnHold, hold_answer};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, LoanDesk, RenewRequest};
use elzevir_app::staff::{Permission, StaffDirectory};
use elzevir_app::transfers::{TransferOutcome, TransferRefusal, TransferRequest};
use elzevir_domain::account::PaymentKind;
use elzevir_domain::catalog::Money;
use elzevir_domain::checkin::LoanOutcome;
use elzevir_domain::hold::HoldMatch;
use elzevir_domain::patron::PatronId;
use elzevir_store::{CommandFailed, ElzevirStore};
use jiff::Zoned;

use crate::open_store_with;

/// Largest day file read, far above the output of `MAX_STEPS` steps.
const MAX_DAY_BYTES: u64 = 16 * 1024 * 1024;

/// `elzevir desk-day`.
#[derive(Args)]
pub(crate) struct DeskDayArgs {
    /// Institution data directory that received the switch of the copy, before Koha's day.
    #[arg(long)]
    data_dir: PathBuf,
    /// Confirms that the folder is a copy: the day writes to it.
    #[arg(long)]
    on_a_copy: bool,
    /// The JSON written by `tools/koha-parity/desk_day.pl` on the same copy.
    day: PathBuf,
}

/// Replays the day, prints the comparison and fails on any step that differs (items 7
/// to 10).
pub(crate) fn run(args: &DeskDayArgs) -> Result<(), String> {
    if !args.on_a_copy {
        return Err(
            "desk-day writes to the data directory: run it on a copy, with --on-a-copy".to_owned(),
        );
    }
    let koha = read_day(&args.day)?;
    let loaded = crate::config::load(&args.data_dir)?;
    let data = open_store_with(&args.data_dir, loaded.choices())?;
    let zone = loaded.time_zone;
    let mut answers = Vec::with_capacity(koha.steps.len());
    for step in &koha.steps {
        let at = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M", &step.at)
            .and_then(|moment| moment.to_zoned(zone.clone()))
            .map_err(|e| format!("{}: `at` is not YYYY-MM-DD HH:MM: {e}", args.day.display()))?;
        answers.push(replay(&data.store, step, at)?);
    }
    let check = compare(&koha, &answers);
    print!("{}", report(&koha, &check));
    if check.agrees() {
        Ok(())
    } else {
        Err("the day differs from Koha's".to_owned())
    }
}

fn read_day(path: &PathBuf) -> Result<KohaDay, String> {
    let size = std::fs::metadata(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    if size > MAX_DAY_BYTES {
        return Err(format!(
            "{}: larger than {MAX_DAY_BYTES} bytes",
            path.display()
        ));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let day: KohaDay =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if day.steps.len() > MAX_STEPS {
        return Err(format!("{}: more than {MAX_STEPS} steps", path.display()));
    }
    Ok(day)
}

/// The answer of one step, or why it could not be done; the outer error is a storage
/// failure, which stops the day.
type Replayed = Result<Result<StepAnswer, String>, String>;

/// What a desk command gave: its output, or the circulation refusal.
type Done = Result<CirculationOutput, CirculationRefusal>;

fn submit(store: &ElzevirStore, command: CirculationCommand) -> Result<Done, String> {
    let outcome = store
        .submit(WriteCommand::Circulation(command))
        .map_err(|e| e.to_string())?
        .wait();
    match outcome {
        Ok(WriteOutput::Circulation(output)) => Ok(Ok(output)),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => Ok(Err(refusal)),
        Ok(_) => Err("unexpected answer from the store".to_owned()),
        Err(failed) => Err(failed.to_string()),
    }
}

fn item(store: &ElzevirStore, itemnumber: u64) -> Result<Result<DeskItem, String>, String> {
    Ok(store
        .desk_item(itemnumber)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("the Item {itemnumber} did not come")))
}

fn patron(
    store: &ElzevirStore,
    borrowernumber: u64,
) -> Result<Result<(PatronId, elzevir_domain::catalog::BranchId), String>, String> {
    Ok(store
        .desk_patron(borrowernumber)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("the patron {borrowernumber} did not come")))
}

/// The branch of a Koha `branchcode`; a branch that did not come is a gap.
fn desk_branch(
    store: &ElzevirStore,
    code: &str,
) -> Result<Result<elzevir_domain::catalog::BranchId, String>, String> {
    Ok(store
        .desk_branch(code)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("the branch {code} did not come")))
}

fn owed(store: &ElzevirStore, patron: Option<PatronId>) -> Result<Option<Money>, String> {
    patron
        .map(|patron| store.owed_by(patron).map_err(|e| e.to_string()))
        .transpose()
}

/// Does one step at `at` through the desk command (items 7 to 9).
/// The renewal base and the in-house use of check-ins are the store's policy, opened
/// with the copy's `elzevir.toml`.
fn replay(store: &ElzevirStore, step: &KohaStep, at: Zoned) -> Replayed {
    match step.step.clone() {
        Step::Checkout {
            borrowernumber,
            itemnumber,
            confirm,
            on_site,
        } => checkout(store, (borrowernumber, itemnumber), (confirm, on_site), at),
        Step::Checkin {
            itemnumber,
            borrowernumber,
            desk,
        } => checkin(store, (itemnumber, borrowernumber, desk.as_deref()), at),
        Step::Lose { itemnumber, lost } => lose(store, (itemnumber, lost), at),
        Step::Renew { itemnumber } => renew(store, itemnumber, at),
        Step::Hold {
            borrowernumber,
            itemnumber,
            level,
        } => hold(store, (borrowernumber, itemnumber, level), at),
        Step::Pay {
            borrowernumber,
            amount_cents,
            credit,
        } => pay(store, borrowernumber, (credit, Money(amount_cents)), at),
        Step::Void { borrowernumber } => void(store, borrowernumber, at),
        Step::Transfer {
            itemnumber,
            to,
            from,
            ignore_hold,
        } => transfer(store, itemnumber, (from.as_deref(), &to, ignore_hold), at),
        Step::Where { itemnumber } => whereabouts(store, itemnumber),
        Step::May { login, permission } => may(store, &login, &permission),
    }
}

/// Whether the account the switch made for `login` may do the work of `permission`; it
/// changes nothing, so no patron is read.
fn may(store: &ElzevirStore, login: &str, permission: &str) -> Replayed {
    let Some(permission) = Permission::from_name(permission) else {
        return Ok(Err(format!("unknown permission `{permission}`")));
    };
    let account = StaffDirectory::by_login(store, login).map_err(|e| e.to_string())?;
    let allowed = account.is_some_and(|account| {
        account.active
            && account.permissions.contains(&Permission::StaffInterface)
            && account.permissions.contains(&permission)
    });
    answered(store, may_answer(allowed), None)
}

/// Where the Item is and travels; it changes nothing, so no patron is read.
fn whereabouts(store: &ElzevirStore, itemnumber: u64) -> Replayed {
    let Some((holding, transfer)) = store
        .desk_whereabouts(itemnumber)
        .map_err(|e| e.to_string())?
    else {
        return Ok(Err(format!("the Item {itemnumber} did not come")));
    };
    let transfer = transfer
        .as_ref()
        .map(|(to, reason)| (to.as_str(), reason.as_str()));
    answered(store, where_answer(&holding, transfer), None)
}

fn checkout(
    store: &ElzevirStore,
    (borrowernumber, itemnumber): (u64, u64),
    (confirm, on_site): (bool, bool),
    at: Zoned,
) -> Replayed {
    let (item, (patron, _)) = match (item(store, itemnumber)?, patron(store, borrowernumber)?) {
        (Ok(item), Ok(patron)) => (item, patron),
        (Err(gap), _) | (_, Err(gap)) => return Ok(Err(gap)),
    };
    let done = submit(
        store,
        CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: item.barcode,
            desk: item.holding,
            on_site,
            confirmed: confirm,
            // What Koha's desk confirmed that day may need an exception here (the loan
            // limit, a debt over it), so the replay states one.
            exception: confirm.then(|| DeskException {
                reason: None,
                note: "confirmed on the day recorded from Koha".to_owned(),
                authorized_by: None,
            }),
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at,
        }),
    )?;
    let answer = match done {
        Ok(CirculationOutput::CheckedOut(out)) => checkout_answer(Ok(&out.due)),
        Err(CirculationRefusal::Checkout(refusal)) => checkout_answer(Err(&refusal)),
        other => return Err(format!("unexpected checkout answer: {other:?}")),
    };
    answered(store, answer, Some(patron))
}

fn checkin(
    store: &ElzevirStore,
    (itemnumber, borrowernumber, desk): (u64, Option<u64>, Option<&str>),
    at: Zoned,
) -> Replayed {
    let item = match item(store, itemnumber)? {
        Ok(item) => item,
        Err(gap) => return Ok(Err(gap)),
    };
    let desk = match desk.map(|code| desk_branch(store, code)).transpose()? {
        None => item.holding,
        Some(Ok(desk)) => desk,
        Some(Err(gap)) => return Ok(Err(gap)),
    };
    // Not on loan, the patron named by the step is the one whose account the day reads.
    let reader = match (item.borrower, borrowernumber) {
        (Some(borrower), _) => Some(borrower),
        (None, Some(number)) => match patron(store, number)? {
            Ok((patron, _)) => Some(patron),
            Err(gap) => return Ok(Err(gap)),
        },
        (None, None) => None,
    };
    let done = submit(
        store,
        CirculationCommand::Checkin(CheckinRequest {
            barcode: item.barcode,
            desk,
            at,
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        }),
    )?;
    let answer = match done {
        Ok(CirculationOutput::CheckedIn(checked)) => {
            let returned = match checked.loan {
                LoanOutcome::NotOnLoan if checked.local_use => "local_use",
                LoanOutcome::NotOnLoan => "not_on_loan",
                LoanOutcome::Ended { .. } => "ok",
                LoanOutcome::KeptLost => "kept_lost",
            };
            checkin_answer(returned, &hold_text(store, checked.hold)?)
        }
        // Koha refuses before it looks for a hold.
        Err(CirculationRefusal::Checkin(_)) => checkin_answer("refused", &hold_answer(None)),
        other => return Err(format!("unexpected checkin answer: {other:?}")),
    };
    answered(store, answer, reader)
}

/// The hold a check-in or transfer found, in Koha's words.
fn hold_text(store: &ElzevirStore, hold: Option<CheckinHold>) -> Result<String, String> {
    let Some(hold) = hold else {
        return Ok(hold_answer(None));
    };
    let borrowernumber = store
        .hold_borrowernumber(hold.found.hold())
        .map_err(|e| e.to_string())?;
    let state = match hold.found {
        HoldMatch::Waiting(_) => ReturnHold::Waiting,
        HoldMatch::InTransit(_) => ReturnHold::InTransit,
        HoldMatch::Reserved(_) => ReturnHold::Reserved,
    };
    Ok(hold_answer(Some((state, borrowernumber.as_deref()))))
}

/// Sends the Item from the desk's branch, as Koha's `branchtransfers.pl` does
/// (transfers.md, items 1 to 5); the patron is the one whose loan it ends.
fn transfer(
    store: &ElzevirStore,
    itemnumber: u64,
    (from, to, ignore_hold): (Option<&str>, &str, bool),
    at: Zoned,
) -> Replayed {
    let item = match item(store, itemnumber)? {
        Ok(item) => item,
        Err(gap) => return Ok(Err(gap)),
    };
    let branch = |code: &str| desk_branch(store, code);
    let from = match from.map(branch).transpose()? {
        None => item.holding,
        Some(Ok(from)) => from,
        Some(Err(gap)) => return Ok(Err(gap)),
    };
    let to = match branch(to)? {
        Ok(to) => to,
        Err(gap) => return Ok(Err(gap)),
    };
    let done = submit(
        store,
        CirculationCommand::Transfer(TransferRequest {
            barcode: item.barcode,
            from,
            to,
            ignore_hold,
            at,
        }),
    )?;
    let answer = match done {
        Ok(CirculationOutput::Transferred(sent)) => {
            let mut keys = Vec::new();
            if sent.returned_from.is_some() {
                keys.push("WasReturned");
            }
            let hold = match sent.outcome {
                TransferOutcome::Sent { ignored } => {
                    keys.push("WasTransfered");
                    ignored
                }
                TransferOutcome::HoldFound(hold) => Some(hold),
            };
            let sent = keys.contains(&"WasTransfered");
            transfer_answer(sent, &keys, &hold_text(store, hold)?)
        }
        Err(CirculationRefusal::Transfer(TransferRefusal::SameBranch)) => {
            transfer_answer(false, &["DestinationEqualsHolding"], &hold_answer(None))
        }
        Err(CirculationRefusal::Transfer(TransferRefusal::NotAllowed)) => {
            transfer_answer(false, &["NotAllowed"], &hold_answer(None))
        }
        Err(CirculationRefusal::Transfer(refusal)) => format!("refused {refusal:?}"),
        other => return Err(format!("unexpected transfer answer: {other:?}")),
    };
    answered(store, answer, item.borrower)
}

/// Marks the Item lost from its page, as Koha's `updateitem.pl` does (lost-items.md,
/// item 19); the patron is the one who had it.
fn lose(store: &ElzevirStore, (itemnumber, lost): (u64, i64), at: Zoned) -> Replayed {
    let item = match item(store, itemnumber)? {
        Ok(item) => item,
        Err(gap) => return Ok(Err(gap)),
    };
    if item.lost == lost {
        return answered(store, "unchanged".to_owned(), item.borrower);
    }
    let Some(desk) = store
        .item_at_the_desk(&item.barcode)
        .map_err(|e| e.to_string())?
    else {
        return Ok(Err(format!("the Item {itemnumber} did not come")));
    };
    let done = submit(
        store,
        CirculationCommand::SetItemStatus(ItemStatusChange {
            desk: None,
            item: desk.item,
            kind: StatusKind::Lost,
            from: item.lost,
            to: lost,
            at,
            price: None,
        }),
    )?;
    let answer = match done {
        Ok(CirculationOutput::ItemStatusChanged(_)) => "ok".to_owned(),
        Err(CirculationRefusal::ItemStatus(_)) => "refused".to_owned(),
        other => return Err(format!("unexpected status answer: {other:?}")),
    };
    answered(store, answer, item.borrower)
}

fn renew(store: &ElzevirStore, itemnumber: u64, at: Zoned) -> Replayed {
    let item = match item(store, itemnumber)? {
        Ok(item) => item,
        Err(gap) => return Ok(Err(gap)),
    };
    let done = submit(
        store,
        CirculationCommand::Renew(RenewRequest {
            barcode: item.barcode,
            override_limit: false,
            exception: None,
            desk: None,
            at,
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        }),
    )?;
    let answer = match done {
        Ok(CirculationOutput::Renewed(renewed)) => renew_answer(Ok(&renewed.due)),
        Err(CirculationRefusal::Renew(refusal)) => renew_answer(Err(&refusal)),
        other => return Err(format!("unexpected renewal answer: {other:?}")),
    };
    answered(store, answer, item.borrower)
}

fn hold(
    store: &ElzevirStore,
    (borrowernumber, itemnumber, level): (u64, u64, StepLevel),
    at: Zoned,
) -> Replayed {
    let (item, (patron, branch)) = match (item(store, itemnumber)?, patron(store, borrowernumber)?)
    {
        (Ok(item), Ok(patron)) => (item, patron),
        (Err(gap), _) | (_, Err(gap)) => return Ok(Err(gap)),
    };
    let done = submit(
        store,
        CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron,
            barcode: item.barcode,
            level: match level {
                StepLevel::Record => HoldLevel::Record,
                StepLevel::Item => HoldLevel::Item,
            },
            pickup: branch,
            from: None,
            until: None,
            note: None,
            at,
            send: None,
            by_patron: false,
        }),
    )?;
    let answer = match done {
        Ok(CirculationOutput::HoldPlaced(placed)) => hold_placed_answer(Ok(placed.priority)),
        Err(CirculationRefusal::Hold(refusal)) => hold_placed_answer(Err(&refusal)),
        other => return Err(format!("unexpected hold answer: {other:?}")),
    };
    answered(store, answer, Some(patron))
}

fn pay(
    store: &ElzevirStore,
    borrowernumber: u64,
    (kind, amount): (PaymentKind, Money),
    at: Zoned,
) -> Replayed {
    let (patron, branch) = match patron(store, borrowernumber)? {
        Ok(patron) => patron,
        Err(gap) => return Ok(Err(gap)),
    };
    // The day's record does not name the method; where the library requires one, the first
    // of the register stands for it (account.md, item 54).
    let method = match kind {
        PaymentKind::Payment => store
            .payment_methods()
            .map_err(|error| error.to_string())?
            .first()
            .map(|method| method.id),
        _ => None,
    };
    let done = submit(
        store,
        CirculationCommand::Pay(PaymentRequest {
            patron,
            kind,
            amount,
            lines: Vec::new(),
            desk: branch,
            at,
            method,
            send: None,
            register: None,
            terminal: None,
        }),
    )?;
    let answer = match done {
        Ok(CirculationOutput::Paid(_)) => "ok".to_owned(),
        Err(CirculationRefusal::Pay(_)) => "refused".to_owned(),
        other => return Err(format!("unexpected payment answer: {other:?}")),
    };
    answered(store, answer, Some(patron))
}

/// Voids the patron's newest credit that is not void yet (desk-day.md, item 4).
fn void(store: &ElzevirStore, borrowernumber: u64, at: Zoned) -> Replayed {
    let (patron, branch) = match patron(store, borrowernumber)? {
        Ok(patron) => patron,
        Err(gap) => return Ok(Err(gap)),
    };
    let newest = store
        .account(patron)
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|line| matches!(line.kind, LineKind::Credit(_)) && !line.void);
    let Some(credit) = newest else {
        return answered(store, "none".to_owned(), Some(patron));
    };
    let done = submit(
        store,
        CirculationCommand::VoidCredit(VoidRequest {
            patron,
            line: credit.id,
            note: None,
            desk: branch,
            at,
            register: None,
            no_money_left: false,
        }),
    )?;
    let answer = match done {
        Ok(CirculationOutput::Voided(_)) => "ok".to_owned(),
        other => return Err(format!("unexpected void answer: {other:?}")),
    };
    answered(store, answer, Some(patron))
}

/// The answer with what the patron owes after it, and their account lines.
fn answered(store: &ElzevirStore, answer: String, patron: Option<PatronId>) -> Replayed {
    let lines = patron
        .map(|patron| store.desk_lines(patron).map_err(|e| e.to_string()))
        .transpose()?;
    Ok(Ok(StepAnswer {
        answer,
        balance: owed(store, patron)?,
        lines,
    }))
}

/// Counts, then each step that differs, by its position and values only (item 10).
fn report(koha: &KohaDay, check: &DayCheck) -> String {
    let mut text = format!(
        "Koha {}: {} steps, {} the same, {} different\n",
        koha.koha_version.as_deref().unwrap_or("(version unknown)"),
        check.steps,
        check.same,
        check.divergences.len()
    );
    for divergence in &check.divergences {
        // Writing to a String cannot fail.
        let _written = writeln!(
            text,
            "  DIFFERENT step {} ({}): Koha {}, Elzevir {}",
            divergence.position, divergence.op, divergence.koha, divergence.elzevir
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_names_steps_by_position() {
        let koha: KohaDay = serde_json::from_str(
            r#"{"koha_version": "26.05", "steps": [
                {"op": "renew", "itemnumber": 3, "at": "2026-11-27 10:00",
                 "answer": "too_soon", "balance_cents": 0}
            ]}"#,
        )
        .unwrap();
        let check = compare(
            &koha,
            &[Ok(StepAnswer {
                answer: "ok due 2026-12-11 23:59".to_owned(),
                balance: Some(Money(0)),
                lines: None,
            })],
        );
        assert_eq!(
            report(&koha, &check),
            "Koha 26.05: 1 steps, 0 the same, 1 different\n  DIFFERENT step 1 (renew): \
             Koha too_soon (owes 0), Elzevir ok due 2026-12-11 23:59 (owes 0)\n"
        );
    }
}
