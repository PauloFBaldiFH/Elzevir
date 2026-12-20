// SPDX-License-Identifier: GPL-3.0-or-later
//! Orphan references as graded evidence (ADR 0022, option C, definition
//! `orphans-1`): one test per row of the ADR's table, the band edges, the
//! competition rule and the composite prerequisite.
use elzevir_app::import::{
    evidence::keys::{self, Assessment, Band, Inventory, Pair, pass},
    scratch::MemoryScratch,
};

type Table = Vec<Vec<String>>;

fn rows(header: &str, body: impl IntoIterator<Item = String>) -> Table {
    std::iter::once(header.to_owned())
        .chain(body)
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
}

/// Parent `id,title` with keys `k1..kN`, text so their weight is high.
fn parent(keys: usize) -> Table {
    rows("id,title", (1..=keys).map(|n| format!("k{n},t{n}")))
}

/// A child column of `matched` rows cycling over `keys` parent keys, then
/// `orphan_values` values absent from the parent, `each` rows apiece.
fn child(keys: usize, matched: usize, orphan_values: usize, each: usize) -> Table {
    let valid = (0..matched).map(|n| format!("k{}", n % keys + 1));
    let orphans = (1..=orphan_values).flat_map(|n| std::iter::repeat_n(format!("gone{n}"), each));
    rows("ref", valid.chain(orphans))
}

fn analyze(tables: &[Table], child: usize) -> Result<Inventory, keys::Error> {
    pass::analyze(
        child,
        tables.len(),
        |n| {
            tables
                .get(n - 1)
                .map(|t| t.iter().cloned().map(Ok::<_, ()>))
                .ok_or(())
        },
        &mut MemoryScratch::default(),
        u64::MAX,
    )
}

/// The pair from the child's columns to the parent's, by position.
fn find<'a>(inventory: &'a Inventory, child: &[usize], parent: &[usize]) -> Option<&'a Pair> {
    inventory.pairs.iter().find(|p| {
        p.child.components().eq(child.iter().copied())
            && p.parent.components().eq(parent.iter().copied())
    })
}

/// The assessment and band of the child's only column against the parent
/// key, or `None` when the analysis fails or the pair is missing.
fn single(
    keys: usize,
    matched: usize,
    orphan_values: usize,
    each: usize,
) -> Option<(Assessment, Band)> {
    let tables = [child(keys, matched, orphan_values, each), parent(keys)];
    let inventory = analyze(&tables, 1).ok()?;
    let pair = find(&inventory, &[1], &[1])?;
    Some((pair.assessment, pair.band()))
}

#[test]
fn without_orphans_a_reference_stays_a_candidate() {
    let (assessment, band) = single(40, 200, 0, 0).unwrap();
    assert_eq!(band, Band::Clean);
    assert!(matches!(assessment, Assessment::Candidate));
}

#[test]
fn one_percent_of_orphans_is_a_candidate_with_orphans() {
    // 2 of 202 rows (0.99%) and 1 of 41 values (2.4%).
    let inventory = analyze(&[child(40, 200, 1, 2), parent(40)], 1).unwrap();
    let pair = find(&inventory, &[1], &[1]).unwrap();
    assert_eq!(pair.band(), Band::Review);
    assert!(matches!(pair.assessment, Assessment::CandidateWithOrphans));
    assert_eq!((pair.orphans, pair.orphan_values), (2, 1));
    assert_eq!(pair.first_orphan, Some(202));
    let report = serde_json::to_value(&inventory).unwrap();
    assert_eq!(report["orphans"], "orphans-1");
    let json = report["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["assessment"] == "candidate_with_orphans")
        .unwrap();
    assert_eq!(json["orphan_values"], 1);
    assert!(json.get("shorter_outside_review").is_none());
}

#[test]
fn three_percent_of_orphans_is_a_candidate_with_orphans() {
    // 9 of 309 rows (2.9%) and 3 of 103 values (2.9%).
    let (assessment, band) = single(100, 300, 3, 3).unwrap();
    assert_eq!(band, Band::Review);
    assert!(matches!(assessment, Assessment::CandidateWithOrphans));
}

#[test]
fn twenty_percent_of_orphans_stays_incompatible() {
    // 50 of 250 rows and 10 of 50 values: exactly 20%.
    let (assessment, band) = single(40, 200, 10, 5).unwrap();
    assert_eq!(band, Band::Refused);
    assert!(matches!(assessment, Assessment::Incompatible));
}

#[test]
fn many_distinct_orphans_on_few_rows_are_ambiguous_not_incompatible() {
    // 6 of 206 rows (2.9%) but 6 of 26 values (23%): the refused band
    // reads the row share, so this stays for review as evidence.
    let (assessment, band) = single(20, 200, 6, 1).unwrap();
    assert_eq!(band, Band::Wide);
    assert!(matches!(assessment, Assessment::Ambiguous));
}

#[test]
fn a_parent_with_duplicate_keys_does_not_compete_with_orphans() {
    // Member 3 holds every key twice: it cannot be a reference target.
    let mut twice = parent(40);
    twice.extend(parent(40).into_iter().skip(1));
    let inventory = analyze(&[child(40, 200, 1, 2), parent(40), twice], 1).unwrap();
    let pair = inventory
        .pairs
        .iter()
        .find(|p| p.parent.member == 2 && p.parent.column == 1)
        .unwrap();
    assert!(!pair.competing);
    assert!(matches!(pair.assessment, Assessment::CandidateWithOrphans));
}

#[test]
fn exactly_five_percent_is_in_the_review_band() {
    // 20 of 400 rows and 4 of 80 values: 5% each.
    let (assessment, band) = single(76, 380, 4, 5).unwrap();
    assert_eq!(band, Band::Review);
    assert!(matches!(assessment, Assessment::CandidateWithOrphans));
}

#[test]
fn fewer_than_fifty_matched_rows_stay_ambiguous() {
    // 1 of 46 rows (2.2%) and 1 of 31 values (3.2%), 45 matched.
    let (assessment, band) = single(30, 45, 1, 1).unwrap();
    assert_eq!(band, Band::Review);
    assert!(matches!(assessment, Assessment::Ambiguous));
}

#[test]
fn one_broken_value_on_many_rows_is_ambiguous() {
    // 20 of 220 rows (9%) though 1 of 41 values (2.4%).
    let (assessment, band) = single(40, 200, 1, 20).unwrap();
    assert_eq!(band, Band::Wide);
    assert!(matches!(assessment, Assessment::Ambiguous));
}

#[test]
fn many_distinct_broken_values_are_ambiguous() {
    // 4 of 404 rows (1%) though 4 of 44 values (9%).
    let (assessment, band) = single(40, 400, 4, 1).unwrap();
    assert_eq!(band, Band::Wide);
    assert!(matches!(assessment, Assessment::Ambiguous));
}

#[test]
fn a_duplicate_parent_key_stays_incompatible_with_few_orphans() {
    let mut parent = parent(40);
    parent.push(vec!["k1".into(), "again".into()]);
    let inventory = analyze(&[child(40, 200, 1, 2), parent], 1).unwrap();
    assert!(matches!(
        find(&inventory, &[1], &[1]).unwrap().assessment,
        Assessment::Incompatible
    ));
}

#[test]
fn two_parents_with_orphans_compete() {
    let inventory = analyze(&[child(40, 200, 1, 2), parent(40), parent(40)], 1).unwrap();
    for member in [2, 3] {
        let pair = inventory
            .pairs
            .iter()
            .find(|p| p.parent.member == member && p.parent.column == 1)
            .unwrap();
        assert!(pair.competing);
        assert!(matches!(pair.assessment, Assessment::Ambiguous));
    }
}

#[test]
fn a_clean_parent_keeps_its_candidate_beside_one_with_orphans() {
    // Member 3 lacks k40, so 5 of 200 rows (2.5%) and 1 of 40 values have
    // no parent there; member 2 holds every value.
    let short = parent(39);
    let inventory = analyze(&[child(40, 200, 0, 0), parent(40), short], 1).unwrap();
    let clean = inventory
        .pairs
        .iter()
        .find(|p| p.parent.member == 2 && p.parent.column == 1)
        .unwrap();
    let dirty = inventory
        .pairs
        .iter()
        .find(|p| p.parent.member == 3 && p.parent.column == 1)
        .unwrap();
    assert!(matches!(clean.assessment, Assessment::Candidate));
    assert_eq!(dirty.band(), Band::Review);
    assert!(dirty.competing);
    assert!(matches!(dirty.assessment, Assessment::Ambiguous));
}

#[test]
fn an_incomplete_inventory_has_no_candidate_with_orphans() {
    // Long titles make the parent far larger than the child.
    let long = rows(
        "id,title",
        (1..=40).map(|n| format!("k{n},{}", "t".repeat(400))),
    );
    let tables = [child(40, 200, 1, 2), long];
    let inventory = pass::analyze(
        1,
        2,
        |n| {
            tables
                .get(n - 1)
                .map(|t| t.iter().cloned().map(Ok::<_, ()>))
                .ok_or(())
        },
        &mut MemoryScratch::default(),
        // Room for the child's cells (about 4 KiB) only, so the parent,
        // about 17 KiB, is left out.
        8 * 1024,
    )
    .unwrap();
    assert!(!inventory.coverage.as_ref().unwrap().complete);
    assert!(
        inventory
            .pairs
            .iter()
            .all(|p| !matches!(p.assessment, Assessment::CandidateWithOrphans))
    );
}

/// Parent tuples `(a, b, title)` over `x1..x10` and `y1..y5`, minus
/// `(x10, y5)`; child tuples cycle over the 49 present ones four times,
/// then `(x10, y5)` four times: 2% orphans whose components all exist.
#[test]
fn a_two_column_key_with_clean_components_is_a_candidate_with_orphans() {
    let tuples: Vec<(usize, usize)> = (1..=10)
        .flat_map(|a| (1..=5).map(move |b| (a, b)))
        .filter(|t| *t != (10, 5))
        .collect();
    let parent = rows(
        "a,b,title",
        tuples.iter().map(|(a, b)| format!("x{a},y{b},t{a}-{b}")),
    );
    let valid = (0..196).map(|n| {
        let (a, b) = tuples[n % tuples.len()];
        format!("x{a},y{b}")
    });
    let child = rows(
        "a,b",
        valid.chain(std::iter::repeat_n("x10,y5".to_owned(), 4)),
    );
    let inventory = analyze(&[child, parent], 1).unwrap();
    let pair = find(&inventory, &[1, 2], &[1, 2]).unwrap();
    assert_eq!((pair.orphans, pair.orphan_values), (4, 1));
    assert_eq!(pair.band(), Band::Review);
    assert!(matches!(pair.assessment, Assessment::CandidateWithOrphans));
}

fn three_columns(missing: (usize, usize, usize), orphan: &str) -> Result<Inventory, keys::Error> {
    let tuples: Vec<(usize, usize, usize)> = (1..=5)
        .flat_map(|a| (1..=2).flat_map(move |b| (1..=10).map(move |c| (a, b, c))))
        .filter(|t| *t != missing)
        .collect();
    let parent = rows(
        "a,b,c,title",
        tuples
            .iter()
            .map(|(a, b, c)| format!("x{a},y{b},z{c},t{a}-{b}-{c}")),
    );
    let valid = (0..tuples.len() * 4).map(|n| {
        let (a, b, c) = tuples.get(n % tuples.len()).copied().unwrap_or_default();
        format!("x{a},y{b},z{c}")
    });
    let child = rows(
        "a,b,c",
        valid.chain(std::iter::repeat_n(orphan.to_owned(), 4)),
    );
    analyze(&[child, parent], 1)
}

#[test]
fn a_three_column_key_grows_from_shorter_keys_in_the_review_band() {
    // The orphan (x5, y2, z10) has every shorter tuple in the parent.
    let inventory = three_columns((5, 2, 10), "x5,y2,z10").unwrap();
    let pair = find(&inventory, &[1, 2, 3], &[1, 2, 3]).unwrap();
    assert_eq!(pair.band(), Band::Review);
    assert!(matches!(pair.assessment, Assessment::CandidateWithOrphans));
}

#[test]
fn a_three_column_key_over_a_prefix_outside_the_band_is_not_proposed() {
    // (x6, y1) is in no parent row: 1 of 11 prefixes (9%) are orphans.
    let inventory = three_columns((0, 0, 0), "x6,y1,z1").unwrap();
    let prefix = find(&inventory, &[1, 2], &[1, 2]).unwrap();
    assert_eq!(prefix.band(), Band::Wide);
    assert!(inventory.pairs.iter().all(|p| {
        p.child.third.is_none()
            || !matches!(
                p.assessment,
                Assessment::Candidate | Assessment::CandidateWithOrphans
            )
    }));
}
