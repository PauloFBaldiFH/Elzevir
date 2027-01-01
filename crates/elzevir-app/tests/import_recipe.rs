// SPDX-License-Identifier: GPL-3.0-or-later
//! Executable import recipe, version 1: parsing, canonical form and checks.

use elzevir_app::import::recipe::{
    Column, ColumnProblem, Decision, Engine, ForeignKey, Format, KeyProblem, Mapping,
    MappingProblem, Member, Observed, Orphans, Reader, Recipe, RecipeError, Source, Status,
};

const TITLES: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const LINKS: &str = "2222222222222222222222222222222222222222222222222222222222222222";

fn column(position: usize, header: &str) -> Column {
    Column {
        position,
        header: header.into(),
        null: Vec::new(),
        separator: None,
        trim: false,
        clean: None,
    }
}

fn decision(position: usize, target: &str) -> Decision {
    Decision {
        position,
        target: target.into(),
    }
}

fn sample() -> Recipe {
    Recipe {
        recipe: Format::ElzevirImport,
        version: 1,
        engine: Engine::current(),
        source: Source {
            members: vec![
                Member {
                    sha256: TITLES.into(),
                    reader: Reader::Csv,
                    columns: vec![
                        column(1, "Título"),
                        column(2, "ISBN"),
                        column(3, "Assuntos"),
                        column(4, "Código"),
                    ],
                    primary_key: Some(vec![4]),
                    foreign_keys: None,
                },
                Member {
                    sha256: LINKS.into(),
                    reader: Reader::Tsv,
                    columns: vec![column(1, "obra"), column(2, "autor")],
                    primary_key: None,
                    foreign_keys: Some(vec![ForeignKey {
                        columns: vec![1],
                        member: 1,
                        key: vec![4],
                        orphans: None,
                        chosen: None,
                    }]),
                },
            ],
        },
        mapping: Mapping {
            fixed: std::collections::BTreeMap::default(),
            leave_out: Vec::new(),
            untitled: None,
            subject: 1,
            columns: vec![
                decision(1, "Work.title"),
                decision(2, "Instance.catalog.isbn"),
                decision(3, "preserve"),
                decision(4, "preserve"),
            ],
            items: None,
            links: None,
            patrons: None,
        },
    }
}

fn headers(recipe: &Recipe) -> Vec<(String, Vec<String>)> {
    recipe
        .source
        .members
        .iter()
        .map(|m| {
            (
                m.sha256.clone(),
                m.columns.iter().map(|c| c.header.clone()).collect(),
            )
        })
        .collect()
}

fn observed(headers: &[(String, Vec<String>)]) -> Vec<Observed<'_>> {
    headers
        .iter()
        .map(|(sha256, header)| Observed { sha256, header })
        .collect()
}

#[test]
fn canonical_form_is_stable_and_omits_defaults() {
    let recipe = sample();
    recipe.validate().unwrap();
    let bytes = recipe.canonical().unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.starts_with("{\n  \"recipe\": \"elzevir-import\",\n  \"version\": 1,\n"));
    assert!(text.ends_with("}\n"));
    for absent in ["\"null\"", "\"separator\"", "\"trim\""] {
        assert!(!text.contains(absent), "{absent} written at its default");
    }
    let reparsed = Recipe::parse(&bytes).unwrap();
    assert_eq!(reparsed, recipe);
    assert_eq!(reparsed.canonical().unwrap(), bytes);
    assert_eq!(recipe.recipe_sha256().unwrap().len(), 64);
}

#[test]
fn compact_document_with_defaults_reads_as_the_same_recipe() {
    let recipe = sample();
    let mut value: serde_json::Value =
        serde_json::from_slice(&recipe.canonical().unwrap()).unwrap();
    let first = &mut value["source"]["members"][0]["columns"][0];
    first["trim"] = false.into();
    first["null"] = serde_json::json!([]);
    let compact = serde_json::to_vec(&value).unwrap();
    let parsed = Recipe::parse(&compact).unwrap();
    assert_eq!(
        parsed.recipe_sha256().unwrap(),
        recipe.recipe_sha256().unwrap()
    );
}

#[test]
fn options_survive_the_round_trip() {
    let mut recipe = sample();
    let isbn = &mut recipe.source.members[0].columns[1];
    isbn.null = vec!["s/n".into()];
    isbn.trim = true;
    recipe.source.members[0].columns[2].separator = Some('|');
    let bytes = recipe.canonical().unwrap();
    assert_eq!(Recipe::parse(&bytes).unwrap(), recipe);
    assert_ne!(
        recipe.recipe_sha256().unwrap(),
        sample().recipe_sha256().unwrap()
    );
}

#[test]
fn malformed_documents_are_refused_without_echo() {
    let canonical = String::from_utf8(sample().canonical().unwrap()).unwrap();
    let unknown = canonical.replacen(
        "\"version\": 1,",
        "\"version\": 1,\n  \"secret\": \"x\",",
        1,
    );
    let duplicate = canonical.replacen("\"version\": 1,", "\"version\": 1,\n  \"version\": 1,", 1);
    let format = canonical.replacen("elzevir-import", "other", 1);
    for document in [unknown, duplicate, format, "not json".into()] {
        let error = Recipe::parse(document.as_bytes()).unwrap_err();
        assert_eq!(error, RecipeError::Malformed);
        assert!(!error.to_string().contains("secret"));
    }
    let version = canonical.replacen("\"version\": 1,", "\"version\": 5,", 1);
    assert_eq!(
        Recipe::parse(version.as_bytes()).unwrap_err(),
        RecipeError::Version { found: 5 }
    );
    let large = vec![b' '; 256 * 1024 + 1];
    assert_eq!(Recipe::parse(&large).unwrap_err(), RecipeError::TooLarge);
}

#[test]
fn members_and_columns_follow_their_limits() {
    let mut recipe = sample();
    recipe.source.members.clear();
    assert_eq!(
        recipe.validate().unwrap_err(),
        RecipeError::Members { count: 0 }
    );

    let mut recipe = sample();
    recipe.source.members[1].sha256 = TITLES.into();
    assert_eq!(
        recipe.validate().unwrap_err(),
        RecipeError::RepeatedMember { member: 2 }
    );

    let mut recipe = sample();
    recipe.source.members[0].sha256 = TITLES.to_uppercase().replace('1', "A");
    assert_eq!(
        recipe.validate().unwrap_err(),
        RecipeError::Digest { member: 1 }
    );

    let mut recipe = sample();
    recipe.source.members[1].columns[1].position = 3;
    assert_eq!(
        recipe.validate().unwrap_err(),
        RecipeError::Columns { member: 2 }
    );

    let mut recipe = sample();
    recipe.source.members[0].columns[0].separator = Some(',');
    assert_eq!(
        recipe.validate().unwrap_err(),
        RecipeError::Column {
            member: 1,
            position: 1,
            problem: ColumnProblem::Separator
        }
    );

    let mut recipe = sample();
    recipe.source.members[0].columns[1].null = vec!["  ".into()];
    assert_eq!(
        recipe.validate().unwrap_err(),
        RecipeError::Column {
            member: 1,
            position: 2,
            problem: ColumnProblem::NullTokens
        }
    );
}

#[test]
fn keys_stay_inside_their_members() {
    let mut recipe = sample();
    recipe.source.members[0].primary_key = Some(vec![5]);
    assert_eq!(
        recipe.validate().unwrap_err(),
        RecipeError::Key {
            member: 1,
            problem: KeyProblem::Primary
        }
    );

    let mut recipe = sample();
    recipe.source.members[0].primary_key = Some(vec![1, 2, 3, 4, 1]);
    assert!(matches!(
        recipe.validate().unwrap_err(),
        RecipeError::Key { .. }
    ));

    let mut recipe = sample();
    recipe.source.members[1].foreign_keys = Some(Vec::new());
    assert_eq!(
        recipe.validate().unwrap_err(),
        RecipeError::Key {
            member: 2,
            problem: KeyProblem::ForeignKeys
        }
    );

    for broken in [
        ForeignKey {
            columns: vec![1],
            member: 3,
            key: vec![1],
            orphans: None,
            chosen: None,
        },
        ForeignKey {
            columns: vec![1, 2],
            member: 1,
            key: vec![4],
            orphans: None,
            chosen: None,
        },
        ForeignKey {
            columns: vec![1],
            member: 1,
            key: vec![9],
            orphans: None,
            chosen: None,
        },
    ] {
        let mut recipe = sample();
        recipe.source.members[1].foreign_keys = Some(vec![broken]);
        assert_eq!(
            recipe.validate().unwrap_err(),
            RecipeError::Key {
                member: 2,
                problem: KeyProblem::Foreign { index: 1 }
            }
        );
    }

    let mut recipe = sample();
    recipe.source.members[1].foreign_keys = Some(vec![ForeignKey {
        columns: vec![1],
        member: 2,
        key: vec![2],
        orphans: None,
        chosen: None,
    }]);
    recipe.validate().unwrap();
}

#[test]
fn mapping_covers_the_subject_with_version_one_targets() {
    let mut recipe = sample();
    recipe.mapping.subject = 3;
    assert_eq!(
        recipe.validate().unwrap_err(),
        RecipeError::Mapping(MappingProblem::Subject)
    );

    let mut recipe = sample();
    recipe.mapping.columns.pop();
    assert_eq!(
        recipe.validate().unwrap_err(),
        RecipeError::Mapping(MappingProblem::Coverage)
    );

    for target in ["Item.catalog.call_number", "Hub.title", "nonsense"] {
        let mut recipe = sample();
        recipe.mapping.columns[3].target = target.into();
        assert_eq!(
            recipe.validate().unwrap_err(),
            RecipeError::Mapping(MappingProblem::Target { position: 4 }),
            "{target}"
        );
    }

    let mut recipe = sample();
    recipe.mapping.columns[3].target = "Work.title".into();
    assert_eq!(
        recipe.validate().unwrap_err(),
        RecipeError::Mapping(MappingProblem::RepeatedTarget { position: 4 })
    );

    for target in ["Instance.catalog.issn", "Instance.catalog.doi"] {
        let mut recipe = sample();
        recipe.mapping.columns[3].target = target.into();
        recipe.validate().unwrap();
    }

    // `ignore`, like `preserve` and `pending`, may stand on any number of columns.
    let mut recipe = sample();
    recipe.mapping.columns[2].target = "ignore".into();
    recipe.mapping.columns[3].target = "ignore".into();
    recipe.validate().unwrap();
}

#[test]
fn pending_or_missing_title_keeps_a_draft() {
    assert_eq!(sample().status(), Status::Complete);

    let mut recipe = sample();
    recipe.mapping.columns[2].target = "pending".into();
    recipe.validate().unwrap();
    assert_eq!(recipe.status(), Status::Draft);

    let mut recipe = sample();
    recipe.mapping.columns[0].target = "preserve".into();
    recipe.validate().unwrap();
    assert_eq!(recipe.status(), Status::Draft);
}

#[test]
fn check_binds_members_headers_and_engine() {
    let recipe = sample();
    let mut batch = headers(&recipe);
    recipe.check(&observed(&batch)).unwrap();

    batch.reverse();
    recipe.check(&observed(&batch)).unwrap();

    let missing = vec![batch[1].clone()];
    assert_eq!(
        recipe.check(&observed(&missing)).unwrap_err(),
        RecipeError::MissingMember { member: 2 }
    );

    let mut twice = batch.clone();
    twice.push(batch[0].clone());
    assert_eq!(
        recipe.check(&observed(&twice)).unwrap_err(),
        RecipeError::AmbiguousMember { member: 2 }
    );

    let mut renamed = headers(&recipe);
    renamed[0].1[1] = "ISBN ".into();
    assert_eq!(
        recipe.check(&observed(&renamed)).unwrap_err(),
        RecipeError::Header { member: 1 }
    );

    let mut wider = headers(&recipe);
    wider[1].1.push("extra".into());
    assert_eq!(
        recipe.check(&observed(&wider)).unwrap_err(),
        RecipeError::Header { member: 2 }
    );

    let mut older = sample();
    older.engine.keys = 2;
    assert_eq!(
        older.check(&observed(&headers(&recipe))).unwrap_err(),
        RecipeError::Engine
    );
}

#[test]
fn confirmed_orphans_survive_the_round_trip_and_only_leave_out_is_read() {
    let mut recipe = sample();
    let canonical = String::from_utf8(recipe.canonical().unwrap()).unwrap();
    assert!(
        !canonical.contains("\"orphans\""),
        "absent when unconfirmed"
    );
    let keys = recipe.source.members[1].foreign_keys.as_mut().unwrap();
    keys[0].orphans = Some(Orphans::LeaveOut);
    assert!(keys[0].leaves_out_orphans());
    let bytes = recipe.canonical().unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.contains("\"orphans\": \"leave_out\""));
    assert_eq!(Recipe::parse(&bytes).unwrap(), recipe);
    assert_ne!(
        recipe.recipe_sha256().unwrap(),
        sample().recipe_sha256().unwrap(),
        "the confirmation is part of what the recipe says"
    );
    let other = text.replacen("\"leave_out\"", "\"write_anyway\"", 1);
    assert_eq!(
        Recipe::parse(other.as_bytes()).unwrap_err(),
        RecipeError::Malformed
    );
}
