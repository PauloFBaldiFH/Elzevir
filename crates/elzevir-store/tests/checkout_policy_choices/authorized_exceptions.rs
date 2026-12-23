// SPDX-License-Identifier: GPL-3.0-or-later
//! A desk exception that another account authorizes on the spot
//! (docs/specs/circulation/desk-exceptions.md, items 39 to 42; W2-35): the store reads that
//! account's permission, state and reach before writing, and the log keeps both accounts.

use std::collections::BTreeSet;

use elzevir_app::commands::StaffCommand;
use elzevir_app::desk_exceptions::{Authorizer, DeskException};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, Reach};

use super::debt::owing;
use super::desk_blocks::{account, allow_debts, lend_as, written};
use super::*;

fn authorized(id: i64, login: &str) -> DeskException {
    DeskException {
        authorized_by: Some(Authorizer {
            id: StaffId(id),
            login: login.to_owned(),
        }),
        ..written("Coursework")
    }
}

fn staff(library: &Library, command: ProfileCommand) {
    let command = WriteCommand::Staff(StaffCommand::Profile(command));
    library.store.submit(command).unwrap().wait().unwrap();
}

#[test]
fn the_store_reads_who_authorizes_before_lending() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    allow_debts(&library);
    let clerk = account(&library, "balcao", &[]);
    let other = account(&library, "outra", &[]);
    let head = account(&library, "chefe", &[Permission::DeskException]);
    let ask = |exception| lend_as(&library, Some(clerk), "0001", Some(exception));
    let not_permitted =
        |answer: Result<_, _>| matches!(answer, Err(CheckoutRefusal::ExceptionNotPermitted(_)));

    // An account without the permission authorizes nothing, the operator's own included, and
    // neither does an account that does not exist.
    assert!(not_permitted(ask(authorized(other, "outra"))));
    assert!(not_permitted(ask(authorized(clerk, "balcao"))));
    assert!(not_permitted(ask(authorized(9_999, "ninguem"))));

    // Its permission holds only where its reach goes.
    let reach = |reach| {
        staff(
            &library,
            ProfileCommand::SetReach {
                staff: StaffId(head),
                reach,
            },
        );
    };
    reach(Reach::Only(BTreeSet::from([library.central])));
    assert!(not_permitted(ask(authorized(head, "chefe"))));
    reach(Reach::Only(BTreeSet::from([library.annex])));

    // Disabled between the page and the loan.
    let active = |active| {
        staff(
            &library,
            ProfileCommand::SetActive {
                staff: StaffId(head),
                active,
            },
        );
    };
    active(false);
    assert!(not_permitted(ask(authorized(head, "chefe"))));
    active(true);

    ask(authorized(head, "chefe")).unwrap();
    let logged: String = library.read(
        "SELECT actor || ' ' || command FROM audit_log WHERE kind = 'circ.checkout'
          ORDER BY seq DESC LIMIT 1",
    );
    assert!(logged.starts_with(&format!("{clerk} ")), "{logged}");
    assert!(
        logged.contains(&format!(
            r#""authorized_by":{{"id":{head},"login":"chefe"}}"#
        )),
        "{logged}"
    );
}
