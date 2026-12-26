// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's guarantors for the migration: the list of relationships, the categories' rules
//! and limits, the links of `borrower_relationships`, the person outside the library and
//! the guarantees' choices (docs/specs/circulation/guarantors.md, item 15).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::catalog::Money;
use elzevir_domain::guarantor::{
    GuaranteeLimits, GuaranteeRule, GuarantorView, MAX_GUARANTORS, MAX_NAME, MAX_RELATIONSHIP,
    MAX_RELATIONSHIPS,
};
use serde::{Deserialize, Serialize};

use super::accounts::cents;
use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPlan, number, text};

/// Most links in one write command.
pub const LINKS_PER_COMMAND: usize = 5_000;

/// A category's guarantee settings as Koha has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaGuarantee {
    /// Whether its patrons have guarantors.
    pub rule: GuaranteeRule,
    /// Whether its patrons may be guarantors: not for Koha's children (`category_type`
    /// `C`).
    pub may_guarantee: bool,
    /// The limits on the family's debt.
    pub limits: GuaranteeLimits,
}

impl Default for KohaGuarantee {
    /// The Elzevir's default for a category: no guarantors, may guarantee, no limits.
    fn default() -> Self {
        Self {
            rule: GuaranteeRule::Never,
            may_guarantee: true,
            limits: GuaranteeLimits::default(),
        }
    }
}

impl KohaGuarantee {
    /// Whether it is the default, which the writer leaves as the category has it.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The guarantor outside the library of a guarantee (Koha: `contactfirstname`,
/// `contactname` and `relationship` of the guarantee).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaOutsideGuarantor {
    /// The name, first name first.
    pub name: String,
    /// The relationship; empty when Koha has none.
    pub relationship: String,
}

/// A link of `borrower_relationships`, by Koha's patron numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaLink {
    /// The guarantee's `borrowernumber`.
    pub guarantee: u64,
    /// The guarantor's `borrowernumber`.
    pub guarantor: u64,
    /// The relationship; empty when Koha has none.
    pub relationship: String,
}

/// One write of the guarantors: the relationships (on the first) and a share of the links.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaGuarantorsBatch {
    /// Koha's list of relationships, added to the library's.
    pub relationships: Vec<String>,
    /// The links.
    pub links: Vec<KohaLink>,
}

/// What a write of the guarantors did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaGuarantorsMigrated {
    /// Relationships added to the library's list.
    pub relationships: usize,
    /// Relationships left out: the list was full.
    pub relationships_full: usize,
    /// Links added.
    pub links: usize,
    /// Links a former run added.
    pub already: usize,
    /// Links whose guarantee or guarantor the store does not have.
    pub missing: usize,
}

impl KohaGuarantorsMigrated {
    /// Adds what another write did.
    pub fn add(&mut self, other: &Self) {
        self.relationships += other.relationships;
        self.relationships_full += other.relationships_full;
        self.links += other.links;
        self.already += other.already;
        self.missing += other.missing;
    }
}

/// Why a link does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LinkLeftover {
    /// The guarantee or the guarantor does not come.
    Patron,
    /// The guarantee is their own guarantor.
    Itself,
    /// The guarantee's category says never.
    Category,
    /// The guarantee has more guarantors than the Elzevir keeps.
    TooMany,
}

/// What reading the guarantors left out or changed; counts only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuarantorsRead {
    /// Categories whose patrons may have guarantors.
    pub categories_allowed: usize,
    /// Categories whose patrons must have one.
    pub categories_required: usize,
    /// Categories with a limit on the family's debt.
    pub categories_limited: usize,
    /// Relationships of Koha's list left out: repeated, too long or beyond the most.
    pub relationships_left: usize,
    /// Guarantees with a guarantor outside the library.
    pub outside: usize,
    /// Guarantors outside the library left out: the guarantee's category says never.
    pub outside_left: usize,
    /// Patrons who let their guarantors see something.
    pub views: usize,
    /// Links left out, by why.
    pub links_left: BTreeMap<LinkLeftover, usize>,
}

/// The first `most` characters of `text`.
fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// A limit: the category's, or else the preference's; zero or less is none.
///
/// Koha: `Koha::Patron::is_patron_inside_charge_limits`, with `||`.
pub(super) fn limit(row: &Row, column: &str, preference: Option<&str>) -> Option<Money> {
    let positive = |value: Option<&str>| cents(value).map(|(money, _)| money).filter(|m| m.0 > 0);
    positive(text(row, column).as_deref()).or_else(|| positive(preference))
}

/// Koha's `borrowerRelationship`, cut to the Elzevir's rules; how many were left out.
fn relationships(list: Option<&str>) -> (Vec<String>, usize) {
    let mut names: Vec<String> = Vec::new();
    let mut left = 0;
    // Koha's form splits on commas too (`members/memberentry.pl`).
    for name in list.unwrap_or("").split(['|', ',']) {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        if name.chars().count() > MAX_RELATIONSHIP
            || names.len() == MAX_RELATIONSHIPS
            || names.iter().any(|seen| seen == name)
        {
            left += 1;
        } else {
            names.push(name.to_owned());
        }
    }
    (names, left)
}

/// Gives the categories and patrons their guarantee settings and reads the links.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let pref = |name| preference(tables, name);
    let child_needs = pref("ChildNeedsGuarantor").as_deref() == Some("1");
    let (guarantees_pref, family_pref) = (
        pref("NoIssuesChargeGuarantees"),
        pref("NoIssuesChargeGuarantorsWithGuarantees"),
    );
    let (names, left) = relationships(pref("borrowerRelationship").as_deref());
    plan.relationships = names;
    plan.guarantors_read.relationships_left = left;
    let settings: BTreeMap<String, KohaGuarantee> = rows(Table::Categories)
        .iter()
        .filter_map(|row| {
            let child = text(row, "category_type").as_deref() == Some("C");
            let allowed = text(row, "can_be_guarantee").as_deref() == Some("1");
            let rule = match (child_needs && (child || allowed), allowed) {
                (true, _) => GuaranteeRule::Required,
                (false, true) => GuaranteeRule::Allowed,
                (false, false) => GuaranteeRule::Never,
            };
            let limits = GuaranteeLimits {
                guarantees: limit(row, "noissueschargeguarantees", guarantees_pref.as_deref()),
                family: limit(
                    row,
                    "noissueschargeguarantorswithguarantees",
                    family_pref.as_deref(),
                ),
            };
            let settings = KohaGuarantee {
                rule,
                may_guarantee: !child,
                limits,
            };
            Some((text(row, "categorycode")?, settings))
        })
        .collect();
    for category in &mut plan.categories {
        if let Some(settings) = settings.get(&category.code) {
            category.guarantee = *settings;
            let read = &mut plan.guarantors_read;
            match settings.rule {
                GuaranteeRule::Allowed => read.categories_allowed += 1,
                GuaranteeRule::Required => read.categories_required += 1,
                GuaranteeRule::Never => {}
            }
            read.categories_limited += usize::from(settings.limits != GuaranteeLimits::default());
        }
    }
    patrons(rows(Table::Borrowers), &settings, plan);
    links(rows(Table::Relationships), &settings, plan);
}

/// The rule of a migrated patron's category, by `borrowernumber`.
fn rules(
    plan: &KohaPlan,
    settings: &BTreeMap<String, KohaGuarantee>,
) -> BTreeMap<u64, GuaranteeRule> {
    plan.patrons
        .iter()
        .map(|patron| {
            let rule = settings
                .get(&patron.category)
                .map_or(GuaranteeRule::Never, |settings| settings.rule);
            (patron.borrowernumber, rule)
        })
        .collect()
}

/// The guarantees' choices and their guarantor outside the library.
fn patrons(rows: &[Row], settings: &BTreeMap<String, KohaGuarantee>, plan: &mut KohaPlan) {
    let mut found: BTreeMap<u64, (GuarantorView, Option<KohaOutsideGuarantor>)> = BTreeMap::new();
    for row in rows {
        let Some(borrowernumber) = number(text(row, "borrowernumber").as_deref()) else {
            continue;
        };
        let view = GuarantorView {
            checkouts: text(row, "privacy_guarantor_checkouts").as_deref() == Some("1"),
            fines: text(row, "privacy_guarantor_fines").as_deref() == Some("1"),
        };
        let name = [text(row, "contactfirstname"), text(row, "contactname")]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let outside = (!name.is_empty()).then(|| KohaOutsideGuarantor {
            name: cut(&name, MAX_NAME),
            relationship: cut(
                &text(row, "relationship").unwrap_or_default(),
                MAX_RELATIONSHIP,
            ),
        });
        if view != GuarantorView::default() || outside.is_some() {
            found.insert(borrowernumber, (view, outside));
        }
    }
    let rules = rules(plan, settings);
    for patron in &mut plan.patrons {
        let Some((view, outside)) = found.remove(&patron.borrowernumber) else {
            continue;
        };
        patron.guarantor_view = view;
        plan.guarantors_read.views += usize::from(view != GuarantorView::default());
        if outside.is_none() {
            continue;
        }
        if rules.get(&patron.borrowernumber) == Some(&GuaranteeRule::Never) {
            plan.guarantors_read.outside_left += 1;
        } else {
            patron.outside_guarantor = outside;
            plan.guarantors_read.outside += 1;
        }
    }
}

/// The links whose guarantee and guarantor both come, at most [`MAX_GUARANTORS`] for a
/// guarantee with the guarantor outside the library among them, in Koha's order.
fn links(rows: &[Row], settings: &BTreeMap<String, KohaGuarantee>, plan: &mut KohaPlan) {
    let rules = rules(plan, settings);
    let mut taken: BTreeMap<u64, usize> = plan
        .patrons
        .iter()
        .filter(|patron| patron.outside_guarantor.is_some())
        .map(|patron| (patron.borrowernumber, 1))
        .collect();
    let mut seen = BTreeSet::new();
    let mut sorted: Vec<(u64, &Row)> = rows
        .iter()
        .filter_map(|row| Some((number(text(row, "id").as_deref())?, row)))
        .collect();
    sorted.sort_by_key(|(id, _)| *id);
    for (_, row) in sorted {
        let guarantee = number(text(row, "guarantee_id").as_deref());
        let guarantor = number(text(row, "guarantor_id").as_deref());
        let left = match (guarantee, guarantor) {
            (Some(guarantee), Some(guarantor)) => {
                match (rules.get(&guarantee), rules.contains_key(&guarantor)) {
                    _ if guarantee == guarantor => Some(LinkLeftover::Itself),
                    (None, _) | (_, false) => Some(LinkLeftover::Patron),
                    (Some(GuaranteeRule::Never), true) => Some(LinkLeftover::Category),
                    // Koha's `UNIQUE (guarantor_id, guarantee_id)` keeps one already.
                    _ if !seen.insert((guarantee, guarantor)) => continue,
                    _ if taken.get(&guarantee).copied().unwrap_or(0) == MAX_GUARANTORS => {
                        Some(LinkLeftover::TooMany)
                    }
                    _ => None,
                }
            }
            _ => Some(LinkLeftover::Patron),
        };
        if let Some(why) = left {
            *plan.guarantors_read.links_left.entry(why).or_default() += 1;
            continue;
        }
        let (Some(guarantee), Some(guarantor)) = (guarantee, guarantor) else {
            continue;
        };
        *taken.entry(guarantee).or_default() += 1;
        plan.links.push(KohaLink {
            guarantee,
            guarantor,
            relationship: cut(
                &text(row, "relationship").unwrap_or_default(),
                MAX_RELATIONSHIP,
            ),
        });
    }
}

impl KohaPlan {
    /// The writes of the guarantors, after the patrons; none when Koha has no relationship
    /// and no link.
    #[must_use]
    pub fn guarantor_batches(&self) -> Vec<KohaGuarantorsBatch> {
        if self.relationships.is_empty() && self.links.is_empty() {
            return Vec::new();
        }
        let mut chunks = self.links.chunks(LINKS_PER_COMMAND);
        let mut batches = vec![KohaGuarantorsBatch {
            relationships: self.relationships.clone(),
            links: chunks.next().map(<[_]>::to_vec).unwrap_or_default(),
        }];
        batches.extend(chunks.map(|links| KohaGuarantorsBatch {
            relationships: Vec::new(),
            links: links.to_vec(),
        }));
        batches
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_relationships_follows_the_elzevir_rules() {
        let long = "x".repeat(MAX_RELATIONSHIP + 1);
        let (names, left) = relationships(Some(&format!(" father | mother|father||{long},aunt")));
        assert_eq!(names, ["father", "mother", "aunt"]);
        assert_eq!(left, 2);
        assert_eq!(relationships(None), (Vec::new(), 0));
    }

    #[test]
    fn a_limit_is_the_category_s_or_else_the_preference_s() {
        let row: Row = vec![("noissueschargeguarantees", Some(b"0.000000".to_vec()))];
        assert_eq!(
            limit(&row, "noissueschargeguarantees", Some("5")),
            Some(Money(500))
        );
        let row: Row = vec![("noissueschargeguarantees", Some(b"2.50".to_vec()))];
        assert_eq!(
            limit(&row, "noissueschargeguarantees", Some("5")),
            Some(Money(250))
        );
        assert_eq!(limit(&row, "other", Some("")), None);
        assert_eq!(limit(&row, "other", Some("-1")), None);
    }
}
