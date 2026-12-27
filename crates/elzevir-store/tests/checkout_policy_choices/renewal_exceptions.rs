// SPDX-License-Identifier: GPL-3.0-or-later
//! What a desk exception renews past (docs/specs/circulation/desk-exceptions.md, items 44 to
//! 46): the choices saved with a reason, the command that reads them, and the hold that
//! stays in its queue.

use elzevir_app::staff::Permission;

use super::desk_blocks::{account, turn, written};
use super::overdue_renewals::renew_as;
use super::*;

const LIMIT: Choice = Choice(ChoiceKey::AllowRenewalLimitOverride);
const DEBT: Choice = Choice(ChoiceKey::AllowRenewalDebtOverride);
const HOLD: Choice = Choice(ChoiceKey::AllowRenewalOnHoldOverride);

/// 0001 on loan with every renewal used, and an account that may open exceptions.
fn spent(dir: &tempfile::TempDir) -> (Library, i64) {
    let library = library(dir);
    library.item("0001", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("renewalperiod", "7"),
        ("renewalsallowed", "0"),
        ("reservesallowed", "5"),
        ("holds_per_record", "5"),
    ]);
    library
        .lend("0001", "2026-11-10T10:00:00-03:00", false)
        .unwrap();
    let head = account(&library, "chefe", &[Permission::DeskException]);
    (library, head)
}

fn by_exception(library: &Library, head: i64) -> Result<Renewed, RenewRefusal> {
    renew_as(
        library,
        head,
        "0001",
        false,
        Some(written("course reading")),
    )
}

/// Koha's default lets no exception pass the count; the choice opens it, and only for an
/// account with the permission.
#[test]
fn the_count_passes_only_where_the_library_opened_it() {
    let dir = tempfile::tempdir().unwrap();
    let (library, head) = spent(&dir);
    let too_many = |answer: &Result<Renewed, RenewRefusal>| {
        matches!(
            answer,
            Err(RenewRefusal::Refused(RenewalRefusal::TooMany { .. }))
        )
    };
    assert!(too_many(&by_exception(&library, head)));
    turn(&library, LIMIT, true);
    // Without an exception, the rules still refuse.
    assert!(too_many(&renew_as(&library, head, "0001", false, None)));
    let clerk = account(&library, "balcao", &[]);
    assert_eq!(
        renew_as(&library, clerk, "0001", false, Some(written("forged"))),
        Err(RenewRefusal::ExceptionNotPermitted)
    );
    assert_eq!(by_exception(&library, head).unwrap().renewals, 1);
}

/// With the count open and the hold not, the exception is refused with the hold and writes
/// nothing; with both open it renews, and the hold keeps its place.
#[test]
fn a_hold_behind_an_open_row_still_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let (library, head) = spent(&dir);
    let waiting = library.another_patron("0077", library.central);
    library
        .hold(waiting, "0001", HoldLevel::Item, library.central)
        .unwrap();
    turn(&library, LIMIT, true);
    turn(&library, DEBT, true);
    assert_eq!(
        by_exception(&library, head),
        Err(RenewRefusal::Refused(RenewalRefusal::OnHold))
    );
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let count = |sql: &str| {
        connection
            .query_row(sql, [], |row| row.get::<_, i64>(0))
            .unwrap()
    };
    assert_eq!(count("SELECT renewals FROM loans"), 0);
    assert_eq!(count("SELECT COUNT(*) FROM desk_exceptions"), 0);
    turn(&library, HOLD, true);
    assert_eq!(by_exception(&library, head).unwrap().renewals, 1);
    assert_eq!(count("SELECT COUNT(*) FROM holds"), 1);
    assert_eq!(count("SELECT COUNT(*) FROM desk_exceptions"), 1);
}
