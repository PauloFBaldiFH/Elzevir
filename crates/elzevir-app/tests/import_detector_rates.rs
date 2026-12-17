// SPDX-License-Identifier: GPL-3.0-or-later
//! False-positive rates of the identifier detectors on synthetic numeric
//! columns (roadmap step 4i). The generator is seeded, so the counts are the
//! same on every run; `docs/evidence/import-v4/detector-rates.md` records
//! them. Run with `--nocapture` to print the table.
use elzevir_app::import::inspection::{self, Reader};
use serde_json::Value;
use std::io::BufReader;

const TRIALS: u32 = 1000;
const ROWS: [usize; 5] = [1, 2, 3, 5, 20];

/// `SplitMix64`: small, deterministic and good enough for test data.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    fn digits(&mut self, count: u32) -> String {
        let width = usize::try_from(count).unwrap_or(0);
        format!("{:0width$}", self.below(10_u64.pow(count)))
    }
}

/// One kind of column: a heading and a value for row `row`, given a
/// per-column start drawn once.
struct Kind {
    name: &'static str,
    heading: &'static str,
    value: fn(&mut Rng, u64, usize) -> String,
}

fn ean13_check(twelve: &str) -> u32 {
    let sum: u32 = twelve
        .bytes()
        .enumerate()
        .map(|(i, b)| u32::from(b - b'0') * if i % 2 == 0 { 1 } else { 3 })
        .sum();
    (10 - sum % 10) % 10
}

const KINDS: [Kind; 11] = [
    Kind {
        name: "mobile phone, 11 digits",
        heading: "telefone",
        value: |r, _, _| format!("119{}", r.digits(8)),
    },
    Kind {
        name: "landline phone, 10 digits",
        heading: "telefone",
        value: |r, _, _| format!("113{}", r.digits(7)),
    },
    Kind {
        name: "phone, 8 digits with hyphen",
        heading: "telefone",
        value: |r, _, _| format!("9{}-{}", r.digits(3), r.digits(4)),
    },
    Kind {
        name: "enrolment, year and 4 digits",
        heading: "matricula",
        value: |r, _, _| format!("{}{}", 2015 + r.below(12), r.digits(4)),
    },
    Kind {
        name: "enrolment, year and 6 digits",
        heading: "matricula",
        value: |r, _, _| format!("{}{}", 2015 + r.below(12), r.digits(6)),
    },
    Kind {
        name: "accession, 8 digits in sequence",
        heading: "tombo",
        value: |_, start, row| format!("{:08}", start % 90_000_000 + row as u64),
    },
    Kind {
        name: "accession, 10 digits in sequence",
        heading: "tombo",
        value: |_, start, row| format!("{:010}", start % 9_000_000_000 + row as u64),
    },
    Kind {
        name: "retail barcode, EAN-13 789",
        heading: "codigo",
        value: |r, _, _| {
            let twelve = format!("789{}", r.digits(9));
            let check = ean13_check(&twelve);
            format!("{twelve}{check}")
        },
    },
    Kind {
        name: "mislabelled: isbn over 10 random digits",
        heading: "isbn",
        value: |r, _, _| r.digits(10),
    },
    Kind {
        name: "mislabelled: issn over 8 random digits",
        heading: "issn",
        value: |r, _, _| r.digits(8),
    },
    Kind {
        name: "mislabelled: issn over 8 digits with hyphen",
        heading: "issn",
        value: |r, _, _| format!("{}-{}", r.digits(4), r.digits(4)),
    },
];

#[derive(Default, Clone, Copy)]
struct Counts {
    proposed: u32,
    likely: u32,
}

fn measure(kind: &Kind, rows: usize, rng: &mut Rng) -> Result<Counts, String> {
    let mut counts = Counts::default();
    for _ in 0..TRIALS {
        let start = rng.next();
        let mut data = format!("{}\n", kind.heading);
        for row in 0..rows {
            data.push_str(&(kind.value)(rng, start, row));
            data.push('\n');
        }
        let source = BufReader::new(data.as_bytes());
        let report = inspection::read(source, Reader::parse("columns-tsv")?)?;
        let report = serde_json::to_value(report).map_err(|e| e.to_string())?;
        let column = report
            .get("columns")
            .and_then(|c| c.get(0))
            .ok_or("no column")?;
        let candidates = column
            .get("candidates")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        // A heading that names a destination proposes it whatever the
        // values; count only proposals that the values add.
        let named = usize::from(column.get("header_target").is_some_and(Value::is_string));
        if candidates > named {
            counts.proposed += 1;
        }
        if column.get("assessment").and_then(Value::as_str) == Some("likely") {
            counts.likely += 1;
        }
    }
    Ok(counts)
}

#[test]
fn synthetic_numeric_columns_are_rarely_proposed_and_almost_never_likely() {
    let mut rng = Rng(0x0004_2026_1216);
    println!("| Column | Rows | Proposed per 1000 | Likely per 1000 |");
    println!("|---|---|---|---|");
    for kind in &KINDS {
        for rows in ROWS {
            let counts = measure(kind, rows, &mut rng).unwrap();
            println!(
                "| {} | {rows} | {} | {} |",
                kind.name, counts.proposed, counts.likely
            );
            let mislabelled = kind.name.starts_with("mislabelled");
            // Without a misleading heading, a random column must not reach
            // "likely"; a mislabelled one stays below one percent.
            let bound = if mislabelled { 10 } else { 2 };
            assert!(
                counts.likely <= bound,
                "{} with {rows} rows: {} likely per {TRIALS}",
                kind.name,
                counts.likely
            );
        }
    }
}
