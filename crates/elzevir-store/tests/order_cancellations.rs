// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's reasons for cancelling an order line, through the writer
//! (docs/specs/acquisitions/orders.md, item 19).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::order_cancellations::{CancelReason, CancelReasonChange, CancelReasonId};
use elzevir_app::order_lines::{
    LineChangeRefusal, LineCommand, LineOutput, LinesError, OrderLines,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn account(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: permissions
                .iter()
                .copied()
                .chain([Permission::StaffInterface])
                .collect::<BTreeSet<_>>(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

fn change(
    store: &ElzevirStore,
    actor: StaffId,
    change: CancelReasonChange,
) -> Result<LineOutput, LinesError> {
    store.change_lines(actor, LineCommand::ChangeCancelReason(change))
}

fn refusal(result: Result<LineOutput, LinesError>) -> LineChangeRefusal {
    match result {
        Err(LinesError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn names(store: &ElzevirStore) -> Vec<String> {
    store
        .cancel_reasons()
        .unwrap()
        .into_iter()
        .map(|reason: CancelReason| reason.name)
        .collect()
}

fn add(name: &str) -> CancelReasonChange {
    CancelReasonChange::Add {
        name: name.to_owned(),
    }
}

#[test]
fn the_reasons_are_added_renamed_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let buyer = account(&store, "compras", &[Permission::Orders]);
    let clerk = account(&store, "balcao", &[Permission::Vendors]);
    assert!(names(&store).is_empty(), "the list starts empty");

    for name in ["Fora de catálogo", " Esgotado "] {
        assert_eq!(
            change(&store, buyer, add(name)).unwrap(),
            LineOutput::CancelReasonChanged
        );
    }
    assert_eq!(
        names(&store),
        ["Esgotado", "Fora de catálogo"],
        "by name, trimmed"
    );

    assert_eq!(
        refusal(change(&store, buyer, add("ESGOTADO"))),
        LineChangeRefusal::CancelReasonTaken,
        "unique without regard to case"
    );
    assert_eq!(
        refusal(change(&store, buyer, add("fora de CATÁLOGO"))),
        LineChangeRefusal::CancelReasonTaken,
        "case folded beyond ASCII"
    );
    assert_eq!(
        refusal(change(&store, buyer, add("  "))),
        LineChangeRefusal::BadCancelReasonName
    );
    assert!(
        matches!(
            change(&store, clerk, add("Reposição")),
            Err(LinesError::Unavailable(_))
        ),
        "staff who do not work with baskets keep no reasons"
    );
    assert_eq!(names(&store).len(), 2);

    let reasons = store.cancel_reasons().unwrap();
    let (sold_out, out_of_print) = (reasons[0].id, reasons[1].id);
    assert_eq!(
        refusal(change(
            &store,
            buyer,
            CancelReasonChange::Rename {
                id: sold_out,
                name: "Fora de Catálogo".to_owned(),
            },
        )),
        LineChangeRefusal::CancelReasonTaken
    );
    change(
        &store,
        buyer,
        CancelReasonChange::Rename {
            id: sold_out,
            name: "esgotado".to_owned(),
        },
    )
    .unwrap();
    assert_eq!(
        names(&store),
        ["esgotado", "Fora de catálogo"],
        "its own name in another case"
    );

    change(
        &store,
        buyer,
        CancelReasonChange::Remove { id: out_of_print },
    )
    .unwrap();
    assert_eq!(names(&store), ["esgotado"]);
    for gone in [
        CancelReasonChange::Remove { id: out_of_print },
        CancelReasonChange::Rename {
            id: CancelReasonId(99),
            name: "Outro".to_owned(),
        },
    ] {
        assert_eq!(
            refusal(change(&store, buyer, gone)),
            LineChangeRefusal::UnknownCancelReason
        );
    }
}
