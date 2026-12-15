// SPDX-License-Identifier: GPL-3.0-or-later
use proptest::prelude::*;

use super::*;

#[test]
fn added_patrons_join_the_end_in_the_order_given() {
    let added = with_added(&[1, 2], &[5, 2, 4, 5]).unwrap();
    assert_eq!(added.list, [1, 2, 5, 4]);
    assert_eq!((added.joined, added.already), (2, 2));
}

#[test]
fn a_list_past_its_limit_is_refused_whole() {
    let full: Vec<usize> = (0..MAX_PATRONS).collect();
    assert_eq!(with_added(&full, &[0]).unwrap().joined, 0);
    assert_eq!(
        with_added(&full, &[MAX_PATRONS]),
        Err(RoutingRefusal::TooMany)
    );
}

#[test]
fn moving_takes_the_patron_out_and_puts_them_back_at_the_position() {
    // Koha's `reorder_members`: [a b c d], d to rank 2 gives [a d b c].
    assert_eq!(moved(&['a', 'b', 'c', 'd'], 'd', 2), ['a', 'd', 'b', 'c']);
    assert_eq!(moved(&['a', 'b', 'c', 'd'], 'a', 3), ['b', 'c', 'a', 'd']);
    assert_eq!(moved(&['a', 'b', 'c'], 'a', 1), ['a', 'b', 'c']);
}

#[test]
fn a_position_past_the_end_puts_the_patron_last() {
    assert_eq!(moved(&['a', 'b', 'c'], 'a', 9), ['b', 'c', 'a']);
}

#[test]
fn position_zero_or_a_stranger_changes_nothing() {
    assert_eq!(moved(&['a', 'b'], 'b', 0), ['a', 'b']);
    assert_eq!(moved(&['a', 'b'], 'z', 1), ['a', 'b']);
}

#[test]
fn removing_keeps_the_others_in_order() {
    assert_eq!(removed(&['a', 'b', 'c'], 'b'), ['a', 'c']);
    assert_eq!(removed(&['a', 'b'], 'z'), ['a', 'b']);
}

#[test]
fn a_note_is_trimmed_and_limited() {
    assert_eq!(
        kept_note("  Pass it on.\n"),
        Ok(Some("Pass it on.".to_owned()))
    );
    assert_eq!(kept_note("   "), Ok(None));
    let long = "é".repeat(MAX_NOTE_CHARS + 1);
    assert_eq!(kept_note(&long), Err(MAX_NOTE_CHARS + 1));
    assert!(kept_note(&"é".repeat(MAX_NOTE_CHARS)).is_ok());
}

proptest! {
    #[test]
    fn every_change_keeps_each_patron_once(
        list in proptest::collection::btree_set(0u16..50, 0..20),
        patron in 0u16..60,
        position in 0usize..25,
    ) {
        let list: Vec<u16> = list.into_iter().collect();
        for changed in [moved(&list, patron, position), removed(&list, patron)] {
            let mut sorted = changed.clone();
            sorted.sort_unstable();
            sorted.dedup();
            prop_assert_eq!(sorted.len(), changed.len());
        }
        let after = moved(&list, patron, position);
        prop_assert_eq!(after.len(), list.len());
        if list.contains(&patron) && position > 0 {
            let at = after.iter().position(|it| *it == patron).unwrap();
            prop_assert_eq!(at, (position - 1).min(list.len() - 1));
        }
    }
}
