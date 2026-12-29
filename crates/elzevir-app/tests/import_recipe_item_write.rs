// SPDX-License-Identifier: GPL-3.0-or-later
//! Each Item row of a recipe gets one outcome from what the catalog showed
//! (spec `import-recipe.md`, Writing items, points 1 to 3).
use std::collections::BTreeMap;

use elzevir_app::catalog::{CodeLists, Named, Place};
use elzevir_app::import::recipe::item_write::{
    Holder, ItemBatch, ItemCounts, ItemOutcome, ItemRefusal, SeenItem, Title,
};
use elzevir_app::import::recipe::project::ProjectedItem;
use elzevir_app::items::ItemFields;
use elzevir_domain::catalog::{BranchId, Money, PolicyId, SublocationId};

fn codes() -> CodeLists {
    CodeLists {
        not_lent_in_koha: std::collections::BTreeSet::new(),
        branches: vec![
            Named {
                id: BranchId(1),
                name: "Central".to_owned(),
            },
            Named {
                id: BranchId(2),
                name: "Bairro".to_owned(),
            },
            Named {
                id: BranchId(3),
                name: "Bairro".to_owned(),
            },
        ],
        policies: vec![Named {
            id: PolicyId(7),
            name: "Empréstimo normal".to_owned(),
        }],
        locations: vec![Place {
            id: SublocationId(4),
            branch: BranchId(1),
            name: "Estante 3".to_owned(),
        }],
        ..CodeLists::default()
    }
}

fn item(id: &str, cells: &[(&'static str, &str)]) -> ProjectedItem {
    ProjectedItem {
        row: 2,
        external_id: format!(r#"[["tombo","{id}"]]"#),
        fields: cells
            .iter()
            .map(|&(field, value)| (field, value.to_owned()))
            .collect::<BTreeMap<_, _>>(),
        lineage: None,
    }
}

fn copy(id: &str, barcode: &str) -> ProjectedItem {
    let mut cells = vec![
        ("home_branch", "Central"),
        ("holding_branch", "Central"),
        ("policy", "Empréstimo normal"),
        ("price", "12,50"),
    ];
    if !barcode.is_empty() {
        cells.push(("barcode", barcode));
    }
    item(id, &cells)
}

fn stored(barcode: &str) -> ItemFields {
    ItemFields {
        barcode: Some(barcode.to_owned()),
        inventory_number: None,
        home_branch: BranchId(1),
        holding_branch: BranchId(1),
        policy: PolicyId(7),
        call_number: None,
        location: None,
        collection: None,
        copy_number: None,
        price: Some(Money(1250)),
    }
}

const MAPPED: [&str; 5] = [
    "price",
    "barcode",
    "home_branch",
    "holding_branch",
    "policy",
];
const UNBOUND: SeenItem = SeenItem::Unbound { barcode: None };

fn batch() -> ItemBatch {
    ItemBatch::new(&MAPPED, false)
}

#[test]
fn an_unknown_copy_is_new_with_the_registry_rows_it_names() {
    let outcome = batch().classify(&copy("T1", "0001"), &codes(), &UNBOUND, Title::Creates);
    assert_eq!(
        outcome,
        ItemOutcome::New {
            fields: Box::new(stored("0001"))
        }
    );
}

#[test]
fn names_resolve_as_the_sheet_form_resolves_them() {
    let mut batch = batch();
    let mut refusal = |cells: &[(&'static str, &str)]| {
        let id = format!("{cells:?}");
        match batch.classify(&item(&id, cells), &codes(), &UNBOUND, Title::Creates) {
            ItemOutcome::Refused(ItemRefusal::Field { detail }) => detail,
            other => panic!("refused, not {other:?}"),
        }
    };
    let base = [
        ("barcode", "0002"),
        ("holding_branch", "Central"),
        ("policy", "Empréstimo normal"),
    ];
    let with = |field, value| {
        let mut cells = base.to_vec();
        cells.push((field, value));
        cells
    };
    assert_eq!(
        refusal(&with("home_branch", "Anexo")),
        r#"unknown home branch "Anexo""#
    );
    assert_eq!(
        refusal(&with("home_branch", "Bairro")),
        r#"ambiguous home branch "Bairro""#
    );
    assert_eq!(refusal(&base), "home branch name is required");
}

#[test]
fn a_shelving_place_belongs_to_the_home_branch() {
    let mut read = copy("T1", "0001");
    read.fields.insert("location", "Estante 3".to_owned());
    let outcome = batch().classify(&read, &codes(), &UNBOUND, Title::Stored(9));
    let ItemOutcome::New { fields } = outcome else {
        panic!("new, not {outcome:?}");
    };
    assert_eq!(fields.location, Some(SublocationId(4)));
}

#[test]
fn a_missing_barcode_needs_the_staff_choice() {
    let read = copy("T1", "");
    assert_eq!(
        batch().classify(&read, &codes(), &UNBOUND, Title::Creates),
        ItemOutcome::Refused(ItemRefusal::MissingBarcode)
    );
    let accepted =
        ItemBatch::new(&MAPPED, true).classify(&read, &codes(), &UNBOUND, Title::Creates);
    assert!(matches!(accepted, ItemOutcome::New { fields } if fields.barcode.is_none()));
}

#[test]
fn barcodes_and_identities_are_unique_across_the_batch() {
    let mut batch = batch();
    let codes = codes();
    assert!(matches!(
        batch.classify(&copy("T1", "0001"), &codes, &UNBOUND, Title::Creates),
        ItemOutcome::New { .. }
    ));
    assert_eq!(
        batch.classify(&copy("T2", "0001"), &codes, &UNBOUND, Title::Creates),
        ItemOutcome::Refused(ItemRefusal::RepeatedBarcode)
    );
    assert_eq!(
        batch.classify(&copy("T1", "0003"), &codes, &UNBOUND, Title::Creates),
        ItemOutcome::Refused(ItemRefusal::RepeatedIdentity)
    );
}

#[test]
fn a_barcode_in_the_catalog_matches_only_on_the_same_instance() {
    let seen = SeenItem::Unbound {
        barcode: Some(Holder {
            item: 40,
            instance: 9,
        }),
    };
    let read = copy("T1", "0001");
    assert_eq!(
        batch().classify(&read, &codes(), &seen, Title::Stored(9)),
        ItemOutcome::Matched { item: 40 }
    );
    for title in [Title::Stored(8), Title::Creates] {
        assert_eq!(
            batch().classify(&read, &codes(), &seen, title),
            ItemOutcome::Refused(ItemRefusal::BarcodeTaken)
        );
    }
}

#[test]
fn a_known_copy_is_compared_on_its_mapped_fields() {
    let holder = Holder {
        item: 40,
        instance: 9,
    };
    let mut on_file = stored("0001");
    // A field the recipe does not map never counts.
    on_file.call_number = Some("869.3 A".to_owned());
    let seen = SeenItem::Bound {
        holder,
        stored: Box::new(on_file.clone()),
    };
    assert_eq!(
        batch().classify(&copy("T1", "0001"), &codes(), &seen, Title::Stored(9)),
        ItemOutcome::Imported { item: 40 }
    );
    on_file.price = Some(Money(1500));
    on_file.barcode = Some("0009".to_owned());
    let seen = SeenItem::Bound {
        holder,
        stored: Box::new(on_file),
    };
    assert_eq!(
        batch().classify(&copy("T1", "0001"), &codes(), &seen, Title::Stored(9)),
        ItemOutcome::Differs {
            item: 40,
            fields: vec!["barcode", "price"]
        }
    );
    // An Item never moves to another Instance.
    for title in [Title::Stored(8), Title::Creates] {
        assert_eq!(
            batch().classify(&copy("T1", "0001"), &codes(), &seen, title),
            ItemOutcome::Refused(ItemRefusal::OtherInstance)
        );
    }
}

#[test]
fn a_refused_title_refuses_its_copies_and_counts_add_up() {
    let mut batch = batch();
    let codes = codes();
    let outcomes = [
        batch.classify(&copy("T1", "0001"), &codes, &UNBOUND, Title::Refused),
        batch.classify(&copy("T2", "0002"), &codes, &UNBOUND, Title::Creates),
        batch.classify(&copy("T3", "0003"), &codes, &UNBOUND, Title::Creates),
    ];
    assert_eq!(outcomes[0], ItemOutcome::Refused(ItemRefusal::Title));
    let mut counts = ItemCounts::default();
    for outcome in &outcomes {
        counts.add(outcome);
    }
    assert_eq!((counts.new, counts.refused), (2, 1));
}
