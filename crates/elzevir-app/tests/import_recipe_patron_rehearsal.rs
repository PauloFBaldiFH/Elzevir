// SPDX-License-Identifier: GPL-3.0-or-later
//! Rehearsal of a version 4 recipe's patron member (ADR 0020, spec
//! `import-recipe.md`, "Writing patrons", point 5). Every patron here is
//! fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::import::recipe::patron_rows::{PatronProjector, PatronReason, PatronRow};
use elzevir_app::import::recipe::rehearse::{
    FirstRefused, PatronRehearsal, RehearsalError, rehearse, rehearse_patrons,
};
use elzevir_app::import::recipe::{Engine, PatronRecipe, Recipe, Status};
use serde_json::{Value, json};

fn digest(byte: char) -> String {
    std::iter::repeat_n(byte, 64).collect()
}

const HEADERS: [&str; 6] = ["matricula", "cartao", "nome", "cpf", "nascimento", "tipo"];

fn columns(headers: &[&str]) -> Value {
    headers
        .iter()
        .enumerate()
        .map(|(index, header)| json!({"position": index + 1, "header": header, "trim": true}))
        .collect()
}

fn patron_mapping(member: usize) -> Value {
    json!({
        "member": member,
        "agency": "cadastro-ficticio",
        "branch": 1,
        "category": {"column": 6, "map": {"A": 2, "I": 3}},
        "enrolled": "2026-01-01",
        "columns": [
            {"position": 1, "target": "ignore"},
            {"position": 2, "target": "cardnumber"},
            {"position": 3, "target": "surname"},
            {"position": 4, "target": "cpf"},
            {"position": 5, "target": "date_of_birth"},
            {"position": 6, "target": "category"}
        ]
    })
}

fn patron_document() -> Value {
    json!({
        "recipe": "elzevir-import",
        "version": 4,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [
            {"sha256": digest('a'), "reader": "columns-csv",
             "columns": columns(&HEADERS), "primary_key": [1]}
        ]},
        "mapping": {"patrons": patron_mapping(1)}
    })
}

fn row(cells: [&str; 6]) -> Vec<String> {
    cells.iter().map(|&cell| cell.to_owned()).collect()
}

/// Fictional patrons, one per rule the rehearsal checks.
fn rows() -> Vec<Result<Vec<String>, ()>> {
    vec![
        Ok(row(HEADERS)),
        Ok(row([
            "001",
            "C-100",
            "Lima Ficticia",
            "111.444.777-35",
            "1990-05-01",
            "A",
        ])),
        Ok(row(["002", "C-101", "Souza Inventada", "", "", "I"])),
        Ok(row(["", "", "", "", "", ""])),
        Ok(row([
            "003",
            "C-102",
            "Prado Exemplo",
            "111.444.777-36",
            "",
            "A",
        ])),
        Ok(row(["004", "C-103", "Rocha Modelo", "", "", "X"])),
        Ok(row(["005", "C-104", "", "", "", "A"])),
        Ok(row(["001", "C-105", "Teles Ficcao", "", "", "A"])),
        Ok(row(["006", "C-200", "Dias Ficticio", "", "", "A"])),
        Ok(row(["007", "C-200", "Nunes Ficticia", "", "", "I"])),
        Ok(row([
            "008",
            "C-106",
            "Alves Ficticio",
            "",
            "2027-01-01",
            "A",
        ])),
    ]
}

fn patron_recipe(document: &Value) -> PatronRecipe {
    PatronRecipe::parse(&serde_json::to_vec(document).unwrap()).unwrap()
}

fn run(recipe: &PatronRecipe, rows: Vec<Result<Vec<String>, ()>>) -> PatronRehearsal {
    rehearse_patrons(recipe, |member| {
        assert_eq!(member, 1);
        Ok::<_, ()>(rows)
    })
    .unwrap()
}

fn reasons(rehearsal: &PatronRehearsal) -> Vec<(PatronReason, u64)> {
    rehearsal
        .patrons
        .refused
        .iter()
        .map(|count| (count.reason, count.rows))
        .collect()
}

#[test]
fn each_row_is_valid_blank_or_refused_for_one_reason() {
    let rehearsal = run(&patron_recipe(&patron_document()), rows());
    assert_eq!(rehearsal.status, Status::Complete);
    let patrons = &rehearsal.patrons;
    assert_eq!(patrons.rows, 10);
    assert_eq!(patrons.blank, 1);
    assert_eq!(patrons.valid, 2, "rows 2 and 3");
    assert_eq!(
        reasons(&rehearsal),
        vec![
            (PatronReason::DuplicateKey, 1),
            (PatronReason::Surname, 1),
            (PatronReason::Cpf, 1),
            (PatronReason::DateOfBirth, 1),
            (PatronReason::Category, 1),
            (PatronReason::DuplicateCardnumber, 2),
        ]
    );
    assert_eq!(patrons.refused_rows(), 7);
    assert_eq!(
        patrons.first_refused,
        Some(FirstRefused {
            row: 5,
            reason: PatronReason::Cpf
        })
    );
    assert!(!rehearsal.offerable());
}

#[test]
fn a_clean_member_is_offerable() {
    let rows = rows().into_iter().take(4).collect();
    let rehearsal = run(&patron_recipe(&patron_document()), rows);
    assert_eq!(rehearsal.patrons.valid, 2);
    assert!(rehearsal.patrons.refused.is_empty());
    assert!(rehearsal.offerable());
}

#[test]
fn rows_sharing_a_cpf_are_both_refused() {
    let rows = vec![
        Ok(row(HEADERS)),
        Ok(row([
            "001",
            "C-1",
            "Lima Ficticia",
            "111.444.777-35",
            "",
            "A",
        ])),
        Ok(row([
            "002",
            "C-2",
            "Souza Inventada",
            "11144477735",
            "",
            "A",
        ])),
        Ok(row([
            "003",
            "C-3",
            "Prado Exemplo",
            "123.456.789-09",
            "",
            "A",
        ])),
    ];
    let rehearsal = run(&patron_recipe(&patron_document()), rows);
    assert_eq!(rehearsal.patrons.valid, 1);
    assert_eq!(reasons(&rehearsal), vec![(PatronReason::DuplicateCpf, 2)]);
}

#[test]
fn the_report_holds_no_cell_or_patron_header() {
    let rehearsal = run(&patron_recipe(&patron_document()), rows());
    let text = serde_json::to_string(&rehearsal).unwrap();
    for secret in [
        "Lima",
        "C-100",
        "111.444",
        "1990",
        "matricula",
        "cartao",
        "nome",
        "\"A\"",
    ] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
}

#[test]
fn a_draft_counts_rows_without_checking_them() {
    let mut document = patron_document();
    document["mapping"]["patrons"]["branch"] = json!("pending");
    let rehearsal = run(&patron_recipe(&document), rows());
    assert_eq!(rehearsal.status, Status::Draft);
    assert_eq!(rehearsal.patrons.rows, 10);
    assert_eq!(rehearsal.patrons.blank, 1);
    assert_eq!(rehearsal.patrons.valid, 0);
    assert!(rehearsal.patrons.refused.is_empty());
    assert!(!rehearsal.offerable());
}

#[test]
fn a_changed_header_or_width_stops_the_rehearsal() {
    let recipe = patron_recipe(&patron_document());
    let mut changed = rows();
    changed[0] = Ok(row(["matricula", "cartao", "nome", "cpf", "nasc", "tipo"]));
    let result = rehearse_patrons(&recipe, |_| Ok::<_, ()>(changed));
    assert!(matches!(result, Err(RehearsalError::Header { member: 1 })));
    let short: Vec<Result<Vec<String>, ()>> = vec![Ok(row(HEADERS)), Ok(vec!["001".to_owned()])];
    let result = rehearse_patrons(&recipe, |_| Ok::<_, ()>(short));
    assert!(matches!(
        result,
        Err(RehearsalError::Table { member: 1, row: 2 })
    ));
}

#[test]
fn a_one_column_key_keeps_the_cell_as_read() {
    let recipe = patron_recipe(&patron_document());
    let mapping = &recipe.mapping.patrons;
    let projector = PatronProjector::new(mapping, &recipe.source.members[0]).unwrap();
    let cells: Vec<String> = [" 007 ", "C-1", "Lima Ficticia", "", "", "I"]
        .iter()
        .map(|&cell| cell.to_owned())
        .collect();
    let PatronRow::Patron(patron) = projector.project(2, &cells) else {
        panic!("expected a patron");
    };
    assert_eq!(patron.external_id, "007");
    assert_eq!(patron.fields.cardnumber, "C-1");
    assert_eq!(patron.fields.category.0, 3);
    assert_eq!(patron.fields.branch.0, 1);
    assert_eq!(format!("{patron:?}"), "ProjectedPatron { row: 2, .. }");
}

#[test]
fn a_composite_key_uses_header_and_value_pairs() {
    let mut document = patron_document();
    document["source"]["members"][0]["primary_key"] = json!([1, 2]);
    let recipe = patron_recipe(&document);
    let projector =
        PatronProjector::new(&recipe.mapping.patrons, &recipe.source.members[0]).unwrap();
    let cells: Vec<String> = ["9", "C-1", "Lima Ficticia", "", "", "A"]
        .iter()
        .map(|&cell| cell.to_owned())
        .collect();
    assert_eq!(
        projector.external_id(&cells).as_deref(),
        Some(r#"[["matricula","9"],["cartao","C-1"]]"#)
    );
}

#[test]
fn a_mixed_rehearsal_counts_the_patron_member() {
    let document = json!({
        "recipe": "elzevir-import",
        "version": 4,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [
            {"sha256": digest('1'), "reader": "columns-csv",
             "columns": [{"position": 1, "header": "Título"},
                         {"position": 2, "header": "Código"}],
             "primary_key": [2]},
            {"sha256": digest('a'), "reader": "columns-csv",
             "columns": columns(&HEADERS), "primary_key": [1]}
        ]},
        "mapping": {
            "subject": 1,
            "columns": [
                {"position": 1, "target": "Work.title"},
                {"position": 2, "target": "ignore"}
            ],
            "patrons": patron_mapping(2)
        }
    });
    let recipe = Recipe::parse(&serde_json::to_vec(&document).unwrap()).unwrap();
    let open = |member: usize| -> Result<Vec<Result<Vec<String>, ()>>, ()> {
        Ok(match member {
            1 => vec![
                Ok(vec!["Título".to_owned(), "Código".to_owned()]),
                Ok(vec!["Um livro".to_owned(), "1".to_owned()]),
            ],
            _ => rows(),
        })
    };
    let report = rehearse(&recipe, open).unwrap();
    assert_eq!(report.valid, 1);
    let patrons = report.patrons.as_ref().unwrap();
    assert_eq!(patrons.member, 2);
    assert_eq!(patrons.valid, 2);
    assert_eq!(patrons.refused_rows(), 7);
    assert!(!report.offerable());

    let clean = |member: usize| -> Result<Vec<Result<Vec<String>, ()>>, ()> {
        Ok(match member {
            1 => vec![
                Ok(vec!["Título".to_owned(), "Código".to_owned()]),
                Ok(vec!["Um livro".to_owned(), "1".to_owned()]),
            ],
            _ => rows().into_iter().take(3).collect(),
        })
    };
    assert!(rehearse(&recipe, clean).unwrap().offerable());

    // A wholly blank patron row is counted as blank, as on a set captured
    // for patrons, and is no blank key; a row with data and no key still
    // blocks the recipe (Paulo, 2026-12-18).
    let with_blank = |member: usize| -> Result<Vec<Result<Vec<String>, ()>>, ()> {
        Ok(match member {
            1 => vec![
                Ok(vec!["Título".to_owned(), "Código".to_owned()]),
                Ok(vec!["Um livro".to_owned(), "1".to_owned()]),
            ],
            _ => rows().into_iter().take(4).collect(),
        })
    };
    let report = rehearse(&recipe, with_blank).unwrap();
    assert_eq!(report.patrons.as_ref().unwrap().blank, 1);
    assert!(report.keys.iter().all(|key| key.blank == 0));
    assert!(report.offerable());
    let without_key = |member: usize| -> Result<Vec<Result<Vec<String>, ()>>, ()> {
        let mut found = with_blank(member)?;
        if member != 1 {
            found.pop();
            found.push(Ok(row(["", "C-109", "Prado Exemplo", "", "", "A"])));
        }
        Ok(found)
    };
    let report = rehearse(&recipe, without_key).unwrap();
    assert_eq!(report.keys.iter().map(|key| key.blank).sum::<u64>(), 1);
    assert!(!report.offerable());
}
