// SPDX-License-Identifier: GPL-3.0-or-later
//! Which branch supplies the rule, against Koha's own code, recorded by
//! `tools/koha-parity/which_branch_rules.pl` (docs/specs/circulation/branch-rules.md,
//! section 3).

use std::collections::BTreeMap;

use super::*;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-which-branch-rules-oracle.tsv");

const HOME: BranchId = BranchId(1);
const HOLDING: BranchId = BranchId(2);
const PATRON: BranchId = BranchId(3);
const DESK: BranchId = BranchId(4);
const LOAN: BranchId = BranchId(5);

/// The Item of every case.
const ITEM: ItemPlaces = ItemPlaces {
    home: HOME,
    holding: HOLDING,
};

struct Case {
    preferences: BTreeMap<&'static str, &'static str>,
    what: &'static str,
    answer: &'static str,
}

/// The recorded cases of `question`, which are `count`.
fn cases(question: &str, count: usize) -> Vec<Case> {
    let found: Vec<Case> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('\t'))
        .filter(|(asked, _)| *asked == question)
        .map(|(_, rest)| {
            let mut columns = rest.splitn(3, '\t');
            let preferences = columns.next().unwrap().split(',');
            Case {
                preferences: preferences.map(|p| p.split_once('=').unwrap()).collect(),
                what: columns.next().unwrap(),
                answer: columns.next().unwrap(),
            }
        })
        .collect();
    assert_eq!(found.len(), count, "{question}");
    found
}

fn name(branch: BranchId) -> &'static str {
    ["home", "holding", "patron", "desk", "loan"][usize::try_from(branch.0).unwrap() - 1]
}

fn named(text: &str) -> BranchId {
    [HOME, HOLDING, PATRON, DESK, LOAN]
        .into_iter()
        .find(|branch| name(*branch) == text)
        .unwrap()
}

impl Case {
    fn item(&self) -> ItemBranch {
        match self.preferences["HomeOrHoldingBranch"] {
            "homebranch" => ItemBranch::Home,
            "holdingbranch" => ItemBranch::Holding,
            other => panic!("{other}"),
        }
    }

    fn loans(&self, preference: &str) -> LoanRules {
        match self.preferences[preference] {
            "ItemHomeLibrary" => LoanRules::Item,
            "PatronLibrary" => LoanRules::Patron,
            "PickupLibrary" => LoanRules::Desk,
            other => panic!("{other}"),
        }
    }

    fn holds(&self) -> HoldRules {
        match self.preferences["ReservesControlBranch"] {
            "PatronLibrary" => HoldRules::Patron,
            "ItemHomeLibrary" => HoldRules::ItemHome,
            other => panic!("{other}"),
        }
    }

    /// The branches, with who is signed in as the case says: the session of a patron in the
    /// OPAC is at the branch of the patron.
    fn places(&self) -> Places {
        Places {
            item: ITEM,
            patron: PATRON,
            desk: match self.what {
                "desk" => Some(DESK),
                "opac" => Some(PATRON),
                "job" => None,
                other => panic!("{other}"),
            },
        }
    }

    fn check(&self, ours: &str) {
        assert_eq!(ours, self.answer, "{:?} {}", self.preferences, self.what);
    }
}

/// Koha: `AddIssue`, `AddRenewal`, `GetRenewCount` and `_calculate_new_debar_dt`.
#[test]
fn the_branch_of_a_loan_a_renewal_and_a_suspension_is_the_one_of_koha() {
    for (question, count) in [
        ("loan_period", 6),
        ("renewal_period", 18),
        ("renewals_allowed", 18),
        ("suspension", 18),
    ] {
        for case in cases(question, count) {
            let rules = case.loans("CircControl");
            case.check(name(rules.now(case.item(), &case.places())));
        }
    }
}

/// Koha: `_CalculateAndUpdateFine`. The desk that asks does not change the answer.
#[test]
fn the_branch_of_a_fine_is_the_one_of_koha() {
    for case in cases("fine", 18) {
        let rules = case.loans("CircControl");
        let ours = name(rules.of_loan(case.item(), ITEM, PATRON, LOAN));
        case.check(&format!("{ours}\tline of {ours}"));
    }
}

/// Koha: `TooMany`. The rule of a branch other than the one that decides is not the one
/// that applies, and the general rule, which allows nothing here, counts every loan.
#[test]
fn the_loans_that_count_against_a_limit_are_the_ones_of_koha() {
    for case in cases("loan_limit", 180) {
        let (rule, loan) = case.what.split_once(" loan at ").unwrap();
        let (lent_at, other) = loan.split_once(" of an Item of ").unwrap();
        let (home, holding) = other.split_once(' ').unwrap();
        let other = ItemPlaces {
            home: named(home),
            holding: named(holding),
        };
        let rules = case.loans("CircControl");
        let at = Places {
            item: ITEM,
            patron: PATRON,
            desk: Some(DESK),
        };
        let decides = rules.now(case.item(), &at);
        let counted = match rule.strip_prefix("rule of ").unwrap() {
            branch if branch != "every" && named(branch) == decides => {
                rules.of_loan(case.item(), other, PATRON, named(lent_at)) == decides
            }
            _ => true,
        };
        case.check(if counted { "counted" } else { "free" });
    }
}

/// Koha: `CanItemBeReserved`, `CheckReserves` and `Koha::Item::holds_fee`.
#[test]
fn the_branch_of_a_hold_is_the_one_of_koha() {
    let refusing = |case: &Case| {
        let (rule, branch) = case.what.split_once(" refuses at ").unwrap();
        (
            rule.to_owned(),
            named(branch) == case.holds().branch(HOME, PATRON),
        )
    };
    for case in cases("hold", 50) {
        let (rule, refused) = refusing(&case);
        case.check(match rule.as_str() {
            _ if !refused => "OK",
            "holdallowed" => "notReservable",
            "holds_per_day" => "tooManyReservesToday",
            "holds_per_record" | "reservesallowed" => "noReservesAllowed",
            "max_holds" => "tooManyReserves",
            other => panic!("{other}"),
        });
    }
    for case in cases("hold_caught", 10) {
        case.check(if refusing(&case).1 {
            "passed"
        } else {
            "caught"
        });
    }
    for case in cases("hold_fee", 2) {
        case.check(name(case.holds().branch(HOME, PATRON)));
    }
    for case in cases("hold_limit", 8) {
        let (any, home) = case.what.rsplit_once(" of ").unwrap();
        let held = (!any.contains("any Item")).then(|| named(home));
        let counted = case.holds().counts(HOME, held);
        case.check(if counted { "tooManyReserves" } else { "OK" });
    }
}

/// Koha: `CanBookBeReturned`, `get_return_branch_policy` and `get_lostreturn_policy`.
#[test]
fn the_branch_of_a_return_is_the_one_of_koha() {
    for case in cases("return_taken", 12) {
        let at = match case.preferences["AllowReturnToBranch"] {
            "anywhere" => ReturnAt::Anywhere,
            "homebranch" => ReturnAt::Home,
            "holdingbranch" => ReturnAt::Holding,
            "homeorholdingbranch" => ReturnAt::HomeOrHolding,
            other => panic!("{other}"),
        };
        case.check(&at.refused(ITEM, named(case.what)).map_or_else(
            || "taken".to_owned(),
            |right| format!("refused, right branch {}", name(right)),
        ));
    }
    for case in cases("return_to", 30) {
        let rules = match case.preferences["CircControlReturnsBranch"] {
            "ItemHomeLibrary" => ReturnRules::ItemHome,
            "ItemHoldingLibrary" => ReturnRules::ItemHolding,
            "CheckInLibrary" => ReturnRules::Desk,
            other => panic!("{other}"),
        };
        let stays = case.what.strip_prefix("stays by the rule of ").unwrap();
        case.check(if name(rules.branch(ITEM, Some(DESK))) == stays {
            "stays"
        } else if case.preferences["AutomaticItemReturn"] == "1" {
            "sent to home"
        } else {
            "asked to send to home"
        });
    }
    for case in cases("lost_refund", 15) {
        let rules = match case.preferences["RefundLostOnReturnControl"] {
            "CheckinLibrary" => ReturnRules::Desk,
            "ItemHomeBranch" => ReturnRules::ItemHome,
            "ItemHoldingBranch" => ReturnRules::ItemHolding,
            other => panic!("{other}"),
        };
        let refused = case.what.strip_prefix("refused at ").unwrap();
        let decides = name(rules.branch(ITEM, Some(DESK)));
        case.check(if decides == refused {
            "no refund"
        } else {
            "refund"
        });
    }
}

/// Koha: `chargelostitem`.
#[test]
fn the_branch_of_a_loss_is_the_one_of_koha() {
    for case in cases("lost_fee", 12) {
        let rules = case.loans("LostChargesControl");
        case.check(&rules.of_loss(case.item(), &case.places()).map_or_else(
            || "every\tline of -".to_owned(),
            |branch| format!("{0}\tline of {0}", name(branch)),
        ));
    }
}

/// Koha: `renewal_branchcode`.
#[test]
fn the_branch_a_renewal_is_counted_for_is_the_one_of_koha() {
    for case in cases("renewal_counted", 11) {
        let (_, value) = case.preferences.first_key_value().unwrap();
        let counted = match *value {
            "opacrenew" | "apirenew" | "none" => RenewalCounted::Channel,
            "itemhomebranch" => RenewalCounted::ItemHome,
            "patronhomebranch" => RenewalCounted::Patron,
            "checkoutbranch" => RenewalCounted::Loan,
            "apiuserbranch" => RenewalCounted::Account,
            other => panic!("{other}"),
        };
        let ours = counted.branch(HOME, PATRON, LOAN, Some(DESK));
        // Koha writes the channel where it writes a branch, or nothing.
        let theirs = Some(case.answer).filter(|a| !["-", "OPACRenew", "APIRenew"].contains(a));
        assert_eq!(ours.map(name), theirs, "{value}");
    }
}

/// With one branch every choice gives the same answer, so a library of one branch sees no
/// difference.
#[test]
fn one_branch_has_one_answer() {
    let item = ItemPlaces {
        home: HOME,
        holding: HOME,
    };
    for desk in [Some(HOME), None] {
        let at = Places {
            item,
            patron: HOME,
            desk,
        };
        for rules in [LoanRules::Item, LoanRules::Patron, LoanRules::Desk] {
            for which in [ItemBranch::Home, ItemBranch::Holding] {
                assert_eq!(rules.now(which, &at), HOME);
                assert_eq!(rules.of_loan(which, item, HOME, HOME), HOME);
                assert_eq!(rules.of_loss(which, &at).unwrap_or(HOME), HOME);
            }
        }
        for rules in [
            ReturnRules::ItemHome,
            ReturnRules::ItemHolding,
            ReturnRules::Desk,
        ] {
            assert_eq!(rules.branch(item, desk), HOME);
        }
    }
    for rules in [HoldRules::Patron, HoldRules::ItemHome] {
        assert_eq!(rules.branch(HOME, HOME), HOME);
        assert!(rules.counts(HOME, Some(HOME)) && rules.counts(HOME, None));
    }
    for at in [
        ReturnAt::Anywhere,
        ReturnAt::Home,
        ReturnAt::Holding,
        ReturnAt::HomeOrHolding,
    ] {
        assert_eq!(at.refused(item, HOME), None);
    }
}
