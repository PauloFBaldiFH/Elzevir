// SPDX-License-Identifier: GPL-3.0-or-later
//! Making an authority, and what the library writes of it, on the real store
//! (docs/specs/catalog/authorities.md, items 105 to 117). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::author_facts::FactKind;
use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_page::{
    AuthorityDescription, AuthorityNote, AuthorityPage, AuthorityText, NewAuthority,
};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unmerge::UndoAuthorityMerge;
use elzevir_app::authority_unused::{AuthorityDeletion, DeletedAuthority};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, NewContribution, NewInstance, NewRecord,
    RecordItems,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_domain::authority_note::AuthorityNoteKind;
use elzevir_domain::catalog::{AgentId, AgentKind, InstanceId, SubjectId, SubjectKind};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const NAME: &str = "Ramos, Ana";

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        Self { _dir: dir, store }
    }

    fn submit(&self, command: CatalogCommand) -> Result<CatalogOutput, CatalogRefusal> {
        let sent = self.store.submit(WriteCommand::Catalog(command)).unwrap();
        match sent.wait() {
            Ok(WriteOutput::Catalog(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn make(&self, new: NewAuthority) -> Result<LinkedAuthority, CatalogRefusal> {
        match self.submit(CatalogCommand::MakeAuthority(Box::new(new)))? {
            CatalogOutput::AuthorityWritten { authority, .. } => Ok(authority),
            other => panic!("{other:?}"),
        }
    }

    fn page(&self, authority: LinkedAuthority) -> Option<AuthorityPage> {
        self.store.authority_page(authority).unwrap()
    }

    fn describe(
        &self,
        authority: LinkedAuthority,
        heading: Option<&str>,
        text: AuthorityText,
    ) -> Result<i64, CatalogRefusal> {
        let description = AuthorityDescription {
            authority,
            version: self.page(authority).unwrap().version,
            heading: heading.map(str::to_owned),
            text,
        };
        match self.submit(CatalogCommand::DescribeAuthority(Box::new(description)))? {
            CatalogOutput::AuthorityWritten { row_version, .. } => Ok(row_version),
            other => panic!("{other:?}"),
        }
    }

    fn count(&self, sql: &str) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }

    /// A book by `author`.
    fn book(&self, author: &str) -> InstanceId {
        let record = NewRecord {
            work_title: "Obra".into(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: vec![NewContribution {
                kind: AgentKind::Person,
                heading: author.to_owned(),
                role: Some("aut".into()),
                role_term: None,
                primary: true,
                name_parts: Vec::new(),
                identifiers: Vec::new(),
                authority: None,
            }],
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Obra".into(),
                ..NewInstance::default()
            },
        };
        self.submit(CatalogCommand::AddRecord(Box::new(record)))
            .unwrap();
        InstanceId(self.count("SELECT max(id) FROM instances"))
    }
}

fn note(kind: AuthorityNoteKind, text: &str) -> AuthorityNote {
    AuthorityNote {
        kind,
        text: text.to_owned(),
    }
}

fn text(variants: &[&str], notes: Vec<AuthorityNote>) -> AuthorityText {
    AuthorityText {
        variants: variants.iter().map(|v| (*v).to_owned()).collect(),
        notes,
    }
}

fn new(kind: SubjectKind, heading: &str, text: AuthorityText) -> NewAuthority {
    NewAuthority {
        kind,
        heading: heading.to_owned(),
        thesaurus: None,
        text,
    }
}

fn written() -> AuthorityText {
    text(
        &["Ramos, A. M.", "Aninha"],
        vec![
            note(AuthorityNoteKind::Source, "Capa do livro fictício"),
            note(AuthorityNoteKind::Staff, "Conferir a data"),
            note(AuthorityNoteKind::Fact(FactKind::Occupation), "Ilustradora"),
        ],
    )
}

#[test]
fn an_authority_is_made_before_any_work_names_it_and_found_by_its_other_names() {
    let library = Library::new();
    let person = library
        .make(new(SubjectKind::Person, NAME, written()))
        .unwrap();
    assert!(matches!(person, LinkedAuthority::Agent(_)));
    let page = library.page(person).unwrap();
    assert_eq!(page.heading, NAME);
    assert_eq!(page.kind, SubjectKind::Person);
    assert_eq!(page.works, 0);
    assert_eq!(page.text, written());
    assert_eq!(page.record, None);
    // The record cataloged afterwards uses it, and makes no second one.
    library.book(NAME);
    assert_eq!(library.count("SELECT count(*) FROM agents"), 1);
    assert_eq!(library.page(person).unwrap().works, 1);

    let topic = NewAuthority {
        thesaurus: Some("lcsh".into()),
        ..new(
            SubjectKind::Topic,
            "Pontes",
            text(&["Viadutos"], Vec::new()),
        )
    };
    let made = library.make(topic.clone()).unwrap();
    assert_eq!(
        library.page(made).unwrap().thesaurus.as_deref(),
        Some("lcsh")
    );
    // The same name in the same thesaurus is the same authority.
    let LinkedAuthority::Subject(other) = made else {
        panic!("{made:?}")
    };
    assert_eq!(
        library.make(topic),
        Err(CatalogRefusal::SubjectHeadingTaken {
            heading: "Pontes".into(),
            other
        })
    );
    assert!(library.page(LinkedAuthority::Agent(AgentId(99))).is_none());
    assert!(
        library
            .page(LinkedAuthority::Subject(SubjectId(99)))
            .is_none()
    );
}

#[test]
fn a_save_replaces_what_the_library_wrote_and_counts_as_a_change_only_when_it_is_one() {
    let library = Library::new();
    library.book(NAME);
    let author = LinkedAuthority::Agent(AgentId(1));
    let before = library.page(author).unwrap().version;
    let records = "SELECT sum(row_version) FROM instances";
    let record_before = library.count(records);
    let version = library.describe(author, None, written()).unwrap();
    assert_eq!(version, before + 1);
    // The record's page shows facts of its author: it is drawn again.
    assert!(library.count(records) > record_before);
    let same = library.describe(author, None, written()).unwrap();
    assert_eq!(same, version);

    let less = text(&["Aninha"], Vec::new());
    library.describe(author, None, less.clone()).unwrap();
    assert_eq!(library.page(author).unwrap().text, less);
}

#[test]
fn a_refused_save_writes_nothing() {
    let library = Library::new();
    let person = library
        .make(new(SubjectKind::Person, NAME, written()))
        .unwrap();
    let other = library
        .make(new(
            SubjectKind::Person,
            "Prado, Lia",
            text(&[], Vec::new()),
        ))
        .unwrap();
    // Somebody else's name is no variant form of this one.
    assert_eq!(
        library.describe(person, None, text(&["Prado, Lia"], Vec::new())),
        Err(CatalogRefusal::VariantIsAnAuthority {
            heading: "Prado, Lia".into(),
            other
        })
    );
    // A name already taken, and a page somebody else saved over.
    assert!(matches!(
        library.describe(person, Some("Prado, Lia"), written()),
        Err(CatalogRefusal::AgentHeadingTaken { .. })
    ));
    let stale = AuthorityDescription {
        authority: person,
        version: 0,
        heading: None,
        text: text(&[], Vec::new()),
    };
    assert!(matches!(
        library.submit(CatalogCommand::DescribeAuthority(Box::new(stale))),
        Err(CatalogRefusal::Stale { read: 0, .. })
    ));
    assert_eq!(library.page(person).unwrap().text, written());

    // The name is corrected here only while no Work uses it.
    library
        .describe(person, Some("Ramos, Ana Maria"), written())
        .unwrap();
    let page = library.page(person).unwrap();
    assert_eq!(page.heading, "Ramos, Ana Maria");
    assert_eq!(page.text, written(), "the old name is no variant form");
    library.book("Ramos, Ana Maria");
    assert_eq!(
        library.describe(person, Some(NAME), written()),
        Err(CatalogRefusal::AuthorityInUse("Ramos, Ana Maria".into()))
    );
}

#[test]
fn a_merge_joins_the_notes_and_undoing_it_gives_each_its_own() {
    let library = Library::new();
    let (from, into) = (
        library
            .make(new(SubjectKind::Person, NAME, written()))
            .unwrap(),
        library
            .make(new(
                SubjectKind::Person,
                "Ramos, Ana Maria",
                text(
                    &[],
                    vec![note(AuthorityNoteKind::Source, "Capa do livro fictício")],
                ),
            ))
            .unwrap(),
    );
    let kept_before = library.page(into).unwrap().text;
    let (LinkedAuthority::Agent(from_id), LinkedAuthority::Agent(into_id)) = (from, into) else {
        panic!("two agents")
    };
    library
        .submit(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair: MergedPair::Agents {
                from: from_id,
                into: into_id,
            },
            from_version: library.page(from).unwrap().version,
            into_version: library.page(into).unwrap().version,
        })))
        .unwrap();
    assert!(library.page(from).is_none());
    let joined = library.page(into).unwrap().text;
    // A note both had is there once.
    assert_eq!(joined.notes, written().notes);
    assert_eq!(joined.variants, [NAME, "Ramos, A. M.", "Aninha"]);

    let merge = library.count("SELECT max(seq) FROM audit_log");
    library
        .submit(CatalogCommand::UndoAuthorityMerge(UndoAuthorityMerge {
            merge,
            removed: from,
        }))
        .unwrap();
    assert_eq!(library.page(from).unwrap().text, written());
    assert_eq!(library.page(into).unwrap().text, kept_before);
}

#[test]
fn deleting_an_unused_authority_takes_its_notes() {
    let library = Library::new();
    let person = library
        .make(new(SubjectKind::Person, NAME, written()))
        .unwrap();
    let deletion = AuthorityDeletion::new(vec![DeletedAuthority {
        authority: person,
        version: library.page(person).unwrap().version,
        heading: NAME.to_owned(),
    }])
    .unwrap();
    library
        .submit(CatalogCommand::DeleteAuthorities(Box::new(deletion)))
        .unwrap();
    assert_eq!(library.count("SELECT count(*) FROM agent_notes"), 0);
}

#[test]
fn readers_see_the_facts_and_never_the_staff_s_notes() {
    let library = Library::new();
    let book = library.book(NAME);
    library
        .describe(LinkedAuthority::Agent(AgentId(1)), None, written())
        .unwrap();
    let authors = library.store.author_facts(book).unwrap();
    let said: Vec<(FactKind, &str)> = authors
        .iter()
        .flat_map(|author| &author.facts)
        .map(|fact| (fact.kind, fact.text.as_str()))
        .collect();
    assert_eq!(said, [(FactKind::Occupation, "Ilustradora")]);
}

#[test]
fn a_reader_is_told_of_the_other_names_the_use_and_the_life_and_of_no_source() {
    let library = Library::new();
    let authority = LinkedAuthority::Agent(AgentId(1));
    library.book(NAME);
    let bare = library.store.public_authority(authority).unwrap().unwrap();
    assert_eq!(
        (bare.heading.as_str(), bare.variants.len(), bare.facts.len()),
        (NAME, 0, 0)
    );

    let mut told = written();
    told.notes.extend([
        note(AuthorityNoteKind::Scope, "Para a ilustradora"),
        note(AuthorityNoteKind::Biography, "Nasceu na serra."),
    ]);
    library.describe(authority, None, told).unwrap();
    let shown = library.store.public_authority(authority).unwrap().unwrap();
    assert_eq!(shown.kind, SubjectKind::Person);
    assert_eq!(shown.variants, ["Ramos, A. M.", "Aninha"]);
    assert_eq!(shown.scope, ["Para a ilustradora"]);
    let facts: Vec<_> = (shown.facts.iter())
        .map(|fact| (fact.kind, fact.text.as_str()))
        .collect();
    assert_eq!(
        facts,
        [
            (FactKind::History, "Nasceu na serra."),
            (FactKind::Occupation, "Ilustradora"),
        ]
    );
    let all = format!("{shown:?}");
    assert!(
        !all.contains("Capa do livro") && !all.contains("Conferir"),
        "{all}"
    );

    let unknown = LinkedAuthority::Agent(AgentId(99));
    assert_eq!(library.store.public_authority(unknown).unwrap(), None);
}
