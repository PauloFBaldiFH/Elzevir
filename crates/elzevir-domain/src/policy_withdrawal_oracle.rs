// SPDX-License-Identifier: GPL-3.0-or-later
//! What keeps an Item from being withdrawn against Koha's own code, recorded by
//! `tools/koha-parity/withdrawal_blocks.pl` (docs/specs/circulation/lost-items.md, item 6),
//! with each value of `PreventWithdrawingItemsStatus` saved in the institution row.

use super::*;
use crate::withdrawal::{WithdrawalBlock, WithdrawalBlocks};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-withdrawal-blocks-oracle.tsv");

/// Koha: `Koha::Item::store`.
#[test]
fn an_item_on_loan_or_in_transit_is_withdrawn_as_in_koha() {
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(lines.len(), 96);
    for fields in lines {
        let [preference, lent, transfer, _from, to, answer] = fields[..] else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            block_withdrawing_when: Some(WithdrawalBlocks::from_koha(preference)),
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        // Taking the status off is never refused.
        let found = (to != "0")
            .then(|| {
                policy
                    .block_withdrawing_when()
                    .value
                    .found(lent == "1", transfer == "sent")
            })
            .flatten();
        let said = match found {
            None => "ok",
            Some(WithdrawalBlock::OnLoan) => "onloan_cannot_withdraw",
            Some(WithdrawalBlock::InTransit) => "intransit_cannot_withdraw",
        };
        assert_eq!(said, answer, "{fields:?}");
    }
}
