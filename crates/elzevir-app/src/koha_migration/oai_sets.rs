// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's OAI-PMH sets for the switch: a set comes when a search of the OPAC says the same
//! as its rules over MARC fields, and is told apart when none does
//! (docs/specs/opac/oai-pmh.md, items 11j and 11k).
//!
//! Koha: `C4::OAI::Sets::CalcOAISetsBiblio` and `_evalRule`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};
use crate::koha_addresses::KohaPlaces;
use crate::oai::OaiSetFields;
use crate::search::{Facet, Filter};

/// A rule of a set: whether a subfield has, or has not, exactly a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaSetRule {
    /// `marcfield` and `marcsubfield`.
    pub field: (String, String),
    /// Whether it asks for the value, or for its absence (`operator` `notequal`).
    pub equal: bool,
    /// `marcvalue`.
    pub value: String,
}

impl fmt::Display for KohaSetRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (tag, code) = &self.field;
        let sign = if self.equal { "is" } else { "is not" };
        write!(f, "{tag}${code} {sign} \"{}\"", self.value)
    }
}

/// A set as Koha keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaOaiSet {
    /// `spec`.
    pub spec: String,
    /// `name`.
    pub name: String,
    /// Its descriptions, in Koha's order.
    pub descriptions: Vec<String>,
    /// Its rules: a record is in the set when every rule of one of the groups holds.
    pub rules: Vec<Vec<KohaSetRule>>,
}

impl KohaOaiSet {
    /// The rules as the report writes them.
    #[must_use]
    pub fn said_rules(&self) -> String {
        let groups: Vec<String> = self
            .rules
            .iter()
            .map(|group| {
                let rules: Vec<String> = group.iter().map(ToString::to_string).collect();
                rules.join(" and ")
            })
            .collect();
        groups.join(", or ")
    }
}

/// Why a set does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OaiSetLeftover {
    /// It has no rule, so nothing was ever in it.
    NoRule,
    /// A rule reads a field that no search of the OPAC reads the same way.
    Field,
    /// A rule asks for what a record does not have.
    Absence,
    /// A rule names a branch, a location or a collection the catalog does not have.
    Code,
    /// Its "and" and "or" make what one search cannot say.
    Combination,
}

/// What the switch brings of the sets, and what it leaves out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OaiSetsPlan {
    /// The sets with their searches, in Koha's order.
    pub sets: Vec<OaiSetFields>,
    /// The sets left out.
    pub left: Vec<(KohaOaiSet, OaiSetLeftover)>,
}

/// Reads the three tables of the sets into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let mut sets: BTreeMap<u64, KohaOaiSet> = BTreeMap::new();
    for row in rows(Table::OaiSets) {
        if let Some(id) = number(text(row, "id").as_deref()) {
            let set = KohaOaiSet {
                spec: text(row, "spec").unwrap_or_default(),
                name: text(row, "name").unwrap_or_default(),
                ..KohaOaiSet::default()
            };
            sets.insert(id, set);
        }
    }
    let of = |row| number(text(row, "set_id").as_deref());
    for row in rows(Table::OaiSetDescriptions) {
        if let Some(set) = of(row).and_then(|id| sets.get_mut(&id)) {
            set.descriptions.extend(text(row, "description"));
        }
    }
    let mut rules: Vec<&Row> = rows(Table::OaiSetMappings).iter().collect();
    rules.sort_by_key(|row| number(text(row, "rule_order").as_deref()));
    for row in rules {
        let Some(set) = of(row).and_then(|id| sets.get_mut(&id)) else {
            continue;
        };
        let word = |column| text(row, column).unwrap_or_default();
        let rule = KohaSetRule {
            field: (word("marcfield"), word("marcsubfield")),
            // Anything but `notequal` asks for the value, as in Koha.
            equal: word("operator") != "notequal",
            value: word("marcvalue"),
        };
        // The first rule and each "or" start a group; the others join the last one.
        match set.rules.last_mut() {
            Some(group) if word("rule_operator") != "or" => group.push(rule),
            _ => set.rules.push(vec![rule]),
        }
    }
    plan.oai_sets.extend(sets.into_values());
}

/// The places of a rule, by the facet that finds them. Only what an Item says of itself is
/// read the same way on both sides: the headings, the languages and the types of content of
/// a record come to the catalog from more than one field.
fn places(
    rule: &KohaSetRule,
    places: &KohaPlaces,
) -> Result<(Facet, BTreeSet<i64>), OaiSetLeftover> {
    let (tag, code) = &rule.field;
    let (facet, codes) = match (tag.as_str(), code.as_str()) {
        ("952", "a") => (Facet::Branch, &places.branches),
        ("952", "b") => (Facet::BranchNow, &places.branches),
        ("952", "c") => (Facet::Location, &places.locations),
        ("952", "8") => (Facet::Collection, &places.collections),
        _ => return Err(OaiSetLeftover::Field),
    };
    if !rule.equal {
        return Err(OaiSetLeftover::Absence);
    }
    let found = codes.get(&rule.value).filter(|places| !places.is_empty());
    let found = found.ok_or(OaiSetLeftover::Code)?;
    Ok((facet, found.iter().copied().collect()))
}

/// What each facet of a group asks.
type Asked = BTreeMap<Facet, BTreeSet<i64>>;

/// The filters that say the same as `set`'s rules. The values of a facet are alternatives
/// and the facets are all required, so the groups must be every combination of one
/// alternative of each facet, as "A or B" and "A in X or A in Y" are.
fn filters(set: &KohaOaiSet, known: &KohaPlaces) -> Result<Vec<Filter>, OaiSetLeftover> {
    let mut groups: BTreeSet<Vec<(Facet, BTreeSet<i64>)>> = BTreeSet::new();
    for rules in &set.rules {
        let mut asked = Asked::new();
        for rule in rules {
            let (facet, wanted) = places(rule, known)?;
            // Two branches at once is not one branch or the other.
            if asked
                .insert(facet, wanted.clone())
                .is_some_and(|other| other != wanted)
            {
                return Err(OaiSetLeftover::Combination);
            }
        }
        groups.insert(asked.into_iter().collect());
    }
    let mut each: BTreeMap<Facet, BTreeSet<BTreeSet<i64>>> = BTreeMap::new();
    for group in &groups {
        for (facet, wanted) in group {
            each.entry(*facet).or_default().insert(wanted.clone());
        }
    }
    if each.is_empty() {
        return Err(OaiSetLeftover::NoRule);
    }
    let same_facets = groups.iter().all(|group| group.len() == each.len());
    let combinations = each
        .values()
        .try_fold(1_usize, |all, wanted| all.checked_mul(wanted.len()));
    if !same_facets || combinations != Some(groups.len()) {
        return Err(OaiSetLeftover::Combination);
    }
    let pairs: BTreeSet<(Facet, i64)> = each
        .into_iter()
        .flat_map(|(facet, wanted)| wanted.into_iter().flatten().map(move |id| (facet, id)))
        .collect();
    let values: Vec<(&str, String)> = pairs
        .iter()
        .map(|(facet, id)| (facet.name(), id.to_string()))
        .collect();
    let filters = Filter::parse(values.iter().map(|(name, value)| (*name, value.as_str())));
    // More than one search takes.
    if filters.len() < values.len() {
        return Err(OaiSetLeftover::Combination);
    }
    Ok(filters)
}

impl KohaPlan {
    /// The sets with their searches, `places` naming where Koha's codes were imported to.
    #[must_use]
    pub fn oai_sets_plan(&self, places: &KohaPlaces) -> OaiSetsPlan {
        let mut plan = OaiSetsPlan::default();
        for set in &self.oai_sets {
            match filters(set, places) {
                Ok(filters) => plan.sets.push(OaiSetFields {
                    spec: set.spec.clone(),
                    name: set.name.clone(),
                    description: set.descriptions.join("\n\n"),
                    search: filters
                        .iter()
                        // Names of facets and numbers: only the colon needs its escape.
                        .map(|filter| format!("f={}%3A{}", filter.facet.name(), filter.value))
                        .collect::<Vec<_>>()
                        .join("&"),
                }),
                Err(why) => plan.left.push((set.clone(), why)),
            }
        }
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `rules` as "or"-separated groups of `(field, value)`; a value with `!` is `notequal`.
    fn set(rules: &[&[(&str, &str)]]) -> KohaOaiSet {
        KohaOaiSet {
            spec: "um".to_owned(),
            name: "Um".to_owned(),
            descriptions: vec!["Uma parte.".to_owned(), "Outra.".to_owned()],
            rules: rules
                .iter()
                .map(|group| {
                    group
                        .iter()
                        .map(|(field, value)| KohaSetRule {
                            field: {
                                let (tag, code) = field.split_at(3);
                                (tag.to_owned(), code.to_owned())
                            },
                            equal: !value.starts_with('!'),
                            value: value.trim_start_matches('!').to_owned(),
                        })
                        .collect()
                })
                .collect(),
        }
    }

    fn known() -> KohaPlaces {
        let of = |codes: &[(&str, &[i64])]| {
            codes
                .iter()
                .map(|(code, places)| ((*code).to_owned(), places.to_vec()))
                .collect()
        };
        KohaPlaces {
            branches: of(&[("NORTE", &[1]), ("SUL", &[2])]),
            locations: of(&[("REF", &[7])]),
            // The same code in the two branches is a collection of each.
            collections: of(&[("INF", &[4, 5])]),
            ..KohaPlaces::default()
        }
    }

    #[test]
    fn rules_over_the_places_of_the_items_become_one_search() {
        for (rules, search) in [
            (set(&[&[("952a", "NORTE")]]), "f=branch%3A1"),
            (
                set(&[&[("952a", "NORTE")], &[("952a", "SUL")]]),
                "f=branch%3A1&f=branch%3A2",
            ),
            (
                set(&[&[("9528", "INF")]]),
                "f=collection%3A4&f=collection%3A5",
            ),
            (
                set(&[
                    &[("952a", "NORTE"), ("952c", "REF")],
                    &[("952c", "REF"), ("952a", "SUL")],
                    &[("952a", "SUL"), ("952c", "REF")],
                ]),
                "f=branch%3A1&f=branch%3A2&f=location%3A7",
            ),
        ] {
            let plan = KohaPlan {
                oai_sets: vec![rules],
                ..KohaPlan::default()
            };
            let read = plan.oai_sets_plan(&known());
            assert_eq!(read.left, []);
            assert_eq!(read.sets[0].search, search);
            assert_eq!(read.sets[0].description, "Uma parte.\n\nOutra.");
        }
    }

    #[test]
    fn what_no_search_says_the_same_is_left_with_its_reason() {
        for (rules, why) in [
            (set(&[]), OaiSetLeftover::NoRule),
            (set(&[&[("650a", "Mar")]]), OaiSetLeftover::Field),
            (
                set(&[&[("952a", "NORTE")], &[("041a", "por")]]),
                OaiSetLeftover::Field,
            ),
            (set(&[&[("952a", "!NORTE")]]), OaiSetLeftover::Absence),
            (set(&[&[("952a", "LESTE")]]), OaiSetLeftover::Code),
            // Copies in both branches; and "in the north, or among the reference books".
            (
                set(&[&[("952a", "NORTE"), ("952a", "SUL")]]),
                OaiSetLeftover::Combination,
            ),
            (
                set(&[&[("952a", "NORTE")], &[("952c", "REF")]]),
                OaiSetLeftover::Combination,
            ),
            (
                set(&[
                    &[("952a", "NORTE"), ("952c", "REF")],
                    &[("952a", "SUL"), ("9528", "INF")],
                ]),
                OaiSetLeftover::Combination,
            ),
        ] {
            assert_eq!(
                filters(&rules, &known()),
                Err(why),
                "{}",
                rules.said_rules()
            );
        }
        assert_eq!(
            set(&[&[("952a", "N"), ("650a", "!Mar")], &[("041a", "por")]]).said_rules(),
            "952$a is \"N\" and 650$a is not \"Mar\", or 041$a is \"por\""
        );
    }
}
