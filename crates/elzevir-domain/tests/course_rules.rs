// SPDX-License-Identifier: GPL-3.0-or-later
//! The current values of an Item set aside for a course against what Koha writes in the Item,
//! recorded on the oracle by `tools/koha-parity/course_reserves.pl`
//! (docs/specs/circulation/course-reserves.md, section 3).

#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_domain::catalog::{CollectionId, PolicyId, SublocationId};
use elzevir_domain::course_rule::{
    CourseChange, CourseDays, CourseRule, ItemValues, OfferingId, in_force,
};
use jiff::civil::{Date, date};

const RECORDED: &str = include_str!("data/koha-course-reserves-oracle.tsv");
const TODAY: Date = date(2026, 4, 1);

/// The codes of the recording as numbers of a register.
fn code(text: &str) -> Option<i64> {
    let codes = [
        "FICTLONG", "FICTCURT", "FICTHORA", "GERAL", "NOVA", "CURSO", "ESTANTE", "OUTRA", "RESERVA",
    ];
    (text != "-" && text != "~")
        .then(|| i64::try_from(codes.iter().position(|known| *known == text).unwrap()).unwrap() + 1)
}

/// Policy, collection and location, the values Elzevir lets a course change.
fn values(text: &str) -> [Option<i64>; 3] {
    let mut each = text.split('/').map(code_or_none);
    [each.next(), each.next(), each.next()].map(Option::flatten)
}

fn code_or_none(text: &str) -> Option<i64> {
    // The branches of the last two fields are read by nobody here.
    if text.starts_with("FICTR") {
        None
    } else {
        code(text)
    }
}

fn item(text: &str) -> ItemValues {
    let [policy, collection, location] = values(text);
    ItemValues {
        policy: PolicyId(policy.unwrap()),
        location: location.map(SublocationId),
        collection: collection.map(CollectionId),
    }
}

/// Each step of the recording that has an Item, told as a rule of today or of a course that
/// ended. The Item's own values are the ones of the first step, which nothing rewrites.
#[test]
fn the_item_has_in_each_step_the_values_koha_writes_in_it() {
    let own = item("FICTLONG/GERAL/ESTANTE/FICTRA/FICTRA");
    let empty = ItemValues {
        location: None,
        collection: None,
        ..own
    };
    let edited = item("FICTHORA/NOVA/OUTRA/FICTRA/FICTRA");
    let mut steps = 0;
    for line in RECORDED.lines().filter(|line| !line.starts_with('#')) {
        let cells: Vec<&str> = line.split('\t').collect();
        let [case, step, koha, on, asked, _] = cells[..] else {
            panic!("{line}")
        };
        if case == "record alone" {
            continue;
        }
        steps += 1;
        let own = match (case, step) {
            ("every field", _) => empty,
            ("edited meanwhile", _) => edited,
            _ => own,
        };
        let rules: Vec<CourseRule> = if asked == "-" {
            Vec::new()
        } else {
            let [policy, collection, location] = values(asked);
            let last = (on == "no").then_some(date(2026, 3, 31));
            vec![CourseRule {
                offering: OfferingId(1),
                days: CourseDays::new(date(2026, 3, 1), last).unwrap(),
                change: CourseChange {
                    policy: policy.map(PolicyId),
                    location: location.map(SublocationId),
                    collection: collection.map(CollectionId),
                },
            }]
        };
        let current = in_force(own, &rules, TODAY);
        let expected = match (case, step) {
            // Koha kept the edit in the Item and hid the course; here the course still says.
            ("edited meanwhile", "the Item is edited") => ItemValues {
                policy: item("FICTCURT/-/-").policy,
                location: code("RESERVA").map(SublocationId),
                collection: code("NOVA").map(CollectionId),
            },
            // Koha wrote back what it had stored, and the edit was lost.
            ("edited meanwhile", _) => edited,
            _ => item(koha),
        };
        assert_eq!(current, expected, "{case}: {step}");
    }
    assert_eq!(steps, 18);
}
