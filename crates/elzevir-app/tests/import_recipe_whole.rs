// SPDX-License-Identifier: GPL-3.0-or-later
//! Adding the pages of a source up into one review (ADR 0048, items 1 to 3;
//! spec `import-recipe.md`, "Reviewing everything at once").
#![expect(
    clippy::unwrap_used,
    reason = "a fixture that does not build fails the test"
)]
use elzevir_app::import::joint_catalog::Page;
use elzevir_app::import::recipe::project::{ProjectedRow, Projector};
use elzevir_app::import::recipe::whole::{Decided, Gather, LISTED, Whole};
use elzevir_app::import::recipe::write::{
    Choice, Counts, OnMatch, Outcome, PageLinks, Refusal, Review,
};
use elzevir_app::import::recipe::{Engine, Recipe};

const TOTAL: usize = 200;
const PAGE: usize = 80;

fn plan() -> Recipe {
    serde_json::from_value(serde_json::json!({
        "recipe": "elzevir-import",
        "version": 1,
        "engine": Engine::current(),
        "source": {"members": [{
            "sha256": "a".repeat(64),
            "reader": "columns-csv",
            "columns": [
                {"position": 1, "header": "id"},
                {"position": 2, "header": "titulo"},
                {"position": 3, "header": "estante"}
            ],
            "primary_key": [1]
        }]},
        "mapping": {"subject": 1, "columns": [
            {"position": 1, "target": "ignore"},
            {"position": 2, "target": "Work.title"},
            {"position": 3, "target": "preserve"}
        ]}
    }))
    .unwrap()
}

fn row(projector: &Projector<'_>, data_row: usize) -> ProjectedRow {
    let cells = [data_row.to_string(), format!("Obra {data_row}"), "1".into()];
    projector
        .project(u64::try_from(data_row).unwrap() + 2, &cells)
        .unwrap()
        .unwrap()
}

fn refused() -> Outcome {
    Outcome::Refused {
        reason: Refusal::Ambiguous,
        link: None,
    }
}

/// Reviews the data rows after `committed`, whose outcome `of` gives, and
/// returns the sum, its digest and how many refused rows went to the list.
fn review(committed: usize, of: impl Fn(usize) -> Outcome) -> (Whole, String, usize) {
    let plan = plan();
    let projector = Projector::new(&plan).unwrap();
    let mut gather = Gather::new(committed, TOTAL);
    let mut kept = 0;
    let mut start = committed;
    while start < TOTAL {
        let end = (start + PAGE).min(TOTAL);
        let rows: Vec<_> = (start..end).map(|at| row(&projector, at)).collect();
        let outcomes: Vec<_> = (start..end).map(&of).collect();
        let mut page = Review {
            page: Page {
                committed: start,
                end,
                total: TOTAL,
                source_without_barcode: None,
            },
            choice: Choice {
                rule: None,
                on_match: OnMatch::Keep,
            },
            counts: Counts::default(),
            differs: Vec::new(),
            refused: Vec::new(),
            untitled: Vec::new(),
            sample: Vec::new(),
            preserved: Vec::new(),
            items: None,
            links: vec![PageLinks {
                index: 1,
                links: 3,
                left_out: 0,
                first_left_out: None,
            }],
        };
        for (row, outcome) in rows.iter().zip(&outcomes) {
            page.add(row, outcome);
        }
        page.list_preserved(&projector.preserved_headers());
        let lists = gather
            .add(
                &rows,
                Decided {
                    review: page,
                    items: vec![Vec::new(); outcomes.len()],
                    outcomes,
                },
            )
            .unwrap();
        kept += lists.refused.len();
        start = end;
    }
    let (whole, digest) = gather.finish().unwrap();
    (whole, digest, kept)
}

#[test]
fn the_pages_add_up_and_the_lists_keep_what_is_not_shown() {
    let (whole, _, kept) = review(0, |row| if row < 150 { refused() } else { Outcome::New });
    let sum = &whole.review;
    assert_eq!((sum.page.committed, sum.page.end), (0, TOTAL));
    assert_eq!((sum.counts.refused, sum.counts.new), (150, 50));
    assert_eq!(sum.links.len(), 1);
    assert_eq!(sum.links.first().unwrap().links, 9);
    assert_eq!(sum.preserved.first().unwrap().cells, 50);
    assert_eq!(kept, 150);
    assert_eq!(sum.refused.len(), LISTED);
    assert_eq!(sum.refused.last().unwrap().row, 101);
    assert!(
        !whole.confirmable(),
        "one refused row stops the whole import"
    );

    // The places of the refused part all give its first new record, once.
    let spread: Vec<_> = whole.spread.iter().map(|one| one.row).collect();
    assert_eq!(spread, [152, 172, 192]);
}

#[test]
fn a_review_starts_at_the_cursor_and_spreads_over_what_is_left() {
    let (whole, _, _) = review(100, |_| Outcome::New);
    assert!(whole.confirmable());
    assert_eq!(whole.review.counts.new, 100);
    assert_eq!(whole.review.sample.len(), 5);
    let spread: Vec<_> = whole.spread.iter().map(|one| one.row).collect();
    assert_eq!(spread, [107, 117, 127, 137, 147, 157, 167, 177, 187, 197]);
}

#[test]
fn the_digest_follows_the_outcome_of_each_row() {
    let (_, one, _) = review(0, |_| Outcome::New);
    let (_, again, _) = review(0, |_| Outcome::New);
    let (_, other, _) = review(0, |row| {
        if row == 199 {
            Outcome::Matched { instance: 1 }
        } else {
            Outcome::New
        }
    });
    assert_eq!(one, again);
    assert_ne!(one, other);
}

#[test]
fn a_kept_review_reads_back_as_it_was() {
    let (whole, _, _) = review(0, |row| if row == 3 { refused() } else { Outcome::New });
    let text = serde_json::to_string(&whole).unwrap();
    let back: Whole = serde_json::from_str(&text).unwrap();
    assert!(back == whole);
}

#[test]
fn nothing_left_gives_no_review() {
    assert!(Gather::new(TOTAL, TOTAL).finish().is_none());
}
