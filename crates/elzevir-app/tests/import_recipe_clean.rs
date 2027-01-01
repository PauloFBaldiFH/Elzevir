// SPDX-License-Identifier: GPL-3.0-or-later
//! Declared cleaning steps and the diagnosis per column (ADR 0036, step 5b;
//! spec `import-recipe.md`, "Column diagnosis and declared cleaning"). Every
//! record and patron here is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::import::recipe::project::Projector;
use elzevir_app::import::recipe::rehearse::{Rehearsal, rehearse, rehearse_patrons};
use elzevir_app::import::recipe::{ColumnProblem, Document, Engine, PatronRecipe, Recipe};
use elzevir_app::import::recipe::{Edit, RecipeError};
use serde_json::{Value, json};

type Table = Vec<Vec<String>>;

fn table(text: &str) -> Table {
    text.lines()
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
}

/// A member with these headers and no options.
fn member(digest: char, headers: &[&str]) -> Value {
    let columns: Value = headers
        .iter()
        .enumerate()
        .map(|(index, header)| json!({"position": index + 1, "header": header}))
        .collect();
    json!({
        "sha256": String::from(digest).repeat(64),
        "reader": "columns-csv",
        "columns": columns,
        "primary_key": [1]
    })
}

fn decisions(targets: &[&str]) -> Value {
    targets
        .iter()
        .enumerate()
        .map(|(index, target)| json!({"position": index + 1, "target": target}))
        .collect()
}

fn document(version: u8, members: &[Value], mapping: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "recipe": "elzevir-import",
        "version": version,
        "engine": Engine::current(),
        "source": {"members": members},
        "mapping": mapping
    }))
    .unwrap()
}

/// `id,titulo,isbn`, the third column going to `target`.
fn books(target: &str) -> Recipe {
    let bytes = document(
        1,
        &[member('a', &["id", "titulo", "isbn"])],
        &json!({"subject": 1, "columns": decisions(&["preserve", "Work.title", target])}),
    );
    Recipe::parse(&bytes).unwrap()
}

fn declare(recipe: Recipe, edit: &str) -> Result<Recipe, RecipeError> {
    let mut document = Document::Catalog(recipe);
    document.declare(edit.parse::<Edit>().unwrap())?;
    match document {
        Document::Catalog(recipe) => Ok(recipe),
        Document::Patrons(_) => Err(RecipeError::Malformed),
    }
}

fn run(recipe: &Recipe, tables: &[Table]) -> Rehearsal {
    rehearse(recipe, |n| {
        tables
            .get(n - 1)
            .map(|rows| rows.iter().cloned().map(Ok::<_, ()>))
            .ok_or(())
    })
    .unwrap()
}

/// The report's entry for one column, as the CLI prints it.
fn entry(report: &impl serde::Serialize, member: usize, position: usize) -> Value {
    serde_json::to_value(report)
        .unwrap()
        .get("columns")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .find(|entry| entry["member"] == member && entry["position"] == position)
        .cloned()
        .unwrap()
}

const BOOKS: &str = "id,titulo,isbn\n\
    1,Um,978-0-306-40615-7\n\
    2,Dois,978.0.14.032872.1\n\
    ,,\n\
    3,Tres,\n\
    4,Quatro,978.0.14.032872.9\n\
    5,Cinco,9780321496942";

#[test]
fn a_step_is_canonical_only_when_declared() {
    let plain = books("Instance.catalog.isbn");
    let text = String::from_utf8(plain.canonical().unwrap()).unwrap();
    assert!(!text.contains("clean"));
    let cleaned = declare(plain.clone(), "1:3=identifier").unwrap();
    let text = String::from_utf8(cleaned.canonical().unwrap()).unwrap();
    assert!(text.contains("\"header\": \"isbn\",\n            \"clean\": \"identifier\"\n"));
    assert_eq!(Recipe::parse(text.as_bytes()).unwrap(), cleaned);
    // Taking the step away gives the first recipe and its digest back.
    let back = declare(cleaned, "1:3=none").unwrap();
    assert_eq!(back.recipe_sha256(), plain.recipe_sha256());
    let date = declare(books("preserve"), "1:3=date-dmy").unwrap();
    let text = String::from_utf8(date.canonical().unwrap()).unwrap();
    assert!(text.contains("\"date\": \"dmy\""));
    assert!(Recipe::parse(text.replace("dmy", "dym").as_bytes()).is_err());
    assert!(Recipe::parse(text.replace("\"date\"", "\"upper\"").as_bytes()).is_err());
}

#[test]
fn a_step_that_does_not_serve_the_destination_or_an_unknown_column_is_refused() {
    let problem = |position, problem| RecipeError::Column {
        member: 1,
        position,
        problem,
    };
    for (target, edit, refused) in [
        ("Instance.catalog.lccn", "1:3=identifier", true),
        ("Instance.catalog.doi", "1:3=identifier", true),
        ("Instance.catalog.isbn", "1:3=date-dmy", true),
        ("Instance.copyrightDate", "1:3=identifier", true),
        ("Instance.copyrightDate", "1:3=date-dmy", false),
        ("Instance.catalog.oclc", "1:3=identifier", false),
        ("pending", "1:3=date-ymd", false),
    ] {
        let result = declare(books(target), edit);
        if refused {
            assert_eq!(result, Err(problem(3, ColumnProblem::Clean)), "{target}");
        } else {
            assert!(result.is_ok(), "{target} {edit}");
        }
    }
    assert_eq!(
        declare(books("preserve"), "1:4=trim"),
        Err(problem(4, ColumnProblem::Unknown))
    );
}

#[test]
fn the_diagnosis_counts_a_refused_column_and_what_a_step_would_leave() {
    let report = run(&books("Instance.catalog.isbn"), &[table(BOOKS)]);
    assert_eq!((report.valid, report.invalid), (3, 2));
    assert_eq!(
        entry(&report, 1, 3),
        json!({
            "member": 1, "position": 3, "target": "Instance.catalog.isbn",
            "values": 4,
            "blank": {"count": 1, "first": 5},
            "refused": {"count": 2, "first": 3},
            "forms": [
                {"form": "plain", "count": 1, "first": 7},
                {"form": "separated", "count": 3, "first": 2}
            ],
            "steps": [{"step": "identifier", "refused": 1}]
        })
    );
    // The title has nothing to say; the wholly blank row is in no count.
    assert_eq!(
        entry(&report, 1, 2),
        json!({
            "member": 1, "position": 2, "target": "Work.title",
            "required": true, "values": 5
        })
    );
}

#[test]
fn a_declared_step_runs_in_the_rehearsal_and_in_the_write() {
    let recipe = declare(books("Instance.catalog.isbn"), "1:3=identifier").unwrap();
    let report = run(&recipe, &[table(BOOKS)]);
    assert_eq!((report.valid, report.invalid), (4, 1));
    assert_eq!(report.first_invalid, Some(6));
    let entry = entry(&report, 1, 3);
    assert_eq!(entry["clean"], "identifier");
    assert_eq!(entry["cleaned"], json!({"count": 3, "first": 2}));
    assert_eq!(entry["refused_before"], json!({"count": 2, "first": 3}));
    assert_eq!(entry["refused"], json!({"count": 1, "first": 6}));
    assert_eq!(
        entry["forms_after"],
        json!([{"form": "plain", "count": 4, "first": 2}])
    );
    assert!(entry.get("steps").is_none());

    let good: Table = table(BOOKS)
        .into_iter()
        .filter(|row| !matches!(row[0].as_str(), "4" | ""))
        .collect();
    assert!(run(&recipe, std::slice::from_ref(&good)).offerable());
    let projector = Projector::new(&recipe).unwrap();
    let window = projector
        .window(good.into_iter().map(Ok::<_, ()>), 0)
        .unwrap();
    let isbns: Vec<_> = window
        .rows
        .iter()
        .flat_map(|row| &row.record.instance.identifiers)
        .map(|identifier| identifier.value.as_str())
        .collect();
    assert_eq!(isbns, ["9780306406157", "9780140328721", "9780321496942"]);
}

#[test]
fn a_step_on_a_key_joins_two_spellings_of_it() {
    let bytes = document(
        2,
        &[
            member('a', &["registro", "titulo"]),
            json!({
                "sha256": "b".repeat(64),
                "reader": "columns-csv",
                "columns": [
                    {"position": 1, "header": "tombo"},
                    {"position": 2, "header": "registro"}
                ],
                "primary_key": [1],
                "foreign_keys": [{"columns": [2], "member": 1, "key": [1]}]
            }),
        ],
        &json!({
            "subject": 1,
            "columns": decisions(&["preserve", "Work.title"]),
            "items": {"member": 2, "columns": decisions(&["Item.catalog.barcode", "ignore"])}
        }),
    );
    let recipe = Recipe::parse(&bytes).unwrap();
    let tables = [
        table("registro,titulo\n12.345,Um\n67.890,Dois"),
        table("tombo,registro\n1,12345\n2,67.890\n3,12-345"),
    ];
    let before = run(&recipe, &tables);
    assert_eq!(before.references[0].unresolved, 2);
    // A key column is diagnosed without a destination of its own.
    assert_eq!(
        entry(&before, 2, 2)["forms"],
        json!([
            {"form": "plain", "count": 1, "first": 2},
            {"form": "separated", "count": 2, "first": 3}
        ])
    );
    let recipe = declare(recipe, "1:1=identifier").unwrap();
    let recipe = declare(recipe, "2:2=identifier").unwrap();
    let after = run(&recipe, &tables);
    assert_eq!(after.references[0].unresolved, 0);
    assert!(after.offerable());
    // The identity is the cleaned key; the preserved cell is the source's.
    let projector = Projector::new(&recipe).unwrap();
    let row = projector
        .project(2, &["12.345".to_owned(), "Um".to_owned()])
        .unwrap()
        .unwrap();
    assert_eq!(row.external_id, r#"[["registro","12345"]]"#);
    assert_eq!(
        row.preserved,
        [["registro".to_owned(), "12.345".to_owned()]]
    );
    let copy = projector
        .item_member()
        .unwrap()
        .project(4, &["3".to_owned(), "12-345".to_owned()])
        .unwrap()
        .unwrap();
    assert_eq!(copy.title, row.external_id);
}

fn patrons() -> PatronRecipe {
    let headers = ["matricula", "cartao", "nome", "nascimento", "validade"];
    let bytes = document(
        4,
        &[member('a', &headers)],
        &json!({"patrons": {
            "member": 1, "agency": "cadastro-ficticio", "branch": 1, "category": 1,
            "enrolled": "2026-01-01",
            "columns": decisions(
                &["ignore", "cardnumber", "surname", "date_of_birth", "expires"])
        }}),
    );
    PatronRecipe::parse(&bytes).unwrap()
}

const PATRONS: &str = "matricula,cartao,nome,nascimento,validade\n\
    1,C1,Lima Ficticia,31/12/1990,2027-01-31\n\
    2,C2,Souza Inventada,01/02/1991,01/03/2027\n\
    3,C3,Prado Exemplo,1992-05-06,\n\
    4,C4,Rocha Modelo,06/05/92,2025-12-31";

#[test]
fn a_date_step_lets_patron_rows_through_and_names_no_header() {
    let rows = || table(PATRONS).into_iter().map(Ok::<_, ()>);
    let report = rehearse_patrons(&patrons(), |_| Ok::<_, ()>(rows())).unwrap();
    assert_eq!(report.patrons.valid, 1);
    let birth = entry(&report, 1, 4);
    assert_eq!(birth["refused"], json!({"count": 3, "first": 2}));
    assert_eq!(
        birth["forms"],
        json!([
            {"form": "iso", "count": 1, "first": 4},
            {"form": "day_first", "count": 1, "first": 2},
            {"form": "day_or_month_first", "count": 1, "first": 3},
            {"form": "other", "count": 1, "first": 5}
        ])
    );
    // Both orders are listed with what they leave; neither is chosen.
    assert_eq!(
        birth["steps"],
        json!([
            {"step": "date-dmy", "refused": 1},
            {"step": "date-mdy", "refused": 2}
        ])
    );
    // An expiry before the enrolment date is refused in any spelling.
    assert_eq!(
        entry(&report, 1, 5)["refused"],
        json!({"count": 2, "first": 3})
    );
    let text = serde_json::to_string(&report).unwrap();
    for private in ["nascimento", "cartao", "Ficticia", "31/12/1990"] {
        assert!(!text.contains(private), "{private}");
    }

    let mut cleaned = Document::Patrons(patrons());
    for edit in ["1:4=date-dmy", "1:5=date-dmy"] {
        cleaned.declare(edit.parse().unwrap()).unwrap();
    }
    let Document::Patrons(recipe) = cleaned else {
        panic!("the recipe changed kind");
    };
    let report = rehearse_patrons(&recipe, |_| Ok::<_, ()>(rows())).unwrap();
    assert_eq!(report.patrons.valid, 3);
    assert_eq!(report.patrons.first_refused.map(|first| first.row), Some(5));
    let birth = entry(&report, 1, 4);
    assert_eq!(birth["cleaned"], json!({"count": 2, "first": 2}));
    assert_eq!(birth["refused_before"], json!({"count": 3, "first": 2}));
    assert_eq!(birth["refused"], json!({"count": 1, "first": 5}));
}

#[test]
fn a_draft_is_diagnosed_column_by_column() {
    let bytes = document(
        1,
        &[member('a', &["id", "titulo", "isbn"])],
        &json!({"subject": 1, "columns": decisions(&["preserve", "pending", "Instance.catalog.isbn"])}),
    );
    let report = run(&Recipe::parse(&bytes).unwrap(), &[table(BOOKS)]);
    assert_eq!((report.valid, report.invalid), (0, 0));
    assert_eq!(
        entry(&report, 1, 3)["refused"],
        json!({"count": 2, "first": 3})
    );
    let positions: Vec<_> = report.columns.iter().map(|c| c.position).collect();
    assert_eq!(positions, [1, 3], "a pending column has no destination");
}

#[test]
fn lists_spaces_and_required_blanks_are_told_apart() {
    let mut recipe = books("Work.summary");
    recipe.source.members[0].columns[2].separator = Some('|');
    let rows = table("id,titulo,isbn\n1,Um,a|b\n2, Dois ,c\n3,,d\n4,Quatro,[{x");
    let report = run(&recipe, std::slice::from_ref(&rows));
    let summary = entry(&report, 1, 3);
    assert_eq!(summary["values"], 5);
    assert_eq!(summary["several"], json!({"count": 1, "first": 2}));
    assert_eq!(summary["refused"], json!({"count": 1, "first": 5}));
    assert!(summary.get("steps").is_none(), "no step reads it");
    let title = entry(&report, 1, 2);
    assert_eq!(title["blank"], json!({"count": 1, "first": 4}));
    assert_eq!(title["spaced"], json!({"count": 1, "first": 3}));
    let trimmed = declare(recipe, "1:2=trim").unwrap();
    assert!(entry(&run(&trimmed, &[rows]), 1, 2).get("spaced").is_none());
}

#[test]
fn a_step_does_not_hide_personal_data_from_the_rule() {
    // Valid CPFs of no one, in a preserved column with a step declared.
    let rows = table("id,titulo,isbn\n1,Um,111.444.777-35\n2,Dois,111.444.777-35");
    let recipe = declare(books("preserve"), "1:3=identifier").unwrap();
    let report = run(&recipe, &[rows]);
    assert_eq!(report.personal.len(), 1);
    assert!(!report.offerable());
}

const MARKED: &str = "id,titulo,assunto\n\
    1,<O> MITO DA CAVERNA,<CENSO><CRIANCAS>\n\
    2,PARABOLAS,<FILOSOFIA>\n\
    3,<b>Aviso</b>: erro,HISTORIA";

/// The titles and subjects of a catalog born in CDS/ISIS: the title with the
/// article in brackets, the subjects in brackets one after the other.
#[test]
fn brackets_give_the_title_its_order_and_split_the_subjects() {
    let mut subjects = member('a', &["id", "titulo", "assunto"]);
    subjects["columns"][2]["separator"] = json!(">");
    subjects["columns"][2]["clean"] = json!("brackets");
    let bytes = document(
        3,
        &[subjects],
        &json!({
            "subject": 1,
            "columns": decisions(&["preserve", "Work.title", "link"]),
            "links": [{"role": "subject", "member": 1, "heading": 3, "kind": "topic",
                       "uncontrolled": true}]
        }),
    );
    let plain = Recipe::parse(&bytes).unwrap();
    let report = run(&plain, &[table(MARKED)]);
    assert_eq!((report.valid, report.invalid), (1, 2));
    // The diagnosis says what the step would leave: the markup, in row 4.
    assert_eq!(
        entry(&report, 1, 2)["steps"],
        json!([{"step": "brackets", "refused": 1}])
    );

    let recipe = declare(plain, "1:2=brackets").unwrap();
    let report = run(&recipe, &[table(MARKED)]);
    assert_eq!((report.valid, report.first_invalid), (2, Some(4)));
    let title = entry(&report, 1, 2);
    assert_eq!(title["cleaned"], json!({"count": 1, "first": 2}));
    assert!(title.get("forms").is_none());

    let rows = table(MARKED).into_iter().take(3).map(Ok::<_, ()>);
    let window = Projector::new(&recipe).unwrap().window(rows, 0).unwrap();
    let read: Vec<_> = window
        .rows
        .iter()
        .map(|row| {
            let record = &row.record;
            let counts = record.instance.nonsort;
            let subjects: Vec<_> = record.subjects.iter().map(|s| s.heading.as_str()).collect();
            (
                record.work_title.as_str(),
                counts.work,
                counts.instance,
                subjects,
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (
                "O MITO DA CAVERNA",
                Some(2),
                Some(2),
                vec!["CENSO", "CRIANCAS"]
            ),
            ("PARABOLAS", None, None, vec!["FILOSOFIA"]),
        ]
    );
}
