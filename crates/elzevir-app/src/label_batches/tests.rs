// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeSet;

use elzevir_domain::catalog::ItemId;
use proptest::prelude::*;

use super::{
    BatchSummary, Direction, EntryId, LabelBatchCommand, LabelBatchId, LabelBatchRefusal,
    MAX_ENTRIES, duplicates, moved, offered, within_limit,
};

fn entries(ids: &[i64]) -> Vec<EntryId> {
    ids.iter().copied().map(EntryId).collect()
}

fn chosen(ids: &[i64]) -> BTreeSet<EntryId> {
    ids.iter().copied().map(EntryId).collect()
}

#[test]
fn remove_duplicates_keeps_the_first_entry_of_each_item() {
    let batch = [
        (EntryId(1), ItemId(7)),
        (EntryId(2), ItemId(8)),
        (EntryId(3), ItemId(7)),
        (EntryId(4), ItemId(7)),
        (EntryId(5), ItemId(9)),
        (EntryId(6), ItemId(8)),
    ];
    assert_eq!(duplicates(&batch), entries(&[3, 4, 6]));
    assert!(duplicates(&batch[..2]).is_empty());
}

#[test]
fn chosen_entries_move_one_place_together() {
    let order = entries(&[1, 2, 3, 4, 5]);
    assert_eq!(
        moved(&order, &chosen(&[3, 4]), Direction::Up),
        entries(&[1, 3, 4, 2, 5])
    );
    assert_eq!(
        moved(&order, &chosen(&[3, 4]), Direction::Down),
        entries(&[1, 2, 5, 3, 4])
    );
    assert_eq!(
        moved(&order, &chosen(&[2, 4]), Direction::Up),
        entries(&[2, 1, 4, 3, 5])
    );
}

#[test]
fn entries_at_the_end_they_move_to_stay() {
    let order = entries(&[1, 2, 3, 4]);
    assert_eq!(
        moved(&order, &chosen(&[1, 3]), Direction::Up),
        entries(&[1, 3, 2, 4])
    );
    assert_eq!(moved(&order, &chosen(&[1, 2]), Direction::Up), order);
    assert_eq!(moved(&order, &chosen(&[4]), Direction::Down), order);
    assert_eq!(moved(&order, &chosen(&[3, 4]), Direction::Down), order);
}

proptest! {
    #[test]
    fn moving_keeps_every_entry_once(
        size in 0_usize..30,
        picks in proptest::collection::btree_set(0_i64..30, 0..10),
        up in any::<bool>(),
    ) {
        let order: Vec<EntryId> = (0..i64::try_from(size).unwrap()).map(EntryId).collect();
        let chosen: BTreeSet<EntryId> = picks.into_iter().map(EntryId).collect();
        let direction = if up { Direction::Up } else { Direction::Down };
        let after = moved(&order, &chosen, direction);
        let mut sorted = after.clone();
        sorted.sort();
        prop_assert_eq!(sorted, order.clone());
        // Unchosen entries keep their order among themselves, and so do chosen ones.
        let keep = |list: &[EntryId], take: bool| -> Vec<EntryId> {
            list.iter().copied().filter(|entry| chosen.contains(entry) == take).collect()
        };
        prop_assert_eq!(keep(&after, true), keep(&order, true));
        prop_assert_eq!(keep(&after, false), keep(&order, false));
        // Each entry moves at most one place, except an unchosen one passed by a block.
        for (place, entry) in after.iter().enumerate() {
            let before = order.iter().position(|other| other == entry).unwrap();
            if chosen.contains(entry) {
                prop_assert!(place.abs_diff(before) <= 1);
            }
        }
    }
}

#[test]
fn a_batch_holds_at_most_five_thousand_entries() {
    let items: Vec<ItemId> = (0..10).map(ItemId).collect();
    assert_eq!(within_limit(MAX_ENTRIES - 10, &items), Ok(items.clone()));
    assert_eq!(
        within_limit(MAX_ENTRIES - 9, &items),
        Err(LabelBatchRefusal::TooMany {
            has: MAX_ENTRIES - 9,
            adding: 10
        })
    );
    let too_many = vec![ItemId(1); MAX_ENTRIES + 1];
    assert_eq!(
        LabelBatchCommand::Create {
            description: None,
            items: too_many,
        }
        .checked(),
        Err(LabelBatchRefusal::TooMany {
            has: 0,
            adding: MAX_ENTRIES + 1
        })
    );
}

#[test]
fn descriptions_are_trimmed_and_limited() {
    let describe = |text: &str| LabelBatchCommand::Describe {
        batch: LabelBatchId(3),
        description: Some(text.to_owned()),
    };
    assert_eq!(
        describe("  March donation ").checked(),
        Ok(LabelBatchCommand::Describe {
            batch: LabelBatchId(3),
            description: Some("March donation".to_owned()),
        })
    );
    assert_eq!(
        describe("   ").checked(),
        Ok(LabelBatchCommand::Describe {
            batch: LabelBatchId(3),
            description: None,
        })
    );
    assert_eq!(describe(&"é".repeat(500)).checked().map(|_| ()), Ok(()));
    assert_eq!(
        describe(&"é".repeat(501)).checked(),
        Err(LabelBatchRefusal::DescriptionTooLong)
    );
}

#[test]
fn adding_removing_or_moving_nothing_is_refused() {
    let batch = LabelBatchId(1);
    for command in [
        LabelBatchCommand::Add {
            batch,
            items: Vec::new(),
        },
        LabelBatchCommand::Remove {
            batch,
            entries: Vec::new(),
        },
        LabelBatchCommand::Move {
            batch,
            entries: Vec::new(),
            direction: Direction::Up,
        },
    ] {
        assert_eq!(command.checked(), Err(LabelBatchRefusal::NothingChosen));
    }
    let empty = LabelBatchCommand::Create {
        description: None,
        items: Vec::new(),
    };
    assert_eq!(empty.checked(), Ok(empty));
}

#[test]
fn a_way_in_offers_the_ten_most_recently_changed_then_the_rest_by_number() {
    let batches: Vec<BatchSummary> = (1..=13)
        .map(|number| BatchSummary {
            id: LabelBatchId(number),
            description: None,
            entries: 0,
            // Batch 1 changed last, then 2, and so on; 13 changed first.
            changed_at: format!("2026-12-{:02}T10:00:00Z", 30 - number),
            changed_by: None,
        })
        .collect();
    let numbers: Vec<i64> = offered(batches).iter().map(|batch| batch.id.0).collect();
    assert_eq!(numbers, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 13, 12, 11]);
    assert!(offered(Vec::new()).is_empty());
}
