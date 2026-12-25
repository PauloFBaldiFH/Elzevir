// SPDX-License-Identifier: GPL-3.0-or-later
//! Which "not for loan" statuses keep an Item from filling a hold, as Koha's `CheckReserves`
//! answers (docs/specs/circulation/holds.md, item 13).

use elzevir_domain::hold::kept_from_holds;

/// Every case of `tools/koha-parity/status_hold.pl`.
#[test]
fn an_item_fills_the_holds_koha_lets_it_fill() {
    let mut compared = 0;
    for line in include_str!("data/koha-status-hold-oracle.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let [left_out, status, found] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line:?}");
        };
        let left_out: Vec<i64> = left_out
            .split('|')
            .filter(|status| *status != "none")
            .map(|status| status.parse().unwrap())
            .collect();
        let kept = kept_from_holds(status.parse().unwrap(), &left_out, false, true);
        assert_eq!(!kept, found == "yes", "{line}");
        compared += 1;
    }
    assert_eq!(compared, 30);
}
