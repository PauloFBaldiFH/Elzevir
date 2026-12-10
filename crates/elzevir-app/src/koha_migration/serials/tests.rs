// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's frequencies and numbering patterns read from a dump
//! (frequencies-and-patterns.md, items 21 to 24), with fictional rows besides Koha's
//! factory ones.

use std::fmt::Write as _;
use std::io::Cursor;

use elzevir_domain::serial::frequency::{Count, TimeUnit};
use elzevir_domain::serial::numbering::{CounterDisplay, Slot};
use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

fn dump(frequencies: &[&str], patterns: &[&str]) -> Vec<u8> {
    let mut sql = String::from(
        "CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `borrowers` VALUES (1,'Ficticia');
CREATE TABLE `subscription_frequencies` (`id` int, `description` mediumtext,
  `displayorder` int, `unit` enum('day','week','month','year'), `unitsperissue` int,
  `issuesperunit` int);
CREATE TABLE `subscription_numberpatterns` (`id` int, `label` varchar(255),
  `displayorder` int, `description` mediumtext, `numberingmethod` varchar(255),
  `label1` varchar(255), `add1` int, `every1` int, `whenmorethan1` int, `setto1` int,
  `numbering1` varchar(255), `label2` varchar(255), `add2` int, `every2` int,
  `whenmorethan2` int, `setto2` int, `numbering2` varchar(255), `label3` varchar(255),
  `add3` int, `every3` int, `whenmorethan3` int, `setto3` int, `numbering3` varchar(255));
",
    );
    if !frequencies.is_empty() {
        writeln!(
            sql,
            "INSERT INTO `subscription_frequencies` VALUES {};",
            frequencies.join(",")
        )
        .unwrap();
    }
    if !patterns.is_empty() {
        writeln!(
            sql,
            "INSERT INTO `subscription_numberpatterns` VALUES {};",
            patterns.join(",")
        )
        .unwrap();
    }
    sql.into_bytes()
}

fn read(frequencies: &[&str], patterns: &[&str]) -> (KohaSerialsBatch, SerialsRead) {
    plan(
        Cursor::new(dump(frequencies, patterns)),
        date(2026, 12, 6),
        &TimeZone::UTC,
    )
    .unwrap()
    .serials_batch()
}

fn named(koha_id: u64, name: &str) -> NamedRow {
    NamedRow {
        koha_id,
        name: name.to_owned(),
    }
}

/// Koha's factory patterns as an installer in Portuguese leaves them: the first with
/// its formula translated, the others as in English.
const FACTORY_PATTERNS: [&str; 4] = [
    "(1,'Número',1,'Simplesmente um número','Não. {X}','Número',1,1,99999,1,NULL,\
     NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL)",
    "(2,'Volume, Number, Issue',2,'','Vol. {X}, Number {Y}, Issue {Z}','Volume',1,48,99999,1,NULL,\
     'Number',1,4,12,1,NULL,'Issue',1,1,4,1,NULL)",
    "(3,'Volume, Number',3,'','Vol. {X}, No. {Y}','Volume',1,12,99999,1,NULL,\
     'Number',1,1,12,1,NULL,NULL,NULL,NULL,NULL,NULL,NULL)",
    "(4,'Seasonal',4,'','{X} {Y}','Season',1,1,3,0,'season',\
     'Year',1,4,99999,1,NULL,NULL,NULL,NULL,NULL,NULL,NULL)",
];

#[test]
fn frequencies_with_a_factory_rule_become_the_factory_row_in_koha_order() {
    let (batch, read) = read(
        &[
            "(9,'4 meses',9,'month',3,1)",
            "(7,'1/month',7,'month',1,1)",
            "(20,'Quinzenal fictícia',NULL,'day',15,1)",
            "(13,'Irregular',13,NULL,1,1)",
            "(21,'Quinzenal',21,'week',2,1)",
            "(22,'Impossível',22,'week',2,2)",
            "(23,'Unidade estranha',23,'fortnight',1,1)",
        ],
        &[],
    );
    let targets: Vec<(u64, &FrequencyTarget)> = batch
        .frequencies
        .iter()
        .map(|frequency| (frequency.koha_id, &frequency.target))
        .collect();
    assert_eq!(
        targets,
        [
            (
                20,
                &FrequencyTarget::Library {
                    name: "Quinzenal fictícia".to_owned(),
                    rule: FrequencyRule::OneEvery {
                        unit: TimeUnit::Day,
                        units: Count::new(15).unwrap(),
                    },
                },
            ),
            (7, &FrequencyTarget::Factory(FactoryFrequency::Monthly)),
            (
                9,
                &FrequencyTarget::Factory(FactoryFrequency::EveryThreeMonths)
            ),
            (13, &FrequencyTarget::Factory(FactoryFrequency::Irregular)),
            (
                21,
                &FrequencyTarget::Factory(FactoryFrequency::EveryTwoWeeks)
            ),
        ]
    );
    // Koha's own English names are not reported; another name is, with its factory row.
    assert_eq!(
        read.frequency_names,
        [
            (named(9, "4 meses"), FactoryFrequency::EveryThreeMonths),
            (named(21, "Quinzenal"), FactoryFrequency::EveryTwoWeeks),
        ]
    );
    assert_eq!(
        read.refused,
        [
            (named(22, "Impossível"), RuleRefusal::BothAboveOne),
            (named(23, "Unidade estranha"), RuleRefusal::UnknownUnit),
        ]
    );
}

#[test]
fn the_factory_patterns_come_as_factory_rows_and_a_translated_formula_stays_the_librarys() {
    let (batch, read) = read(&[], &FACTORY_PATTERNS);
    let factory: Vec<Option<FactoryPattern>> = batch
        .patterns
        .iter()
        .map(|pattern| match pattern.target {
            PatternTarget::Factory(factory) => Some(factory),
            PatternTarget::Library { .. } => None,
        })
        .collect();
    assert_eq!(
        factory,
        [
            None,
            Some(FactoryPattern::VolumeNumberIssue),
            Some(FactoryPattern::VolumeNumber),
            Some(FactoryPattern::Seasonal),
        ]
    );
    let Some(KohaPattern {
        koha_id: 1,
        target:
            PatternTarget::Library {
                name,
                description,
                pattern,
            },
    }) = batch.patterns.first()
    else {
        panic!("{:?}", batch.patterns.first());
    };
    assert_eq!(name, "Número");
    assert_eq!(description.as_deref(), Some("Simplesmente um número"));
    assert_eq!(pattern.formula(), "Não. {X}");
    assert_eq!(
        pattern.counter(Slot::X).unwrap().label.as_deref(),
        Some("Número")
    );
    assert_eq!(
        read.resembling,
        [(named(1, "Número"), FactoryPattern::Number)]
    );
    assert!(read.pattern_names.is_empty());
    assert!(read.repaired.is_empty());
}

#[test]
fn a_pattern_item_10_refuses_arrives_repaired() {
    let (batch, read) = read(
        &[],
        &[
            "(30,'Edição fictícia',1,NULL,'Ed. {X} {Ano}','Ed.',1,0,99999,1,'',\
             NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL)",
            "(31,'',2,NULL,'',NULL,NULL,NULL,NULL,NULL,NULL,\
             NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL)",
            "(32,'edição FICTÍCIA',3,NULL,'  {Y}/{X}  ','',1,1,9,1,'monthname',\
             '',1,1,99,1,NULL,NULL,NULL,NULL,NULL,NULL,NULL)",
        ],
    );
    assert_eq!(
        read.repaired,
        [(
            named(30, "Edição fictícia"),
            vec![
                PatternRepair::KeptAsText("Ano".to_owned()),
                PatternRepair::StepSetToOne(Slot::X),
            ]
        )]
    );
    assert_eq!(read.empty_formulas, [named(31, "")]);
    assert_eq!(
        read.renamed,
        [
            (named(31, ""), "Koha pattern 31".to_owned()),
            (
                named(32, "edição FICTÍCIA"),
                "edição FICTÍCIA (2)".to_owned()
            ),
        ]
    );
    let formulas: Vec<&str> = batch
        .patterns
        .iter()
        .filter_map(|pattern| match &pattern.target {
            PatternTarget::Library { pattern, .. } => Some(pattern.formula()),
            PatternTarget::Factory(_) => None,
        })
        .collect();
    // The spaces around a formula stay: Koha prints them.
    assert_eq!(formulas, ["Ed. {X} {Ano}", " ", "  {Y}/{X}  "]);
    let PatternTarget::Library { pattern, .. } = &batch.patterns[2].target else {
        panic!();
    };
    let x = pattern.counter(Slot::X).unwrap();
    assert_eq!(
        (x.display, x.label.as_deref()),
        (CounterDisplay::MonthName, None)
    );
}

#[test]
fn long_names_and_texts_are_cut_and_names_stay_unique() {
    let long = "N".repeat(150);
    let label = "L".repeat(120);
    let description = "D".repeat(600);
    let pattern = format!(
        "(40,'{long}',1,'{description}','n. {{X}}','{label}',1,1,99,1,NULL,\
         NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL)"
    );
    let frequencies = [
        "(40,'Mensal fictícia',1,'day',5,1)",
        "(41,'Mensal fictícia',2,'day',6,1)",
    ];
    let (batch, read) = read(&frequencies, &[pattern.as_str()]);
    let PatternTarget::Library {
        name,
        description,
        pattern,
    } = &batch.patterns[0].target
    else {
        panic!();
    };
    assert_eq!(name.chars().count(), MAX_NAME_CHARS);
    assert_eq!(
        description.as_ref().unwrap().chars().count(),
        MAX_DESCRIPTION_CHARS
    );
    let label = pattern.counter(Slot::X).unwrap().label.as_ref().unwrap();
    assert_eq!(label.chars().count(), MAX_LABEL_CHARS);
    assert_eq!(read.shortened, 1);
    let names: Vec<&str> = batch
        .frequencies
        .iter()
        .filter_map(|frequency| match &frequency.target {
            FrequencyTarget::Library { name, .. } => Some(name.as_str()),
            FrequencyTarget::Factory(_) => None,
        })
        .collect();
    assert_eq!(names, ["Mensal fictícia", "Mensal fictícia (2)"]);
}

#[test]
fn a_dump_without_the_tables_brings_none() {
    let plan = plan(
        Cursor::new(
            b"CREATE TABLE `borrowers` (`borrowernumber` int);\nINSERT INTO `borrowers` VALUES (1);\n"
                .to_vec(),
        ),
        date(2026, 12, 6),
        &TimeZone::UTC,
    )
    .unwrap();
    assert_eq!(
        plan.serials_batch(),
        (KohaSerialsBatch::default(), SerialsRead::default())
    );
}
