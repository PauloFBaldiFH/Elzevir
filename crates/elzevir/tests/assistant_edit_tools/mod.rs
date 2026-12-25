// SPDX-License-Identifier: GPL-3.0-or-later
//! What the assistant finds and prepares to edit a record, over a real database
//! (docs/specs/interface/assistant.md, sections 5.10 to 5.12). The store finds a heading by
//! its start only; the server puts the index of authorities before it.

use elzevir_app::assistant::{EditField, EditShown, Edited};
use elzevir_app::catalog::{
    AgentChange, InstanceChange, InstanceUpdate, SubjectUpdate, WorkChange,
};
use elzevir_app::editing::Edit;
use elzevir_domain::catalog::SubjectId;

use super::*;

/// "Varanda sem fim" as `r1`.
fn varanda(library: &Library, references: &mut References) -> InstanceId {
    let search = json!({ "conditions": [{ "text": "varanda" }] });
    let (_, read, _) = library.call(references, Tool::SearchCatalog, &search);
    assert_eq!(read["records"][0]["record"], "r1");
    references.record("r1").unwrap()
}

impl Library {
    fn prepared(&self, references: &mut References, tool: Tool, asked: &Value) -> EditShown {
        let (refused, read, shown) = self.call(references, tool, asked);
        assert!(!refused, "{read}");
        assert_eq!(read["changed_so_far"], 0);
        let Some(Shown::Edit(shown)) = shown else {
            panic!("no edit for the screen");
        };
        *shown
    }

    fn edit_of(&self, shown: &EditShown) -> Option<Edit> {
        shown
            .edit(&*self.store, &*self.store, editing(&self.store))
            .unwrap()
    }

    fn subjects(&self, instance: InstanceId) -> Vec<String> {
        let view = self.store.instance(instance).unwrap().unwrap();
        view.subjects.into_iter().map(|(_, name)| name).collect()
    }

    fn change(&self, instance: InstanceId, change: InstanceChange) {
        let row_version = self.store.instance(instance).unwrap().unwrap().version;
        let update = InstanceUpdate {
            instance,
            row_version,
            changes: vec![change],
        };
        submit(&self.store, Edit::Instance(update).into());
    }

    fn named(&self, references: &mut References, words: &str) -> Value {
        let (refused, read, shown) =
            self.call(references, Tool::FindSubjects, &json!({ "words": words }));
        assert!(!refused && shown.is_none(), "{read}");
        read["subjects"].clone()
    }
}

#[test]
fn an_edit_shows_before_and_after_and_holds_while_its_fields_are_the_same() {
    let library = library();
    let mut references = References::default();
    let instance = varanda(&library, &mut references);
    let before = library.store.instance(instance).unwrap();
    let asked = json!({ "record": "r1", "changes": [
        { "field": "publisher", "value": "  Editora\n Buriti " },
        { "field": "edition", "value": "2. ed." },
        // It is this one already.
        { "field": "date", "value": "1946" },
    ] });
    let (_, read, _) = library.call(&mut references, Tool::PrepareEdit, &asked);
    assert_eq!(
        read["fields"],
        json!([
            { "field": "publisher", "now": "Editora Igarapé", "after": "Editora Buriti" },
            { "field": "edition", "now": null, "after": "2. ed." },
        ])
    );
    assert_eq!(read["editions_that_show_it"], 1);
    let shown = library.prepared(&mut references, Tool::PrepareEdit, &asked);
    assert!(!shown.of_work());
    assert_eq!(library.store.instance(instance).unwrap(), before);

    // Another field changed in the meantime, which the card did not show.
    library.change(instance, InstanceChange::Series(Some("Rios".into())));
    let edit = library.edit_of(&shown).expect("still as shown");
    submit(&library.store, edit.into());
    let after = library.store.instance(instance).unwrap().unwrap();
    assert_eq!(after.publisher.as_deref(), Some("Editora Buriti"));
    assert_eq!(after.series.as_deref(), Some("Rios"));
    // One of the fields it showed is another now.
    assert!(library.edit_of(&shown).is_none());
}

#[test]
fn a_change_of_the_work_says_and_keeps_how_many_editions_show_it() {
    let library = library();
    let mut references = References::default();
    let instance = varanda(&library, &mut references);
    let asked = json!({ "record": "r1", "changes": [
        { "field": "summary", "value": "" },
        { "field": "work_title", "value": "Varanda" },
        { "field": "classification", "value": "581" },
    ] });
    let shown = library.prepared(&mut references, Tool::PrepareEdit, &asked);
    assert!(shown.of_work());
    let Edited::Fields(changes) = &shown.edited else {
        panic!("fields");
    };
    let summary = &changes[0];
    assert_eq!((summary.field, &summary.after), (EditField::Summary, &None));
    assert_eq!(summary.before.as_deref(), Some(INJECTED));
    let Some(Edit::Work(update)) = library.edit_of(&shown) else {
        panic!("an edit of the work");
    };
    assert!(
        update
            .changes
            .contains(&WorkChange::Title("Varanda".into()))
    );

    // One more edition than the card said.
    let edition = NewInstanceOfWork {
        work: shown.work,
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
    assert!(library.edit_of(&shown).is_none());
    let (_, read, _) = library.call(&mut references, Tool::PrepareEdit, &asked);
    assert_eq!(read["editions_that_show_it"], 2);
    let shown = library.prepared(&mut references, Tool::PrepareEdit, &asked);
    submit(&library.store, library.edit_of(&shown).unwrap().into());
    let view = library.store.instance(instance).unwrap().unwrap();
    assert_eq!((view.summary, view.work_title.as_str()), (None, "Varanda"));
}

#[test]
fn an_edit_that_does_not_fit_returns_to_the_model_with_the_reason() {
    let library = library();
    let mut references = References::default();
    varanda(&library, &mut references);
    let one = |field: &str, value: &str| json!({ "field": field, "value": value });
    for changes in [
        json!([]),
        json!(vec![one("date", "2000"); 6]),
        json!([one("date", "2000"), one("date", "2001")]),
        json!([one("date", "2000"), one("summary", "Um rio.")]),
        json!([one("title", " ")]),
        json!([one("date", "1946")]),
        json!([one("publisher", &"a".repeat(501))]),
        json!([one("summary", &"a".repeat(4_001))]),
        json!([one("opac_hidden", "true")]),
        json!([one("subjects", "Rios")]),
        json!([{ "field": "date", "value": "2000", "confirm": true }]),
    ] {
        let asked = json!({ "record": "r1", "changes": changes });
        let (refused, read, shown) = library.call(&mut references, Tool::PrepareEdit, &asked);
        assert!(refused && shown.is_none(), "{asked}: {read}");
        assert!(read["error"].is_string(), "{read}");
    }
    let asked = json!({ "record": "r9", "changes": [one("date", "2000")] });
    assert!(library.call(&mut references, Tool::PrepareEdit, &asked).0);
}

#[test]
fn only_a_subject_the_library_has_can_be_added() {
    let library = library();
    let mut references = References::default();
    let instance = varanda(&library, &mut references);
    let found = library.named(&mut references, "educa");
    assert_eq!(
        found,
        json!([{ "subject": "a1", "heading": "Educação", "names": "topic",
                 "thesaurus": found[0]["thesaurus"], "works": 2, "sources": [] }])
    );
    library.named(&mut references, "bot");
    assert_eq!(library.named(&mut references, "astronomia"), json!([]));
    for words in ["", "a", &"a".repeat(201)] {
        library.refused(Tool::FindSubjects, &json!({ "words": words }));
    }
    for subjects in [
        json!([]),
        json!(["Educação"]),
        json!(["r1"]),
        json!(["a9"]),
        // The work has it.
        json!(["a2"]),
        json!(vec!["a1"; 6]),
    ] {
        let asked = json!({ "record": "r1", "subjects": subjects });
        let (refused, read, shown) = library.call(&mut references, Tool::PrepareSubjects, &asked);
        assert!(refused && shown.is_none(), "{asked}: {read}");
    }

    let asked = json!({ "record": "r1", "subjects": ["a2", "a1", "a1"] });
    let shown = library.prepared(&mut references, Tool::PrepareSubjects, &asked);
    let Edited::Subjects { added, existing } = &shown.edited else {
        panic!("subjects");
    };
    assert_eq!((added.len(), existing.len()), (1, 1));
    assert_eq!(library.subjects(instance), ["Botânica"]);
    submit(&library.store, library.edit_of(&shown).unwrap().into());
    assert_eq!(library.subjects(instance), ["Botânica", "Educação"]);
    // The link is to the authority that was there, and not to another of the same name.
    let found = library.named(&mut references, "educa");
    assert_eq!(
        (found.as_array().unwrap().len(), &found[0]["works"]),
        (1, &json!(3))
    );
    // The list of the work is another now.
    assert!(library.edit_of(&shown).is_none());
}

#[test]
fn a_subject_renamed_after_it_was_shown_is_not_added() {
    let library = library();
    let mut references = References::default();
    varanda(&library, &mut references);
    library.named(&mut references, "educa");
    let asked = json!({ "record": "r1", "subjects": ["a1"] });
    let shown = library.prepared(&mut references, Tool::PrepareSubjects, &asked);
    let Edited::Subjects { added, .. } = &shown.edited else {
        panic!("subjects");
    };
    let (subject, row_version): (SubjectId, i64) = (added[0].id, added[0].version);
    let rename = SubjectUpdate {
        subject,
        row_version,
        changes: vec![AgentChange::Heading("Ensino".to_owned())],
        works: None,
    };
    submit(
        &library.store,
        CatalogCommand::UpdateSubject(Box::new(rename)),
    );
    assert!(library.edit_of(&shown).is_none());
}
