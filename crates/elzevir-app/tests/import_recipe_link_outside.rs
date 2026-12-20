// SPDX-License-Identifier: GPL-3.0-or-later
//! Links read from another member, N:1 and N:N, given to the projector row
//! by row (spec `import-recipe.md`, Writing links, points 3 to 5; ADR 0019).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::import::recipe::link_values::{HeadingRow, HeadingRows, LinkRow, LinkRows};
use elzevir_app::import::recipe::project::{
    Copies, LeftOutTitleLink, ProjectedRow, ProjectionError, Projector,
};
use elzevir_app::import::recipe::rehearse::{LinkRefusal, RefusedLink};
use elzevir_app::import::recipe::{Engine, Orphans, Recipe};
use elzevir_domain::catalog::AgentKind;
use serde_json::{Value, json};

fn columns(headers: &[&str]) -> Value {
    headers
        .iter()
        .enumerate()
        .map(|(index, header)| json!({"position": index + 1, "header": header}))
        .collect()
}

/// Titles (1), places (2), authors (3) and a junction from titles to
/// authors (4): one author on the title row, the others through the
/// junction, and the place through the title's reference to member 2.
fn recipe() -> Recipe {
    let document = json!({
        "recipe": "elzevir-import",
        "version": 3,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [
            {"sha256": "1".repeat(64), "reader": "columns-csv",
             "columns": columns(&["Título", "Autor", "Código", "Local"]),
             "primary_key": [3],
             "foreign_keys": [{"columns": [4], "member": 2, "key": [1]}]},
            {"sha256": "2".repeat(64), "reader": "columns-csv",
             "columns": columns(&["id", "nome"]), "primary_key": [1]},
            {"sha256": "3".repeat(64), "reader": "columns-csv",
             "columns": columns(&["id", "nome", "tipo", "viaf"]), "primary_key": [1]},
            {"sha256": "4".repeat(64), "reader": "columns-csv",
             "columns": columns(&["obra", "autor", "funcao"]),
             "foreign_keys": [
                 {"columns": [1], "member": 1, "key": [3]},
                 {"columns": [2], "member": 3, "key": [1]}]}
        ]},
        "mapping": {
            "subject": 1,
            "columns": [
                {"position": 1, "target": "Work.title"},
                {"position": 2, "target": "link"},
                {"position": 3, "target": "ignore"},
                {"position": 4, "target": "ignore"}
            ],
            "links": [
                {"role": "contribution", "member": 1, "heading": 2, "kind": "person",
                 "relator": "aut", "primary": true},
                {"role": "contribution", "member": 3, "via": 4, "heading": 2,
                 "kind": {"member": 3, "column": 3,
                          "values": {"c": "organization", "p": "person"}},
                 "relator": {"member": 4, "column": 3},
                 "identifier": {"member": 3, "column": 4}},
                {"role": "place", "member": 2, "heading": 2}
            ]
        }
    });
    Recipe::parse(&serde_json::to_vec(&document).unwrap()).unwrap()
}

fn cells(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn junction(row: u64, via: &[&str], author: Option<(u64, &[&str])>) -> LinkRow {
    LinkRow {
        mapping: 1,
        via: Some((row, cells(via))),
        authority: author.map(|(row, values)| (row, cells(values))),
    }
}

fn place(row: u64, values: &[&str]) -> LinkRow {
    LinkRow {
        mapping: 2,
        via: None,
        authority: Some((row, cells(values))),
    }
}

fn project(rows: LinkRows) -> ProjectedRow {
    project_with(&recipe(), rows)
}

fn project_with(recipe: &Recipe, rows: LinkRows) -> ProjectedRow {
    Projector::new(recipe)
        .unwrap()
        .project_linked(
            2,
            &cells(&["Dom Casmurro", "Assis, Machado de", "1", "rj"]),
            rows,
        )
        .unwrap()
        .unwrap()
}

#[test]
fn a_reference_and_the_row_it_points_to_give_the_same_key() {
    let recipe = recipe();
    let projector = Projector::new(&recipe).unwrap();
    assert!(projector.reads_other_members());
    let sources = projector.link_sources().unwrap();
    let shapes: Vec<_> = sources
        .iter()
        .map(|source| (source.mapping(), source.authority(), source.via()))
        .collect();
    assert_eq!(shapes, [(1, 3, Some(4)), (2, 2, None)]);
    let (junction, place) = (&sources[0], &sources[1]);
    let title = cells(&["Dom Casmurro", "Assis, Machado de", "1", "rj"]);
    let via = cells(&["1", "7", "ilustrador"]);
    assert_eq!(
        junction.refers_to_title(&via),
        projector.identity(&title),
        "the junction names the title by its external_id"
    );
    assert_eq!(
        junction.refers_to_authority(&via),
        junction.authority_key(&cells(&["7", "Lima, Rui", "p", ""]))
    );
    assert_eq!(
        place.refers_to_authority(&title),
        place.authority_key(&cells(&["rj", "Rio de Janeiro"]))
    );
    assert_eq!(place.refers_to_title(&title), None);
    // A blank reference gives no link.
    assert_eq!(
        junction.refers_to_authority(&cells(&["1", "", "aut"])),
        None
    );
    assert!(
        projector
            .check_link_header(3, &cells(&["id", "nome", "tipo", "viaf"]))
            .is_ok()
    );
    assert_eq!(
        projector.check_link_header(2, &cells(&["id", "cidade"])),
        Err(ProjectionError::LinkHeader { member: 2 })
    );
}

#[test]
fn junction_rows_and_a_reference_give_links_in_mapping_then_junction_order() {
    let projected = project(LinkRows::Rows(vec![
        junction(
            3,
            &["1", "9", "ilustrador"],
            Some((4, &["9", "Silva, J.", "p", ""])),
        ),
        junction(
            5,
            &["1", "7", "edt"],
            Some((
                2,
                &["7", "Editora Garnier.", "c", "https://viaf.org/viaf/2"],
            )),
        ),
        place(2, &["rj", "Rio de Janeiro :"]),
    ]));
    assert_eq!(projected.link_refusal, None);
    let contributions: Vec<_> = projected
        .record
        .contributions
        .iter()
        .map(|link| {
            (
                link.heading.as_str(),
                link.kind,
                link.role.as_deref(),
                link.role_term.as_deref(),
                link.primary,
                link.identifiers.len(),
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
                true,
                0
            ),
            (
                "Silva, J.",
                AgentKind::Person,
                None,
                Some("ilustrador"),
                false,
                0
            ),
            (
                "Editora Garnier",
                AgentKind::Organization,
                Some("edt"),
                None,
                false,
                1
            ),
        ],
        "the kind and identifier come from the author row, the relator from the junction"
    );
    assert_eq!(
        projected.record.instance.place.as_deref(),
        Some("Rio de Janeiro")
    );
    assert_eq!(projected.links, 4);
    let at = |member, row| HeadingRow { member, row };
    assert_eq!(
        projected.heading_rows,
        HeadingRows {
            contributions: vec![at(1, 2), at(3, 4), at(3, 2)],
            subjects: Vec::new(),
        },
        "each heading is named at the row that holds it"
    );
}

#[test]
fn a_blank_authority_heading_gives_no_link() {
    let projected = project(LinkRows::Rows(vec![junction(
        3,
        &["1", "9", "aut"],
        Some((4, &["9", "", "p", ""])),
    )]));
    assert_eq!(projected.link_refusal, None);
    assert_eq!(projected.record.contributions.len(), 1);
}

#[test]
fn refused_rows_are_named_at_the_member_that_holds_the_cell() {
    let cases = [
        (
            junction(3, &["1", "9", "aut"], None),
            RefusedLink {
                member: 4,
                row: 3,
                reason: LinkRefusal::DanglingReference,
            },
        ),
        (
            junction(3, &["1", "9", "aut"], Some((4, &["9", "Silva", "x", ""]))),
            RefusedLink {
                member: 3,
                row: 4,
                reason: LinkRefusal::UnknownKind,
            },
        ),
        (
            junction(
                3,
                &["1", "9", "aut"],
                Some((4, &["9", "Silva", "p", "http://"])),
            ),
            RefusedLink {
                member: 3,
                row: 4,
                reason: LinkRefusal::BadIdentifier,
            },
        ),
        (
            LinkRow {
                mapping: 2,
                via: None,
                authority: None,
            },
            RefusedLink {
                member: 1,
                row: 2,
                reason: LinkRefusal::DanglingReference,
            },
        ),
    ];
    for (row, refused) in cases {
        let projected = project(LinkRows::Rows(vec![row]));
        assert_eq!(projected.link_refusal, Some(refused));
        assert!(projected.record.contributions.is_empty());
    }
}

#[test]
fn a_title_with_too_many_link_rows_is_refused_without_reading_them() {
    let projected = project(LinkRows::TooMany);
    assert_eq!(
        projected.link_refusal,
        Some(RefusedLink {
            member: 1,
            row: 2,
            reason: LinkRefusal::TooManyLinks,
        })
    );
}

#[test]
fn the_window_asks_for_the_link_rows_of_its_titles_in_order() {
    let recipe = recipe();
    let projector = Projector::new(&recipe).unwrap();
    let rows = [
        cells(&["Título", "Autor", "Código", "Local"]),
        cells(&["Dom Casmurro", "Assis, Machado de", "1", "rj"]),
        cells(&["Iracema", "Alencar, José de", "2", ""]),
    ];
    let mut asked = Vec::new();
    let window = projector
        .window_linked(
            rows.into_iter().map(Ok::<_, ProjectionError>),
            0,
            |_, _| Ok(Copies::Rows(Vec::new())),
            |index, row| {
                asked.push((index, row));
                Ok(LinkRows::Rows(Vec::new()))
            },
        )
        .unwrap();
    assert_eq!(asked, [(0, 2), (1, 3)]);
    assert_eq!(window.rows.len(), 2);
}

#[test]
fn a_title_the_link_index_left_for_later_starts_the_next_page() {
    let recipe = recipe();
    let projector = Projector::new(&recipe).unwrap();
    let rows = || {
        [
            cells(&["Título", "Autor", "Código", "Local"]),
            cells(&["Dom Casmurro", "Assis, Machado de", "1", "rj"]),
            cells(&["Iracema", "Alencar, José de", "2", ""]),
        ]
        .into_iter()
        .map(Ok::<_, ProjectionError>)
    };
    let later = |index: usize, _| {
        Ok(if index == 1 {
            LinkRows::Later
        } else {
            LinkRows::Rows(Vec::new())
        })
    };
    let first = projector
        .window_linked(rows(), 0, |_, _| Ok(Copies::Rows(Vec::new())), later)
        .unwrap();
    assert_eq!((first.rows.len(), first.end), (1, 1));
    // The first title of a window is always read, so Later there means the
    // index no longer matches the members.
    assert_eq!(
        projector
            .window_linked(rows(), 1, |_, _| Ok(Copies::Rows(Vec::new())), later)
            .err(),
        Some(ProjectionError::LinkIndex { row: 3 })
    );
}

/// The recipe with orphans confirmed as left out on the junction's
/// reference to the authors and, when `place` is set, on the titles'
/// reference to the places.
fn leaving_out(place: bool) -> Recipe {
    let mut recipe = recipe();
    let mut confirm = |member: usize, place: usize| {
        let reference = recipe
            .source
            .members
            .get_mut(member)
            .and_then(|member| member.foreign_keys.as_mut())
            .and_then(|keys| keys.get_mut(place))
            .unwrap();
        reference.orphans = Some(Orphans::LeaveOut);
    };
    confirm(3, 1);
    if place {
        confirm(0, 0);
    }
    recipe
}

#[test]
fn confirmed_orphan_link_rows_are_left_out_and_the_title_keeps_its_other_links() {
    let rows = || {
        LinkRows::Rows(vec![
            junction(3, &["1", "9", "aut"], None),
            junction(5, &["1", "7", "edt"], Some((2, &["7", "Garnier", "c", ""]))),
            LinkRow {
                mapping: 2,
                via: None,
                authority: None,
            },
        ])
    };
    let projected = project_with(&leaving_out(true), rows());
    assert_eq!(projected.link_refusal, None);
    let headings: Vec<_> = projected
        .record
        .contributions
        .iter()
        .map(|link| link.heading.as_str())
        .collect();
    assert_eq!(headings, ["Assis, Machado de", "Garnier"]);
    assert_eq!(
        projected.record.instance.place, None,
        "written without the place"
    );
    assert_eq!(
        projected.left_out_links,
        [
            LeftOutTitleLink {
                link: 2,
                member: 4,
                row: 3
            },
            LeftOutTitleLink {
                link: 3,
                member: 1,
                row: 2
            },
        ],
        "the junction row in N:N, the title row in N:1"
    );

    // An unconfirmed reference still refuses the title, and nothing is
    // listed as left out.
    let projected = project_with(&leaving_out(false), rows());
    assert_eq!(
        projected.link_refusal,
        Some(RefusedLink {
            member: 1,
            row: 2,
            reason: LinkRefusal::DanglingReference,
        })
    );
    assert!(projected.left_out_links.is_empty());
    let projected = project(rows());
    assert_eq!(
        projected
            .link_refusal
            .map(|refused| (refused.member, refused.row)),
        Some((4, 3))
    );
}
