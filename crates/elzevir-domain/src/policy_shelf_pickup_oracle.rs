// SPDX-License-Identifier: GPL-3.0-or-later
//! The pickup branches closed because the title is on the shelf there, against Koha's own
//! code, recorded by `tools/koha-parity/shelf_pickup.pl` (docs/specs/circulation/holds.md,
//! item 4.10).

use super::*;
use crate::catalog::BranchId;
use crate::hold::{ItemAtBranch, closed_pickups};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-shelf-pickup-oracle.tsv");

/// The pickup branch, and the other one, which always has an Item on the shelf.
const HERE: BranchId = BranchId(1);
const AWAY: BranchId = BranchId(2);

/// Koha: `opac-reserve.pl` (`not_available_at`). The form, once sent, refuses nothing, which
/// is DEV-0030.
#[test]
fn the_form_closes_the_branches_koha_closes() {
    let at = |holding, not_for_loan, lent| ItemAtBranch {
        holding,
        not_for_loan,
        lent,
    };
    let mut lines = 0;
    for line in ORACLE.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [allowed, listed, state, closed, refused] = fields[..] else {
            panic!("{line}");
        };
        let mut items = vec![at(AWAY, 0, false)];
        match state {
            "none" => {}
            "lent" => items.push(at(HERE, 0, true)),
            "lent+shelf" => items.extend([at(HERE, 0, true), at(HERE, 0, false)]),
            "ordered" => items.push(at(HERE, -1, false)),
            "reference" => items.push(at(HERE, 1, false)),
            "shelf" | "lost" | "damaged" | "withdrawn" | "waiting" => {
                items.push(at(HERE, 0, false));
            }
            _ => panic!("{line}"),
        }
        let row = CirculationRow {
            pickup_where_on_shelf: Some(allowed == "1"),
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let applies = !policy.pickup_where_on_shelf().value && listed == "0";
        let here = applies && closed_pickups(&items).contains(&HERE);
        assert_eq!(here, closed == "1", "{line}");
        assert_eq!(refused, "0", "{line}");
        lines += 1;
    }
    assert_eq!(lines, 40);
}
