// SPDX-License-Identifier: GPL-3.0-or-later
//! The overdue row of the block matrix (evolution roadmap item W1-8c, PR 3;
//! docs/specs/circulation/desk-exceptions.md, items 16 to 18): `OverduesBlockRenewing` in
//! its three values, saved with a reason, and the desk exception that lets an overdue loan
//! renew, checked by the server.

use elzevir_app::circulation_settings::OptionName;
use elzevir_app::desk_exceptions::{DeskException, DeskExceptionRefusal, ExceptionReasonChange};
use elzevir_app::staff::Permission;

use super::debt::save_money;
use super::desk_blocks::{account, chosen, written};
use super::*;

const OVERDUES: Choice = Choice(ChoiceKey::OverduesBlockRenewing);
const AT: &str = "2026-11-12T10:00:00-03:00";

pub(super) fn choose(library: &Library, value: &'static str) {
    save_money(
        library,
        OVERDUES,
        ChoiceValue::Option(OptionName(value)),
        Some("matrix test"),
    )
    .unwrap();
}

/// A patron with 0001 overdue since 2026-11-08 and 0002 due on 2026-11-17, two renewals
/// allowed.
pub(super) fn late(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("renewalperiod", "7"),
        ("renewalsallowed", "1"),
    ]);
    library
        .lend("0001", "2026-11-01T10:00:00-03:00", false)
        .unwrap();
    library
        .lend("0002", "2026-11-10T10:00:00-03:00", false)
        .unwrap();
    library
}

/// A renewal of `barcode` by `actor`, with `override_limit` and `exception`.
pub(super) fn renew_as(
    library: &Library,
    actor: i64,
    barcode: &str,
    override_limit: bool,
    exception: Option<DeskException>,
) -> Result<Renewed, RenewRefusal> {
    renew_until(library, actor, barcode, (override_limit, exception), None)
}

/// As [`renew_as`], until the day the desk chose.
pub(super) fn renew_until(
    library: &Library,
    actor: i64,
    barcode: &str,
    (override_limit, exception): (bool, Option<DeskException>),
    chosen_due: Option<jiff::civil::Date>,
) -> Result<Renewed, RenewRefusal> {
    let command = WriteCommand::Circulation(CirculationCommand::Renew(RenewRequest {
        barcode: barcode.to_owned(),
        override_limit,
        exception,
        desk: None,
        at: format!("{AT}[America/Sao_Paulo]").parse().unwrap(),
        by_patron: None,
        as_shown: None,
        self_check: false,
        at_desk: false,
        through_api: false,
        chosen_due,
    }));
    match library.store.submit_as(actor, command).unwrap().wait() {
        Ok(WriteOutput::Circulation(CirculationOutput::Renewed(done))) => Ok(done),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Renew(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn overdue(refused: &Result<Renewed, RenewRefusal>) -> bool {
    matches!(
        refused,
        Err(RenewRefusal::Refused(RenewalRefusal::Overdue {
            origin: Source::Institution { .. }
        }))
    )
}

/// Koha's default renews whatever is overdue; `block` refuses every loan of a patron with
/// an overdue; `blockitem` refuses only the overdue loan; the value is a word of the list.
#[test]
fn the_overdue_row_decides_the_next_renewal_in_its_three_values() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir);
    let policy = library.store.circulation_policy().unwrap();
    assert_eq!(policy.overdues_block_renewing().source, Source::KohaDefault);
    choose(&library, "block");
    assert!(overdue(&library.renew("0002", AT, false)));
    assert!(overdue(&library.renew("0001", AT, false)));
    choose(&library, "blockitem");
    assert!(overdue(&library.renew("0001", AT, false)));
    library.renew("0002", AT, false).unwrap();
    choose(&library, "allow");
    library.renew("0001", AT, false).unwrap();
    // A word outside the list never reaches the row.
    let row_version = library.store.circulation_row().unwrap().row_version;
    assert!(matches!(
        change(
            &library,
            CirculationSettingsCommand::Save {
                choice: OVERDUES,
                value: ChoiceValue::Option(OptionName("sometimes")),
                row_version,
                reason: Some("matrix test".to_owned()),
            },
        ),
        Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(
            CirculationSettingsRefusal::WrongType(_)
        )))
    ));
}

/// A patron block needs a reason.
#[test]
fn the_overdue_row_is_saved_only_with_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir);
    assert!(
        save_money(
            &library,
            OVERDUES,
            ChoiceValue::Option(OptionName("block")),
            None
        )
        .is_err()
    );
    assert_eq!(
        library
            .store
            .circulation_policy()
            .unwrap()
            .overdues_block_renewing()
            .source,
        Source::KohaDefault
    );
}

/// Under `block`, only an account with the desk exception permission renews past the
/// overdue, with the register's reason; the override is the same permission; and the
/// exception passes the overdue row only, never the renewal count.
#[test]
fn an_overdue_loan_renews_only_through_an_exception() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir);
    choose(&library, "block");
    let clerk = account(&library, "balcao", &[]);
    assert_eq!(
        renew_as(&library, clerk, "0002", false, Some(written("forged"))),
        Err(RenewRefusal::ExceptionNotPermitted)
    );
    assert_eq!(
        renew_as(&library, clerk, "0002", true, None),
        Err(RenewRefusal::ExceptionNotPermitted)
    );
    let head = account(&library, "chefe", &[Permission::DeskException]);
    change(
        &library,
        CirculationSettingsCommand::ExceptionReason(ExceptionReasonChange::Add {
            name: "Course reading".to_owned(),
        }),
    )
    .unwrap();
    assert_eq!(
        renew_as(&library, head, "0002", false, Some(written("no reason"))),
        Err(RenewRefusal::ExceptionReason(
            DeskExceptionRefusal::ReasonRequired
        ))
    );
    let renewed = renew_as(
        &library,
        head,
        "0002",
        false,
        Some(chosen(1, "Course reading")),
    )
    .unwrap();
    assert_eq!(renewed.renewals, 1);
    // The exception is a row of its own for the reports: a renewal, by this account.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let kept: (i64, i64, i64) = connection
        .query_row(
            "SELECT kind, staff_id, reason_id FROM desk_exceptions",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(kept, (3, head, 1));
    // The one renewal allowed is spent: the exception does not pass the count.
    assert!(matches!(
        renew_as(
            &library,
            head,
            "0002",
            false,
            Some(chosen(1, "Course reading"))
        ),
        Err(RenewRefusal::Refused(RenewalRefusal::TooMany { .. }))
    ));
    // The exception is in the logged renewal, with the account.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (actor, command): (i64, String) = connection
        .query_row(
            "SELECT actor, command FROM audit_log WHERE kind = 'circ.renew'
             ORDER BY seq DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(actor, head);
    assert!(command.contains("\"Course reading\""), "{command}");
}

/// The preview counts the open loans whose renewal the overdues refuse, now and after.
#[test]
fn the_preview_counts_the_loans_the_overdues_keep_from_renewing() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir);
    let store = &library.store;
    let preview = |value| {
        store
            .impact(
                ChoiceKey::OverduesBlockRenewing,
                ChoiceValue::Option(OptionName(value)),
                &previewed(),
            )
            .unwrap()
    };
    // Both loans are overdue at the time of the preview (after 2026-11-17).
    assert_eq!(
        preview("block"),
        Some(Impact::LoansNotRenewing { now: 0, after: 2 })
    );
    assert_eq!(
        preview("blockitem"),
        Some(Impact::LoansNotRenewing { now: 0, after: 2 })
    );
    assert_eq!(
        preview("allow"),
        Some(Impact::LoansNotRenewing { now: 0, after: 0 })
    );
}
