// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item is kept once it passes the desk, as Koha keeps it
//! (docs/specs/circulation/lost-items.md, item 2b).

use elzevir_domain::catalog::{BranchId, SublocationId};
use elzevir_domain::desk_status::DeskMoment;
use elzevir_domain::shelf_rule::{PlaceGiven, PlaceHad, ShelfRule, Standing, after_the_desk};

const HOME: BranchId = BranchId(1);

fn place(code: &str) -> Option<SublocationId> {
    ["A", "B", "CART", "PROC"]
        .iter()
        .zip(1..)
        .find(|(known, _)| **known == code)
        .map(|(_, id)| SublocationId(id))
}

const fn passes(code: &str) -> bool {
    matches!(code.as_bytes(), b"CART" | b"PROC")
}

/// The location and the permanent location of Koha as where the Item stands here.
fn standing(at: &str, own: &str) -> Standing {
    match place(at) {
        Some(at_place) if passes(at) => Standing::Passing {
            at: at_place,
            own: place(own),
        },
        at => Standing::Own(at),
    }
}

/// The rules of a recorded case: `A: B;_BLANK_: A`.
fn rules(moment: DeskMoment, written: &str) -> Vec<ShelfRule> {
    written
        .split(';')
        .filter_map(|rule| rule.split_once(": "))
        .map(|(from, to)| ShelfRule {
            moment,
            branch: HOME,
            from: match from {
                "_ALL_" => PlaceHad::Any,
                "_BLANK_" => PlaceHad::Nowhere,
                code => PlaceHad::At(place(code).unwrap()),
            },
            to: match to {
                "_BLANK_" => PlaceGiven::Nowhere,
                "_PERM_" => PlaceGiven::Own,
                code if passes(code) => PlaceGiven::Passing(place(code).unwrap()),
                code => PlaceGiven::At(place(code).unwrap()),
            },
        })
        .collect()
}

/// Every case of `tools/koha-parity/shelf_rule.pl`. In Koha a lent Item leaves the cart by
/// itself and leaves `PROC` only by a rule; here it leaves any location it passes through,
/// so the lent Items in `PROC` are compared as if they had gone back first.
#[test]
fn an_item_is_kept_where_koha_keeps_it() {
    let recorded = include_str!("data/koha-shelf-rule-oracle.tsv");
    let cases: Vec<Vec<&str>> = recorded
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    let mut lent_in_process = 0;
    for case in &cases {
        let [moment, written, at, own, at_after, own_after] = case[..] else {
            panic!("{case:?}");
        };
        let lent = moment == "out";
        let moment = if lent {
            DeskMoment::CheckOut
        } else {
            DeskMoment::CheckIn
        };
        let mut expected = standing(at_after, own_after);
        if lent && at == "PROC" {
            lent_in_process += 1;
            let shelved = cases
                .iter()
                .find(|other| other[..4] == ["out", written, own, own])
                .unwrap();
            expected = standing(shelved[4], shelved[5]);
        }
        let after = after_the_desk(&rules(moment, written), moment, HOME, standing(at, own));
        assert_eq!(after, expected, "{case:?}");
    }
    assert_eq!((cases.len(), lent_in_process), (156, 13));
}
