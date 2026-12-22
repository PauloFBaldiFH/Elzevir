// SPDX-License-Identifier: GPL-3.0-or-later
//! What keeps an Item from being withdrawn (evolution roadmap item W2-28;
//! docs/specs/circulation/lost-items.md, item 6; item-batches.md, item 16a).

use elzevir_app::circulation_settings::OptionSet;
use elzevir_app::item_list::{ItemListChange, ItemResult, ListLoans, ListSet};
use elzevir_domain::withdrawal::WithdrawalBlock;

use super::*;

const AT: &str = "2026-11-21T10:00:00-03:00";

fn choose(library: &Library, when: &str) {
    let row_version = library.store.circulation_row().unwrap().row_version;
    let saved = change(
        library,
        CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::BlockWithdrawingWhen),
            value: ChoiceValue::OptionSet(OptionSet::from_text(when).unwrap()),
            row_version,
            reason: None,
        },
    );
    assert!(
        matches!(saved, Ok(WriteOutput::CirculationSettings)),
        "{saved:?}"
    );
}

fn withdraw(library: &Library, barcode: &str, (from, to): (i64, i64)) -> Option<WithdrawalBlock> {
    match set_status(library, barcode, (StatusKind::Withdrawn, from, to), AT) {
        Ok(_) => None,
        Err(ItemStatusRefusal::NotWithdrawn(found)) => Some(found),
        Err(refusal) => panic!("{refusal:?}"),
    }
}

#[test]
fn an_item_on_loan_is_not_withdrawn_when_the_library_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.lend("0001", AT, false).unwrap();
    // As in Koha, the default withdraws it, and taking the status off is never refused.
    assert_eq!(withdraw(&library, "0001", (0, 1)), None);
    choose(&library, "checkedout");
    assert_eq!(
        withdraw(&library, "0001", (1, 2)),
        Some(WithdrawalBlock::OnLoan)
    );
    assert_eq!(withdraw(&library, "0001", (1, 0)), None);
    assert_eq!(
        withdraw(&library, "0001", (0, 1)),
        Some(WithdrawalBlock::OnLoan)
    );
    assert_eq!(
        library.read::<i64>("SELECT withdrawn FROM items WHERE barcode = '0001'"),
        0
    );
    // The other situation, and an Item on the shelf, do not stop it.
    assert_eq!(withdraw(&library, "0002", (0, 1)), None);
    choose(&library, "intransit");
    assert_eq!(withdraw(&library, "0001", (0, 1)), None);
}

#[test]
fn an_item_in_transit_is_not_withdrawn_when_the_library_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let (library, _, _, second) = two_holds(&dir);
    library
        .set_aside(second.hold, "0002", (library.annex, AT))
        .unwrap();
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM transfers WHERE arrived_at IS NULL"),
        1
    );
    choose(&library, "checkedout");
    assert_eq!(withdraw(&library, "0002", (0, 1)), None);
    assert_eq!(withdraw(&library, "0002", (1, 0)), None);
    choose(&library, "checkedout,intransit");
    assert_eq!(
        withdraw(&library, "0002", (0, 1)),
        Some(WithdrawalBlock::InTransit)
    );
}

/// The Item on loan is refused alone, with its other fields as they were, even when the
/// batch also marks its loan as returned.
#[test]
fn a_batch_withdraws_the_others_and_leaves_the_item_on_loan_whole() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.lend("0001", AT, false).unwrap();
    choose(&library, "checkedout");
    let item = |barcode: &str| {
        ItemId(library.read(&format!("SELECT id FROM items WHERE barcode = '{barcode}'")))
    };
    let at = AT
        .parse::<jiff::Timestamp>()
        .unwrap()
        .in_tz("America/Sao_Paulo")
        .unwrap();
    let change = ItemListChange::with_loans(
        vec![item("0001"), item("0002")],
        vec![ListSet::Withdrawn(1), ListSet::Damaged(1)],
        ListLoans::MarkedReturned,
        at,
    )
    .unwrap();
    let output = submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::ChangeItemList(Box::new(change))),
    );
    let Ok(WriteOutput::Catalog(CatalogOutput::ItemListChanged(outcomes))) = output else {
        panic!("{output:?}");
    };
    assert_eq!(
        outcomes[0].result,
        ItemResult::NotWithdrawn {
            because: WithdrawalBlock::OnLoan
        }
    );
    assert!(matches!(outcomes[1].result, ItemResult::Changed { .. }));
    assert_eq!(
        library.read::<i64>("SELECT sum(withdrawn + 10 * damaged) FROM items"),
        11
    );
    assert_eq!(library.read::<i64>("SELECT count(*) FROM loans"), 1);
}
