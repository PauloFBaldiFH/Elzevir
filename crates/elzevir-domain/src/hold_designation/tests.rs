// SPDX-License-Identifier: GPL-3.0-or-later
//! The branch that pulls for each hold: the comparison with Koha's queue, the examples of
//! ADR 0033 and the properties it asks for.

use proptest::prelude::*;

use super::*;

const A: BranchId = BranchId(1);
const B: BranchId = BranchId(2);
const C: BranchId = BranchId(3);

/// The 600 cases of `tools/koha-parity/holds_queue_branches.pl`, on Koha 26.05.06.
const RECORDING: &str = include_str!("../../tests/data/koha-holds-queue-branches-oracle.tsv");

fn branch(letter: char) -> BranchId {
    BranchId(i64::from(u32::from(letter)) - i64::from(u32::from('a')) + 1)
}

fn letters<const N: usize>(text: &str) -> [char; N] {
    text.chars().collect::<Vec<_>>().try_into().unwrap()
}

fn places(home: BranchId, holding: BranchId) -> ItemPlaces {
    ItemPlaces { home, holding }
}

fn waiting(pickup: BranchId) -> WaitingHold {
    WaitingHold {
        patron: pickup,
        pickup,
        item: None,
        designated: None,
    }
}

fn all_serve(
    holds: &[WaitingHold],
    items: &[ItemPlaces],
    order: &[BranchId],
) -> Vec<Result<Designation, Undesignated>> {
    let left_out = &BTreeSet::new();
    designate(holds, items, |_, _| true, Branches { order, left_out })
}

/// Every hold gets the Item it gets in Koha, but for one difference that the ADR decided: a
/// copy already at the pickup branch is taken before one of that branch that stands
/// elsewhere. The holds after such a one follow from it, so the case ends there.
#[test]
fn the_queue_of_a_title_is_kohas_but_for_the_copy_already_at_the_pickup_branch() {
    let (mut same, mut nearer) = (0, 0);
    for line in RECORDING.lines().filter(|line| !line.starts_with('#')) {
        let [order, items, holds, answer] =
            <[&str; 4]>::try_from(line.split('\t').collect::<Vec<_>>()).unwrap();
        let order: Vec<BranchId> = order.chars().map(branch).collect();
        let items: Vec<ItemPlaces> = items
            .split(' ')
            .map(|item| {
                let [home, holding] = letters(item).map(branch);
                places(home, holding)
            })
            .collect();
        let holds: Vec<WaitingHold> = holds
            .split(' ')
            .map(|hold| {
                let [patron, pickup, item] = letters(hold);
                WaitingHold {
                    patron: branch(patron),
                    pickup: branch(pickup),
                    item: item.to_digit(10).map(|n| usize::try_from(n).unwrap()),
                    designated: None,
                }
            })
            .collect();
        let ours = all_serve(&holds, &items, &order);
        let koha: Vec<Option<usize>> = answer.split(' ').map(|n| n.parse().ok()).collect();
        assert_eq!(ours.len(), koha.len(), "{line}");
        let first = ours
            .iter()
            .zip(&koha)
            .zip(&holds)
            .find(|((ours, koha), _)| ours.ok().map(|given| given.item) != **koha);
        let Some(((ours, koha), hold)) = first else {
            same += 1;
            continue;
        };
        assert_eq!(ours.unwrap().reason, Reason::Pickup, "{line}");
        let theirs = items.get(koha.unwrap()).unwrap();
        assert_eq!(theirs.home, hold.pickup, "{line}");
        assert_ne!(theirs.holding, hold.pickup, "{line}");
        nearer += 1;
    }
    assert_eq!((same, nearer), (534, 66));
}

/// ADR 0033, item 3: the pickup branch, then where a copy of it stands, then the order.
#[test]
fn a_hold_is_pulled_as_near_its_pickup_as_it_can_be() {
    let answer = |items: &[ItemPlaces]| {
        all_serve(&[waiting(A)], items, &[A, B, C])
            .into_iter()
            .map(|given| given.map(|given| (given.branch, given.reason)))
            .collect::<Vec<_>>()
    };
    let (at_a, of_a_at_c) = (places(B, A), places(A, C));
    let (at_b, at_c) = (places(B, B), places(C, C));
    assert_eq!(answer(&[at_b, of_a_at_c, at_a]), [Ok((A, Reason::Pickup))]);
    assert_eq!(answer(&[at_b, of_a_at_c]), [Ok((C, Reason::GoesHome))]);
    assert_eq!(answer(&[at_c, at_b]), [Ok((B, Reason::Order))]);
    assert_eq!(answer(&[]), [Err(Undesignated::NoCopy)]);
}

/// A branch missing from the order is asked last instead of never.
#[test]
fn a_branch_missing_from_the_order_comes_last() {
    let items = [places(B, B), places(C, C)];
    let chosen = |order: &[BranchId]| all_serve(&[waiting(A)], &items, order)[..].to_vec();
    assert!(matches!(
        chosen(&[C])[..],
        [Ok(Designation { branch: C, .. })]
    ));
    assert!(matches!(
        all_serve(&[waiting(A)], &[places(B, B)], &[C])[..],
        [Ok(Designation { branch: B, .. })]
    ));
}

/// Closed branches are left out, and the reason tells a day closed from no copy at all and
/// from a queue longer than the shelf.
#[test]
fn the_reason_of_no_branch_is_told() {
    let items = [places(B, B)];
    let closed = BTreeSet::from([B]);
    let answer = |holds: &[WaitingHold], left_out| {
        let branches = Branches {
            order: &[A, B, C],
            left_out,
        };
        designate(
            holds,
            &items,
            |hold, _| holds.get(hold).unwrap().pickup != C,
            branches,
        )
    };
    let open = BTreeSet::new();
    assert_eq!(answer(&[waiting(A)], &closed), [Err(Undesignated::Closed)]);
    assert_eq!(answer(&[waiting(C)], &closed), [Err(Undesignated::NoCopy)]);
    assert!(matches!(
        answer(&[waiting(A), waiting(A)], &open)[..],
        [Ok(Designation { branch: B, .. }), Err(Undesignated::Taken)]
    ));
}

/// Somebody may be at the shelf of the branch designated, so a nearer copy that comes back
/// does not move the row; the queue still comes first when the copies do not reach everybody.
#[test]
fn a_designation_stays_while_it_leaves_nobody_out() {
    let kept = WaitingHold {
        designated: Some(C),
        ..waiting(A)
    };
    let items = [places(A, A), places(C, C)];
    assert!(matches!(
        all_serve(&[kept], &items, &[A, B, C])[..],
        [Ok(Designation {
            branch: C,
            reason: Reason::Kept,
            ..
        })]
    ));
    // One copy, and somebody now comes before.
    let one = [places(C, C)];
    assert!(matches!(
        all_serve(&[waiting(B), kept], &one, &[A, B, C])[..],
        [Ok(Designation { branch: C, .. }), Err(Undesignated::Taken)]
    ));
}

/// Shuffled, a title keeps its order, and over many titles each branch comes first about as
/// often as the others.
#[test]
fn a_shuffled_order_is_the_titles_own() {
    let order = [A, B, C];
    let mut first = [0; 3];
    for title in 1..=3000 {
        let shuffled = shuffled_for(&order, InstanceId(title));
        assert_eq!(shuffled, shuffled_for(&[C, A, B], InstanceId(title)));
        assert_eq!(
            shuffled.iter().copied().collect::<BTreeSet<_>>(),
            order.into()
        );
        for (count, branch) in first.iter_mut().zip(order) {
            *count += i32::from(shuffled.first() == Some(&branch));
        }
    }
    assert!(
        first.iter().all(|count| (900..1100).contains(count)),
        "{first:?}"
    );
}

/// A title of up to eight holds and eight Items over four branches, with an answer of
/// whether each Item serves each hold.
fn title() -> impl Strategy<
    Value = (
        Vec<WaitingHold>,
        Vec<ItemPlaces>,
        Vec<bool>,
        BTreeSet<BranchId>,
    ),
> {
    let one = || (1_i64..=4).prop_map(BranchId);
    let hold = (
        one(),
        one(),
        proptest::option::weighted(0.2, 0_usize..8),
        proptest::option::of(one()),
    )
        .prop_map(|(patron, pickup, item, designated)| WaitingHold {
            patron,
            pickup,
            item,
            designated,
        });
    let item = (one(), one()).prop_map(|(home, holding)| places(home, holding));
    (
        proptest::collection::vec(hold, 0..8),
        proptest::collection::vec(item, 0..8),
        proptest::collection::vec(any::<bool>(), 16),
        proptest::collection::btree_set(one(), 0..3),
    )
}

/// Whether an Item serves a hold, by the branches alone, as a limit of transfer does.
fn allowed(answers: &[bool], hold: &WaitingHold, item: &ItemPlaces) -> bool {
    let index = usize::try_from((hold.pickup.0 - 1) * 4 + item.holding.0 - 1).unwrap();
    *answers.get(index).unwrap()
}

proptest! {
    /// Only a copy that serves, on the shelf of an open branch, and never one for two holds.
    #[test]
    fn no_item_counts_for_two_holds((holds, items, answers, closed) in title()) {
        let branches = Branches { order: &[C, A], left_out: &closed };
        let chosen = designate(&holds, &items, |h, i| allowed(&answers, holds.get(h).unwrap(), items.get(i).unwrap()), branches);
        prop_assert_eq!(chosen.len(), holds.len());
        let mut counted = BTreeSet::new();
        for (hold, given) in holds.iter().zip(&chosen) {
            let Ok(given) = given else { continue };
            let item = items.get(given.item).unwrap();
            prop_assert_eq!(item.holding, given.branch);
            prop_assert!(allowed(&answers, hold, item));
            prop_assert!(!closed.contains(&given.branch));
            prop_assert!(hold.item.is_none_or(|asked| asked == given.item));
            prop_assert!(counted.insert(given.item));
        }
    }

    /// Asked again with its own answer, a title keeps every branch.
    #[test]
    fn an_answer_is_kept_when_asked_again((mut holds, items, answers, closed) in title()) {
        let branches = Branches { order: &[C, A], left_out: &closed };
        let ask = |holds: &[WaitingHold]| {
            designate(holds, &items, |h, i| allowed(&answers, holds.get(h).unwrap(), items.get(i).unwrap()), branches)
                .into_iter()
                .map(|given| given.map(|given| given.branch))
                .collect::<Vec<_>>()
        };
        let first = ask(&holds);
        for (hold, given) in holds.iter_mut().zip(&first) {
            hold.designated = given.ok();
        }
        prop_assert_eq!(ask(&holds), first);
    }

    /// What was designated before never leaves without a branch a hold that would have one.
    #[test]
    fn keeping_costs_nobody_a_copy((holds, items, answers, closed) in title()) {
        let branches = Branches { order: &[C, A], left_out: &closed };
        let ask = |holds: &[WaitingHold]| {
            designate(holds, &items, |h, i| allowed(&answers, holds.get(h).unwrap(), items.get(i).unwrap()), branches)
        };
        let anew: Vec<_> = holds.iter().map(|h| WaitingHold { designated: None, ..*h }).collect();
        for (kept, anew) in ask(&holds).iter().zip(ask(&anew)) {
            prop_assert!(kept.is_ok() || anew.is_err());
        }
    }
}
