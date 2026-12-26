// SPDX-License-Identifier: GPL-3.0-or-later
//! What the model learns of a report and what it may fill in (docs/specs/interface/
//! assistant.md, sections 5.16 to 5.19), over reports read by the engine itself.

use elzevir_app::assistant::{
    REPORT_EXAMPLES, ReportAsk, ReportEntry, ReportField, ReportId, ReportLink, ReportLook,
    ReportPrepared, ReportRows, ReportShape, ReportShelf, ReportShown,
};
use elzevir_app::reports::ReportError;
use elzevir_app::reports::compiler::Given;
use elzevir_app::reports::definition::{Checked, Choice, Definition, Show, open};
use elzevir_app::reports::model::{EntityId, Kind};
use elzevir_domain::catalog::Money;
use jiff::civil::date;

use super::*;

/// Words of an author, which may name a person.
const TITLE: &str = "Comprados desde a saída da Iolanda";

const ACQUIRED: &str = r#"{
    "version": 2, "entity": "item",
    "questions": [
        {"name": "since", "title": "Comprados desde a saída da Iolanda"},
        {"name": "most"}, {"name": "where"}, {"name": "codes"}
    ],
    "show": {"rows": {"columns": [{"field": "barcode"}]}},
    "filter": {"all": [
        {"where": {"field": "acquired_on", "is": {"at_least": {"question": "since"}}}},
        {"where": {"field": "price", "is": {"at_most": {"question": "most"}}}},
        {"where": {"field": "home_branch.id", "is": {"one_of_answers": "where"}}},
        {"where": {"field": "barcode", "is": {"one_of_answers": "codes"}}}
    ]}
}"#;

/// Three reports: one with questions, one in a page of its own and one that is gone.
pub(super) struct Shelf;

impl ReportShelf for Shelf {
    fn reports(&self) -> Result<Vec<ReportEntry>, ReportError> {
        let entry = |id, name: &str| ReportEntry {
            id: ReportId::Own(id),
            place: Place {
                name: name.to_owned(),
                area: "Estúdio de relatórios".to_owned(),
                href: format!("/report-of/{id}"),
            },
        };
        Ok(vec![
            entry(1, "Aquisições por período"),
            entry(2, "Consulta escrita à mão"),
            entry(3, "Aquisições antigas"),
        ])
    }

    fn look(&self, report: ReportId) -> Result<Option<ReportLook>, ReportError> {
        match report {
            ReportId::Own(1) => {}
            ReportId::Own(2) => return Ok(Some(ReportLook::OwnPage)),
            _ => return Ok(None),
        }
        Ok(Some(ReportLook::Asks(
            self.shape(&open(ACQUIRED).unwrap())?,
        )))
    }

    fn has(&self, entity: EntityId) -> bool {
        entity.module().is_none()
    }

    fn rows(&self, entity: EntityId) -> Result<ReportRows, ReportError> {
        assert_eq!(entity, EntityId::Item);
        let field = |name, kind, optional, offered| ReportField {
            name,
            label: format!("O campo {name}"),
            kind,
            optional,
            offered,
        };
        let many = (0..30).map(|at| (at, format!("Coleção {at}"))).collect();
        let link = |name, to| ReportLink {
            name,
            label: format!("O caminho {name}"),
            to,
        };
        Ok(ReportRows {
            rows: "Exemplar".to_owned(),
            fields: vec![
                field("id", Kind::Identifier, false, Some(branches())),
                field("price", Kind::Money, true, None),
                field("collection", Kind::Number, false, Some(many)),
                field("lost", Kind::YesNo, false, Some(branches())),
            ],
            leads_to: vec![link("instance", EntityId::Instance)],
            lists: vec![link("loans", EntityId::Loan)],
        })
    }

    fn shape(&self, report: &Checked) -> Result<ReportShape, ReportError> {
        let questions = report.questions().map(|(question, asked)| ReportAsk {
            field: format!("q.{}", question.name),
            title: question.title.clone().unwrap_or_default(),
            about: asked.field.name.to_owned(),
            asked,
            offered: matches!(asked.choice, Some(Choice::Named(_))).then(branches),
        });
        Ok(ReportShape {
            rows: "Exemplar".to_owned(),
            adds_up: matches!(report.definition().show, Show::Summary(_)),
            fields: vec!["Código de barras".to_owned()],
            questions: questions.collect(),
        })
    }
}

fn branches() -> Vec<(i64, String)> {
    vec![(4, "Sucursal do Cais".to_owned()), (9, "Sede".to_owned())]
}

impl Library {
    /// Finds the report with questions and opens it with `answers`.
    fn filled(&self, answers: &Value) -> (bool, Value, Option<ReportShown>) {
        let mut references = References::default();
        let found = json!({ "text": "aquisições período" });
        let (_, read, _) = self.call(&mut references, Tool::FindReport, &found);
        assert_eq!(read["reports"][0]["report"], "b1");
        let asked = json!({ "report": "b1", "answers": answers });
        let (refused, read, shown) = self.call(&mut references, Tool::OpenReport, &asked);
        let shown = shown.map(|shown| match shown {
            Shown::Report(shown) => *shown,
            _ => panic!("no report for the screen"),
        });
        (refused, read, shown)
    }
}

#[test]
fn a_report_is_found_by_its_name_and_says_what_it_asks() {
    let library = library();
    let mut references = References::default();
    let found = json!({ "text": "aquisicao" });
    let (refused, read, shown) = library.call(&mut references, Tool::FindReport, &found);
    assert!(!refused && shown.is_none(), "{read}");
    let expected = json!({
        "today": "2026-12-24",
        "reports": [{
            "report": "b1",
            "name": "Aquisições por período",
            "whose": "own",
            "lists": "Exemplar",
            "shows": ["Código de barras"],
            "asks": [
                { "question": 1, "about": "acquired_on", "answer": "day", "several": false },
                { "question": 2, "about": "price", "answer": "amount", "several": false },
                { "question": 3, "about": "id", "answer": "choice", "several": true,
                  "choices": ["Sucursal do Cais", "Sede"] },
                { "question": 4, "about": "barcode", "answer": "text", "several": true },
            ],
        }],
    });
    assert_eq!(read, expected, "the one that is gone is not there");
    let told = read.to_string();
    assert!(
        !told.contains("Iolanda") && !told.contains("/report-of/"),
        "{TITLE}: {told}"
    );
}

#[test]
fn without_a_match_every_name_comes() {
    let library = library();
    for asked in [json!({}), json!({ "text": "multas" })] {
        let (refused, read, _) = library.call(&mut References::default(), Tool::FindReport, &asked);
        assert!(!refused);
        assert_eq!(read["reports"], json!([]));
        assert_eq!(read["every_name"].as_array().unwrap().len(), 3);
    }
}

#[test]
fn answers_are_read_as_the_page_reads_them_and_the_others_wait_for_the_person() {
    let library = library();
    let answers = json!([
        { "question": 1, "values": ["2026-11-01"] },
        { "question": 2, "values": ["12.50"] },
        { "question": 3, "values": ["sede", "Sede"] },
    ]);
    let (refused, read, shown) = library.filled(&answers);
    assert!(!refused, "{read}");
    assert_eq!(read["questions_answered"], json!([1, 2, 3]));
    assert_eq!(read["questions_the_person_answers"], json!([4]));
    assert_eq!(read["was_run"], false);
    assert!(!read.to_string().contains("Iolanda"));
    let shown = shown.unwrap();
    assert_eq!(shown.id, ReportId::Own(1));
    let values: Vec<_> = shown
        .questions
        .iter()
        .map(|one| one.values.clone())
        .collect();
    assert_eq!(
        values,
        [
            vec![(Given::Day(date(2026, 11, 1)), None)],
            vec![(Given::Amount(Money(1250)), None)],
            vec![(Given::Number(9), Some("Sede".to_owned()))],
            vec![],
        ]
    );
    assert_eq!(shown.questions[0].title, TITLE, "the screen has its words");
}

#[test]
fn every_wrong_answer_returns_with_its_reason_and_leaves_no_card() {
    let library = library();
    let answers = json!([
        { "question": 1, "values": ["01/11/2026"] },
        { "question": 2, "values": ["dez"] },
        { "question": 3, "values": ["Filial do Porto"] },
        { "question": 4, "values": [" "] },
        { "question": 7, "values": ["x"] },
    ]);
    let (refused, read, shown) = library.filled(&answers);
    assert!(refused && shown.is_none());
    let expected = json!({ "error": "answers", "wrong": [
        { "question": 1, "problem": "not a day of the calendar as YYYY-MM-DD" },
        { "question": 2, "problem": "not an amount such as 12.50" },
        { "question": 3, "problem": "not in the list",
          "choices": ["Sucursal do Cais", "Sede"], "choices_in_the_list": 2 },
        { "question": 4, "problem": "no value" },
        { "question": 7, "problem": "the report has no such question" },
    ]});
    assert_eq!(read, expected);
    let twice = json!([
        { "question": 1, "values": ["2026-11-01", "2026-11-30"] },
        { "question": 4, "values": ["A1"] },
        { "question": 4, "values": ["A2"] },
    ]);
    let (refused, read, _) = library.filled(&twice);
    assert!(refused);
    assert_eq!(read["wrong"][0]["problem"], "it takes only one value");
    assert_eq!(read["wrong"][1]["question"], 4);
}

#[test]
fn a_report_opens_only_by_a_reference_and_its_own_page_takes_no_answers() {
    let mut library = library();
    let mut references = References::default();
    let found = json!({ "text": "consulta" });
    let (_, read, _) = library.call(&mut references, Tool::FindReport, &found);
    assert_eq!(read["reports"][0]["opens_in"], "its own page");
    let answers = json!([{ "question": 1, "values": ["1"] }]);
    let with = json!({ "report": "b1", "answers": answers });
    let (refused, _, shown) = library.call(&mut references, Tool::OpenReport, &with);
    assert!(refused && shown.is_none());
    let (refused, _, shown) = library.call(
        &mut references,
        Tool::OpenReport,
        &json!({ "report": "b1" }),
    );
    assert!(!refused && shown.is_some());
    for asked in [json!({ "report": "b2" }), json!({ "report": "1" })] {
        library.refused(Tool::OpenReport, &asked);
    }
    library.has_studio = false;
    library.refused(Tool::FindReport, &json!({ "text": "consulta" }));
}

impl Library {
    /// Prepares a report, called as the model would.
    fn new_report(&self, asked: &Value) -> (bool, Value, Option<ReportPrepared>) {
        let (refused, read, shown) =
            self.call(&mut References::default(), Tool::PrepareReport, asked);
        let shown = shown.map(|shown| match shown {
            Shown::NewReport(shown) => *shown,
            _ => panic!("no new report for the screen"),
        });
        (refused, read, shown)
    }
}

/// A list of Items by their barcode, with this filter.
fn items(filter: &Value) -> Value {
    json!({
        "title": "Caros",
        "rows": "item",
        "show": { "rows": { "columns": [{ "field": "barcode", "title": "Um título" }] } },
        "filter": filter,
    })
}

#[test]
fn the_examples_the_model_reads_are_reports() {
    let library = library();
    for (asked, example) in REPORT_EXAMPLES {
        let mut example: Value = serde_json::from_str(example).unwrap();
        example["title"] = json!("Exemplo");
        let (refused, read, shown) = library.new_report(&example);
        assert!(!refused, "{asked}: {read}");
        assert_eq!(read["was_saved"], false);
        assert_eq!(read["was_run"], false);
        Definition::read(&shown.unwrap().definition).unwrap();
    }
}

#[test]
fn the_parts_of_a_report_have_names_and_types_and_never_a_number_of_a_list() {
    let mut library = library();
    library.may.remove(&Permission::OperateDesk);
    let asked = json!({ "rows": ["item", "loan"] });
    let mut references = References::default();
    let (refused, read, shown) = library.call(&mut references, Tool::ReportParts, &asked);
    assert!(!refused && shown.is_none(), "{read}");
    let expected = json!([
        {
            "rows": "item",
            "one_is": "Exemplar",
            "fields": {
                "id": ["O campo id", "choice"],
                "price": ["O campo price", "amount"],
                "collection": ["O campo collection", "choice"],
                "lost": ["O campo lost", "yes or no"],
            },
            "can_be_missing": ["price"],
            "choices": {
                "id": ["Sucursal do Cais", "Sede"],
                "collection": { "choices_in_the_list": 30 },
            },
            "leads_to": { "instance": ["O caminho instance", "instance"] },
            "lists": { "loans": ["O caminho loans", "loan"] },
        },
        { "rows": "loan", "needs_the_permission": Permission::OperateDesk.as_str() },
    ]);
    assert_eq!(read["made_of"], expected);
    for asked in [json!({ "rows": [] }), json!({ "rows": ["users"] })] {
        library.refused(Tool::ReportParts, &asked);
    }
}

#[test]
fn a_value_is_written_by_its_name_and_the_questions_stay_with_the_person() {
    let library = library();
    let mut asked = items(&json!({ "all": [
        { "where": { "field": "home_branch.id", "is": { "one_of": [
            { "named": "sede" }, { "named": "SUCURSAL DO CAIS" },
        ] } } },
        { "where": { "field": "price", "is": { "more": { "question": "price" } } } },
    ] }));
    asked["questions"] = json!([{ "name": "price", "title": "Mais caros que" }]);
    let (refused, read, shown) = library.new_report(&asked);
    assert!(!refused, "{read}");
    assert_eq!(read["asks_the_person"], json!(["Mais caros que"]));
    let shown = shown.unwrap();
    assert_eq!(shown.questions, ["Mais caros que"]);
    let written: Value = serde_json::from_str(&shown.definition).unwrap();
    let expected = json!({
        "version": 2,
        "entity": "item",
        "questions": [{ "name": "price", "title": "Mais caros que" }],
        "show": { "rows": { "columns": [{ "field": "barcode", "title": "Um título" }] } },
        "filter": { "all": [
            { "where": { "field": "home_branch.id", "is": { "one_of": [
                { "number": 9 }, { "number": 4 },
            ] } } },
            { "where": { "field": "price", "is": { "more": { "question": "price" } } } },
        ] },
    });
    assert_eq!(written, expected);
}

#[test]
fn what_is_not_a_report_of_this_account_returns_with_its_reason_and_leaves_no_card() {
    let mut library = library();
    library.may.remove(&Permission::SeePatrons);
    let place = |is: &Value| items(&json!({ "where": { "field": "home_branch.id", "is": is } }));
    let unknown = place(&json!({ "equal": { "named": "Filial do Porto" } }));
    let (refused, read, shown) = library.new_report(&unknown);
    assert!(refused && shown.is_none());
    let expected = json!({ "error": "values by name", "wrong": [{
        "named": "Filial do Porto", "problem": "not in the list",
        "choices": ["Sucursal do Cais", "Sede"], "choices_in_the_list": 2,
    }] });
    assert_eq!(read, expected);

    let price = json!({ "where": { "field": "price", "is": { "more": { "named": "Sede" } } } });
    let mut blank = items(&Value::Null);
    blank["title"] = json!(" ");
    let mut sql = items(&Value::Null);
    sql["sql"] = json!("SELECT 1");
    let mut patrons = items(&Value::Null);
    patrons["rows"] = json!("patron");
    patrons["show"]["rows"]["columns"][0]["field"] = json!("category");
    let mut unused = items(&Value::Null);
    unused["questions"] = json!([{ "name": "since" }]);
    let seventeen = vec![json!({ "named": "Sede" }); 17];
    let field = json!({ "where": { "field": "password", "is": "present" } });
    for (asked, reason) in [
        (items(&price), "no list of names"),
        (items(&field), "no field at password"),
        (
            place(&json!({ "one_of": seventeen })),
            "too many values by name",
        ),
        (blank, "the title"),
        (sql, "unknown field `sql`"),
        (patrons, Permission::SeePatrons.as_str()),
        (unused, "no filter uses the question since"),
    ] {
        let (refused, read, shown) = library.new_report(&asked);
        assert!(refused && shown.is_none(), "{reason}: {read}");
        assert!(read.to_string().contains(reason), "{reason}: {read}");
    }
}
