// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields Koha's cataloguing frameworks require, read as the rules a library may want
//! (docs/specs/catalog/quality-rules.md, section 6). A suggestion turns nothing on.
//!
//! Only MARC21 is read. A Koha in UNIMARC, told by the title it keeps in `200`, suggests
//! nothing: the same number names another thing there.
//!
//! Koha: `marc_tag_structure.mandatory` and `marc_subfield_structure.mandatory`

use std::collections::BTreeSet;

use elzevir_domain::quality::QualityRule;
use elzevir_domain::statement::EntityKind::{self, Instance, Item, Work};

use super::{LeftBehind, LeftLine};

/// What the frameworks of one Koha required, all of them together.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RequiredFields {
    /// The rules that ask for the same, in the order of the entities.
    pub rules: BTreeSet<QualityRule>,
    /// Fields no rule asks for: what they say has no property of its own that a rule could
    /// name, as `504` (one kind of note among others), or this version does not know them.
    pub without_rule: BTreeSet<String>,
}

/// Where the title of a UNIMARC record is. MARC21 has no such field.
const UNIMARC_TITLE: &str = "200";

/// What the program writes by itself or never saves a record without: control fields, who
/// described it, the title and, of an Item, its branches and its type.
const ALWAYS_THERE: [&str; 10] = [
    "001", "003", "005", "008", "040", "245$a", "942$c", "952$a", "952$b", "952$y",
];

/// The MARC21 subfield that fills each property. The first line of a field says what a
/// framework that requires the field, and none of its subfields, asks for.
const FILLS: [(&str, EntityKind, &str); 56] = [
    ("020$a", Instance, "identifiedBy"),
    ("022$a", Instance, "identifiedBy"),
    ("024$a", Instance, "identifiedBy"),
    ("041$a", Work, "language"),
    ("043$a", Work, "geographicCoverage"),
    ("050$a", Work, "classification"),
    ("080$a", Work, "classification"),
    ("082$a", Work, "classification"),
    ("084$a", Work, "classification"),
    ("100$a", Work, "contribution"),
    ("110$a", Work, "contribution"),
    ("111$a", Work, "contribution"),
    ("245$c", Instance, "responsibilityStatement"),
    ("250$a", Instance, "editionStatement"),
    ("260$a", Instance, "provisionActivity.place"),
    ("260$b", Instance, "provisionActivity.agent"),
    ("260$c", Instance, "provisionActivity.date"),
    ("264$a", Instance, "provisionActivity.place"),
    ("264$b", Instance, "provisionActivity.agent"),
    ("264$c", Instance, "provisionActivity.date"),
    ("300$a", Instance, "extent"),
    ("300$c", Instance, "dimensions"),
    ("310$a", Instance, "frequency"),
    ("336$b", Work, "content"),
    ("337$b", Instance, "media"),
    ("338$b", Instance, "carrier"),
    ("380$a", Work, "genreForm"),
    ("440$a", Instance, "seriesStatement"),
    ("490$a", Instance, "seriesStatement"),
    ("500$a", Instance, "note"),
    ("505$a", Instance, "tableOfContents"),
    ("520$a", Work, "summary"),
    ("521$a", Work, "intendedAudience"),
    ("561$a", Instance, "custodialHistory"),
    ("600$a", Work, "subject"),
    ("610$a", Work, "subject"),
    ("611$a", Work, "subject"),
    ("630$a", Work, "subject"),
    ("648$a", Work, "subject"),
    ("650$a", Work, "subject"),
    ("651$a", Work, "subject"),
    ("653$a", Work, "subject"),
    ("655$a", Work, "subject"),
    ("690$a", Work, "subject"),
    ("700$a", Work, "contribution"),
    ("710$a", Work, "contribution"),
    ("711$a", Work, "contribution"),
    ("830$a", Instance, "seriesStatement"),
    ("856$u", Instance, "electronicLocator"),
    ("952$p", Item, "identifiedBy"),
    ("952$8", Item, "sublocation"),
    ("952$c", Item, "sublocation"),
    ("952$d", Item, "immediateAcquisition"),
    ("952$h", Item, "enumerationAndChronology"),
    ("952$i", Item, "identifiedBy"),
    ("952$o", Item, "shelfMark"),
];

/// What one requirement asks for.
enum Asked {
    /// Every record has it.
    Always,
    /// A rule asks for the same.
    Rule(QualityRule),
    /// No rule does.
    Nothing,
}

fn asked(field: &str) -> Asked {
    let tag = field.get(..3).unwrap_or(field);
    // The Leader, `000`, has no other reading.
    if tag == "000" || ALWAYS_THERE.contains(&field) || ALWAYS_THERE.contains(&tag) {
        return Asked::Always;
    }
    let whole = field == tag;
    if whole && matches!(tag, "245" | "942" | "952") {
        return Asked::Always;
    }
    FILLS
        .iter()
        .find(|(filled, _, _)| *filled == field || (whole && filled.starts_with(tag)))
        .and_then(|(_, entity, property)| QualityRule::new(*entity, property).ok())
        .map_or(Asked::Nothing, Asked::Rule)
}

impl LeftBehind {
    /// What the frameworks required, as rules a library may turn on.
    #[must_use]
    pub fn required_fields(&self) -> RequiredFields {
        let frameworks = || {
            self.lines.iter().filter_map(|line| match line {
                LeftLine::Framework { required, .. } => Some(required),
                _ => None,
            })
        };
        let unimarc = |field: &String| field.starts_with(UNIMARC_TITLE);
        let mut found = RequiredFields::default();
        if frameworks().flatten().any(unimarc) {
            return found;
        }
        for required in frameworks() {
            for field in required {
                // The field says nothing more when one of its subfields is required too.
                let covered = field.len() == 3
                    && required
                        .iter()
                        .any(|other| other.len() > 3 && other.starts_with(field.as_str()));
                if covered {
                    continue;
                }
                match asked(field) {
                    Asked::Always => {}
                    Asked::Rule(rule) => {
                        found.rules.insert(rule);
                    }
                    Asked::Nothing => {
                        found.without_rule.insert(field.clone());
                    }
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn framework(code: &str, required: &[&str]) -> LeftLine {
        LeftLine::Framework {
            code: code.to_owned(),
            name: String::new(),
            required: required.iter().map(|field| (*field).to_owned()).collect(),
        }
    }

    fn of(lines: Vec<LeftLine>) -> (Vec<String>, Vec<String>) {
        let found = LeftBehind { lines }.required_fields();
        (
            found
                .rules
                .iter()
                .map(|rule| format!("{:?} {}", rule.entity(), rule.property()))
                .collect(),
            found.without_rule.into_iter().collect(),
        )
    }

    #[test]
    fn every_line_of_the_table_makes_a_rule_and_none_repeats() {
        let mut seen = BTreeSet::new();
        for (field, entity, property) in FILLS {
            assert!(seen.insert(field), "{field} twice");
            assert!(QualityRule::new(entity, property).is_ok(), "{field}");
            assert!(matches!(asked(field), Asked::Rule(_)), "{field}");
        }
    }

    #[test]
    fn what_koha_ships_as_required_suggests_nothing() {
        let shipped = [
            "000", "000$@", "003", "003$@", "008", "008$@", "040", "040$c", "245", "245$a",
            "942$c", "952$a", "952$b", "952$y",
        ];
        assert_eq!(of(vec![framework("", &shipped)]), (Vec::new(), Vec::new()));
    }

    #[test]
    fn the_frameworks_add_up_and_what_has_no_rule_is_named() {
        let (rules, without_rule) = of(vec![
            framework("", &["082", "245$a", "260", "260$c", "504$a"]),
            framework("BK", &["650$a", "260$c", "952$o", "999$x"]),
        ]);
        assert_eq!(
            rules,
            [
                "Work classification",
                "Work subject",
                "Instance provisionActivity.date",
                "Item shelfMark",
            ]
        );
        assert_eq!(without_rule, ["504$a", "999$x"]);
    }

    #[test]
    fn a_koha_in_unimarc_suggests_nothing() {
        assert_eq!(
            of(vec![framework("", &["200$a", "700$a", "300$a"])]),
            (Vec::new(), Vec::new())
        );
    }
}
