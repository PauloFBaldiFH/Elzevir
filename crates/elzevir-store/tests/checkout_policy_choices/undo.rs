// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing a checkout made by mistake (evolution roadmap item W2-34, ADR 0024;
//! docs/specs/circulation/checkout.md, items 38 to 43): afterwards the database is as if
//! the checkout had not been made, except for the History, and the undo is refused when
//! anything else happened, to whoever may not make it, and without a reason.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::desk_exceptions::{DeskException, DeskExceptionRefusal, ExceptionReasonChange};
use elzevir_app::loans::LoanId;
use elzevir_app::return_claims::{MakeClaim, ReturnClaimCommand};
use elzevir_app::staff::Permission;
use elzevir_app::undo_checkout::{CheckoutUndone, HappenedSince, UndoCheckout, UndoRefusal};

use super::desk_blocks::{account, chosen, written};
use super::*;

const LENT_AT: &str = "2026-11-20T12:00:00-03:00";
const UNDONE_AT: &str = "2026-11-20T12:05:00-03:00[America/Sao_Paulo]";

/// Tables that keep what happened: the undo adds to them. `availability_changes` and
/// `effect_outbox` list the titles the search index still has to read again.
const HISTORY: [&str; 5] = [
    "audit_log",
    "audit_entities",
    "availability_changes",
    "effect_outbox",
    "sqlite_sequence",
];

const NOTHING: [&str; 0] = [];

/// Every row of every other table, by column name, without the Items' version, which
/// counts each write.
fn everything(dir: &tempfile::TempDir) -> Vec<String> {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let names = |sql: &str| -> Vec<String> {
        connection
            .prepare(sql)
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let mut rows = Vec::new();
    for table in names(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND sql NOT LIKE 'CREATE VIRTUAL%'
         ORDER BY name",
    ) {
        if HISTORY.contains(&table.as_str()) {
            continue;
        }
        let columns: Vec<String> = names(&format!(
            "SELECT 'quote(\"' || name || '\")' FROM pragma_table_info('{table}')
             WHERE NOT ('{table}' = 'items' AND name = 'row_version') ORDER BY cid"
        ));
        rows.extend(
            names(&format!(
                "SELECT {} FROM \"{table}\" ORDER BY 1",
                columns.join(" || ' ' || ")
            ))
            .into_iter()
            .map(|row| format!("{table}: {row}")),
        );
    }
    rows
}

/// The rows that are in one of the two readings only.
fn differences(before: &[String], after: &[String]) -> Vec<String> {
    let only = |sign: &str, these: &[String], those: &[String]| -> Vec<String> {
        these
            .iter()
            .filter(|row| !those.contains(row))
            .map(|row| format!("{sign} {row}"))
            .collect()
    };
    let mut rows = only("-", before, after);
    rows.extend(only("+", after, before));
    if rows.is_empty() && before.len() != after.len() {
        rows.push(format!("{} rows, then {}", before.len(), after.len()));
    }
    rows
}

fn lend_as(library: &Library, actor: Option<i64>, whom: (PatronId, &str)) -> CheckedOut {
    lend_by(library, actor, whom, None)
}

/// [`lend_as`], through this exception.
fn lend_by(
    library: &Library,
    actor: Option<i64>,
    (patron, barcode): (PatronId, &str),
    exception: Option<DeskException>,
) -> CheckedOut {
    let command = WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
        patron,
        barcode: barcode.to_owned(),
        desk: library.annex,
        on_site: false,
        confirmed: true,
        exception,
        keep_loan_period: false,
        chosen_due: None,
        at: format!("{LENT_AT}[America/Sao_Paulo]").parse().unwrap(),
        automatic_renewal: false,
        later_in_list: false,
    }));
    let done = match actor {
        Some(actor) => library.store.submit_as(actor, command),
        None => library.store.submit(command),
    };
    match done.unwrap().wait() {
        Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(lent))) => lent,
        other => panic!("{other:?}"),
    }
}

fn undo_as(
    library: &Library,
    actor: Option<i64>,
    (patron, barcode): (PatronId, &str),
    lent: &CheckedOut,
    reason: DeskException,
) -> Result<CheckoutUndone, UndoRefusal> {
    let command =
        WriteCommand::Circulation(CirculationCommand::UndoCheckout(Box::new(UndoCheckout {
            patron,
            desk: library.annex,
            barcode: barcode.to_owned(),
            loan: lent.loan,
            before: lent.before.clone(),
            reason,
            at: UNDONE_AT.parse().unwrap(),
        })));
    let done = match actor {
        Some(actor) => library.store.submit_as(actor, command),
        None => library.store.submit(command),
    };
    match done.unwrap().wait() {
        Ok(WriteOutput::Circulation(CirculationOutput::CheckoutUndone(undone))) => Ok(undone),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::UndoCheckout(refusal),
        ))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// [`undo_as`] by the code itself, with a written reason.
fn undo(
    library: &Library,
    whom: (PatronId, &str),
    lent: &CheckedOut,
) -> Result<CheckoutUndone, UndoRefusal> {
    undo_as(library, None, whom, lent, written("Wrong book"))
}

/// The patron asks for the checkout notice by e-mail.
fn wants_notices(library: &Library, patron: PatronId) {
    rusqlite::Connection::open(library.read::<String>("SELECT file FROM pragma_database_list"))
        .unwrap()
        .execute(
            "INSERT INTO due_notice_preferences (patron_id, kind, email, sms, digest)
             VALUES (?1, 'CHECKOUT', 1, 0, 0)",
            [patron.0],
        )
        .unwrap();
}

/// What a hold may have besides its place, by column.
const HOLD_DATA: [(&str, &str); 4] = [
    ("starts_on", "2026-11-19"),
    ("wanted_until", "2026-12-30"),
    ("note", "Large print, please"),
    ("passed_on", "2026-11-18"),
];

fn hold_data(library: &Library, hold: HoldId) {
    let file = library.read::<String>("SELECT file FROM pragma_database_list");
    let connection = rusqlite::Connection::open(file).unwrap();
    for (column, value) in HOLD_DATA {
        let sql = format!("UPDATE holds SET {column} = ?2 WHERE id = ?1");
        let changed = connection.execute(&sql, (hold.0, value)).unwrap();
        assert_eq!(changed, 1, "{column}");
    }
    // Written past the commands, so the note of the change is left for none to read.
    connection
        .execute("DELETE FROM designation_changes", [])
        .unwrap();
}

/// A hold in the middle of the queue and suspended until a day goes back to its place, one
/// set aside waits again, and a lost Item is lost again: nothing else differs in any table.
#[test]
fn undoing_leaves_everything_as_before_the_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let (library, bia, first, second) = two_holds(&dir);
    library.item(
        "0003",
        ItemStatus {
            lost: 1,
            ..ItemStatus::default()
        },
    );
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    let caio = PatronId(library.read("SELECT patron_id FROM holds ORDER BY id DESC LIMIT 1"));
    let last = library.another_patron("000126", library.central);
    library
        .hold(last, "0001", HoldLevel::Record, library.central)
        .unwrap();
    suspend(
        &library,
        caio,
        second.hold,
        SuspensionChange::Suspend(Suspension::Until(date(2026, 12, 24))),
    )
    .unwrap();
    wants_notices(&library, caio);
    hold_data(&library, second.hold);
    hold_data(&library, first.hold);

    // From the middle of the queue, a lost Item, and a notice that has not gone out.
    let before = everything(&dir);
    let lent = lend_by(
        &library,
        None,
        (caio, "0003"),
        Some(written("the last copy")),
    );
    assert_eq!(library.read::<i64>("SELECT count(*) FROM notice_items"), 1);
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM desk_exceptions"),
        1
    );
    assert_ne!(everything(&dir), before);
    let undone = undo(&library, (caio, "0003"), &lent).unwrap();
    assert_eq!(undone.hold, Some(second.hold));
    assert_eq!(differences(&before, &everything(&dir)), NOTHING);

    // Set aside and waiting for pickup.
    let desk = (library.annex, "2026-11-20T11:00:00-03:00");
    library.set_aside(first.hold, "0001", desk).unwrap();
    let before = everything(&dir);
    let lent = lend_as(&library, None, (bia, "0001"));
    assert_eq!(library.read::<i64>("SELECT count(*) FROM ended_holds"), 1);
    let undone = undo(&library, (bia, "0001"), &lent).unwrap();
    assert_eq!(undone.hold, Some(first.hold));
    assert_eq!(differences(&before, &everything(&dir)), NOTHING);

    // Without a hold, over the hold of another patron, who keeps it.
    let before = everything(&dir);
    let lent = lend_as(&library, None, (library.patron, "0001"));
    let undone = undo(&library, (library.patron, "0001"), &lent).unwrap();
    assert_eq!(undone.hold, None);
    assert_eq!(differences(&before, &everything(&dir)), NOTHING);
}

/// The patron claimed that `0009` was returned, the staff gave it up or the patron paid for it,
/// which leaves the claim open, and another patron lent it by mistake. Where the library gives nothing back, the checkout only closes the charges and
/// dates the claim; undoing it leaves both as they were, for a later finding.
#[test]
fn undoing_the_checkout_of_a_lost_item_leaves_its_charges_and_its_claim_as_they_were() {
    for given_up in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let library = lending(&dir);
        library.rules(&[
            ("maxissueqty", "5"),
            ("issuelength", "7"),
            ("lostreturn", "0"),
            ("processingreturn", "0"),
            ("lost_item_processing_fee", "3.00"),
        ]);
        library.priced_item("0009", ItemStatus::default(), Some(Money(4500)));
        library
            .lend("0009", "2026-11-10T10:00:00-03:00", false)
            .unwrap();
        let item = "SELECT id FROM items WHERE barcode = '0009'";
        let claim = ReturnClaimCommand::Make(MakeClaim {
            patron: library.patron,
            loan: LoanId(library.read("SELECT id FROM loans")),
            item: ItemId(library.read(item)),
            note: None,
            charge: true,
            give_back: false,
            desk: library.annex,
            at: "2026-11-11T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        });
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::ReturnClaim(claim)),
        )
        .unwrap();
        if given_up {
            let lost = library.read("SELECT lost FROM items WHERE barcode = '0009'");
            let at = "2026-11-12T10:00:00-03:00";
            set_status(&library, "0009", (StatusKind::Lost, lost, lost + 1), at).unwrap();
        } else {
            let line = library.read("SELECT id FROM account_lines WHERE debit_type = 'LOST'");
            pay(&library, PaymentKind::Payment, 4500, &[line]).unwrap();
        }
        assert_eq!(library.read::<i64>("SELECT count(*) FROM loans"), 0);
        let other = library.another_patron("000130", library.central);
        let before = everything(&dir);
        let lent = lend_as(&library, None, (other, "0009"));
        let closed = "SELECT count(*) FROM account_lines WHERE status = 'FOUND'";
        assert_eq!(library.read::<i64>(closed), 2);
        let found = "SELECT count(*) FROM return_claims WHERE found_at IS NOT NULL";
        assert_eq!(library.read::<i64>(found), 1);
        undo(&library, (other, "0009"), &lent).unwrap();
        assert_eq!(differences(&before, &everything(&dir)), NOTHING);
    }
}

/// A loan for the room that became a regular one by mistake is a loan for the room again.
#[test]
fn undoing_a_switch_brings_the_on_site_loan_back() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    hold_end::choose(
        &library,
        ChoiceKey::SwitchOnSite,
        ChoiceValue::Boolean(true),
    );
    hold_end::choose(
        &library,
        ChoiceKey::LastBorrowers,
        ChoiceValue::WholeNumber(2),
    );
    wants_notices(&library, library.patron);
    on_site::lend(&library, "0001", "2026-11-20T09:00:00-03:00", true).unwrap();
    let before = everything(&dir);
    let lent = lend_as(&library, None, (library.patron, "0001"));
    assert_ne!(everything(&dir), before);
    let undone = undo(&library, (library.patron, "0001"), &lent).unwrap();
    assert!(undone.on_site_again);
    assert_eq!(differences(&before, &everything(&dir)), NOTHING);
}

/// One that was late had its fine charged as it ended: the return is the way back.
#[test]
fn a_switch_that_charged_the_late_on_site_loan_is_not_undone() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("fine", "1"),
        ("chargeperiod", "1"),
    ]);
    hold_end::choose(
        &library,
        ChoiceKey::SwitchOnSite,
        ChoiceValue::Boolean(true),
    );
    on_site::lend(&library, "0001", "2026-11-16T09:00:00-03:00", true).unwrap();
    let lent = lend_by(
        &library,
        None,
        (library.patron, "0001"),
        Some(written("back tomorrow")),
    );
    let before = everything(&dir);
    assert_eq!(
        undo(&library, (library.patron, "0001"), &lent),
        Err(UndoRefusal::OnSiteLate)
    );
    assert_eq!(differences(&before, &everything(&dir)), NOTHING);
}

/// A hold placed after the checkout never takes the number of the one it filled, which comes
/// back with its own. An older version gave that number again: then the hold is back at its
/// place with another number, and the newer one keeps the one it has.
#[test]
fn a_hold_whose_number_was_taken_comes_back_at_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let (library, _, _, second) = two_holds(&dir);
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    let caio = PatronId(library.read("SELECT patron_id FROM holds ORDER BY id DESC LIMIT 1"));
    let lent = lend_as(&library, None, (caio, "0001"));
    let late = library.another_patron("000126", library.central);
    let newer = library
        .hold(late, "0002", HoldLevel::Record, library.central)
        .unwrap();
    assert_ne!(newer.hold, second.hold);
    let back = undo(&library, (caio, "0001"), &lent).unwrap().hold.unwrap();
    assert_eq!(back, second.hold);

    let lent = lend_as(&library, None, (caio, "0001"));
    let file = library.read::<String>("SELECT file FROM pragma_database_list");
    rusqlite::Connection::open(file)
        .unwrap()
        .execute(
            "UPDATE holds SET id = ?1 WHERE id = ?2",
            [second.hold.0, newer.hold.0],
        )
        .unwrap();
    let back = undo(&library, (caio, "0001"), &lent).unwrap().hold.unwrap();
    assert_ne!(back, second.hold);
    assert_eq!(
        library.read::<String>(
            "SELECT group_concat(patron_id || ':' || priority, ' ')
             FROM (SELECT * FROM holds ORDER BY priority)"
        ),
        format!(
            "{}:1 {}:2 {}:3",
            library.read::<i64>("SELECT patron_id FROM holds ORDER BY id LIMIT 1"),
            caio.0,
            late.0
        )
    );
}

/// The patron's latest day of checkout goes back only while no other checkout has it, and
/// a notice with another Item keeps that one.
#[test]
fn another_checkout_of_the_day_stays_whole() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    wants_notices(&library, library.patron);
    let kept = lend_as(&library, None, (library.patron, "0001"));
    let wrong = lend_as(&library, None, (library.patron, "0002"));
    undo(&library, (library.patron, "0002"), &wrong).unwrap();
    assert_eq!(
        library.read::<String>("SELECT last_issued_on FROM patrons"),
        "2026-11-20"
    );
    assert_eq!(
        library.read::<String>("SELECT group_concat(item_id) FROM notice_items"),
        "1"
    );
    // The first one is undone too, and the day is empty again.
    undo(&library, (library.patron, "0001"), &kept).unwrap();
    assert_eq!(
        library.read::<Option<String>>("SELECT last_issued_on FROM patrons"),
        None
    );
    assert_eq!(library.read::<i64>("SELECT count(*) FROM notices"), 0);
}

/// Anything done to the loan or the Item after the checkout leaves the check-in as the
/// only way back, and an undo sent twice finds no loan.
#[test]
fn an_undo_is_refused_once_something_else_happened() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.rules(&[("reservesallowed", "5")]);
    let ana = library.patron;
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let happened = |since| Err(UndoRefusal::Happened(since));

    let lent = lend_as(&library, None, (ana, "0001"));
    undo(&library, (ana, "0001"), &lent).unwrap();
    assert_eq!(
        undo(&library, (ana, "0001"), &lent),
        Err(UndoRefusal::NotOnLoan)
    );

    let lent = lend_as(&library, None, (ana, "0001"));
    library
        .renew("0001", "2026-11-20T12:03:00-03:00", true)
        .unwrap();
    assert_eq!(
        undo(&library, (ana, "0001"), &lent),
        happened(HappenedSince::Renewed)
    );
    library
        .give_back("0001", library.annex, "2026-11-20T12:04:00-03:00")
        .unwrap();
    assert_eq!(
        undo(&library, (ana, "0001"), &lent),
        Err(UndoRefusal::NotOnLoan)
    );

    // A hold placed on the Item.
    let lent = lend_as(&library, None, (ana, "0002"));
    let bia = library.another_patron("000124", library.central);
    library
        .hold(bia, "0002", HoldLevel::Item, library.central)
        .unwrap();
    assert_eq!(
        undo(&library, (ana, "0002"), &lent),
        happened(HappenedSince::ItemChanged)
    );

    // A notice of the due date, and a charge of the loan: the automatic runs write both.
    let lent = lend_as(&library, None, (ana, "0003"));
    database
        .execute_batch(&format!(
            "INSERT INTO notices (id, patron_id, kind, branch_id, transport, day, created_at)
             VALUES (90, {}, 'DUE', 1, 'print', '2026-11-20', '{UNDONE_AT}');
             INSERT INTO notice_items (notice_id, item_id, due)
             SELECT 90, item_id, due FROM loans WHERE id = {};",
            ana.0, lent.loan.0
        ))
        .unwrap();
    assert_eq!(
        undo(&library, (ana, "0003"), &lent),
        happened(HappenedSince::Noticed)
    );
    database
        .execute_batch("DELETE FROM notice_items; DELETE FROM notices;")
        .unwrap();
    database
        .execute(
            "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, loan_id,
                                        created_at, updated_at)
             VALUES (?1, 'OVERDUE', 100, 100, ?2, ?3, ?3)",
            rusqlite::params![ana.0, lent.loan.0, UNDONE_AT],
        )
        .unwrap();
    assert_eq!(
        undo(&library, (ana, "0003"), &lent),
        happened(HappenedSince::Charged)
    );
}

/// A lost Item whose loss was charged: lending it gave the money back, which an undo would
/// have to charge again, so it is returned instead.
#[test]
fn a_checkout_that_settled_a_loss_is_not_undone() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.priced_item("0001", ItemStatus::default(), Some(Money(5_000)));
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    library
        .lend("0001", "2026-06-01T10:00:00-03:00", false)
        .unwrap();
    let marked = mark_long_overdue(
        &library,
        "2026-11-19T03:00:00-03:00",
        LongOverdueSettings {
            days: 30,
            max_days: DEFAULT_MAX_DAYS,
            lost_status: 2,
            charge: true,
            mark_returned: true,
            skip_lost_statuses: Vec::new(),
        },
    );
    assert_eq!(marked.charged, 1, "{marked:?}");
    let bia = library.another_patron("000124", library.central);
    let lent = lend_as(&library, None, (bia, "0001"));
    assert!(lent.before.settled, "{:?}", lent.before);
    assert_eq!(
        undo(&library, (bia, "0001"), &lent),
        Err(UndoRefusal::LossSettled)
    );
}

/// The account that lent undoes it; another one needs the desk exception permission; and
/// the reason follows the library's register, as in an exception.
#[test]
fn who_lent_undoes_with_a_reason_and_another_account_needs_the_exception() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let whom = (library.patron, "0001");
    let clerk = account(&library, "balcao", &[]);
    let other = account(&library, "balcao2", &[]);
    let head = account(&library, "chefe", &[Permission::DeskException]);
    let lent = lend_as(&library, Some(clerk), whom);
    assert_eq!(
        undo_as(&library, Some(other), whom, &lent, written("Not mine")),
        Err(UndoRefusal::NotPermitted)
    );
    assert_eq!(
        undo_as(&library, Some(clerk), whom, &lent, written(" ")),
        Err(UndoRefusal::Reason(DeskExceptionRefusal::NoteRequired))
    );
    undo_as(&library, Some(clerk), whom, &lent, written("Wrong book")).unwrap();

    change(
        &library,
        CirculationSettingsCommand::ExceptionReason(ExceptionReasonChange::Add {
            name: "Read by mistake".to_owned(),
        }),
    )
    .unwrap();
    let lent = lend_as(&library, Some(clerk), whom);
    assert_eq!(
        undo_as(&library, Some(head), whom, &lent, written("Wrong book")),
        Err(UndoRefusal::Reason(DeskExceptionRefusal::ReasonRequired))
    );
    undo_as(
        &library,
        Some(head),
        whom,
        &lent,
        chosen(1, "Read by mistake"),
    )
    .unwrap();
    // Lent by the code itself, with no account: the clerk did not lend it.
    let lent = lend_as(&library, None, whom);
    assert_eq!(
        undo_as(
            &library,
            Some(clerk),
            whom,
            &lent,
            chosen(1, "Read by mistake")
        ),
        Err(UndoRefusal::NotPermitted)
    );
}

/// The History of the patron, the Item and the hold shows both, and the circulation report
/// neither.
#[test]
fn the_history_keeps_both_and_the_report_neither() {
    let dir = tempfile::tempdir().unwrap();
    let (library, bia, first, _) = two_holds(&dir);
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    let lent = lend_as(&library, None, (bia, "0001"));
    undo(&library, (bia, "0001"), &lent).unwrap();
    for (entity, id) in [
        (AuditEntity::Patron, bia.0),
        (AuditEntity::Item, 1),
        (AuditEntity::Hold, first.hold.0),
    ] {
        assert_eq!(
            library.read::<String>(&format!(
                "SELECT group_concat(kind, ' ') FROM (
                     SELECT a.kind FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
                     WHERE e.entity_kind = {} AND e.entity_id = {id}
                       AND a.kind IN ('circ.checkout', 'circ.undo_checkout') ORDER BY a.seq)",
                entity.number()
            )),
            "circ.checkout circ.undo_checkout",
            "{entity:?}"
        );
    }
    assert_eq!(
        library.read::<i64>(
            "SELECT (SELECT count(*) FROM loans) + (SELECT count(*) FROM returned_loans)
                  + (SELECT count(*) FROM ended_holds)"
        ),
        0
    );
}

/// A column added to `holds` would be lost by an undo that does not know it: this fails
/// until the snapshot carries it.
#[test]
fn the_snapshot_of_a_hold_knows_every_column() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        library(&dir).read::<String>(
            "SELECT group_concat(name, ' ') FROM (
                 SELECT name FROM pragma_table_info('holds') ORDER BY name)"
        ),
        "branch_desk_id channel created_at expires_on found id instance_id item_id item_level \
         note passed_on patron_id pickup_id placed_on priority recall_asked_at recall_due_before \
         recall_loan_id request_id starts_on suspended suspended_until volume \
         waiting_since wanted_until"
    );
}

/// A checkout that charged the fee of the hold it answered is not undone: the debit is in the
/// account, and may be paid already.
#[test]
fn a_checkout_that_charged_the_fee_of_a_hold_is_not_undone() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.rules(&[("reservesallowed", "5"), ("hold_fee", "1.50")]);
    hold_fees::option(&library, ChoiceKey::HoldFeeMode, "any_time_is_collected");
    let ana = library.patron;
    library
        .hold(ana, "0001", HoldLevel::Record, library.annex)
        .unwrap();
    let lent = lend_as(&library, None, (ana, "0001"));
    assert_eq!(lent.hold_fee, Some(Money(150)));
    let before = everything(&dir);
    assert_eq!(
        undo(&library, (ana, "0001"), &lent),
        Err(UndoRefusal::Happened(HappenedSince::Charged))
    );
    assert_eq!(differences(&before, &everything(&dir)), NOTHING);
}

/// The same of the fee of the loan.
#[test]
fn a_checkout_that_charged_the_fee_of_the_loan_is_not_undone() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.rules(&[("rental_fee", "2.00")]);
    let whom = (library.patron, "0001");
    let lent = lend_as(&library, None, whom);
    assert_eq!(lent.rental.fixed, Some(Money(200)));
    assert_eq!(
        undo(&library, whom, &lent),
        Err(UndoRefusal::Happened(HappenedSince::Charged))
    );
}

/// EMP-12 of the audit of 2026-12: the status and the location the library's rules change at a
/// checkout stayed changed after the undo.
#[test]
fn undoing_gives_back_the_status_and_the_location() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    library.item("0009", ItemStatus::default());
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO sublocations (id, branch_id, name) VALUES
                 (1, {0}, 'Stacks'), (2, {0}, 'Cart'), (3, {0}, 'New books');
             UPDATE items SET sublocation_id = 2 WHERE barcode = '0009';
             INSERT INTO items_in_passing (item_id, at_sublocation, own_sublocation)
                 SELECT id, 2, 1 FROM items WHERE barcode = '0009';
             INSERT INTO desk_status_rules (at_check_in, policy_id, from_status, to_status)
                 VALUES (0, NULL, 0, -2);
             INSERT INTO shelf_rules (at_check_in, branch_id, reads, from_sublocation, gives,
                                      to_sublocation)
                 SELECT 0, home_branch, 0, NULL, 2, 3 FROM items WHERE barcode = '0009';",
            library.central.0
        ))
        .unwrap();
    let before = everything(&dir);
    let stands = || {
        library.read::<String>(
            "SELECT not_for_loan || ' ' || sublocation_id FROM items WHERE barcode = '0009'",
        )
    };
    let whom = (library.patron, "0009");
    let lent = lend_as(&library, None, whom);
    assert_eq!(stands(), "-2 3");
    undo(&library, whom, &lent).unwrap();
    assert_eq!(stands(), "0 2");
    assert_eq!(differences(&before, &everything(&dir)), NOTHING);
}
