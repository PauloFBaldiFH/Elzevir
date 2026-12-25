// SPDX-License-Identifier: GPL-3.0-or-later
//! Links on the subject member become contributions, subjects and the place
//! of the written record (spec `import-recipe.md`, Writing links, points 3
//! to 7; ADR 0019).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{AuthorityLink, NewRecord};
use elzevir_app::import::recipe::project::{PAGE_LINKS, ProjectedRow, ProjectionError, Projector};
use elzevir_app::import::recipe::rehearse::{LinkRefusal, RefusedLink};
use elzevir_app::import::recipe::write::{
    Choice, Earlier, Outcome, Refusal, Seen, classify, differences,
};
use elzevir_app::import::recipe::{Engine, Recipe};
use elzevir_domain::catalog::{AgentKind, AuthorityLinkKind, SubjectKind};
use serde_json::{Value, json};

/// One member of titles: authors and their roles split by `|`, subjects by
/// `;`, one place and one authority identifier per author.
fn document() -> Value {
    json!({
        "recipe": "elzevir-import",
        "version": 3,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [
            {"sha256": "1".repeat(64), "reader": "columns-csv",
             "columns": [
                 {"position": 1, "header": "id"},
                 {"position": 2, "header": "Título"},
                 {"position": 3, "header": "Autores", "separator": "|"},
                 {"position": 4, "header": "Funções", "separator": "|"},
                 {"position": 5, "header": "VIAF", "separator": "|"},
                 {"position": 6, "header": "Assuntos", "separator": ";"},
                 {"position": 7, "header": "Local"}
             ],
             "primary_key": [1]}
        ]},
        "mapping": {
            "subject": 1,
            "columns": [
                {"position": 1, "target": "ignore"},
                {"position": 2, "target": "Work.title"},
                {"position": 3, "target": "link"},
                {"position": 4, "target": "link"},
                {"position": 5, "target": "link"},
                {"position": 6, "target": "link"},
                {"position": 7, "target": "link"}
            ],
            "links": [
                {"role": "contribution", "member": 1, "heading": 3, "kind": "person",
                 "relator": {"member": 1, "column": 4},
                 "identifier": {"member": 1, "column": 5}, "primary": true},
                {"role": "subject", "member": 1, "heading": 6, "kind": "topic",
                 "thesaurus": "lcsh"},
                {"role": "place", "member": 1, "heading": 7}
            ]
        }
    })
}

fn recipe() -> Recipe {
    Recipe::parse(&serde_json::to_vec(&document()).unwrap()).unwrap()
}

fn row(cells: [&str; 7]) -> Vec<String> {
    cells.iter().map(|cell| (*cell).to_owned()).collect()
}

const DOM_CASMURRO: [&str; 7] = [
    "1",
    "Dom Casmurro",
    "Assis, Machado de.|Silva, J.",
    "aut|Ilustrador",
    "https://viaf.org/viaf/1|n79021164",
    "Romance brasileiro.;Ficção",
    "Rio de Janeiro :",
];

fn project(cells: [&str; 7]) -> ProjectedRow {
    let recipe = recipe();
    Projector::new(&recipe)
        .unwrap()
        .project(2, &row(cells))
        .unwrap()
        .unwrap()
}

#[test]
fn links_on_the_subject_member_are_written_as_marc_import_reads_them() {
    let projected = project(DOM_CASMURRO);
    let record = &projected.record;
    assert_eq!(projected.link_refusal, None);
    assert_eq!(projected.links, 5);
    let contributions: Vec<_> = record
        .contributions
        .iter()
        .map(|link| {
            (
                link.heading.as_str(),
                link.kind,
                link.role.as_deref(),
                link.role_term.as_deref(),
                link.primary,
            )
        })
        .collect();
    assert_eq!(
        contributions,
        [
            (
                "Assis, Machado de",
                AgentKind::Person,
                Some("aut"),
                None,
                true
            ),
            (
                "Silva, J.",
                AgentKind::Person,
                None,
                Some("Ilustrador"),
                false
            ),
        ],
        "headings are cleaned as MARC import cleans them, an initial keeps its period"
    );
    assert_eq!(
        record.contributions[0].identifiers,
        [AuthorityLink {
            kind: AuthorityLinkKind::AuthorityRecord,
            value: "https://viaf.org/viaf/1".to_owned(),
        }]
    );
    assert_eq!(
        record.contributions[1].identifiers[0].value, "n79021164",
        "a control number is an identifier too"
    );
    let subjects: Vec<_> = record
        .subjects
        .iter()
        .map(|link| {
            (
                link.heading.as_str(),
                link.kind,
                link.thesaurus.as_deref(),
                link.uncontrolled,
            )
        })
        .collect();
    assert_eq!(
        subjects,
        [
            (
                "Romance brasileiro",
                SubjectKind::Topic,
                Some("lcsh"),
                false
            ),
            ("Ficção", SubjectKind::Topic, Some("lcsh"), false),
        ]
    );
    assert_eq!(record.instance.place.as_deref(), Some("Rio de Janeiro"));
}

#[test]
fn a_relator_on_the_lc_list_is_a_code_kept_as_written_when_it_says_more() {
    let mut cells = DOM_CASMURRO;
    cells[2] = "Assis, Machado de";
    cells[3] = "AUT";
    cells[4] = "";
    let projected = project(cells);
    let author = &projected.record.contributions[0];
    assert_eq!(
        (author.role.as_deref(), author.role_term.as_deref()),
        (Some("aut"), Some("AUT"))
    );
}

#[test]
fn blank_headings_give_no_link_and_the_targets_name_the_link_roles() {
    let recipe = recipe();
    let projector = Projector::new(&recipe).unwrap();
    assert_eq!(
        projector.targets(),
        ["Work.title", "contribution", "subject", "place"]
    );
    let projected = projector
        .project(2, &row(["1", "Iracema", "", "", "", " . ", ""]))
        .unwrap()
        .unwrap();
    assert_eq!(projected.links, 0);
    assert!(projected.record.contributions.is_empty());
    assert!(projected.record.subjects.is_empty());
    assert_eq!(projected.record.instance.place, None);
}

#[test]
fn a_refused_link_row_refuses_the_title_with_its_member_row_and_reason() {
    let cases = [
        (
            ["1", "A", "X|Y|Z", "aut|edt", "", "", ""],
            LinkRefusal::Unpaired,
        ),
        (
            ["1", "A", "X", "aut", "http://", "", ""],
            LinkRefusal::BadIdentifier,
        ),
    ];
    for (cells, reason) in cases {
        let projected = project(cells);
        let refused = RefusedLink {
            member: 1,
            row: 2,
            reason,
        };
        assert_eq!(projected.link_refusal, Some(refused));
        assert!(projected.record.contributions.is_empty());
        let outcome = classify(
            &projected,
            &Seen::Unbound {
                candidates: Vec::new(),
            },
            Choice::default_for(["Work.title"]),
            &["Work.title".to_owned()],
            &Earlier::default(),
        );
        assert_eq!(
            outcome,
            Outcome::Refused {
                reason: Refusal::Link,
                link: Some(refused),
            }
        );
    }
}

#[test]
fn a_title_with_too_many_links_is_refused() {
    let authors = vec!["Autor"; 513].join("|");
    let recipe = recipe();
    let projected = Projector::new(&recipe)
        .unwrap()
        .project(2, &row(["1", "A", &authors, "aut", "", "", ""]))
        .unwrap()
        .unwrap();
    assert_eq!(
        projected.link_refusal.map(|refused| refused.reason),
        Some(LinkRefusal::TooManyLinks)
    );
}

#[test]
fn a_page_ends_before_the_title_whose_links_pass_the_page_limit() {
    let authors = vec!["Autor"; 500].join("|");
    let recipe = recipe();
    let projector = Projector::new(&recipe).unwrap();
    let header = row([
        "id",
        "Título",
        "Autores",
        "Funções",
        "VIAF",
        "Assuntos",
        "Local",
    ]);
    let titles = PAGE_LINKS / 500 + 2;
    let rows = std::iter::once(header).chain((1..=titles).map(|id| {
        let id = id.to_string();
        row([&id, "A", &authors, "aut", "", "", ""])
    }));
    let window = projector
        .window(rows.map(Ok::<_, ProjectionError>), 0)
        .unwrap();
    assert_eq!(window.rows.len(), PAGE_LINKS / 500);
    assert_eq!(window.end, PAGE_LINKS / 500);
    assert_eq!(window.total, titles);
}

#[test]
fn a_reimport_compares_links_in_order() {
    let targets = ["contribution", "subject", "place"].map(str::to_owned);
    let projected = project(DOM_CASMURRO).record;
    assert!(differences(&projected, &projected, &targets).is_empty());
    let mut swapped: NewRecord = projected.clone();
    swapped.contributions.reverse();
    swapped.subjects.reverse();
    assert_eq!(
        differences(&projected, &swapped, &targets),
        ["contribution", "subject"],
        "the order of links counts"
    );
    let mut moved = projected.clone();
    moved.instance.place = Some("Lisboa".to_owned());
    moved.subjects[0].thesaurus = Some("local".to_owned());
    assert_eq!(
        differences(&projected, &moved, &targets),
        ["subject", "place"]
    );
}

#[test]
fn a_mapping_on_another_member_reads_the_link_index() {
    let mut document = document();
    document["source"]["members"].as_array_mut().unwrap().push(
        json!({"sha256": "2".repeat(64), "reader": "columns-csv",
            "columns": [{"position": 1, "header": "id"}, {"position": 2, "header": "nome"}],
            "primary_key": [1]}),
    );
    document["source"]["members"][0]["foreign_keys"] =
        json!([{"columns": [7], "member": 2, "key": [1]}]);
    document["mapping"]["links"][2] = json!({"role": "place", "member": 2, "heading": 2});
    document["mapping"]["columns"][6]["target"] = json!("ignore");
    let recipe = Recipe::parse(&serde_json::to_vec(&document).unwrap()).unwrap();
    assert!(Projector::new(&recipe).unwrap().reads_other_members());
}
