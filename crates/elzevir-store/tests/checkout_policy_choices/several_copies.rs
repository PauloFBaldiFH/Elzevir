// SPDX-License-Identifier: GPL-3.0-or-later
//! The block matrix row of a title the patron already has (evolution roadmap item W2-28;
//! docs/specs/circulation/desk-exceptions.md, item 33).

use super::debt::save_money;
use super::*;

const AT: &str = "2026-11-12T10:00:00-03:00";

#[test]
fn a_second_copy_asks_only_when_the_library_chose_so_and_the_title_is_no_serial() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.lend("0001", AT, false).unwrap();
    // Koha's default: the second copy goes with nothing said.
    assert_eq!(library.lend("0002", AT, false).unwrap().alerts, []);
    save_money(
        &library,
        Choice(ChoiceKey::AllowSeveralCopies),
        ChoiceValue::Boolean(false),
        Some("matrix test"),
    )
    .unwrap();
    let Err(CheckoutRefusal::NeedsConfirmation(asked)) = library.lend("0003", AT, false) else {
        panic!("the third copy was lent without asking");
    };
    assert!(
        matches!(
            asked[..],
            [Confirm::TitleOnLoan {
                origin: Source::Institution { .. }
            }]
        ),
        "{asked:?}"
    );
    library.lend("0003", AT, true).unwrap();
    // Another patron has no copy of it, so nothing is asked.
    let other = library.another_patron("0002", library.annex);
    library
        .give_back("0003", library.central, "2026-11-13T10:00:00-03:00")
        .unwrap();
    library
        .lend_to(other, "0003", "2026-11-13T10:00:00-03:00", false)
        .unwrap();
}
