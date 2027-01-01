// SPDX-License-Identifier: GPL-3.0-or-later
//! What is done to a scanned barcode before the Item is looked for
//! (docs/specs/circulation/checkout.md, item 12a).

use elzevir_app::listing::{CatalogListing, ScanCode};
use elzevir_app::staff_api_reads::{ItemNamed, StaffApiReads};

use super::*;

/// The same scan finds the Item at every door of the store, and only while the library
/// chose the filter.
#[test]
fn every_door_reads_the_barcode_as_the_library_chose() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0892685001928", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "9"),
        ("issuelength", "7"),
        ("renewalsallowed", "3"),
        ("renewalperiod", "7"),
    ]);
    let scanned = "892685001928";
    let found = || {
        library
            .store
            .scanned(ScanCode::Barcode(scanned))
            .unwrap()
            .is_some()
    };
    let asked_by_a_system = || {
        library
            .store
            .item(&ItemNamed::Barcode(scanned.to_owned()))
            .unwrap()
            .is_some()
    };
    assert!(
        library
            .lend(scanned, "2026-11-19T10:00:00-03:00", false)
            .is_err()
    );
    assert!(!found() && !asked_by_a_system());
    change(
        &library,
        CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::BarcodeFilter),
            value: ChoiceValue::Option(OptionName("EAN13")),
            row_version: library
                .store
                .rows()
                .unwrap()
                .version(ChoiceKey::BarcodeFilter),
            reason: None,
        },
    )
    .unwrap();
    assert!(found() && asked_by_a_system());
    library
        .lend(scanned, "2026-11-19T10:00:00-03:00", false)
        .unwrap();
    library
        .give_back(scanned, library.central, "2026-11-20T10:00:00-03:00")
        .unwrap();
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM returned_loans"),
        1
    );
    // The history of the Item has both, though the scan was not its barcode.
    let count = |kind: &str| {
        library.read::<i64>(&format!(
            "SELECT count(*) FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
             JOIN items i ON i.id = e.entity_id
             WHERE a.kind = '{kind}' AND i.barcode = '0892685001928'
               AND e.entity_kind = {}",
            AuditEntity::Item.number()
        ))
    };
    assert_eq!((count("circ.checkout"), count("circ.checkin")), (1, 1));
}
