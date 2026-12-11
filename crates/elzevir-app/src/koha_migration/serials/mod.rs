// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's serial frequencies and numbering patterns for the switch:
//! `subscription_frequencies` and `subscription_numberpatterns`
//! (docs/specs/serials/frequencies-and-patterns.md, items 21 to 25).

pub(super) mod issues;
pub(super) mod subscriptions;

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::serial::MAX_NAME_CHARS;
use elzevir_domain::serial::frequency::{FactoryFrequency, FrequencyRule, RuleRefusal};
use elzevir_domain::serial::numbering::{
    FactoryPattern, KohaCounter, NumberingPattern, PatternRepair,
};
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};
use crate::serials::MAX_DESCRIPTION_CHARS;

/// The most characters of a counter's label, as the store keeps it.
const MAX_LABEL_CHARS: usize = 100;

/// A row of `subscription_frequencies` as the dump has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaFrequencyRow {
    /// `id`, Koha's key.
    pub id: u64,
    /// `description`, the name Koha shows.
    pub description: String,
    /// `displayorder`.
    pub display_order: Option<i64>,
    /// `unit`; empty is irregular.
    pub unit: Option<String>,
    /// `issuesperunit`.
    pub issues_per_unit: i64,
    /// `unitsperissue`.
    pub units_per_issue: i64,
}

/// A row of `subscription_numberpatterns` as the dump has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaPatternRow {
    /// `id`, Koha's key.
    pub id: u64,
    /// `label`, the name Koha shows.
    pub label: String,
    /// `displayorder`.
    pub display_order: Option<i64>,
    /// `description`.
    pub description: Option<String>,
    /// `numberingmethod`, as written, spaces included.
    pub formula: String,
    /// The three counters, `add1` to `numbering3`.
    pub counters: [KohaCounter; 3],
}

/// What a Koha frequency becomes (item 22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrequencyTarget {
    /// The factory row with the same rule, which takes the Koha row's place in the list.
    Factory(FactoryFrequency),
    /// A library row.
    Library {
        /// Its name, unique among the batch's.
        name: String,
        /// Its rule.
        rule: FrequencyRule,
    },
}

/// A Koha frequency, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaFrequency {
    /// Koha's `id`, kept at the edge (item 21).
    pub koha_id: u64,
    /// What it becomes.
    pub target: FrequencyTarget,
}

/// What a Koha pattern becomes (item 23).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatternTarget {
    /// The factory row with the same counters, displays and English formula.
    Factory(FactoryPattern),
    /// A library row.
    Library {
        /// Its name, unique among the batch's.
        name: String,
        /// Its description, if any.
        description: Option<String>,
        /// Its formula and counters, repaired where item 24 says.
        pattern: Box<NumberingPattern>,
    },
}

/// A Koha pattern, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaPattern {
    /// Koha's `id`, kept at the edge (item 21).
    pub koha_id: u64,
    /// What it becomes.
    pub target: PatternTarget,
}

/// The frequencies and patterns of a switch, in Koha's order, written in one command.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaSerialsBatch {
    /// The frequencies, by `displayorder` and then `id`.
    pub frequencies: Vec<KohaFrequency>,
    /// The patterns, by `displayorder` and then `id`.
    pub patterns: Vec<KohaPattern>,
}

/// What the writer did with the batch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaSerialsMigrated {
    /// Koha frequencies that became a factory row.
    pub factory_frequencies: usize,
    /// Library frequencies written.
    pub library_frequencies: usize,
    /// Koha patterns that became a factory row.
    pub factory_patterns: usize,
    /// Library patterns written.
    pub library_patterns: usize,
    /// Rows an earlier switch brought, found again by their Koha number.
    pub again: usize,
}

/// A Koha row the report names, by `id`, with the name Koha showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedRow {
    /// Koha's `id`.
    pub koha_id: u64,
    /// The name Koha showed.
    pub name: String,
}

/// What reading the frequencies and patterns found, for the report (items 22 to 24).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SerialsRead {
    /// Frequencies whose rule Elzevir refuses, with why; they do not come.
    pub refused: Vec<(NamedRow, RuleRefusal)>,
    /// Frequencies that became a factory row under another name than Koha's own.
    pub frequency_names: Vec<(NamedRow, FactoryFrequency)>,
    /// Patterns that became a factory row under another name than Koha's own.
    pub pattern_names: Vec<(NamedRow, FactoryPattern)>,
    /// Patterns with a factory row's counters but another formula, which stay the
    /// library's: the library can retire one of the two.
    pub resembling: Vec<(NamedRow, FactoryPattern)>,
    /// Patterns repaired to arrive (item 24).
    pub repaired: Vec<(NamedRow, Vec<PatternRepair>)>,
    /// Patterns whose formula was empty and became one space, which prints as nothing.
    pub empty_formulas: Vec<NamedRow>,
    /// Rows whose name was empty, too long or taken, with the name they come with.
    pub renamed: Vec<(NamedRow, String)>,
    /// Rows whose description or counter labels were cut to the length Elzevir keeps.
    pub shortened: usize,
}

/// Koha's English names of its factory frequencies (`sample_frequencies.yml`).
const fn koha_frequency_name(factory: FactoryFrequency) -> &'static str {
    match factory {
        FactoryFrequency::TwicePerDay => "2/day",
        FactoryFrequency::Daily => "1/day",
        FactoryFrequency::ThricePerWeek => "3/week",
        FactoryFrequency::Weekly => "1/week",
        FactoryFrequency::EveryTwoWeeks => "1/2 weeks",
        FactoryFrequency::EveryThreeWeeks => "1/3 weeks",
        FactoryFrequency::Monthly => "1/month",
        FactoryFrequency::EveryTwoMonths => "1/2 months",
        FactoryFrequency::EveryThreeMonths => "1/3 months",
        FactoryFrequency::TwicePerYear => "2/year",
        FactoryFrequency::Yearly => "1/year",
        FactoryFrequency::EveryTwoYears => "1/2 year",
        FactoryFrequency::Irregular => "Irregular",
    }
}

/// Koha's English names of its factory patterns (`sample_numberpatterns.yml`).
const fn koha_pattern_name(factory: FactoryPattern) -> &'static str {
    match factory {
        FactoryPattern::Number => "Number",
        FactoryPattern::VolumeNumberIssue => "Volume, Number, Issue",
        FactoryPattern::VolumeNumber => "Volume, Number",
        FactoryPattern::Seasonal => "Seasonal",
    }
}

/// The cell `column` as written, spaces kept; `None` when NULL or not UTF-8.
fn raw(row: &Row, column: &str) -> Option<String> {
    let value = row.iter().find(|(name, _)| *name == column)?.1.as_deref()?;
    std::str::from_utf8(value).ok().map(str::to_owned)
}

/// A whole number, of any sign.
fn integer(row: &Row, column: &str) -> Option<i64> {
    text(row, column)?.parse().ok()
}

/// Reads the two tables into the plan (item 21).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    for row in rows(Table::SerialFrequencies) {
        let Some(id) = number(text(row, "id").as_deref()) else {
            continue;
        };
        plan.serial_frequencies.push(KohaFrequencyRow {
            id,
            description: text(row, "description").unwrap_or_default(),
            display_order: integer(row, "displayorder"),
            unit: text(row, "unit"),
            // Koha's columns default to 1.
            issues_per_unit: integer(row, "issuesperunit").unwrap_or(1),
            units_per_issue: integer(row, "unitsperissue").unwrap_or(1),
        });
    }
    for row in rows(Table::SerialPatterns) {
        let Some(id) = number(text(row, "id").as_deref()) else {
            continue;
        };
        let counter = |n: u8| KohaCounter {
            label: text(row, &format!("label{n}")),
            add: integer(row, &format!("add{n}")),
            every: integer(row, &format!("every{n}")),
            ceiling: integer(row, &format!("whenmorethan{n}")),
            reset_to: integer(row, &format!("setto{n}")),
            display: text(row, &format!("numbering{n}")),
        };
        plan.serial_patterns.push(KohaPatternRow {
            id,
            label: text(row, "label").unwrap_or_default(),
            display_order: integer(row, "displayorder"),
            description: text(row, "description"),
            formula: raw(row, "numberingmethod").unwrap_or_default(),
            counters: [counter(1), counter(2), counter(3)],
        });
    }
}

/// `text` cut to `most` characters, and whether it was cut.
fn cut(text: &str, most: usize) -> (String, bool) {
    let kept: String = text.chars().take(most).collect();
    let was_cut = kept.len() < text.len();
    (kept, was_cut)
}

/// Gives library rows names that are usable and unique, ignoring case, as the store asks.
struct Names {
    taken: BTreeSet<String>,
    fallback: &'static str,
}

impl Names {
    fn new(fallback: &'static str) -> Self {
        Self {
            taken: BTreeSet::new(),
            fallback,
        }
    }

    /// The name a row comes with, and whether it differs from Koha's.
    fn take(&mut self, koha_id: u64, name: &str) -> (String, bool) {
        let trimmed = name.trim();
        let base = if trimmed.is_empty() {
            format!("{} {koha_id}", self.fallback)
        } else {
            cut(trimmed, MAX_NAME_CHARS).0
        };
        let mut chosen = base.clone();
        let mut again = 2_u32;
        while self.taken.contains(&chosen.to_lowercase()) {
            let suffix = format!(" ({again})");
            let room = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
            chosen = format!("{}{suffix}", cut(&base, room).0);
            again += 1;
        }
        self.taken.insert(chosen.to_lowercase());
        let renamed = chosen != trimmed;
        (chosen, renamed)
    }
}

/// The order Koha lists the rows in: `displayorder`, NULL first as `MySQL` sorts it, then
/// `id`.
fn koha_order<T>(rows: &[T], key: impl Fn(&T) -> (Option<i64>, u64)) -> Vec<&T> {
    let mut ordered: Vec<&T> = rows.iter().collect();
    ordered.sort_by_key(|row| key(row));
    ordered
}

impl KohaPlan {
    /// The frequencies and patterns that come, and what the report says about them
    /// (items 22 to 24).
    #[must_use]
    pub fn serials_batch(&self) -> (KohaSerialsBatch, SerialsRead) {
        let mut read = SerialsRead::default();
        let mut batch = KohaSerialsBatch::default();
        let mut frequency_names = Names::new("Koha frequency");
        for row in koha_order(&self.serial_frequencies, |row| (row.display_order, row.id)) {
            let named = NamedRow {
                koha_id: row.id,
                name: row.description.clone(),
            };
            let rule = match FrequencyRule::from_koha(
                row.unit.as_deref(),
                row.issues_per_unit,
                row.units_per_issue,
            ) {
                Ok(rule) => rule,
                Err(why) => {
                    read.refused.push((named, why));
                    continue;
                }
            };
            let target = if let Some(factory) = FactoryFrequency::with_rule(rule) {
                if row.description.trim() != koha_frequency_name(factory) {
                    read.frequency_names.push((named, factory));
                }
                FrequencyTarget::Factory(factory)
            } else {
                let (name, renamed) = frequency_names.take(row.id, &row.description);
                if renamed {
                    read.renamed.push((named, name.clone()));
                }
                FrequencyTarget::Library { name, rule }
            };
            batch.frequencies.push(KohaFrequency {
                koha_id: row.id,
                target,
            });
        }
        let mut pattern_names = Names::new("Koha pattern");
        for row in koha_order(&self.serial_patterns, |row| (row.display_order, row.id)) {
            let target = pattern_target(row, &mut pattern_names, &mut read);
            batch.patterns.push(KohaPattern {
                koha_id: row.id,
                target,
            });
        }
        (batch, read)
    }
}

/// What a Koha pattern becomes (items 23 and 24).
fn pattern_target(
    row: &KohaPatternRow,
    library_names: &mut Names,
    read: &mut SerialsRead,
) -> PatternTarget {
    let named = NamedRow {
        koha_id: row.id,
        name: row.label.clone(),
    };
    let mut shortened = false;
    let counters = row.counters.clone().map(|mut counter| {
        if let Some(label) = &counter.label {
            let (kept, was_cut) = cut(label, MAX_LABEL_CHARS);
            shortened |= was_cut;
            counter.label = Some(kept);
        }
        counter
    });
    let formula = if row.formula.is_empty() {
        read.empty_formulas.push(named.clone());
        " "
    } else {
        row.formula.as_str()
    };
    let (pattern, repairs) = NumberingPattern::from_koha(formula, counters);
    let factory = FactoryPattern::ALL
        .into_iter()
        .find(|factory| factory.same_counters(&pattern));
    if let Some(factory) = factory {
        if pattern.formula() == factory.formula() && repairs.is_empty() {
            if row.label.trim() != koha_pattern_name(factory) {
                read.pattern_names.push((named, factory));
            }
            return PatternTarget::Factory(factory);
        }
        read.resembling.push((named.clone(), factory));
    }
    if !repairs.is_empty() {
        read.repaired.push((named.clone(), repairs));
    }
    let (name, renamed) = library_names.take(row.id, &row.label);
    if renamed {
        read.renamed.push((named, name.clone()));
    }
    let description = row.description.as_deref().map(|description| {
        let (kept, was_cut) = cut(description, MAX_DESCRIPTION_CHARS);
        shortened |= was_cut;
        kept
    });
    read.shortened += usize::from(shortened);
    PatternTarget::Library {
        name,
        description,
        pattern: Box::new(pattern),
    }
}

#[cfg(test)]
mod tests;
