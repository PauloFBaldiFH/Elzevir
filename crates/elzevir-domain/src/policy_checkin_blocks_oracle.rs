// SPDX-License-Identifier: GPL-3.0-or-later
//! The check-in rows of the block matrix against Koha's own code, recorded by
//! `tools/koha-parity/checkin_blocks.pl` (docs/specs/circulation/desk-exceptions.md, items
//! 25 to 27): a withdrawn Item and a lost one, on loan and not, with each value of the
//! preference saved in the institution row, end as they end in Koha.

use super::*;
use crate::catalog::BranchId;
use crate::checkin::{
    CheckinFacts, CheckinRefusal, LoanOutcome, LostOutcome, ReturnPolicy, checkin,
};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-checkin-blocks-oracle.tsv");

/// Koha: `C4::Circulation::AddReturn` (`withdrawn`, `WasLost` and `NotIssued`).
#[test]
fn the_checkin_rows_decide_as_koha_decides() {
    let at = jiff::civil::date(2026, 11, 19)
        .at(10, 0, 0, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap();
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(lines.len(), 16);
    for fields in lines {
        let [
            preference,
            value,
            status,
            on_loan,
            returned,
            messages,
            still_lost,
            kept,
        ] = fields[..]
        else {
            panic!("{fields:?}");
        };
        let (on, status, on_loan) = (value == "1", status.parse().unwrap(), on_loan == "1");
        let messages: Vec<&str> = messages.split(',').collect();
        let mut row = CirculationRow::EMPTY;
        let mut facts = CheckinFacts {
            desk: BranchId(1),
            home: BranchId(1),
            holding: BranchId(1),
            withdrawn: 0,
            lost: 0,
            due: on_loan.then(|| at.clone()),
            transfer: None,
            policy: ReturnPolicy::Home,
            held: false,
            return_blocked: false,
            at: at.clone(),
        };
        match preference {
            "BlockReturnOfWithdrawnItems" => {
                row.block_withdrawn_returns = Some(on);
                facts.withdrawn = status;
            }
            "BlockReturnOfLostItems" => {
                row.block_lost_returns = Some(on);
                facts.lost = status;
            }
            _ => panic!("{fields:?}"),
        }
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        match checkin(&facts, &policy.checkin()) {
            Err(CheckinRefusal::Withdrawn) => {
                assert!(messages.contains(&"withdrawn"), "{fields:?}");
                assert_eq!((returned, kept == "1"), ("0", on_loan), "{fields:?}");
            }
            Err(refusal) => panic!("{refusal:?} {fields:?}"),
            Ok(done) => {
                let ended = matches!(done.loan, LoanOutcome::Ended { .. });
                assert_eq!(ended, returned == "1", "{fields:?}");
                assert_eq!(
                    done.loan == LoanOutcome::NotOnLoan,
                    messages.contains(&"NotIssued"),
                    "{fields:?}"
                );
                assert_eq!(
                    done.loan == LoanOutcome::KeptLost,
                    kept == "1",
                    "{fields:?}"
                );
                assert_eq!(
                    done.lost != LostOutcome::NotLost,
                    messages.contains(&"WasLost"),
                    "{fields:?}"
                );
                assert_eq!(
                    done.lost == LostOutcome::StaysLost,
                    still_lost == "1",
                    "{fields:?}"
                );
            }
        }
    }
}
