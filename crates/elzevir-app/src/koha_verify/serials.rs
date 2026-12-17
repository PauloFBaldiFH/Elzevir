// SPDX-License-Identifier: GPL-3.0-or-later
//! The serials, by Koha number (docs/specs/migration/koha-verification.md, items 20 to 22):
//! frequencies, numbering patterns and subscriptions, each compared with what the switch's
//! own reading gives.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::serial::frequency::{FactoryFrequency, FrequencyRule, RuleRefusal};
use elzevir_domain::serial::numbering::{Counter, FactoryPattern, NumberingPattern, Slot};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use jiff::civil::Date;

use super::{Cause, Footprint, Table, TableCheck, Unexplained, extras, sorted};
use crate::koha_migration::{
    FrequencyTarget, KohaPlan, KohaSubscription, PatternTarget, SubscriptionLeftOut,
};

/// A serial frequency as the Elzevir holds it under a Koha number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundFrequency {
    /// The Elzevir row, which several Koha numbers may share when they became one factory
    /// row.
    pub id: i64,
    /// The factory row it is, if it is one.
    pub factory: Option<FactoryFrequency>,
    /// Its rule.
    pub rule: FrequencyRule,
}

/// A numbering pattern as the Elzevir holds it under a Koha number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundPattern {
    /// The Elzevir row.
    pub id: i64,
    /// The factory row it is, if it is one.
    pub factory: Option<FactoryPattern>,
    /// Its formula and counters.
    pub pattern: NumberingPattern,
}

/// A subscription as the Elzevir holds it under a Koha number, with what it names as
/// Koha's numbers and codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundSubscription {
    /// The `biblionumber`s of its Instance.
    pub biblionumbers: Vec<String>,
    /// Its branch's Koha code.
    pub branch: Option<String>,
    /// Its frequency's Elzevir row.
    pub frequency: i64,
    /// Its pattern's Elzevir row.
    pub pattern: i64,
    /// Its vendor's Koha number.
    pub vendor: Option<String>,
    /// Its terms.
    pub terms: Terms,
    /// The issue of its unit the counters stand at.
    pub in_unit: i64,
    /// Whether it is closed.
    pub closed: bool,
    /// The day of its last renewal.
    pub renewed_on: Option<Date>,
}

/// Why a serials row of the dump is not in the Elzevir (items 20 to 22).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SerialCause {
    /// The switch refuses the frequency's rule.
    Rule(RuleRefusal),
    /// The switch's reading refuses the subscription.
    Subscription(SubscriptionLeftOut),
    /// What the row needs is not in the Elzevir.
    Missing(SerialPart),
    /// The switch's reading leaves the issue out (item 23).
    Issue(crate::koha_migration::IssueLeftOut),
    /// An earlier row of `serialitems` linked the same Item (item 24).
    LinkedBefore,
    /// The history holds no list, date or note, so nothing is written (item 25).
    EmptyHistory,
    /// The alert is of another type than new issues (item 26).
    AlertType,
    /// The alert names no patron.
    AlertWithoutPatron,
    /// An earlier alert of the same patron asks for the same subscription.
    RepeatedAlert,
    /// The alert's patron was anonymized after the switch, which removes the request; for
    /// a routing list place, anonymizing removes the patron from every list.
    PatronAnonymized,
    /// The routing list place names no patron (item 29).
    PlaceWithoutPatron,
    /// The routing list place comes after the most places a list holds.
    PastListLimit,
}

/// What a serials row needs that may not be in the Elzevir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SerialPart {
    /// Its record, as one Instance.
    Record,
    /// Its branch.
    Branch,
    /// Its frequency.
    Frequency,
    /// Its numbering pattern.
    Pattern,
    /// Its subscription.
    Subscription,
    /// Its issue.
    Issue,
    /// Its Item, as one Item.
    Item,
    /// Its patron.
    Patron,
}

/// Compares each frequency the dump brings with the row under its Koha number: the
/// factory row the switch chose, or a library row with the same rule (item 20).
#[must_use]
pub fn frequencies(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Frequencies);
    let (batch, read) = plan.serials_batch();
    let refused: BTreeMap<String, RuleRefusal> = read
        .refused
        .iter()
        .map(|(row, why)| (row.koha_id.to_string(), *why))
        .collect();
    let kept: BTreeMap<String, &FrequencyTarget> = batch
        .frequencies
        .iter()
        .map(|frequency| (frequency.koha_id.to_string(), &frequency.target))
        .collect();
    let mut seen = BTreeSet::new();
    for row in &plan.serial_frequencies {
        let number = row.id.to_string();
        check.in_dump += 1;
        seen.insert(number.clone());
        if let Some(why) = refused.get(&number) {
            if found.frequencies.contains_key(&number) {
                check.differ(&number, Unexplained::Extra);
            } else {
                check.explain(Cause::Serial(SerialCause::Rule(*why)), &number);
            }
            continue;
        }
        let Some(stored) = found.frequencies.get(&number) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        let (factory, rule) = match kept.get(&number) {
            Some(FrequencyTarget::Factory(factory)) => (Some(*factory), factory.rule()),
            Some(FrequencyTarget::Library { rule, .. }) => (None, *rule),
            None => continue,
        };
        if stored.factory != factory {
            check.differ(&number, Unexplained::Field("factory row"));
        }
        let (stored_rule, expected) = (stored.rule.to_koha(), rule.to_koha());
        for (column, same) in [
            ("unit", stored_rule.0 == expected.0),
            ("issuesperunit", stored_rule.1 == expected.1),
            ("unitsperissue", stored_rule.2 == expected.2),
        ] {
            if !same {
                check.differ(&number, Unexplained::Field(column));
            }
        }
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.frequencies.iter(), &seen);
    sorted(check)
}

/// The Koha columns of each counter slot, in the order of [`Counter`]'s fields.
const COUNTER_COLUMNS: [[&str; 6]; 3] = [
    [
        "label1",
        "add1",
        "every1",
        "whenmorethan1",
        "setto1",
        "numbering1",
    ],
    [
        "label2",
        "add2",
        "every2",
        "whenmorethan2",
        "setto2",
        "numbering2",
    ],
    [
        "label3",
        "add3",
        "every3",
        "whenmorethan3",
        "setto3",
        "numbering3",
    ],
];

/// The Koha columns where two counters of one slot differ, a missing counter differing in
/// every column.
fn counter_columns(
    columns: &[&'static str; 6],
    stored: Option<&Counter>,
    expected: Option<&Counter>,
) -> Vec<&'static str> {
    let (Some(stored), Some(expected)) = (stored, expected) else {
        return if stored == expected {
            Vec::new()
        } else {
            columns.to_vec()
        };
    };
    let same = [
        stored.label == expected.label,
        stored.add == expected.add,
        stored.every == expected.every,
        stored.ceiling == expected.ceiling,
        stored.reset_to == expected.reset_to,
        stored.display == expected.display,
    ];
    columns
        .iter()
        .zip(same)
        .filter_map(|(column, same)| (!same).then_some(*column))
        .collect()
}

/// The Koha columns where `stored` differs from `expected`.
fn pattern_columns(stored: &NumberingPattern, expected: &NumberingPattern) -> Vec<&'static str> {
    let mut columns = Vec::new();
    if stored.formula() != expected.formula() {
        columns.push("numberingmethod");
    }
    for (slot, slot_columns) in Slot::ALL.into_iter().zip(&COUNTER_COLUMNS) {
        columns.extend(counter_columns(
            slot_columns,
            stored.counter(slot),
            expected.counter(slot),
        ));
    }
    columns
}

/// Compares each pattern the dump brings with the row under its Koha number: the factory
/// row the switch chose, or a library row with the formula and counters the switch gives
/// it (item 21).
#[must_use]
pub fn patterns(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Patterns);
    let (batch, _) = plan.serials_batch();
    let kept: BTreeMap<String, &PatternTarget> = batch
        .patterns
        .iter()
        .map(|pattern| (pattern.koha_id.to_string(), &pattern.target))
        .collect();
    let mut seen = BTreeSet::new();
    for row in &plan.serial_patterns {
        let number = row.id.to_string();
        check.in_dump += 1;
        seen.insert(number.clone());
        let Some(stored) = found.patterns.get(&number) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        let columns = match kept.get(&number) {
            Some(PatternTarget::Factory(factory)) => {
                if stored.factory == Some(*factory) {
                    Vec::new()
                } else {
                    vec!["factory row"]
                }
            }
            Some(PatternTarget::Library { pattern, .. }) => {
                let mut columns = pattern_columns(&stored.pattern, pattern);
                if stored.factory.is_some() {
                    columns.insert(0, "factory row");
                }
                columns
            }
            None => Vec::new(),
        };
        for column in columns {
            check.differ(&number, Unexplained::Field(column));
        }
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.patterns.iter(), &seen);
    sorted(check)
}

/// The Koha column of a length, by its kind.
const fn length_column(length: Option<Length>) -> &'static str {
    match length {
        Some(Length::Weeks(_)) => "weeklength",
        Some(Length::Months(_)) => "monthlength",
        Some(Length::Issues(_)) | None => "numberlength",
    }
}

/// The Koha columns where the terms differ.
fn terms_columns(stored: &Terms, expected: &Terms) -> Vec<&'static str> {
    let counters = |stored: [i64; 3], expected: [i64; 3], names: [&'static str; 3]| {
        stored
            .into_iter()
            .zip(expected)
            .zip(names)
            .filter_map(|((stored, expected), name)| (stored != expected).then_some(name))
            .collect::<Vec<_>>()
    };
    let mut columns: Vec<&'static str> = [
        ("firstacquidate", stored.first_issue == expected.first_issue),
        ("startdate", stored.start == expected.start),
        (
            length_column(expected.length),
            stored.length == expected.length,
        ),
        ("enddate", stored.typed_end == expected.typed_end),
        ("graceperiod", stored.grace_days == expected.grace_days),
        ("irregularity", stored.irregular == expected.irregular),
        (
            "skip_serialseq",
            stored.skip_numbers == expected.skip_numbers,
        ),
        ("callnumber", stored.call_number == expected.call_number),
        ("notes", stored.note == expected.note),
        ("internalnotes", stored.staff_note == expected.staff_note),
    ]
    .into_iter()
    .filter_map(|(column, same)| (!same).then_some(column))
    .collect();
    columns.extend(counters(
        stored.values,
        expected.values,
        ["lastvalue1", "lastvalue2", "lastvalue3"],
    ));
    columns.extend(counters(
        stored.inner,
        expected.inner,
        ["innerloop1", "innerloop2", "innerloop3"],
    ));
    columns
}

/// The Koha columns where a switched subscription differs from what the switch brings.
fn subscription_columns(
    stored: &FoundSubscription,
    koha: &KohaSubscription,
    found: &Footprint,
) -> Vec<&'static str> {
    let number = |id: u64| id.to_string();
    let vendor = koha
        .vendor
        .map(number)
        .filter(|vendor| found.vendors.contains_key(vendor));
    let row = |map: &BTreeMap<String, i64>, id: u64| map.get(&number(id)).copied();
    let frequencies: BTreeMap<String, i64> = found
        .frequencies
        .iter()
        .map(|(key, frequency)| (key.clone(), frequency.id))
        .collect();
    let patterns: BTreeMap<String, i64> = found
        .patterns
        .iter()
        .map(|(key, pattern)| (key.clone(), pattern.id))
        .collect();
    let mut columns: Vec<&'static str> = [
        (
            "biblionumber",
            stored.biblionumbers == [number(koha.biblionumber)],
        ),
        ("branchcode", stored.branch == koha.branch),
        (
            "periodicity",
            row(&frequencies, koha.frequency) == Some(stored.frequency),
        ),
        (
            "numberpattern",
            row(&patterns, koha.pattern) == Some(stored.pattern),
        ),
        ("aqbooksellerid", stored.vendor == vendor),
        (
            "countissuesperunit",
            stored.in_unit == i64::from(koha.in_unit.get()),
        ),
        ("closed", stored.closed == koha.closed),
        ("reneweddate", stored.renewed_on == koha.renewed_on),
    ]
    .into_iter()
    .filter_map(|(column, same)| (!same).then_some(column))
    .collect();
    columns.extend(terms_columns(&stored.terms, &koha.terms));
    columns
}

/// What a subscription the switch's reading keeps needs and the Elzevir lacks, in the
/// order the writer looks for it.
fn missing_part(koha: &KohaSubscription, found: &Footprint) -> Option<SerialPart> {
    let one_instance = found
        .records
        .get(&koha.biblionumber.to_string())
        .is_some_and(|instances| instances.len() == 1);
    if !one_instance {
        return Some(SerialPart::Record);
    }
    if !koha
        .branch
        .as_ref()
        .is_some_and(|code| found.branches.contains_key(code))
    {
        return Some(SerialPart::Branch);
    }
    if !found.frequencies.contains_key(&koha.frequency.to_string()) {
        return Some(SerialPart::Frequency);
    }
    if !found.patterns.contains_key(&koha.pattern.to_string()) {
        return Some(SerialPart::Pattern);
    }
    None
}

/// Compares each subscription the dump brings with the one under its Koha number: its
/// record, branch, frequency, pattern, vendor, terms, counters, closing and last renewal
/// (item 22).
#[must_use]
pub fn subscriptions(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Subscriptions);
    let (batch, read) = plan.subscriptions_batch();
    let refused: BTreeMap<String, &SubscriptionLeftOut> = read
        .refused
        .iter()
        .map(|(id, why)| (id.to_string(), why))
        .collect();
    let kept: BTreeMap<String, &KohaSubscription> = batch
        .iter()
        .map(|subscription| (subscription.koha_id.to_string(), subscription))
        .collect();
    let mut seen = BTreeSet::new();
    for row in &plan.subscriptions {
        let number = row.id.to_string();
        check.in_dump += 1;
        seen.insert(number.clone());
        let stored = found.subscriptions.get(&number);
        if let Some(why) = refused.get(&number) {
            if stored.is_some() {
                check.differ(&number, Unexplained::Extra);
            } else {
                let cause = SerialCause::Subscription((*why).clone());
                check.explain(Cause::Serial(cause), &number);
            }
            continue;
        }
        let Some(koha) = kept.get(&number) else {
            continue;
        };
        let Some(stored) = stored else {
            match missing_part(koha, found) {
                Some(part) => check.explain(Cause::Serial(SerialCause::Missing(part)), &number),
                None => check.differ(&number, Unexplained::Missing),
            }
            continue;
        };
        check.arrived += 1;
        for column in subscription_columns(stored, koha, found) {
            check.differ(&number, Unexplained::Field(column));
        }
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.subscriptions.iter(), &seen);
    sorted(check)
}
