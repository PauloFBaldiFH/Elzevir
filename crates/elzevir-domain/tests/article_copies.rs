// SPDX-License-Identifier: GPL-3.0-or-later
//! What may be copied for a patron, how many and for how much, against what Koha answered,
//! recorded on the oracle by `tools/koha-parity/article_copies.pl`
//! (docs/specs/circulation/article-copies.md, section 6).

#![expect(
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_data::RuleKind;
use elzevir_domain::article_copies::{MayCopy, counts, fee, limit_reached, of_title};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::interlibrary::RequestState;
use elzevir_domain::patron::PatronCategoryId;

const RECORDED: &str = include_str!("data/koha-article-copies-oracle.tsv");
const CATEGORY: PatronCategoryId = PatronCategoryId(1);
/// The branch of the desk, called B in the recording; A is that of the patron, C the one
/// where the copy is picked up.
const BRANCHES: [(BranchId, usize); 3] = [(BranchId(1), 1), (BranchId(2), 2), (BranchId(3), 3)];

fn lines(kind: &str) -> Vec<Vec<&'static str>> {
    RECORDED
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|fields| fields.first() == Some(&kind))
        .collect()
}

fn rule(kind: RuleKind, branch: Option<BranchId>, value: &str) -> CirculationRule {
    CirculationRule {
        kind,
        scope: RuleScopeKey {
            branch,
            ..RuleScopeKey::default()
        },
        value: value.to_owned(),
    }
}

fn yes(answer: bool) -> &'static str {
    if answer { "yes" } else { "no" }
}

#[test]
fn a_title_may_be_copied_when_koha_says_it_may() {
    let recorded = lines("may");
    assert_eq!(recorded.len(), 29);
    for fields in recorded {
        let [_, title, items, _, asked, of_items] = fields[..] else {
            panic!("{fields:?}");
        };
        let title = MayCopy::of_rule(title);
        let items: Vec<Option<MayCopy>> = items
            .split(' ')
            .filter(|item| *item != "none")
            .map(MayCopy::of_rule)
            .collect();
        let may = of_title(title, &items);
        assert_eq!(yes(may != MayCopy::No), asked, "{fields:?}");
        let each: Vec<&str> = items
            .iter()
            .map(|item| yes(item.is_some_and(MayCopy::offers_item)))
            .collect();
        let each = if each.is_empty() {
            "-".to_owned()
        } else {
            each.join(" ")
        };
        assert_eq!(each, of_items, "{fields:?}");
    }
}

/// The requests of a case of the recording, and whether each ended today.
fn requests(case: &str) -> Vec<(RequestState, bool)> {
    use RequestState as S;
    if let Some(one) = case.strip_prefix("one, one ") {
        let mut words = one.split(' ');
        let state = match words.next() {
            Some("REQUESTED") => S::Asked,
            Some("PENDING") => S::Approved,
            Some("PROCESSING") => S::Promised,
            Some("COMPLETED") => S::Delivered,
            Some("CANCELED") => S::Cancelled,
            _ => panic!("{case}"),
        };
        return vec![(state, words.next().is_none())];
    }
    match case {
        "no rule, three open" => vec![(S::Asked, false); 3],
        "an empty rule" | "the limit zero" | "one, none asked" => Vec::new(),
        "two, one open and one completed today" => vec![(S::Asked, false), (S::Delivered, true)],
        "two, one open and one completed yesterday" => {
            vec![(S::Asked, false), (S::Delivered, false)]
        }
        "two, one open and one canceled" => vec![(S::Asked, false), (S::Cancelled, true)],
        other => panic!("{other} was not recorded"),
    }
}

#[test]
fn the_limit_has_room_when_koha_says_it_has() {
    let recorded = lines("limit");
    assert_eq!(recorded.len(), 14);
    for fields in recorded {
        let [_, case, limit, may] = fields[..] else {
            panic!("{fields:?}");
        };
        let rules = if limit == "-" {
            Vec::new()
        } else {
            vec![rule(RuleKind::OpenArticleRequestsLimit, None, limit)]
        };
        let counted = requests(case)
            .into_iter()
            .filter(|(state, today)| counts(*state, *today))
            .count();
        let counted = u32::try_from(counted).unwrap_or(u32::MAX);
        let reached = limit_reached(&rules, (CATEGORY, BranchId(1)), counted);
        assert_eq!(yes(reached.is_none()), may, "{fields:?}");
    }
}

#[test]
fn the_limit_and_the_fee_are_those_of_the_desk() {
    let recorded = lines("branch");
    assert_eq!(recorded.len(), 5);
    for fields in recorded {
        let of_all = fields[4];
        let mut rules: Vec<CirculationRule> = BRANCHES
            .into_iter()
            .filter(|(_, column)| fields[*column] != "-")
            .map(|(branch, column)| {
                rule(
                    RuleKind::OpenArticleRequestsLimit,
                    Some(branch),
                    fields[column],
                )
            })
            .collect();
        rules.push(rule(RuleKind::OpenArticleRequestsLimit, None, of_all));
        let reached = limit_reached(&rules, (CATEGORY, BranchId(2)), 0);
        assert_eq!(yes(reached.is_none()), fields[5], "{fields:?}");
    }
    let rules = [
        rule(RuleKind::ArticleRequestFee, Some(BranchId(2)), "2"),
        rule(RuleKind::ArticleRequestFee, None, "4"),
    ];
    assert_eq!(fee(&rules, (CATEGORY, BranchId(2))), Some(Money(200)));
    assert_eq!(fee(&rules, (CATEGORY, BranchId(1))), Some(Money(400)));
}
