// SPDX-License-Identifier: GPL-3.0-or-later
//! `opacitemholds` (docs/specs/circulation/holds.md, item 4.9).

use elzevir_app::loans::LoanDesk;
use elzevir_domain::catalog::{ItemId, PolicyId};
use elzevir_domain::hold::HoldChoices;

use super::*;

/// The recording of `tools/koha-parity/opac_item_holds.pl`.
const ORACLE: &str = include_str!("../data/koha-opac-item-holds-oracle.tsv");

impl Library {
    /// The policy of the Item type named `name`.
    fn policy(&self, name: &str) -> PolicyId {
        self.store
            .codes()
            .unwrap()
            .policies
            .into_iter()
            .find(|policy| policy.name == name)
            .unwrap()
            .id
    }

    /// Sets `opacitemholds` for the policy named `name` to `value`, or leaves it unset.
    fn opac_item_rule(&self, name: &str, value: Option<&str>) {
        let Some(value) = value else {
            return;
        };
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey {
                    policy: Some(self.policy(name)),
                    ..RuleScopeKey::default()
                },
                values: [("opacitemholds".to_owned(), Some(value.to_owned()))]
                    .into_iter()
                    .collect(),
            })),
        )
        .unwrap();
    }

    fn item_id(&self, barcode: &str) -> ItemId {
        ItemId(
            self.store
                .readers()
                .read(|c| {
                    c.query_row(
                        "SELECT id FROM items WHERE barcode = ?1",
                        [barcode],
                        |row| row.get(0),
                    )
                })
                .unwrap(),
        )
    }

    /// What the patron's hold form offers.
    fn choices(&self, patron: PatronId) -> HoldChoices {
        self.store
            .hold_choices(patron, self.instance, date(2026, 11, 20))
            .unwrap()
            .unwrap()
    }
}

/// A record with two lent Items, A of "Livros" and B of "Periódicos", each policy with its
/// `opacitemholds`, and a patron about to hold it.
fn two_lent(a: Option<&str>, b: Option<&str>) -> (Library, PatronId) {
    let library = library(Some("1"));
    library.item_of("P1", "000A", ItemStatus::default());
    library.item_of("P2", "000B", ItemStatus::default());
    let other = library.patron("000900");
    library.lend(other, "000A");
    library.lend(other, "000B");
    library.opac_item_rule("Livros", a);
    library.opac_item_rule("Periódicos", b);
    let asks = library.patron("000901");
    (library, asks)
}

/// Pass 2 probe `p2_rule_kinds_without_effect`, `opacitemholds` part, inverted: until W2-20
/// a patron held the Item on the OPAC whatever the rule said; now "N" refuses the choice,
/// "F" refuses the record hold, and "Y" allows both.
#[test]
fn opacitemholds_decides_since_w2_20() {
    let outcome = |value: &str| {
        let (library, asks) = two_lent(Some(value), Some(value));
        let second = library.patron("000902");
        [
            library.hold(asks, "000A", HoldLevel::Item, true),
            library.hold(second, "000B", HoldLevel::Record, true),
        ]
    };
    assert_eq!(
        ["N", "Y", "F"].map(outcome),
        [
            [Err(HoldRefusal::ItemChoiceNotAllowed), Ok(1)],
            [Ok(1), Ok(2)],
            [Ok(1), Err(HoldRefusal::ItemChoiceRequired)],
        ]
    );
}

#[test]
fn the_desk_is_not_held_to_opacitemholds() {
    for value in ["N", "F"] {
        let (library, asks) = two_lent(Some(value), Some(value));
        let second = library.patron("000902");
        assert_eq!(library.hold(asks, "000A", HoldLevel::Item, false), Ok(1));
        assert_eq!(
            library.hold(second, "000B", HoldLevel::Record, false),
            Ok(2)
        );
    }
}

#[test]
fn an_item_the_patron_could_not_hold_forces_no_choice() {
    // B is on the shelf and A is out, so under "If any unavailable" only A may be held:
    // "F" on B does not hide "next available".
    let library = library(Some("0"));
    library.item_of("P1", "000A", ItemStatus::default());
    library.item_of("P2", "000B", ItemStatus::default());
    let other = library.patron("000900");
    library.lend(other, "000A");
    library.opac_item_rule("Periódicos", Some("F"));
    let asks = library.patron("000901");
    assert_eq!(
        library.choices(asks),
        HoldChoices {
            any_item: true,
            items: vec![library.item_id("000A")],
            closed: Vec::new(),
        }
    );
    assert_eq!(library.hold(asks, "000A", HoldLevel::Record, true), Ok(1));
}

/// Koha: `opac-reserve.pl` and `opac-reserve.tt`. Every case of the recording offers the
/// same choices on Elzevir's form, and placing what the form offers, or does not, comes to
/// the same answer.
#[test]
fn the_form_offers_what_koha_offers() {
    let cases: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(cases.len(), 6);
    for fields in cases {
        let [a, b, a_chosen, b_chosen, next, specific] = fields[..] else {
            panic!("{fields:?}");
        };
        let rule = |value: &'static str| (value != "none").then_some(value);
        let (library, asks) = two_lent(rule(a), rule(b));
        let choices = library.choices(asks);
        let (item_a, item_b) = (library.item_id("000A"), library.item_id("000B"));
        assert_eq!(
            [
                choices.items.contains(&item_a),
                choices.items.contains(&item_b),
                choices.any_item,
                !choices.items.is_empty(),
            ],
            [a_chosen, b_chosen, next, specific].map(|answer| answer == "1"),
            "{fields:?}"
        );
        // What the form does not offer, the server refuses too.
        let placed = [
            ("000A", HoldLevel::Record, asks),
            ("000A", HoldLevel::Item, library.patron("000902")),
            ("000B", HoldLevel::Item, library.patron("000903")),
        ]
        .map(|(barcode, level, patron)| library.hold(patron, barcode, level, true).is_ok());
        assert_eq!(
            placed,
            [next, a_chosen, b_chosen].map(|answer| answer == "1"),
            "{fields:?}"
        );
    }
}
