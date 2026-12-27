// SPDX-License-Identifier: GPL-3.0-or-later
//! The debt rows of the block matrix (evolution roadmap item W1-8c, PR 2;
//! docs/specs/circulation/desk-exceptions.md, items 8 to 14): `AllowFineOverride` and
//! `AllFinesNeedOverride` saved with a reason, a debt over the limit that passes only
//! through a desk exception the server checks, and the exception kept with the checkout.

use std::collections::BTreeSet;

use elzevir_app::circulation_settings::OptionName;
use elzevir_app::commands::StaffCommand;
use elzevir_app::desk_exceptions::{
    DeskException, DeskExceptionRefusal, ExceptionReasonChange, ExceptionReasonId, GivenReason,
};
use elzevir_app::staff::Permission;
use elzevir_domain::checkout::Passed;

use super::debt::{limit, owing, save_money};
use super::*;

const ALLOW: Choice = Choice(ChoiceKey::AllowFineOverride);
const ALL: Choice = Choice(ChoiceKey::AllFinesNeedOverride);
const AT: &str = "2026-11-11T10:00:00-03:00[America/Sao_Paulo]";

pub(super) fn turn(library: &Library, choice: Choice, on: bool) {
    save_money(
        library,
        choice,
        ChoiceValue::Boolean(on),
        Some("matrix test"),
    )
    .unwrap();
}

/// A staff account with `permissions` besides the staff interface and circulation.
pub(super) fn account(library: &Library, login: &str, more: &[Permission]) -> i64 {
    let mut permissions = BTreeSet::from([Permission::StaffInterface, Permission::OperateDesk]);
    permissions.extend(more.iter().copied());
    match library
        .store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions,
        }))
        .unwrap()
        .wait()
        .unwrap()
    {
        WriteOutput::StaffCreated(staff) => staff.0,
        other => panic!("{other:?}"),
    }
}

/// Lets a debt over the limit pass through an exception.
pub(super) fn allow_debts(library: &Library) {
    turn(library, ALLOW, true);
}

/// A confirmed checkout of `barcode` by `actor` with `exception`.
pub(super) fn lend_as(
    library: &Library,
    actor: Option<i64>,
    barcode: &str,
    exception: Option<DeskException>,
) -> Result<CheckedOut, CheckoutRefusal> {
    let command = WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
        patron: library.patron,
        barcode: barcode.to_owned(),
        desk: library.annex,
        on_site: false,
        confirmed: true,
        exception,
        keep_loan_period: false,
        later_in_list: false,
        chosen_due: None,
        automatic_renewal: false,
        at: AT.parse().unwrap(),
    }));
    let done = match actor {
        Some(actor) => library.store.submit_as(actor, command),
        None => library.store.submit(command),
    };
    match done.unwrap().wait() {
        Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(lent))) => Ok(lent),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Checkout(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

pub(super) fn written(note: &str) -> DeskException {
    DeskException {
        reason: None,
        note: note.to_owned(),
        authorized_by: None,
    }
}

pub(super) fn chosen(id: i64, name: &str) -> DeskException {
    DeskException {
        reason: Some(GivenReason {
            id: ExceptionReasonId(id),
            name: name.to_owned(),
        }),
        note: String::new(),
        authorized_by: None,
    }
}

/// The patron's debt of 6.00 over Koha's limit of 5.00.
fn over(library: &Library) -> Confirm {
    let debt = library.store.circulation_policy().unwrap().debt();
    let owed = Owed::against(Money(600), &debt, None);
    assert!(matches!(owed.passed, Passed::Library { .. }));
    Confirm::Debt(owed)
}

/// With `AllowFineOverride` on, a debt over the limit asks to confirm, but a confirmation
/// alone is refused by the server: only an account with the desk exception permission
/// lends, with the library's reason, and the reason stays with the checkout.
#[test]
fn a_debt_over_the_limit_passes_only_through_an_exception() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    // Koha's default: over the limit the checkout is impossible, whatever the account.
    assert!(matches!(
        library.lend("0001", "2026-11-11T10:00:00-03:00", true),
        Err(CheckoutRefusal::Impossible(_))
    ));
    turn(&library, ALLOW, true);
    let debt = over(&library);
    assert_eq!(
        library.lend("0001", "2026-11-11T10:00:00-03:00", false),
        Err(CheckoutRefusal::NeedsConfirmation(vec![debt.clone()]))
    );
    // A forged confirmation, as a page without the button would send it.
    let clerk = account(&library, "balcao", &[]);
    assert_eq!(
        lend_as(&library, Some(clerk), "0001", None),
        Err(CheckoutRefusal::NeedsException(vec![debt.clone()]))
    );
    // An exception from an account without the permission is refused by the server.
    assert_eq!(
        lend_as(&library, Some(clerk), "0001", Some(written("forged"))),
        Err(CheckoutRefusal::ExceptionNotPermitted(vec![debt.clone()]))
    );
    let head = account(&library, "chefe", &[Permission::DeskException]);
    // The register offers a reason: one is required, by its id and its name.
    change(
        &library,
        CirculationSettingsCommand::ExceptionReason(ExceptionReasonChange::Add {
            name: "Course reading".to_owned(),
        }),
    )
    .unwrap();
    for (exception, refusal) in [
        (
            Some(written("no reason")),
            DeskExceptionRefusal::ReasonRequired,
        ),
        (
            Some(chosen(1, "Renamed")),
            DeskExceptionRefusal::UnknownReason,
        ),
        (
            Some(chosen(9, "Course reading")),
            DeskExceptionRefusal::UnknownReason,
        ),
    ] {
        assert_eq!(
            lend_as(&library, Some(head), "0001", exception),
            Err(CheckoutRefusal::ExceptionReason(refusal))
        );
    }
    let lent = lend_as(
        &library,
        Some(head),
        "0001",
        Some(chosen(1, "Course reading")),
    )
    .unwrap();
    assert!(lent.alerts.is_empty());
    // The exception is in the logged checkout, with the account and the time.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (actor, command): (i64, String) = connection
        .query_row(
            "SELECT actor, command FROM audit_log WHERE kind = 'circ.checkout'
             ORDER BY seq DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(actor, head);
    assert!(command.contains("\"Course reading\""), "{command}");
    // And is a row of its own for the reports, with what the log says and nobody's name; the
    // refused ones are not.
    let kept: Vec<(i64, i64, i64, i64, String)> = connection
        .prepare(
            "SELECT e.kind, e.branch_id, e.staff_id, e.reason_id, i.barcode
             FROM desk_exceptions e JOIN items i ON i.id = e.item_id",
        )
        .unwrap()
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(kept, [(1, library.annex.0, head, 1, "0001".to_owned())]);
}

/// While the register is empty the exception asks for text, and one exception covers two
/// situations of the same checkout.
#[test]
fn one_exception_covers_every_situation_of_the_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    library.item("0003", ItemStatus::default());
    turn(&library, ALLOW, true);
    // The patron's loan of 0001 reaches the limit of one: 0003 also passes it, and both
    // the debt and the limit need the exception.
    lend_as(&library, None, "0001", Some(written("first loan"))).unwrap();
    library.rules(&[("maxissueqty", "1")]);
    let refused = library.lend("0003", "2026-11-11T10:00:00-03:00", false);
    let Err(CheckoutRefusal::NeedsConfirmation(confirms)) = refused else {
        panic!("{refused:?}")
    };
    assert_eq!(confirms.len(), 2, "{confirms:?}");
    assert_eq!(
        confirms.iter().filter(|c| c.needs_exception()).count(),
        2,
        "{confirms:?}"
    );
    assert_eq!(
        lend_as(&library, None, "0003", Some(written("  "))),
        Err(CheckoutRefusal::ExceptionReason(
            DeskExceptionRefusal::NoteRequired
        ))
    );
    assert_eq!(
        lend_as(&library, None, "0003", Some(written(&"x".repeat(501)))),
        Err(CheckoutRefusal::ExceptionReason(
            DeskExceptionRefusal::NoteTooLong
        ))
    );
    lend_as(
        &library,
        None,
        "0003",
        Some(written("Found on the shelf, debt agreed")),
    )
    .unwrap();
}

/// Under the limit, `AllFinesNeedOverride` decides: on, any debt asks for a plain
/// confirmation, which needs no exception; off, the checkout goes through and the desk is
/// only warned of the debt.
#[test]
fn a_debt_under_the_limit_asks_to_confirm_or_only_warns() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    library.item("0003", ItemStatus::default());
    save_money(
        &library,
        Choice(ChoiceKey::CheckoutDebtLimit),
        limit(1000),
        Some("raise"),
    )
    .unwrap();
    let refused = library.lend("0001", "2026-11-11T10:00:00-03:00", false);
    let Err(CheckoutRefusal::NeedsConfirmation(confirms)) = refused else {
        panic!("{refused:?}")
    };
    assert!(!confirms.iter().any(Confirm::needs_exception));
    let clerk = account(&library, "balcao", &[]);
    lend_as(&library, Some(clerk), "0001", None).unwrap();

    turn(&library, ALL, false);
    let lent = library
        .lend("0003", "2026-11-11T10:00:00-03:00", false)
        .unwrap();
    assert!(
        matches!(
            lent.alerts[..],
            [Alert::Debt(Owed {
                owed: Money(600),
                ..
            })]
        ),
        "{:?}",
        lent.alerts
    );
}

/// The loan limit and an Item not for loan pass through an exception while the library
/// lets them, and block when it does not (items 21 and 22).
#[test]
fn the_loan_limit_and_not_for_loan_pass_or_block_as_the_library_chose() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    library.item(
        "0003",
        ItemStatus {
            not_for_loan: 1,
            ..ItemStatus::default()
        },
    );
    library.rules(&[("maxissueqty", "1"), ("issuelength", "7")]);
    let head = account(&library, "chefe", &[Permission::DeskException]);
    // Not for loan blocks by default, exception or not.
    assert!(matches!(
        lend_as(&library, Some(head), "0003", Some(written("course"))),
        Err(CheckoutRefusal::Impossible(reasons)) if reasons == [Impossible::NotForLoan(1)]
    ));
    turn(&library, Choice(ChoiceKey::AllowNotForLoanOverride), true);
    assert_eq!(
        lend_as(&library, Some(head), "0003", None),
        Err(CheckoutRefusal::NeedsException(vec![Confirm::NotForLoan(
            1
        )]))
    );
    lend_as(&library, Some(head), "0003", Some(written("course"))).unwrap();

    // One loan of one allowed: the limit needs an exception by default.
    assert!(matches!(
        lend_as(&library, Some(head), "0001", None),
        Err(CheckoutRefusal::NeedsException(reasons)) if matches!(reasons[..], [Confirm::TooMany(_)])
    ));
    lend_as(&library, Some(head), "0001", Some(written("exam"))).unwrap();
    turn(&library, Choice(ChoiceKey::AllowTooManyOverride), false);
    assert!(matches!(
        lend_as(&library, Some(head), "0002", Some(written("exam"))),
        Err(CheckoutRefusal::Impossible(reasons)) if matches!(reasons[..], [Impossible::TooMany(_)])
    ));
}

/// Each answer to a lost Item, as the library chose it (item 23).
#[test]
fn a_lost_item_asks_warns_or_says_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    for (barcode, answer) in [("0001", "alert"), ("0002", "nothing"), ("0003", "confirm")] {
        library.item(
            barcode,
            ItemStatus {
                lost: 1,
                ..ItemStatus::default()
            },
        );
        save_money(
            &library,
            Choice(ChoiceKey::LostItemCheckout),
            ChoiceValue::Option(OptionName(answer)),
            Some("matrix test"),
        )
        .unwrap();
        let at = "2026-11-19T10:00:00-03:00";
        if answer == "confirm" {
            let Err(CheckoutRefusal::NeedsConfirmation(asked)) = library.lend(barcode, at, false)
            else {
                panic!("no confirmation asked");
            };
            assert!(
                matches!(asked[..], [Confirm::Lost { lost: 1, .. }]),
                "{asked:?}"
            );
            // Anyone at the desk confirms: no exception.
            library.lend(barcode, at, true).unwrap();
        } else {
            let alerts = library.lend(barcode, at, false).unwrap().alerts;
            assert_eq!(
                alerts.contains(&Alert::Lost(1)),
                answer == "alert",
                "{alerts:?}"
            );
        }
    }
}

/// Both choices are patron blocks: a change without a reason writes nothing.
#[test]
fn the_debt_rows_need_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for choice in [ALLOW, ALL] {
        assert_eq!(
            save_money(&library, choice, ChoiceValue::Boolean(true), None),
            Err(CirculationSettingsRefusal::ReasonRequired(choice))
        );
    }
    let row = library.store.circulation_row().unwrap();
    assert_eq!(
        (row.allow_fine_override, row.all_fines_need_override),
        (None, None)
    );
}
