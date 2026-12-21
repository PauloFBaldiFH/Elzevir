// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_app::advanced_search::{MAX_ROWS, Mode, Operator, RowField, Rows};
use elzevir_app::discovery::interpret;
use elzevir_app::search::YearRange;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    if let Some(plan) = interpret(text) {
        // The public search must retain every accepted row and year bound.
        let mut previous = Vec::new();
        let mut serial = false;
        let mut parts = text.split(['"', '“', '”']);
        assert_eq!(plan.rows.first.operator, Operator::And);
        for row in std::iter::once(&plan.rows.first).chain(&plan.rows.later) {
            assert!(previous.len() < MAX_ROWS);
            assert!(!row.field.is_staff_only());
            // Derive polarity from the input between quotes, independently of the plan.
            let prefix = parts.next().unwrap().to_lowercase();
            let mut words = prefix.split_whitespace();
            let operator = match (words.next(), words.next()) {
                (Some("or" | "ou"), None) => Operator::Or,
                (Some("except" | "exceto"), _)
                | (Some("and"), Some("not"))
                | (Some("e"), Some("não" | "nao")) => Operator::Not,
                _ => Operator::And,
            };
            assert_eq!(row.operator, operator);
            assert_eq!(parts.next().unwrap().trim(), row.text);
            if operator == Operator::Or {
                assert!(!previous.is_empty());
                assert_eq!(row.mode, plan.rows.first.mode);
                for &(field, value) in &previous {
                    assert_eq!(row.field, field);
                    assert_ne!(row.text.as_str(), value);
                }
            } else {
                assert!(!previous.iter().any(|&(field, _)| row.field == field));
                let last = prefix.split_whitespace().next_back();
                assert_eq!(
                    row.field == RowField::Note,
                    matches!(last, Some("notes" | "notas"))
                );
                let exact = prefix
                    .split_whitespace()
                    .any(|word| matches!(word, "exact" | "exactly" | "exato" | "exata"));
                assert_eq!(row.mode == Mode::Exact, exact);
                let approximate = prefix
                    .split_whitespace()
                    .any(|word| matches!(word, "approximate" | "aproximado"));
                assert_eq!(row.mode == Mode::Approximate, approximate);
            }
            if row.field == RowField::CallNumber {
                assert_eq!(row.mode, Mode::All);
                assert!(!row.text.contains(['*', '?']));
            }
            if row.field == RowField::Classification {
                assert_eq!(row.mode, Mode::All);
                assert!(row.text.chars().any(char::is_alphanumeric));
                assert!(!row.text.contains('?'));
                if let Some((_, rest)) = row.text.split_once('*') {
                    assert!(rest.is_empty());
                }
            }
            if row.field == RowField::Identifier {
                let compact = row.text.replace([' ', '-'], "");
                if operator != Operator::Or {
                    serial = prefix.split_whitespace().next_back() == Some("issn");
                }
                if serial {
                    assert_eq!(compact.len(), 8);
                    assert_ne!(compact, "00000000");
                    assert_eq!(
                        elzevir_app::editing::review_issn(&row.text),
                        elzevir_app::editing::IssnReview::Clear
                    );
                } else {
                    assert!(matches!(compact.len(), 10 | 13));
                }
                assert!(
                    compact
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'x' | b'X'))
                );
                assert_eq!(row.mode, Mode::All);
            }
            match row.mode {
                Mode::All => {}
                Mode::Approximate => {
                    assert!(matches!(
                        row.field,
                        RowField::Title | RowField::Author | RowField::Subject
                    ));
                    assert!(
                        row.text
                            .split(|c: char| !c.is_alphanumeric())
                            .all(|word| word.len() < 40)
                    );
                }
                Mode::Exact => assert!(row.field.has_exact()),
                Mode::Start | Mode::Phrase => assert_eq!(row.field, RowField::Title),
                _ => panic!("unsupported guided mode"),
            }
            previous.push((row.field, row.text.as_str()));
        }
        let mut pairs = plan.rows.pairs();
        pairs.push(("q".into(), plan.rows.first.text.clone()));
        assert_eq!(Rows::from_pairs(&pairs, false), plan.rows);
        // Inspect only text after the last quoted value, never the title itself.
        let suffix = parts.next().unwrap().to_lowercase();
        if suffix
            .split_whitespace()
            .any(|word| matches!(word, "the" | "anos" | "década" | "decada"))
        {
            let last = suffix.split_whitespace().next_back().unwrap();
            let start = last.strip_suffix('s').unwrap_or(last);
            assert_eq!(start.len(), 4);
            let first = start.parse::<u16>().unwrap();
            assert_eq!(first % 10, 0);
            let years = plan.years.unwrap();
            assert_eq!((years.from, years.to), (Some(first), Some(first + 9)));
        }
        let words: Vec<_> = suffix.split_whitespace().collect();
        if let ["after", start, "and", "before", end]
        | ["após" | "apos", start, "e", "antes", "de", end]
        | ["depois", "de", start, "e", "antes", "de", end] = words.as_slice()
        {
            let years = plan.years.unwrap();
            assert_eq!(years.from.unwrap() - 1, start.parse::<u16>().unwrap());
            assert_eq!(years.to.unwrap() + 1, end.parse::<u16>().unwrap());
            assert!(years.from <= years.to);
        }
        if let Some((start, end)) = suffix.trim().split_once(['-', '–']) {
            let start = start.split_whitespace().next_back().unwrap();
            let years = plan.years.unwrap();
            assert_eq!(years.from.unwrap().to_string(), start);
            assert_eq!(years.to.unwrap().to_string(), end);
            assert!(years.from <= years.to);
        }
        if let Some(years) = plan.years {
            let from = years.from.map(|year| year.to_string());
            let to = years.to.map(|year| year.to_string());
            assert_eq!(
                YearRange::parse(from.as_deref(), to.as_deref()),
                Some(years)
            );
        }
    }
});
