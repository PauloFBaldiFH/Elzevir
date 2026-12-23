// SPDX-License-Identifier: GPL-3.0-or-later
//! The search-only terms of an authority on the real store
//! (docs/specs/catalog/authorities.md, items 56 to 64). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::catalog::{
    AgentChange, AgentUpdate, CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal,
    NewContribution, NewInstance, NewRecord, NewSubject, RecordItems, SubjectUpdate,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::import::authority::koha::{
    KohaAuthorityBatch, KohaAuthorityRow, koha_authorities,
};
use elzevir_app::suggestions::AuthoritySuggestions;
use elzevir_domain::catalog::{AgentId, AgentKind, InstanceId, SubjectId, SubjectKind};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

#[path = "authority_search_terms/own_identifiers.rs"]
mod own_identifiers;

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        Self { _dir: dir, store }
    }

    fn submit(&self, command: WriteCommand) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        self.store.submit(command).unwrap().wait()
    }

    /// A record of one contributor and one subject.
    fn add(&self, title: &str, author: &str, topic: &str) -> InstanceId {
        let record = NewRecord {
            work_title: title.to_owned(),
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
                role: Some("aut".to_owned()),
                role_term: None,
                primary: true,
                name_parts: Vec::new(),
                identifiers: Vec::new(),
                authority: None,
            }],
            subjects: vec![NewSubject {
                kind: SubjectKind::Topic,
                heading: topic.to_owned(),
                thesaurus: Some("lcsh".to_owned()),
                uncontrolled: false,
                subdivisions: Vec::new(),
                name_parts: Vec::new(),
                identifiers: Vec::new(),
                authority: None,
            }],
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: title.to_owned(),
                ..NewInstance::default()
            },
        };
        match self.submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record,
        )))) {
            Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) => instance,
            other => panic!("{other:?}"),
        }
    }

    fn id(&self, sql: &'static str, heading: &str) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [heading], |row| row.get(0)))
            .unwrap()
    }

    fn agent(&self, heading: &str) -> AgentId {
        AgentId(self.id("SELECT id FROM agents WHERE heading = ?1", heading))
    }

    fn subject(&self, heading: &str) -> SubjectId {
        SubjectId(self.id("SELECT id FROM subjects WHERE heading = ?1", heading))
    }

    fn edit_agent(
        &self,
        agent: AgentId,
        changes: Vec<AgentChange>,
    ) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        let row_version = self.store.agent(agent).unwrap().unwrap().version;
        self.submit(WriteCommand::Catalog(CatalogCommand::UpdateAgent(
            Box::new(AgentUpdate {
                agent,
                row_version,
                changes,
                works: None,
            }),
        )))
    }

    fn edit_subject(
        &self,
        subject: SubjectId,
        changes: Vec<AgentChange>,
    ) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        let row_version = self.store.subject(subject).unwrap().unwrap().version;
        self.submit(WriteCommand::Catalog(CatalogCommand::UpdateSubject(
            Box::new(SubjectUpdate {
                subject,
                row_version,
                changes,
                works: None,
            }),
        )))
    }

    fn agent_terms(&self, agent: AgentId) -> Vec<String> {
        self.store.agent(agent).unwrap().unwrap().search_terms
    }

    fn subject_terms(&self, subject: SubjectId) -> Vec<String> {
        self.store.subject(subject).unwrap().unwrap().search_terms
    }
}

fn terms(terms: &[&str]) -> Vec<AgentChange> {
    vec![AgentChange::SearchTerms(
        terms.iter().map(|&term| term.to_owned()).collect(),
    )]
}

fn refusal(result: Result<WriteOutput, CommandFailed<WriteRefusal>>) -> CatalogRefusal {
    match result {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => refusal,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_terms_of_an_authority_reach_the_search_and_no_list_of_names() {
    let library = Library::new();
    let instance = library.add("Quintal", "Ribeiro, Lia", "Literatura infantojuvenil");
    let topic = library.subject("Literatura infantojuvenil");
    let before = library.store.instance(instance).unwrap().unwrap();
    library
        .edit_subject(topic, terms(&["criança", "livro para criança"]))
        .unwrap();
    assert_eq!(
        library.subject_terms(topic),
        ["criança", "livro para criança"]
    );
    let after = library.store.instance(instance).unwrap().unwrap();
    // The record is indexed again (item 58), with the terms beside the variant forms.
    assert!(after.version > before.version);
    assert_eq!(after.subject_variants, ["criança", "livro para criança"]);
    assert_eq!(after.subjects, before.subjects);
    // Neither the suggestions of the editor nor the variant forms have them.
    assert!(
        AuthoritySuggestions::subjects(&library.store, "crian", 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        library.id(
            "SELECT count(*) FROM subject_variants WHERE heading <> ?1",
            ""
        ),
        0
    );
    // An empty list takes them away.
    library.edit_subject(topic, terms(&[])).unwrap();
    assert!(library.subject_terms(topic).is_empty());
    let cleared = library.store.instance(instance).unwrap().unwrap();
    assert!(cleared.subject_variants.is_empty());
}

#[test]
fn a_term_that_is_a_name_of_the_authority_is_refused_and_nothing_is_stored() {
    let library = Library::new();
    library.add("Quintal", "Ribeiro, Lia", "Hortas");
    let author = library.agent("Ribeiro, Lia");
    library.edit_agent(author, terms(&["Lili"])).unwrap();
    let version = library.store.agent(author).unwrap().unwrap().version;
    assert_eq!(
        refusal(library.edit_agent(author, terms(&["Lili", "RIBEIRO, LÍA"]))),
        CatalogRefusal::SearchTermIsAName {
            term: "RIBEIRO, LÍA".to_owned(),
            name: "Ribeiro, Lia".to_owned(),
        }
    );
    assert_eq!(library.agent_terms(author), ["Lili"]);
    assert_eq!(
        library.store.agent(author).unwrap().unwrap().version,
        version
    );
    // A term that becomes the heading is a name from then on (item 60).
    library
        .edit_agent(
            author,
            vec![
                AgentChange::SearchTerms(vec!["Lili".to_owned(), "Ribeirinho".to_owned()]),
                AgentChange::Heading("Lili".to_owned()),
            ],
        )
        .unwrap();
    assert_eq!(library.agent_terms(author), ["Ribeirinho"]);
    // The old heading stays as a variant form, so it is a name too, unless the library
    // chose not to keep it (items 46 and 60).
    assert_eq!(
        refusal(library.edit_agent(author, terms(&["ribeiro, lia"]))),
        CatalogRefusal::SearchTermIsAName {
            term: "ribeiro, lia".to_owned(),
            name: "Ribeiro, Lia".to_owned(),
        }
    );
    library
        .edit_agent(
            author,
            vec![
                AgentChange::Heading("Ribeiro, Lia Maria".to_owned()),
                AgentChange::DropOldForm(true),
                AgentChange::SearchTerms(vec!["Lili".to_owned()]),
            ],
        )
        .unwrap();
    assert_eq!(library.agent_terms(author), ["Lili"]);
}

#[test]
fn a_merge_keeps_the_terms_of_both_without_the_names_of_the_kept_one() {
    let library = Library::new();
    let first = library.add("Quintal", "Ribeyro, Lia", "Hortas");
    library.add("Pomar", "Ribeiro, Lia", "Pomares");
    let (removed, kept) = (library.agent("Ribeyro, Lia"), library.agent("Ribeiro, Lia"));
    library
        .edit_agent(removed, terms(&["Lili", "Lia do quintal"]))
        .unwrap();
    // The heading of the one removed becomes a variant form, so it is no longer a term.
    library
        .edit_agent(kept, terms(&["Ribeyro, Lia", "lili"]))
        .unwrap();
    let version = |agent| library.store.agent(agent).unwrap().unwrap().version;
    library
        .submit(WriteCommand::Catalog(CatalogCommand::MergeAuthorities(
            Box::new(AuthorityMerge {
                pair: MergedPair::Agents {
                    from: removed,
                    into: kept,
                },
                from_version: version(removed),
                into_version: version(kept),
            }),
        )))
        .unwrap();
    assert_eq!(library.agent_terms(kept), ["lili", "Lia do quintal"]);
    let view = library.store.instance(first).unwrap().unwrap();
    assert_eq!(
        view.contributor_variants,
        ["Ribeyro, Lia", "Lia do quintal", "lili"]
    );
}

#[test]
fn an_agent_and_a_subject_of_one_record_have_the_same_terms() {
    let library = Library::new();
    let row = KohaAuthorityRow {
        authid: 4,
        xml: Some(
            b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
              <record xmlns=\"http://www.loc.gov/MARC21/slim\">\
              <leader>00000nz  a2200000n  4500</leader>\
              <controlfield tag=\"001\">4</controlfield>\
              <datafield tag=\"100\" ind1=\"1\" ind2=\" \">\
              <subfield code=\"a\">Nogueira, Iara</subfield></datafield>\
              <datafield tag=\"400\" ind1=\"1\" ind2=\" \">\
              <subfield code=\"a\">Nogueira, I. M.</subfield></datafield></record>"
                .to_vec(),
        ),
    };
    let plan = koha_authorities(&[row], Some("XX-Lib"));
    library
        .submit(WriteCommand::MigrateKohaAuthorities(Box::new(
            KohaAuthorityBatch::Records {
                origin: "koha".into(),
                units: plan.units,
            },
        )))
        .unwrap();
    let (agent, subject) = (
        library.agent("Nogueira, Iara"),
        library.subject("Nogueira, Iara"),
    );
    library.edit_agent(agent, terms(&["Iarinha"])).unwrap();
    assert_eq!(library.subject_terms(subject), ["Iarinha"]);
    library
        .edit_subject(subject, terms(&["A poeta do rio"]))
        .unwrap();
    assert_eq!(library.agent_terms(agent), ["A poeta do rio"]);
    // A form of the authority record finds it already, so it is a name too (item 59).
    assert_eq!(
        refusal(library.edit_subject(subject, terms(&["nogueira, i. m."]))),
        CatalogRefusal::SearchTermIsAName {
            term: "nogueira, i. m.".to_owned(),
            name: "Nogueira, I. M.".to_owned(),
        }
    );
    assert_eq!(library.subject_terms(subject), ["A poeta do rio"]);
}
