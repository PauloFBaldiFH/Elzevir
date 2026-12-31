// SPDX-License-Identifier: GPL-3.0-or-later
//! Whose rules charge a lost Item and give the charge back, through the store, replayed
//! against the recording of `tools/koha-parity/which_branch_rules.pl`
//! (docs/specs/circulation/branch-rules.md, item 9).

use super::hold_fees::option;
use super::rule_branches::{DAY, Network, PLACES, moment, recorded, whose};
use super::*;

/// Due long before [`DAY`].
const DUE: &str = "2026-10-01T23:59:00-03:00";

/// The processing fee of the first branch, in cents; each one after has 1.00 more. The rule
/// for every branch has one less.
const FEE: i64 = 200;

impl Network {
    /// The first Item, which has a price, lent and with no charge.
    fn on_loan_and_priced(&self) {
        self.write(
            "DELETE FROM account_offsets; DELETE FROM account_lines;
             UPDATE items SET lost = 0, lost_on = NULL, replacement_price_cents = 4500
             WHERE barcode = '0001'",
        );
        self.lent(DUE);
    }

    /// Changes the lost status of the first Item, by somebody at the desk.
    fn lost_at_the_desk(&self, from: i64, to: i64) -> ItemStatusChanged {
        let id = self
            .library
            .read("SELECT id FROM items WHERE barcode = '0001'");
        let change = ItemStatusChange {
            item: ItemId(id),
            kind: StatusKind::Lost,
            from,
            to,
            desk: Some(self.at("desk")),
            at: moment(DAY),
            price: None,
        };
        match submit(
            &self.library.store,
            WriteCommand::Circulation(CirculationCommand::SetItemStatus(change)),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::ItemStatusChanged(done))) => done,
            other => panic!("{other:?}"),
        }
    }

    /// The loss of the first Item, by who says it: whose fee it has and the branch of its
    /// two charges, as the recording writes them.
    fn loss(&self, who: &str) -> String {
        self.on_loan_and_priced();
        if who == "desk" {
            self.lost_at_the_desk(0, 1);
        } else {
            let settings = LongOverdueSettings {
                days: 30,
                max_days: DEFAULT_MAX_DAYS,
                lost_status: 1,
                charge: true,
                mark_returned: false,
                skip_lost_statuses: Vec::new(),
            };
            mark_long_overdue(&self.library, DAY, settings);
        }
        let read = |sql: &str| self.library.read::<i64>(sql);
        assert_eq!(read("SELECT count(*) FROM account_lines"), 2);
        let one = "SELECT count(DISTINCT coalesce(branch_id, 0)) FROM account_lines";
        assert_eq!(read(one), 1, "the two charges are of one branch");
        let fee = read("SELECT amount FROM account_lines WHERE debit_type = 'PROCESSING'") / 100;
        let of = read("SELECT coalesce(max(branch_id), 0) FROM account_lines");
        format!(
            "{}\tline of {}",
            if fee < FEE / 100 {
                "every"
            } else {
                whose(fee, FEE / 100)
            },
            PLACES
                .into_iter()
                .find(|place| self.at(place).0 == of)
                .unwrap_or("-")
        )
    }
}

#[test]
fn a_loss_is_charged_by_the_branch_the_network_chose_as_in_koha() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::new(&dir);
    let fee = |cents: i64| Some(format!("{}.00", cents / 100));
    network.rule("every", "lost_item_processing_fee", fee(FEE - 100));
    for (n, place) in (0..).zip(PLACES) {
        network.rule(place, "lost_item_processing_fee", fee(FEE + 100 * n));
    }
    for item in ["homebranch", "holdingbranch"] {
        option(&network.library, ChoiceKey::ItemBranch, item);
        for rules_of in ["ItemHomeLibrary", "PatronLibrary", "PickupLibrary"] {
            option(&network.library, ChoiceKey::LossRulesOf, rules_of);
            let control = format!("HomeOrHoldingBranch={item},LostChargesControl={rules_of}");
            let cases = recorded("lost_fee", &control);
            assert_eq!(cases.len(), 2);
            for (who, answer) in cases {
                assert_eq!(network.loss(who), answer, "{control} {who}");
            }
        }
    }
}

#[test]
fn a_found_item_gives_back_by_the_branch_the_network_chose_as_in_koha() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::new(&dir);
    for rules_of in ["CheckinLibrary", "ItemHomeBranch", "ItemHoldingBranch"] {
        option(&network.library, ChoiceKey::RefundRulesOf, rules_of);
        let cases = recorded(
            "lost_refund",
            &format!("RefundLostOnReturnControl={rules_of}"),
        );
        assert_eq!(cases.len(), 5);
        for (case, answer) in cases {
            let place = case.strip_prefix("refused at ").unwrap();
            network.rule(place, "lostreturn", Some("0".to_owned()));
            network.on_loan_and_priced();
            network.lost_at_the_desk(0, 1);
            let found = network.lost_at_the_desk(1, 0).found;
            network.rule(place, "lostreturn", None);
            let ours = if found.lost_refunded.is_some() {
                "refund"
            } else {
                "no refund"
            };
            assert_eq!(ours, answer, "{rules_of} {case}");
        }
    }
}
