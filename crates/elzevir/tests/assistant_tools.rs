// SPDX-License-Identifier: GPL-3.0-or-later
//! The tools of the assistant over a real database and a real index, with a fictional
//! catalog (docs/specs/interface/assistant.md, sections 5.2 to 5.8 and 5.10 to 5.19).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

mod assistant_deposit_tools;
mod assistant_edit_tools;
mod assistant_name_tools;
mod assistant_report_tools;
mod fictional_catalog;
mod files_desk;

use std::collections::BTreeSet;
use std::sync::Arc;

use elzevir_app::advanced_search::Mode;
use elzevir_app::assistant::guide::{
    DeskCount, DeskCounts, Opening, Place, ScreenEntry, SystemGuide, Topic, TopicKind,
};
use elzevir_app::assistant::tools::{Tool, Toolbox};
use elzevir_app::assistant::{
    Call, DepositSide, EditSide, ItemSide, References, ReportSide, SearchShown, Shown,
};
use elzevir_app::catalog::{CatalogCommand, CatalogReader as _, NewInstance, NewInstanceOfWork};
use elzevir_app::repository::Operator;
use elzevir_app::search::Sort;
use elzevir_app::staff::{Permission, StaffId, StaffIdentity};
use elzevir_domain::catalog::InstanceId;
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use fictional_catalog::{BOOKS, INJECTED, stock, submit};
use files_desk::files_desk;
use serde_json::{Value, json};

/// Two screens and two things to explain.
struct Registries;

impl SystemGuide for Registries {
    fn screens(&self) -> Vec<ScreenEntry> {
        let screen = |name: &str, word: &str, opening| ScreenEntry {
            name: name.to_owned(),
            area: "Administration".to_owned(),
            words: vec![word.to_owned()],
            keys: vec![("Alt+Q".to_owned(), "Opens it".to_owned())],
            opening,
        };
        vec![
            screen("Calendário", "feriado", Opening::Open(calendar())),
            screen(
                "Contas da equipe",
                "feriado",
                Opening::Closed(vec!["Contas".to_owned()]),
            ),
            screen("Etiquetas", "imprimir", Opening::Closed(Vec::new())),
        ]
    }

    fn deposit(&self, instance: InstanceId) -> Place {
        Place {
            href: format!("/deposit-of/{}", instance.0),
            ..calendar()
        }
    }

    fn desk(&self) -> DeskCounts {
        DeskCounts {
            branch: Some("Sucursal do Cais".to_owned()),
            counts: vec![DeskCount {
                text: "Nenhuma reserva para separar".to_owned(),
                count: 0,
                list: calendar(),
            }],
            ..DeskCounts::default()
        }
    }

    fn topics(&self) -> Vec<Topic> {
        let topic = |kind, name: &str, now: Option<&str>, opening| Topic {
            kind,
            name: name.to_owned(),
            words: vec!["empréstimo".to_owned()],
            text: format!("O que é {name}."),
            now: now.map(str::to_owned),
            opening,
        };
        vec![
            topic(TopicKind::Term, "devolução", None, None),
            topic(
                TopicKind::Choice,
                "Cobrar na devolução?",
                Some("Sim"),
                Some(Opening::Open(calendar())),
            ),
        ]
    }
}

fn calendar() -> Place {
    Place {
        name: "Calendário".to_owned(),
        area: "Administration".to_owned(),
        href: "/equipe/admin/calendario".to_owned(),
    }
}

struct Library {
    _dir: tempfile::TempDir,
    store: Arc<ElzevirStore>,
    index: TantivyIndex,
    /// Whether the operator may open the hold queues.
    sees_holds: bool,
    /// Whether the library keeps digital files.
    keeps_files: bool,
    /// Whether the library has the Report Studio.
    has_studio: bool,
    /// What the operator is permitted.
    may: BTreeSet<Permission>,
}

const fn editing(store: &ElzevirStore) -> EditSide<'_> {
    EditSide {
        records: store,
        suggestions: store,
        authorities: store,
    }
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let index = stock(dir.path(), &store, &BOOKS);
    Library {
        _dir: dir,
        store: Arc::new(store),
        index,
        sees_holds: true,
        keeps_files: true,
        has_studio: true,
        may: [
            Permission::ReportStudio,
            Permission::OperateDesk,
            Permission::SeePatrons,
        ]
        .into(),
    }
}

/// Somebody who catalogues.
fn operator() -> Operator {
    let identity = StaffIdentity {
        id: StaffId(1),
        login: "fictional".to_owned(),
        permissions: [Permission::StaffInterface, Permission::Cataloguing].into(),
    };
    Operator::try_from(&identity).unwrap()
}

impl Library {
    /// Runs one call: whether it was refused, what the model reads, what the screen gets.
    fn call(
        &self,
        references: &mut References,
        tool: Tool,
        arguments: &Value,
    ) -> (bool, Value, Option<Shown>) {
        let files = files_desk(&self.store);
        let tools = Toolbox {
            today: jiff::civil::date(2026, 12, 1),
            index: &self.index,
            catalog: &*self.store,
            listing: &*self.store,
            guide: &Registries,
            patrons: None,
            items: Some(ItemSide {
                loans: &*self.store,
                sees_holds: self.sees_holds,
            }),
            editing: editing(&self.store),
            deposits: self.keeps_files.then(|| DepositSide {
                desk: &*files,
                actor: operator(),
            }),
            reports: self.has_studio.then_some(ReportSide {
                shelf: &assistant_report_tools::Shelf,
                today: jiff::civil::date(2026, 12, 24),
                permissions: &self.may,
            }),
        };
        let call = Call {
            id: "call-1".to_owned(),
            name: tool.name().to_owned(),
            arguments: arguments.as_object().unwrap().clone(),
        };
        let mut ran = tools.run(references, vec![call]).unwrap();
        let one = ran.pop().unwrap();
        assert_eq!((one.tool, one.output.call.as_str()), (tool, "call-1"));
        (
            one.output.refused,
            serde_json::from_str(&one.output.content).unwrap(),
            one.shown,
        )
    }

    /// The titles a search gives the model, with what the screen shows.
    fn titles(&self, arguments: &Value) -> (Vec<String>, SearchShown) {
        let (refused, read, shown) =
            self.call(&mut References::default(), Tool::SearchCatalog, arguments);
        assert!(!refused, "{read}");
        let Some(Shown::Search(shown)) = shown else {
            panic!("no search for the screen");
        };
        let titles: Vec<String> = read["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| one["title"].as_str().unwrap().to_owned())
            .collect();
        let on_screen: Vec<&String> = shown.records.iter().map(|one| &one.title).collect();
        assert_eq!(titles.iter().collect::<Vec<_>>(), on_screen);
        assert_eq!(read["total"], shown.total);
        (titles, shown)
    }

    fn refused(&self, tool: Tool, arguments: &Value) -> Value {
        let (refused, read, shown) = self.call(&mut References::default(), tool, arguments);
        assert!(refused && shown.is_none(), "{arguments}: {read}");
        read
    }
}

#[test]
fn a_search_joins_conditions_filters_years_and_order() {
    let library = library();
    let by_prado = json!([{ "field": "author", "text": "iolanda prado" }]);
    let (titles, shown) = library.titles(&json!({ "conditions": by_prado, "sort": "oldest" }));
    assert_eq!(titles, ["Varanda sem fim", "Endless porch"]);
    assert_eq!(shown.sort, Some(Sort::DateAsc));
    assert_eq!((shown.records[0].items, shown.records[0].available), (3, 2));
    for (arguments, expected) in [
        (
            json!({ "conditions": by_prado, "languages": ["ENG"] }),
            vec!["Endless porch"],
        ),
        (
            json!({ "conditions": by_prado, "available": true }),
            vec!["Varanda sem fim"],
        ),
        (
            json!({ "conditions": [
                { "text": "varanda" },
                { "text": "serra", "join": "or" },
                { "field": "subject", "text": "botânica", "join": "not" },
            ] }),
            vec!["Serra do sertão"],
        ),
        (
            json!({
                "conditions": [{ "field": "subject", "text": "educacao" }],
                "year_from": 2005, "year_to": 1990,
            }),
            vec!["Ponte de vidro"],
        ),
        (
            json!({ "branch": "sucursal do cais", "location": "fica" }),
            // As on the search screen, one Item may answer the branch and another the
            // location.
            vec!["Endless porch", "Varanda sem fim"],
        ),
        (
            json!({ "conditions": [{ "field": "subject", "text": "botânica", "join": "not" }],
                    "languages": ["por"], "sort": "newest" }),
            vec!["Ponte de vidro", "Serra do sertão"],
        ),
    ] {
        assert_eq!(library.titles(&arguments).0, expected, "{arguments}");
    }
}

#[test]
fn a_search_that_finds_nothing_tries_once_with_similar_spelling() {
    let library = library();
    let (titles, shown) = library.titles(&json!({ "conditions": [{ "text": "varamda" }] }));
    assert_eq!(titles, ["Varanda sem fim"]);
    assert!(shown.approximate);
    assert_eq!(shown.rows.first.mode, Mode::Approximate);
    let (titles, shown) = library.titles(&json!({ "conditions": [{ "text": "xilofone" }] }));
    assert!(titles.is_empty() && !shown.approximate);
    assert_eq!(shown.rows.first.mode, Mode::All);
}

#[test]
fn arguments_that_do_not_fit_return_to_the_model_with_the_reason() {
    let library = library();
    for arguments in [
        json!({}),
        json!({ "conditions": [] }),
        json!({ "conditions": [{ "text": "  " }] }),
        json!({ "conditions": [{ "text": "a".repeat(5_000) }] }),
        json!({ "conditions": [{ "text": "a", "field": "patron" }] }),
        json!({ "conditions": vec![json!({ "text": "a" }); 40] }),
        json!({ "sql": "SELECT * FROM patrons" }),
        json!({ "languages": ["português"] }),
        json!({ "conditions": [{ "text": "a" }], "page": 0 }),
        json!({ "conditions": [{ "text": "a" }], "page": -1 }),
        json!({ "year_from": 1 }),
        json!({ "year_from": 99_999 }),
    ] {
        assert!(library.refused(Tool::SearchCatalog, &arguments)["error"].is_string());
    }
    let read = library.refused(Tool::SearchCatalog, &json!({ "branch": "Matriz" }));
    assert_eq!(
        read["names"],
        json!(["Biblioteca Fictícia", "Sucursal do Cais"])
    );
}

#[test]
fn a_record_is_read_by_a_reference_of_the_conversation_only() {
    let library = library();
    let mut references = References::default();
    for unknown in ["r1", "1", "id:1", ""] {
        let read = json!({ "record": unknown });
        assert!(library.call(&mut references, Tool::ReadRecord, &read).0);
    }
    let search = json!({ "conditions": [{ "text": "varanda" }] });
    let (_, read, _) = library.call(&mut references, Tool::SearchCatalog, &search);
    assert_eq!(read["records"][0]["record"], "r1");
    let (refused, read, shown) = library.call(
        &mut references,
        Tool::ReadRecord,
        &json!({ "record": "r1" }),
    );
    assert!(!refused);
    assert_eq!(read["record"], "r1");
    assert_eq!(read["contributors"], json!(["Prado, Iolanda"]));
    assert_eq!(read["subjects"], json!(["Botânica"]));
    assert_eq!(read["publisher"], "Editora Igarapé");
    assert_eq!(read["items"], 3);
    assert_eq!(
        read["holdings"],
        json!([
            {
                "branch": "Biblioteca Fictícia", "location": "FICA",
                "call_number": "580 P896v", "state": "available", "items": 2, "next_due": null,
            },
            {
                "branch": "Sucursal do Cais", "location": "FICI",
                "call_number": "580 P896v", "state": "not_for_loan", "items": 1,
                "next_due": null,
            },
        ])
    );
    // What a record says stays data, in its own field and as it was written.
    assert_eq!(read["summary"], INJECTED);
    let Some(Shown::Record(shown)) = shown else {
        panic!("no record for the screen");
    };
    assert_eq!((shown.line.items, shown.line.available), (3, 2));
    assert_eq!(shown.holdings.len(), 2);
}

#[test]
fn an_item_is_read_by_its_barcode_and_the_queue_only_by_whoever_may_open_it() {
    let mut library = library();
    let mut references = References::default();
    for unknown in ["FIC99", "Varanda", "", &"9".repeat(65)] {
        let asked = json!({ "barcode": unknown });
        let (refused, read, shown) = library.call(&mut references, Tool::ItemSituation, &asked);
        assert!(refused && shown.is_none(), "{unknown}: {read}");
    }
    let asked = json!({ "barcode": " FIC00 " });
    let (refused, read, shown) = library.call(&mut references, Tool::ItemSituation, &asked);
    assert!(!refused, "{read}");
    assert_eq!(
        read,
        json!({
            "record": "r1", "title": read["title"], "date": read["date"], "can_be_lent": true,
            "statuses": [], "due": null, "home_branch": "Biblioteca Fictícia",
            "branch_where_it_is": "Biblioteca Fictícia", "location": "FICA",
            "call_number": read["call_number"], "holds_in_queue": { "of_the_title": 0 },
        })
    );
    let Some(Shown::Record(shown)) = shown else {
        panic!("no record for the screen");
    };
    // The card counts the title's Items and shows the one that was asked for.
    assert_eq!(read["title"], shown.line.title);
    assert!(shown.line.items > 1);
    assert_eq!(shown.holdings.iter().map(|one| one.items).sum::<usize>(), 1);

    library.sees_holds = false;
    let (_, read, _) = library.call(&mut references, Tool::ItemSituation, &asked);
    assert!(read["holds_in_queue"]["of_the_title"].is_null(), "{read}");
    assert!(read["holds_in_queue"]["not_shown"].is_string(), "{read}");
}

#[test]
fn a_counter_of_zero_is_an_answer_with_its_list() {
    let library = library();
    let mut references = References::default();
    let (refused, read, _) = library.call(&mut references, Tool::DeskCounts, &json!({}));
    assert!(!refused);
    assert_eq!(
        read,
        json!({
            "branch": "Sucursal do Cais", "incomplete": false,
            "counters": [
                { "text": "Nenhuma reserva para separar", "count": 0, "name": "Calendário", "reference": "s1" },
            ],
        })
    );
    assert_eq!(references.place("s1"), Some(&calendar()));
    let extra = json!({ "branch": "outra" });
    assert!(library.call(&mut references, Tool::DeskCounts, &extra).0);
}

#[test]
fn the_other_editions_get_references_too() {
    let library = library();
    let mut references = References::default();
    let search = json!({ "conditions": [{ "text": "ponte de vidro" }] });
    let (_, _, shown) = library.call(&mut references, Tool::SearchCatalog, &search);
    let Some(Shown::Search(shown)) = shown else {
        panic!("no search");
    };
    let instance: InstanceId = shown.records[0].instance;
    let work = library.store.instance(instance).unwrap().unwrap().work;
    submit(
        &library.store,
        CatalogCommand::AddInstance(Box::new(NewInstanceOfWork {
            work,
            instance: NewInstance {
                title: "Ponte de vidro".to_owned(),
                edition: Some("2. ed.".to_owned()),
                date: Some("2010".to_owned()),
                ..NewInstance::default()
            },
            source: None,
        })),
    );
    let (_, read, _) = library.call(
        &mut references,
        Tool::ReadRecord,
        &json!({ "record": "r1" }),
    );
    assert_eq!(read["other_editions"], 1);
    assert_eq!(read["editions"][0]["record"], "r2");
    assert_eq!(read["editions"][0]["edition"], "2. ed.");
    let (refused, read, _) = library.call(
        &mut references,
        Tool::ReadRecord,
        &json!({ "record": "r2" }),
    );
    assert!(!refused);
    assert_eq!(read["date"], "2010");
}

#[test]
fn a_screen_is_found_by_any_of_its_words_and_named_without_its_address() {
    let library = library();
    let mut references = References::default();
    let (refused, read, shown) = library.call(
        &mut references,
        Tool::FindScreen,
        &json!({ "text": "Feriados" }),
    );
    assert!(!refused && shown.is_none());
    let keys = json!({ "Alt+Q": "Opens it" });
    assert_eq!(
        read,
        json!({ "screens": [
            { "name": "Calendário", "area": "Administration", "keys": keys, "reference": "s1" },
            { "name": "Contas da equipe", "area": "Administration", "keys": keys,
              "needs_permission": ["Contas"] },
        ] })
    );
    assert_eq!(references.place("s1"), Some(&calendar()));

    let every = json!({ "Administration": ["Calendário", "Contas da equipe", "Etiquetas"] });
    for asked in [json!({}), json!({ "text": "acquisitions" })] {
        let (_, read, _) = library.call(&mut references, Tool::FindScreen, &asked);
        assert_eq!(read, json!({ "screens": [], "every_name": every }));
    }
    let (_, read, _) = library.call(
        &mut references,
        Tool::FindScreen,
        &json!({ "text": "etiqueta" }),
    );
    assert_eq!(read["screens"][0]["open"], false);
    for wrong in [
        json!({ "text": "a".repeat(101) }),
        json!({ "text": "a", "screen": 1 }),
    ] {
        let (refused, _, _) = library.call(&mut references, Tool::FindScreen, &wrong);
        assert!(refused, "{wrong}");
    }
}

#[test]
fn an_explanation_has_the_choice_before_the_term() {
    let library = library();
    let mut references = References::default();
    let (refused, read, _) = library.call(
        &mut references,
        Tool::Explain,
        &json!({ "text": "devoluções" }),
    );
    assert!(!refused);
    assert_eq!(
        read,
        json!({ "found": [
            { "what": "choice of the library", "name": "Cobrar na devolução?",
              "text": "O que é Cobrar na devolução?.", "in_force": "Sim", "reference": "s1" },
            { "what": "term", "name": "devolução", "text": "O que é devolução." },
        ] })
    );
    let (_, read, _) = library.call(&mut references, Tool::Explain, &json!({ "text": "xyz" }));
    assert_eq!(
        read["every_name"],
        json!({ "choice of the library": ["Cobrar na devolução?"], "term": ["devolução"] })
    );
}
