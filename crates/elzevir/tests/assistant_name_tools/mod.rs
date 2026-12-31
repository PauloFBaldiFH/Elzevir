// SPDX-License-Identifier: GPL-3.0-or-later
//! What the assistant finds and prepares to correct the name of an authority, over a real
//! database (docs/specs/interface/assistant.md, sections 5.13 and 5.14).

use elzevir_app::assistant::NameShown;
use elzevir_app::catalog::{AgentChange, AgentUpdate};
use elzevir_app::editing::Edit;

use super::*;

impl Library {
    fn names(&self, references: &mut References, words: &str) -> Value {
        let (refused, read, shown) =
            self.call(references, Tool::FindNames, &json!({ "words": words }));
        assert!(!refused && shown.is_none(), "{read}");
        read["names"].clone()
    }

    fn correction(&self, references: &mut References, heading: &str) -> (Value, NameShown) {
        let asked = json!({ "name": "a1", "heading": heading });
        let (refused, read, shown) = self.call(references, Tool::PrepareNameCorrection, &asked);
        assert!(!refused, "{read}");
        let Some(Shown::Name(shown)) = shown else {
            panic!("no correction for the screen");
        };
        (read, *shown)
    }

    fn author(&self) -> String {
        let view = self.store.instance(InstanceId(1)).unwrap().unwrap();
        view.contributors[0].name.clone()
    }
}

#[test]
fn a_name_is_corrected_in_every_work_and_only_as_it_was_shown() {
    let library = library();
    let mut references = References::default();
    let found = library.names(&mut references, "prado");
    assert_eq!(
        found,
        json!([{ "name": "a1", "heading": "Prado, Iolanda", "names": "person",
                 "works": 2, "sources": [] }])
    );
    assert_eq!(library.names(&mut references, "quixote"), json!([]));

    let (read, shown) = library.correction(&mut references, "  Prado,\n Yolanda ");
    assert_eq!(
        read,
        json!({ "name": "a1", "names": "person", "now": "Prado, Iolanda",
                "after": "Prado, Yolanda", "works_that_change": 2,
                "records_that_change": 2, "changed_so_far": 0 })
    );
    assert_eq!(library.author(), "Prado, Iolanda");
    assert_eq!(shown.impact.sample.len(), 2);

    let edit = shown
        .edit(&*library.store)
        .unwrap()
        .expect("still as shown");
    let Edit::Agent(update) = &edit else {
        panic!("an edit of the contributor");
    };
    assert_eq!(update.works, Some(2));
    submit(&library.store, edit.into());
    assert_eq!(library.author(), "Prado, Yolanda");
    // Its name is another now.
    assert!(shown.edit(&*library.store).unwrap().is_none());
    let (_, read, _) = library.call(
        &mut references,
        Tool::PrepareNameCorrection,
        &json!({ "name": "a1", "heading": "Prado, Yolanda" }),
    );
    assert_eq!(read["error"], "it already has this name");
}

#[test]
fn a_correction_that_does_not_fit_returns_to_the_model_with_the_reason() {
    let library = library();
    let mut references = References::default();
    library.names(&mut references, "prado");
    let subjects = json!({ "words": "educa" });
    library.call(&mut references, Tool::FindSubjects, &subjects);
    for (asked, why) in [
        (json!({ "name": "a1", "heading": " " }), "empty"),
        (
            json!({ "name": "a1", "heading": "a".repeat(2_001) }),
            "too long",
        ),
        (json!({ "name": "a9", "heading": "Prado, I." }), "reference"),
        (
            json!({ "name": "Prado", "heading": "Prado, I." }),
            "reference",
        ),
        // Two that exist are joined by a merge, and not by a name.
        (
            json!({ "name": "a1", "heading": "Nogueira, Caetano" }),
            "merge",
        ),
        (json!({ "name": "a2", "heading": "Botânica" }), "merge"),
        (
            json!({ "name": "a1", "heading": "Prado, I.", "drop": true }),
            "arguments",
        ),
    ] {
        let (refused, read, shown) =
            library.call(&mut references, Tool::PrepareNameCorrection, &asked);
        assert!(refused && shown.is_none(), "{asked}: {read}");
        assert!(read["error"].as_str().unwrap().contains(why), "{read}");
    }
}

#[test]
fn a_correction_that_reaches_more_than_it_showed_is_not_done() {
    let library = library();
    let mut references = References::default();
    library.names(&mut references, "prado");
    let (_, shown) = library.correction(&mut references, "Prado, Yolanda");
    let edition = NewInstanceOfWork {
        work: library.store.instance(InstanceId(1)).unwrap().unwrap().work,
        instance: NewInstance {
            title: "Varanda sem fim".to_owned(),
            ..NewInstance::default()
        },
        source: None,
    };
    submit(
        &library.store,
        CatalogCommand::AddInstance(Box::new(edition)),
    );
    assert!(shown.edit(&*library.store).unwrap().is_none());

    // What else changes of the authority does not stop it.
    let (read, shown) = library.correction(&mut references, "Prado, Yolanda");
    assert_eq!(read["records_that_change"], 3);
    let Some(Edit::Agent(edit)) = shown.edit(&*library.store).unwrap() else {
        panic!("an edit of the contributor");
    };
    let terms = AgentUpdate {
        changes: vec![AgentChange::SearchTerms(vec!["Ioiô".to_owned()])],
        works: None,
        ..*edit
    };
    submit(&library.store, CatalogCommand::UpdateAgent(Box::new(terms)));
    submit(
        &library.store,
        shown.edit(&*library.store).unwrap().unwrap().into(),
    );
    assert_eq!(library.author(), "Prado, Yolanda");
}
