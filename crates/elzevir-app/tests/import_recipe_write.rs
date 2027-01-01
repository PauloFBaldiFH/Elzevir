// SPDX-License-Identifier: GPL-3.0-or-later
//! What writing a recipe would do to each row, decided from what the
//! catalog showed (spec `import-recipe.md`, Writing a recipe).
use elzevir_app::import::joint_catalog::Page as Window;
use elzevir_app::import::recipe::{
    Column, Decision, Engine, Format, Mapping, Member, Reader, Recipe, Source, VERSION,
    project::{ProjectedRow, Projector},
    write::{
        Change, Choice, Counts, Earlier, Kept, OnMatch, Outcome, Refusal, Review, Seen, classify,
        differences,
    },
};
use elzevir_domain::catalog::MatchRule;

const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ISBN: &str = "Instance.catalog.isbn";

fn recipe(targets: &[&str]) -> Recipe {
    let header = ["id", "titulo", "isbn", "edicao"];
    Recipe {
        recipe: Format::ElzevirImport,
        version: VERSION,
        engine: Engine::current(),
        source: Source {
            members: vec![Member {
                sha256: DIGEST.to_owned(),
                reader: Reader::Csv,
                columns: header
                    .iter()
                    .enumerate()
                    .map(|(index, text)| Column {
                        position: index + 1,
                        header: (*text).to_owned(),
                        null: Vec::new(),
                        separator: None,
                        trim: false,
                        clean: None,
                    })
                    .collect(),
                primary_key: Some(vec![1]),
                foreign_keys: None,
            }],
        },
        mapping: Mapping {
            fixed: std::collections::BTreeMap::default(),
            leave_out: Vec::new(),
            untitled: None,
            subject: 1,
            columns: targets
                .iter()
                .enumerate()
                .map(|(index, target)| Decision {
                    position: index + 1,
                    target: (*target).to_owned(),
                })
                .collect(),
            items: None,
            links: None,
            patrons: None,
        },
    }
}

fn standard() -> Recipe {
    recipe(&["preserve", "Work.title", ISBN, "Instance.editionStatement"])
}

fn row(plan: &Recipe, line: &str) -> Option<ProjectedRow> {
    let cells: Vec<String> = line.split(',').map(str::to_owned).collect();
    Projector::new(plan).ok()?.project(2, &cells).ok()?
}

fn targets(plan: &Recipe) -> Option<Vec<String>> {
    Some(Projector::new(plan).ok()?.targets().to_vec())
}

#[test]
fn the_default_matches_by_isbn_then_issn_then_not_at_all() {
    let plan = standard();
    let mapped = targets(&plan).unwrap();
    assert_eq!(mapped, ["Work.title", ISBN, "Instance.editionStatement"]);
    let choice = Choice::default_for(mapped.iter().map(String::as_str));
    assert_eq!(choice.rule, Some(MatchRule::Isbn));
    assert_eq!(choice.on_match, OnMatch::Keep);
    let issn = Choice::default_for(["Work.title", "Instance.catalog.issn"]);
    assert_eq!(issn.rule, Some(MatchRule::Issn));
    assert_eq!(Choice::default_for(["Work.title"]).rule, None);
    let biblionumber = Choice {
        rule: Some(MatchRule::KohaBiblionumber),
        on_match: OnMatch::Keep,
    };
    assert!(!biblionumber.is_valid());
}

#[test]
fn keys_follow_the_rule() {
    let plan = standard();
    let projected = row(&plan, "1,Dom Casmurro,978-0-306-40615-7,2. ed.").unwrap();
    let choice = Choice::default_for(targets(&plan).unwrap().iter().map(String::as_str));
    let keys = choice.keys(&projected.record);
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].key, "9780306406157");
    let none = Choice {
        rule: None,
        on_match: OnMatch::Keep,
    };
    assert!(none.keys(&projected.record).is_empty());
}

#[test]
fn a_known_identity_is_imported_or_differs_never_matched() {
    let plan = standard();
    let mapped = targets(&plan).unwrap();
    let choice = Choice::default_for(mapped.iter().map(String::as_str));
    let projected = row(&plan, "1,Dom Casmurro,9780306406157,2. ed.").unwrap();
    let same = Seen::Bound {
        instance: 7,
        stored: Box::new(projected.record.clone()),
        source_row: None,
    };
    assert_eq!(
        classify(&projected, &same, choice, &mapped, &Earlier::default()),
        Outcome::Imported { instance: 7 }
    );
    let edited = row(&plan, "1,Dom Casmurro,9780306406157,3. ed.").unwrap();
    let changed = |source_row: Option<&str>| Seen::Bound {
        instance: 7,
        stored: Box::new(edited.record.clone()),
        source_row: source_row.map(str::to_owned),
    };
    let differs = |change| Outcome::Differs {
        instance: 7,
        properties: vec!["Instance.editionStatement".to_owned()],
        change,
    };
    assert_eq!(
        classify(
            &projected,
            &changed(None),
            choice,
            &mapped,
            &Earlier::default()
        ),
        differs(None),
        "a record bound before step 4m says neither"
    );
    assert_eq!(
        classify(
            &projected,
            &changed(Some(&projected.row_sha256)),
            choice,
            &mapped,
            &Earlier::default()
        ),
        differs(Some(Change::EditedInElzevir))
    );
    assert_eq!(
        classify(
            &projected,
            &changed(Some(&edited.row_sha256)),
            choice,
            &mapped,
            &Earlier::default()
        ),
        differs(Some(Change::ChangedInSource))
    );
}

#[test]
fn values_outside_the_mapping_do_not_count() {
    let plan = standard();
    let projected = row(&plan, "1,Dom Casmurro,9780306406157,2. ed.").unwrap();
    let mut stored = projected.record.clone();
    stored.instance.extent = Some("208 p.".to_owned());
    stored.instance.notes.clear();
    assert!(differences(&projected.record, &stored, &targets(&plan).unwrap()).is_empty());
}

#[test]
fn an_unknown_identity_is_new_matched_or_refused() {
    let plan = standard();
    let mapped = targets(&plan).unwrap();
    let choice = Choice::default_for(mapped.iter().map(String::as_str));
    let projected = row(&plan, "1,Dom Casmurro,9780306406157,").unwrap();
    let seen = |candidates: Vec<i64>| Seen::Unbound { candidates };
    assert_eq!(
        classify(
            &projected,
            &seen(vec![]),
            choice,
            &mapped,
            &Earlier::default()
        ),
        Outcome::New
    );
    assert_eq!(
        classify(
            &projected,
            &seen(vec![4]),
            choice,
            &mapped,
            &Earlier::default()
        ),
        Outcome::Matched { instance: 4 }
    );
    assert_eq!(
        classify(
            &projected,
            &seen(vec![4, 5]),
            choice,
            &mapped,
            &Earlier::default()
        ),
        Outcome::Refused {
            reason: Refusal::Ambiguous,
            link: None,
        }
    );
    let unmatched = Choice {
        rule: None,
        on_match: OnMatch::Keep,
    };
    assert_eq!(
        classify(
            &projected,
            &seen(vec![4, 5]),
            unmatched,
            &mapped,
            &Earlier::default()
        ),
        Outcome::New
    );
}

/// ADR 0048, item 4: rows of the page are compared with each other as a later
/// page would be with the catalog.
#[test]
fn a_row_that_repeats_an_identifier_goes_to_the_earlier_record() {
    let plan = standard();
    let mapped = targets(&plan).unwrap();
    let keep = Choice::default_for(mapped.iter().map(String::as_str));
    let create = Choice {
        on_match: OnMatch::Create,
        ..keep
    };
    let first = row(&plan, "1,Dom Casmurro,9780306406157,").unwrap();
    let other = row(&plan, "2,Iracema,9781234567897,").unwrap();
    let again = row(&plan, "3,Dom Casmurro,9780306406157,").unwrap();
    let none = Seen::Unbound {
        candidates: Vec::new(),
    };
    let stored = Seen::Unbound {
        candidates: vec![4],
    };
    let noted = |outcome: &Outcome, choice| {
        let mut earlier = Earlier::default();
        earlier.add(&first, outcome, choice);
        earlier
    };

    let earlier = noted(&Outcome::New, keep);
    assert_eq!(
        classify(&again, &none, keep, &mapped, &earlier),
        Outcome::Repeats { row: first.row }
    );
    assert_eq!(
        classify(&other, &none, keep, &mapped, &earlier),
        Outcome::New
    );
    assert_eq!(
        classify(&again, &stored, keep, &mapped, &earlier),
        Outcome::Refused {
            reason: Refusal::Ambiguous,
            link: None,
        },
        "a stored record and an earlier row are two"
    );
    assert_eq!(
        classify(
            &again,
            &none,
            keep,
            &mapped,
            &noted(&Outcome::Matched { instance: 4 }, keep)
        ),
        Outcome::New,
        "a row that creates nothing gives the catalog no identifier"
    );
    assert_eq!(
        classify(
            &again,
            &none,
            create,
            &mapped,
            &noted(&Outcome::New, create)
        ),
        Outcome::New
    );
}

#[test]
fn counts_add_each_outcome_and_carry_no_values() {
    let mut counts = Counts::default();
    for outcome in [
        Outcome::New,
        Outcome::New,
        Outcome::Imported { instance: 1 },
        Outcome::Differs {
            instance: 2,
            properties: vec!["Work.title".to_owned()],
            change: None,
        },
        Outcome::Matched { instance: 3 },
        Outcome::Repeats { row: 2 },
        Outcome::Refused {
            reason: Refusal::Ambiguous,
            link: None,
        },
    ] {
        counts.add(&outcome);
    }
    assert_eq!(
        (
            counts.new,
            counts.imported,
            counts.differs,
            counts.matched,
            counts.refused
        ),
        (2, 1, 1, 2, 1)
    );
    let json = serde_json::to_value(Outcome::Differs {
        instance: 2,
        properties: vec!["Work.title".to_owned()],
        change: Some(Change::ChangedInSource),
    })
    .unwrap();
    assert_eq!(json["outcome"], "differs");
    assert_eq!(json["change"], "changed_in_source");
}

#[test]
fn datatype_statements_compare_by_their_values() {
    let plan = recipe(&[
        "preserve",
        "Work.title",
        ISBN,
        "Instance.responsibilityStatement",
    ]);
    let mapped = targets(&plan).unwrap();
    let projected = row(&plan, "1,Dom Casmurro,9780306406157,Machado de Assis").unwrap();
    let same = row(&plan, "1,Dom Casmurro,9780306406157,Machado de Assis").unwrap();
    assert!(differences(&projected.record, &same.record, &mapped).is_empty());
    let other = row(&plan, "1,Dom Casmurro,9780306406157,M. de Assis").unwrap();
    assert_eq!(
        differences(&projected.record, &other.record, &mapped),
        ["Instance.responsibilityStatement"]
    );
}

#[test]
fn the_picked_matching_resolves_against_the_mapped_targets() {
    use elzevir_app::import::recipe::write::Matching;
    let mapped = ["Work.title", "Instance.catalog.issn"];
    let default = Choice::picked(Matching::Default, OnMatch::Create, mapped);
    assert_eq!(default.rule, Some(MatchRule::Issn));
    assert_eq!(default.on_match, OnMatch::Create);
    let isbn = Choice::picked(Matching::Isbn, OnMatch::Keep, mapped);
    assert_eq!(isbn.rule, Some(MatchRule::Isbn));
    assert_eq!(
        Choice::picked(Matching::None, OnMatch::Keep, mapped).rule,
        None
    );
    assert!(isbn.is_valid());
}

/// Spec `import-recipe.md`, Keeping preserved cells and lineage, point 5.
#[test]
fn a_review_lists_each_preserved_column_with_the_cells_the_page_keeps() {
    let plan = recipe(&["preserve", "Work.title", ISBN, "preserve"]);
    let mut review = Review {
        page: Window {
            committed: 0,
            end: 3,
            total: 3,
            source_without_barcode: None,
        },
        choice: Choice::default_for(["Work.title", ISBN]),
        counts: Counts::default(),
        differs: Vec::new(),
        refused: Vec::new(),
        untitled: Vec::new(),
        sample: Vec::new(),
        preserved: Vec::new(),
        items: None,
        links: Vec::new(),
    };
    let written = row(&plan, "1,Dom Casmurro,9780306406157,").unwrap();
    let matched = row(&plan, "2,Iracema,9781234567897,").unwrap();
    let skipped = row(&plan, "3,Helena,,2. ed.").unwrap();
    review.add(&written, &Outcome::New);
    review.add(&matched, &Outcome::Matched { instance: 4 });
    review.add(&skipped, &Outcome::Imported { instance: 5 });
    review.list_preserved(&Projector::new(&plan).unwrap().preserved_headers());
    let kept = |header: &str, cells| Kept {
        header: header.to_owned(),
        cells,
    };
    assert_eq!(
        review.preserved,
        [kept("id", 2), kept("edicao", 0)],
        "rows that write nothing keep nothing; an empty column is still listed"
    );
}
