// SPDX-License-Identifier: GPL-3.0-or-later
//! A proposed recipe takes its structure from key discovery and leaves every
//! mapping decision to the operator (spec `import-recipe.md`, Proposing).
use elzevir_app::import::{
    declared_keys::MemberReference,
    evidence::keys::{self, Assessment, Column, Inventory, Pair, pass},
    recipe::{
        Chosen, ForeignKey, KeyProblem, Reader, Recipe, RecipeError, Status,
        convert::Staged,
        propose::{
            Choice, Declared, Left, ParentKey, PrimaryCandidate, WithOrphans, propose,
            propose_declared,
        },
    },
    scratch::MemoryScratch,
};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

type Table = Vec<Vec<String>>;

fn table(text: &str) -> Table {
    text.lines()
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
}

fn inventory(tables: &[Table], child: usize) -> Result<Inventory, keys::Error> {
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

fn staged<'a>(digest: &'a str, table: &'a Table) -> Staged<'a> {
    Staged {
        sha256: digest,
        reader: Reader::Csv,
        header: table.first().map_or(&[], Vec::as_slice),
    }
}

fn column(member: usize, column: usize) -> Column {
    Column {
        member,
        column,
        second: None,
        third: None,
        fourth: None,
        rows: 4,
        blank: 0,
        partial: None,
        distinct: 4,
        numeric_only: false,
    }
}

fn candidate(child: Column, parent: Column) -> Pair {
    Pair {
        child,
        parent,
        matched: 4,
        orphans: 0,
        orphan_values: 0,
        multiple: 0,
        first_match: Some((2, 2)),
        first_orphan: None,
        first_multiple: None,
        cardinality: None,
        weight: Some(1_000),
        competing: false,
        share: None,
        assessment: Assessment::Candidate,
        shorter_outside_review: false,
    }
}

fn synthetic(pairs: Vec<Pair>) -> Inventory {
    Inventory {
        version: pass::VERSION,
        pairs,
        paths: None,
        coverage: None,
    }
}

#[test]
fn candidate_pairs_become_foreign_keys_and_every_decision_waits() {
    let parent = table("secret,q\nprivate,X2\nx,X7\ny,X9");
    let child = table("a\nX7\nX9\nX7\nX2");
    let found = inventory(&[parent.clone(), child.clone()], 2).unwrap();
    let members = [staged(A, &parent), staged(B, &child)];
    let mut proposal = propose(&members, &[found], 1).unwrap();
    let recipe = &proposal.recipe;
    assert_eq!(
        recipe.source.members[1].foreign_keys,
        Some(vec![ForeignKey {
            columns: vec![1],
            member: 1,
            key: vec![2],
            orphans: None,
            chosen: None,
        }])
    );
    assert!(recipe.source.members[0].primary_key.is_none());
    assert!(recipe.mapping.columns.iter().all(|d| d.target == "pending"));
    assert_eq!(recipe.mapping.columns.len(), 2);
    assert_eq!(recipe.status(), Status::Draft);
    assert!(proposal.unwritten.is_empty());

    let key = PrimaryCandidate {
        member: 1,
        columns: vec![2],
    };
    assert_eq!(proposal.primary_candidates, vec![key.clone()]);
    let other = PrimaryCandidate {
        member: 1,
        columns: vec![1],
    };
    assert!(proposal.keep_primary(&other).is_err());
    assert!(proposal.recipe.source.members[0].primary_key.is_none());
    proposal.keep_primary(&key).unwrap();
    assert_eq!(proposal.recipe.source.members[0].primary_key, Some(vec![2]));

    let canonical = proposal.recipe.canonical().unwrap();
    assert_eq!(Recipe::parse(&canonical).unwrap(), proposal.recipe);
    for value in ["private", "X2", "X7", "X9"] {
        assert!(!String::from_utf8_lossy(&canonical).contains(value));
    }
}

#[test]
fn ambiguous_pairs_stay_evidence_and_write_no_structure() {
    let child = table("q\nA\nA\nB\nC");
    let p = table("p\nB\nC\nA");
    let found = inventory(&[child.clone(), p.clone()], 1).unwrap();
    assert!(
        found
            .pairs
            .iter()
            .all(|pair| !matches!(pair.assessment, Assessment::Candidate))
    );
    let members = [staged(A, &child), staged(B, &p)];
    let proposal = propose(&members, &[found], 1).unwrap();
    assert!(
        proposal
            .recipe
            .source
            .members
            .iter()
            .all(|m| m.foreign_keys.is_none() && m.primary_key.is_none())
    );
    assert!(proposal.primary_candidates.is_empty());
}

#[test]
fn one_child_key_for_several_parents_is_listed_not_chosen() {
    let header = table("a,b\nx,y");
    let members = [staged(A, &header), staged(B, &header), staged(C, &header)];
    let pairs = vec![
        candidate(column(3, 1), column(1, 1)),
        candidate(column(3, 1), column(2, 1)),
    ];
    let proposal = propose(&members, &[synthetic(pairs)], 1).unwrap();
    assert!(proposal.recipe.source.members[2].foreign_keys.is_none());
    assert_eq!(proposal.unwritten.len(), 1);
    assert_eq!(proposal.unwritten[0].member, 3);
    assert_eq!(proposal.unwritten[0].columns, vec![1]);
    assert_eq!(proposal.unwritten[0].reason, Left::SeveralParents);
}

#[test]
fn foreign_keys_past_the_recipe_limit_are_listed() {
    let header: Table = vec![(1..=70).map(|n| format!("c{n}")).collect()];
    let parent = table("k\nx");
    let members = [staged(A, &header), staged(B, &parent)];
    let pairs = (1..=70)
        .map(|n| candidate(column(1, n), column(2, 1)))
        .collect();
    let proposal = propose(&members, &[synthetic(pairs)], 1).unwrap();
    let written = proposal.recipe.source.members[0]
        .foreign_keys
        .as_ref()
        .unwrap();
    assert_eq!(written.len(), 64);
    assert_eq!(proposal.unwritten.len(), 6);
    assert!(proposal.unwritten.iter().all(|u| u.reason == Left::Limit));
}

#[test]
fn another_key_version_or_a_subject_outside_the_batch_is_refused() {
    let header = table("a\nx");
    let members = [staged(A, &header), staged(B, &header)];
    let mut old = synthetic(Vec::new());
    old.version = 2;
    assert!(matches!(
        propose(&members, &[old], 1),
        Err(RecipeError::Engine)
    ));
    assert!(propose(&members, &[synthetic(Vec::new())], 3).is_err());
    let outside = vec![candidate(column(2, 1), column(5, 1))];
    assert!(propose(&members, &[synthetic(outside)], 1).is_err());
}

/// ADR 0022: a reference with orphans in the review band is listed for the
/// operator with its orphan evidence and never written into the draft.
#[test]
fn a_reference_with_orphans_is_listed_and_never_preselected() {
    let parent: String = std::iter::once("id,title".to_owned())
        .chain((1..=40).map(|n| format!("k{n},t{n}")))
        .collect::<Vec<_>>()
        .join("\n");
    // 100 child rows over 40 parents, then 2 rows with an orphan value.
    let mut child: String = std::iter::once("ref".to_owned())
        .chain((0..100).map(|n| format!("k{}", n % 40 + 1)))
        .collect::<Vec<_>>()
        .join("\n");
    child.push_str("\nmissing\nmissing");
    let (parent, child) = (table(&parent), table(&child));
    let found = inventory(&[parent.clone(), child.clone()], 2).unwrap();
    let pair = found.pairs.iter().find(|p| p.parent.column == 1).unwrap();
    assert!(matches!(pair.assessment, Assessment::CandidateWithOrphans));
    let members = [staged(A, &parent), staged(B, &child)];
    let proposal = propose(&members, &[found], 1).unwrap();
    assert!(
        proposal
            .recipe
            .source
            .members
            .iter()
            .all(|m| m.foreign_keys.is_none())
    );
    assert!(proposal.primary_candidates.is_empty());
    assert_eq!(
        proposal.with_orphans,
        vec![WithOrphans {
            member: 2,
            columns: vec![1],
            parent: 1,
            key: vec![1],
            orphans: 2,
            orphan_values: 1,
            nonblank: 102,
            distinct: 41,
            first_orphan: Some(102),
        }]
    );
}

fn ambiguous(child: Column, parent: Column, weight: u64) -> Pair {
    Pair {
        weight: Some(weight),
        competing: true,
        assessment: Assessment::Ambiguous,
        ..candidate(child, parent)
    }
}

fn choice(member: usize, column: usize, parent: usize, key: usize) -> Choice {
    Choice {
        member,
        columns: vec![column],
        parent,
        key: vec![key],
    }
}

/// ADR 0036, 5a: small codes held by two parents stay ambiguous, are listed
/// as alternatives, and the operator's choice becomes a foreign key marked
/// as chosen by a person.
#[test]
fn competing_small_codes_become_alternatives_and_one_can_be_chosen() {
    let branches = table("code,name\n1,north\n2,south\n3,east\n4,west");
    let fines = table("id,amount\n1,x9\n2,y9\n3,z9\n4,w9");
    let copies = table("branch\n1\n2\n2\n3\n4\n1\n4");
    let tables = [branches.clone(), fines.clone(), copies.clone()];
    let found = inventory(&tables, 3).unwrap();
    let members = [staged(A, &branches), staged(B, &fines), staged(C, &copies)];
    let mut proposal = propose(&members, &[found], 1).unwrap();
    assert!(proposal.recipe.source.members[2].foreign_keys.is_none());
    assert_eq!(proposal.alternatives.len(), 1);
    let offered = &proposal.alternatives[0];
    assert_eq!((offered.member, offered.columns.clone()), (3, vec![1]));
    assert_eq!((offered.nonblank, offered.distinct), (7, 4));
    let mut parents: Vec<_> = offered
        .options
        .iter()
        .map(|o| (o.parent, o.key.clone()))
        .collect();
    parents.sort();
    assert_eq!(parents, vec![(1, vec![1]), (2, vec![1])]);
    assert!(
        offered
            .options
            .iter()
            .all(|o| o.matched == 7 && o.orphans == 0)
    );

    let before = proposal.recipe.clone();
    let not_offered = proposal.choose(&choice(3, 1, 1, 2)).unwrap_err();
    assert_eq!(
        not_offered,
        RecipeError::Key {
            member: 3,
            problem: KeyProblem::NotOffered
        }
    );
    assert_eq!(proposal.recipe, before);

    proposal.choose(&choice(3, 1, 1, 1)).unwrap();
    assert_eq!(
        proposal.recipe.source.members[2].foreign_keys,
        Some(vec![ForeignKey {
            columns: vec![1],
            member: 1,
            key: vec![1],
            orphans: None,
            chosen: Some(Chosen::Person),
        }])
    );
    let second = proposal.choose(&choice(3, 1, 2, 1)).unwrap_err();
    assert_eq!(
        second,
        RecipeError::Key {
            member: 3,
            problem: KeyProblem::AlreadyChosen
        }
    );
    let canonical = proposal.recipe.canonical().unwrap();
    assert!(String::from_utf8_lossy(&canonical).contains("\"chosen\": \"person\""));
    assert_eq!(Recipe::parse(&canonical).unwrap(), proposal.recipe);
    let robot = String::from_utf8_lossy(&canonical).replace("\"person\"", "\"robot\"");
    assert!(Recipe::parse(robot.as_bytes()).is_err());
    for value in ["north", "x9"] {
        assert!(!String::from_utf8_lossy(&canonical).contains(value));
    }
}

#[test]
fn a_child_key_with_a_candidate_or_orphans_gets_no_alternatives() {
    let header = table("a,b\nx,y");
    let members = [staged(A, &header), staged(B, &header), staged(C, &header)];
    let mut with_orphans = candidate(column(3, 2), column(1, 1));
    with_orphans.assessment = Assessment::CandidateWithOrphans;
    let pairs = vec![
        candidate(column(3, 1), column(1, 1)),
        ambiguous(column(3, 1), column(2, 1), 900),
        with_orphans,
        ambiguous(column(3, 2), column(2, 2), 900),
    ];
    let proposal = propose(&members, &[synthetic(pairs)], 1).unwrap();
    assert!(proposal.alternatives.is_empty());
}

#[test]
fn options_come_by_weight_and_a_choice_past_the_limit_is_refused() {
    let header: Table = vec![(1..=65).map(|n| format!("c{n}")).collect()];
    let parent = table("k,j\nx,y");
    let members = [staged(A, &header), staged(B, &parent)];
    let mut pairs: Vec<Pair> = (1..=64)
        .map(|n| candidate(column(1, n), column(2, 1)))
        .collect();
    pairs.push(ambiguous(column(1, 65), column(2, 1), 10));
    pairs.push(ambiguous(column(1, 65), column(2, 2), 500));
    let mut proposal = propose(&members, &[synthetic(pairs)], 1).unwrap();
    let weights: Vec<_> = proposal.alternatives[0]
        .options
        .iter()
        .map(|o| o.weight)
        .collect();
    assert_eq!(weights, vec![Some(500), Some(10)]);
    let before = proposal.recipe.clone();
    assert_eq!(
        proposal.choose(&choice(1, 65, 2, 2)).unwrap_err(),
        RecipeError::Key {
            member: 1,
            problem: KeyProblem::ForeignKeys
        }
    );
    assert_eq!(proposal.recipe, before);
}

#[test]
fn a_choice_reads_child_and_parent_columns() {
    let single: Choice = "3:2=1:1".parse().unwrap();
    assert_eq!(single, choice(3, 2, 1, 1));
    let composite: Choice = "9:3+4=2:1+2".parse().unwrap();
    assert_eq!((composite.columns, composite.key), (vec![3, 4], vec![1, 2]));
    for bad in [
        "",
        "3:2",
        "3=1:1",
        "3:x=1:1",
        "3:2=1:",
        "a:1=1:1",
        "3:2=1:1=4:1",
    ] {
        assert!(bad.parse::<Choice>().is_err(), "{bad}");
    }
}

/// ADR 0037, rule 2: a key with one option and no competing parent, such as
/// a one-to-one reference, is marked `sole` and listed first.
#[test]
fn a_sole_option_is_marked_and_listed_first() {
    let header = table("a,b,c\nx,y,z");
    let members = [staged(A, &header), staged(B, &header), staged(C, &header)];
    let one_to_one = Pair {
        competing: false,
        ..ambiguous(column(3, 3), column(2, 1), 400)
    };
    let pairs = vec![
        ambiguous(column(3, 1), column(1, 1), 900),
        ambiguous(column(3, 1), column(2, 1), 800),
        // Alone, but competing with a parent outside the comparison.
        ambiguous(column(3, 2), column(1, 2), 700),
        one_to_one,
    ];
    let proposal = propose(&members, &[synthetic(pairs)], 1).unwrap();
    let keys: Vec<_> = proposal
        .alternatives
        .iter()
        .map(|key| (key.columns.clone(), key.sole, key.options.len()))
        .collect();
    assert_eq!(
        keys,
        vec![(vec![3], true, 1), (vec![1], false, 2), (vec![2], false, 1)]
    );
}

fn declares(references: &[(usize, usize, usize)]) -> Declared {
    Declared {
        primary: Some(vec![1]),
        foreign: references
            .iter()
            .map(|&(column, member, key)| MemberReference {
                columns: vec![column],
                member,
                key: vec![key],
            })
            .collect(),
        ..Declared::default()
    }
}

fn foreign(column: usize, member: usize, key: usize) -> ForeignKey {
    ForeignKey {
        columns: vec![column],
        member,
        key: vec![key],
        orphans: None,
        chosen: None,
    }
}

#[test]
fn declared_keys_are_written_and_listed_as_the_sources_own() {
    let (parent, child) = (table("id,n\n1,a"), table("id,p,q\n1,1,1"));
    let members = [staged(A, &parent), staged(B, &child)];
    // Values agree on column 2, leave column 3 in doubt and say nothing of
    // the reference of the child to itself.
    let pairs = vec![
        candidate(column(2, 2), column(1, 1)),
        ambiguous(column(2, 3), column(1, 1), 500),
    ];
    let declared = [
        declares(&[]),
        declares(&[(1, 2, 1), (2, 1, 1), (3, 1, 2), (3, 1, 2)]),
    ];
    let proposal = propose_declared(&members, &[synthetic(pairs)], &declared, 1).unwrap();
    let written = &proposal.recipe.source.members;
    assert_eq!(written[0].primary_key, Some(vec![1]));
    assert_eq!(written[1].primary_key, Some(vec![1]));
    assert_eq!(
        written[1].foreign_keys,
        Some(vec![foreign(1, 2, 1), foreign(2, 1, 1), foreign(3, 1, 2)])
    );
    assert_eq!(proposal.declared.len(), 3);
    assert_eq!(proposal.declared_primary.len(), 2);
    assert!(proposal.primary_candidates.is_empty());
    assert!(proposal.alternatives.is_empty() && proposal.disagreements.is_empty());
    let listed = serde_json::to_value(&proposal.declared[1]).unwrap();
    assert_eq!(
        listed,
        serde_json::json!({"member": 2, "columns": [2], "parent": 1, "key": [1]})
    );
    // A source that declares nothing says nothing of it.
    let plain = propose(&members, &[], 1).unwrap();
    let plain = serde_json::to_string(&plain).unwrap();
    assert!(!plain.contains("declared") && !plain.contains("disagreements"));
}

#[test]
fn a_declared_key_the_values_contradict_waits_for_the_operator() {
    let tables = [table("id\n1"), table("id\n1"), table("id,p,q\n1,1,1")];
    let members = [
        staged(A, &tables[0]),
        staged(B, &tables[1]),
        staged(C, &tables[2]),
    ];
    let pairs = || vec![candidate(column(3, 2), column(1, 1))];
    let declared = [
        Declared::default(),
        Declared::default(),
        // Column 3 is declared for two tables, which only a person can settle.
        declares(&[(2, 2, 1), (3, 1, 1), (3, 2, 1)]),
    ];
    let mut proposal = propose_declared(&members, &[synthetic(pairs())], &declared, 1).unwrap();
    assert!(proposal.recipe.source.members[2].foreign_keys.is_none());
    assert!(proposal.declared.is_empty() && proposal.unwritten.is_empty());
    let [differing, several] = proposal.disagreements.as_slice() else {
        panic!("{:?}", proposal.disagreements);
    };
    assert_eq!((differing.member, &differing.columns), (3, &vec![2]));
    let parent = |parent| ParentKey {
        parent,
        key: vec![1],
    };
    assert_eq!(differing.declared, [parent(2)]);
    assert_eq!(differing.inferred.len(), 1);
    assert_eq!(differing.inferred[0].matched, 4);
    assert_eq!(several.declared, [parent(1), parent(2)]);
    assert!(several.inferred.is_empty());

    // Both sides can be chosen, once, and nothing else.
    assert!(proposal.choose(&choice(3, 2, 2, 9)).is_err());
    proposal.choose(&choice(3, 2, 2, 1)).unwrap();
    assert!(proposal.choose(&choice(3, 2, 1, 1)).is_err());
    proposal.choose(&choice(3, 3, 1, 1)).unwrap();
    let chosen = proposal.recipe.source.members[2].foreign_keys.as_ref();
    assert!(
        chosen
            .unwrap()
            .iter()
            .all(|key| key.chosen == Some(Chosen::Person))
    );
}
