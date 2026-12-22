// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing the last save of a Hub, a Work or an Instance (docs/specs/catalog/undo.md).

use elzevir_app::authority_in_work::NameInWork;
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::{LinkedAuthority, UnlinkedWork};
use elzevir_app::catalog::{
    AgentChange, AgentUpdate, CatalogCommand, CatalogOutput, CatalogRefusal, ClassChoice,
    InstanceChange, InstanceUpdate, NewContribution, NewIdentifier, NewNote, NewSubject,
    NewWorkRelation, StatementReader, TitleStart, WorkChange, WorkUpdate,
};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::entity_image::EntityImage;
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::record_bin::Unfit;
use elzevir_app::undo::{Left, LeftWhy, Parts, UndoRefusal, UndoSave, Undone, parts};
use elzevir_domain::catalog::{
    AgentId, AgentKind, IdentifierKind, InstanceId, NoteKind, SubjectId, SubjectKind, WorkId,
    WorkRelationKind,
};
use elzevir_domain::statement::{EntityKind, EntityRef, Statement, Value};
use elzevir_store::CommandFailed;

use crate::library::{Answer, Library, at};

impl Library {
    /// The audit entry of the last command.
    pub(crate) fn last(&self) -> i64 {
        self.number_of("SELECT max(seq) FROM audit_log")
    }

    pub(crate) fn try_undo(&self, save: i64) -> Answer {
        self.run(CatalogCommand::UndoSave(UndoSave { save }))
    }

    pub(crate) fn undo(&self, save: i64) -> Undone {
        let output = self.try_undo(save).unwrap();
        let CatalogOutput::Undone(undone) = output else {
            panic!("expected the undoing, got {output:?}")
        };
        undone
    }

    /// The images of a block before and after its last save.
    pub(crate) fn last_save(&self, block: EntityRef) -> (EntityImage, EntityImage) {
        let kind = match block.entity {
            EntityKind::Hub => 1,
            EntityKind::Work => 2,
            EntityKind::Instance => 3,
            EntityKind::Item => 4,
        };
        self.connection()
            .query_row(
                "SELECT before, after FROM last_saves WHERE entity_kind = ?1 AND entity_id = ?2",
                [kind, block.id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .map(|(before, after)| {
                (
                    EntityImage::decode(&before).unwrap(),
                    EntityImage::decode(&after).unwrap(),
                )
            })
            .unwrap()
    }

    pub(crate) fn version(&self, table: &str, id: i64) -> i64 {
        self.number_of(&format!("SELECT row_version FROM {table} WHERE id = {id}"))
    }

    pub(crate) fn edit_work(&self, changes: Vec<WorkChange>) -> i64 {
        let work = self.full.work;
        self.run(CatalogCommand::UpdateWork(Box::new(WorkUpdate {
            work: WorkId(work),
            row_version: self.version("works", work),
            changes,
        })))
        .unwrap();
        self.last()
    }

    fn edit_instance(&self, changes: Vec<InstanceChange>) -> i64 {
        let instance = self.full.instance;
        self.run(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance: InstanceId(instance),
            row_version: self.version("instances", instance),
            changes,
        })))
        .unwrap();
        self.last()
    }

    pub(crate) fn queued(&self, instance: i64) -> i64 {
        self.number_of(&format!(
            "SELECT count(*) FROM effect_outbox
             WHERE kind = 'catalog.reindex_instance' AND payload LIKE '%{instance}%'"
        ))
    }
}

/// Why an undoing was refused.
pub(crate) fn refusal(answer: Answer) -> UndoRefusal {
    match answer {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::Undo(refusal)))) => {
            refusal
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

pub(crate) fn contribution(heading: &str) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: heading.to_owned(),
        role: Some("ill".to_owned()),
        role_term: None,
        primary: false,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

pub(crate) fn topic(heading: &str) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Topic,
        heading: heading.to_owned(),
        thesaurus: None,
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn note(text: &str) -> Statement {
    Statement {
        property: "credits".to_owned(),
        value: Value::Literal {
            text: text.to_owned(),
            language: None,
        },
    }
}

#[test]
fn every_part_of_a_work_goes_back_and_undoing_again_gives_the_change_back() {
    let library = Library::new();
    let full = library.full;
    let work = at(EntityKind::Work, full.work);
    let save = library.edit_work(vec![
        WorkChange::Title("Outro título".to_owned()),
        WorkChange::Classes(vec![ClassChoice {
            class: "Cartography".to_owned(),
        }]),
        WorkChange::Classification {
            number: Some("001".to_owned()),
            scheme: Some("udc".to_owned()),
        },
        WorkChange::Summary(None),
        WorkChange::Audience(None),
        WorkChange::Languages(vec!["spa".to_owned()]),
        WorkChange::Contributions(vec![contribution("Outra, Pessoa")]),
        WorkChange::Subjects(vec![topic("Outro assunto -- Cidade Fictícia")]),
        WorkChange::Relations(vec![NewWorkRelation {
            work: WorkId(full.other_work),
            kind: WorkRelationKind::TranslationOf,
        }]),
    ]);
    let (was, changed) = library.last_save(work);
    let Some(Parts::Work(all)) = parts(&was, &changed) else {
        panic!("expected the parts of a Work")
    };
    assert_eq!(all.len(), 9, "the edit touches every part: {all:?}");
    let version = library.version("works", full.work);
    let record = library.version("instances", full.instance);
    let queued = library.queued(full.instance);

    let undone = library.undo(save);
    assert_eq!(undone.blocks, [work]);
    assert_eq!(undone.unfit, []);
    assert_eq!(undone.left, []);
    let undoing = library.last();
    let (_, now) = library.last_save(work);
    assert!(parts(&was, &now).unwrap().is_empty(), "{now:?}");
    // A new version, seen by whoever shows the record.
    assert_eq!(library.version("works", full.work), version + 1);
    assert_eq!(library.version("instances", full.instance), record + 1);
    assert_eq!(library.queued(full.instance), queued + 1);

    // The History shows both, the newest first.
    let history: Vec<Change> = library
        .store
        .history(work, 2)
        .unwrap()
        .into_iter()
        .map(|logged| entry(logged).change)
        .collect();
    assert_eq!(history[0], Change::Undone);
    assert!(matches!(&history[1], Change::Edited(parts) if parts.len() == 9));

    // Undoing the undoing.
    library.undo(undoing);
    let (_, again) = library.last_save(work);
    assert!(parts(&changed, &again).unwrap().is_empty(), "{again:?}");
}

#[test]
fn every_part_of_an_instance_goes_back() {
    let library = Library::new();
    let full = library.full;
    let instance = at(EntityKind::Instance, full.instance);
    let hidden = library.number_of(&format!(
        "SELECT opac_hidden FROM instances WHERE id = {}",
        full.instance
    )) == 1;
    let keys = "SELECT group_concat(rule || key, '|') FROM
                (SELECT rule, key FROM match_keys WHERE instance_id = {instance} ORDER BY rule, key)";
    let read_keys = || -> String {
        library
            .connection()
            .query_row(&library.numbered(keys), [], |row| row.get(0))
            .unwrap()
    };
    let keys_before = read_keys();
    let some = |text: &str| Some(text.to_owned());
    let save = library.edit_instance(vec![
        InstanceChange::Title("Outro título".to_owned()),
        InstanceChange::Edition(some("9. ed.")),
        InstanceChange::Place(some("Outra Cidade")),
        InstanceChange::Publisher(some("Outra Editora")),
        InstanceChange::Date(some("1999")),
        InstanceChange::Extent(some("9 p.")),
        InstanceChange::Series(some("Outra série")),
        InstanceChange::OpacHidden(!hidden),
        InstanceChange::Identifiers(vec![NewIdentifier {
            kind: IdentifierKind::Issn,
            value: "1234-5679".to_owned(),
            qualifier: None,
        }]),
        InstanceChange::Notes(vec![NewNote {
            kind: NoteKind::General,
            text: "Outra nota".to_owned(),
            visibility: None,
        }]),
        InstanceChange::Statements {
            property: "credits".to_owned(),
            statements: vec![note("outros créditos")],
        },
    ]);
    let (was, changed) = library.last_save(instance);
    let Some(Parts::Instance(all)) = parts(&was, &changed) else {
        panic!("expected the parts of an Instance")
    };
    assert_eq!(all.len(), 11, "the edit touches every part: {all:?}");
    assert_ne!(read_keys(), keys_before);

    let undone = library.undo(save);
    assert_eq!(undone.blocks, [instance]);
    assert_eq!(undone.unfit, []);
    let (_, now) = library.last_save(instance);
    assert!(parts(&was, &now).unwrap().is_empty(), "{now:?}");
    // The keys an import matches by follow the identifiers.
    assert_eq!(read_keys(), keys_before);
}

/// Writing a title forgets that its source record said "O registro" starts with an article.
#[test]
fn a_title_goes_back_with_its_initial_article() {
    let library = Library::new();
    let (work, instance) = (library.full.work, library.full.instance);
    let counted = |table: &str, id: i64| {
        library.number_of(&format!(
            "SELECT coalesce(nonsort, -1) FROM {table} WHERE id = {id}"
        ))
    };
    let filed = |key: &str| {
        library.number_of(&format!(
            "SELECT count(*) FROM works WHERE id = {work} AND sort_key LIKE '{key}%'"
        ))
    };
    assert_eq!((counted("works", work), filed("registro")), (2, 1));
    let save = library.edit_work(vec![WorkChange::Title("Outro".to_owned())]);
    assert_eq!((counted("works", work), filed("outro")), (-1, 1));
    library.undo(save);
    assert_eq!((counted("works", work), filed("registro")), (2, 1));

    // Whoever catalogues says it starts at "O": the Instance of the same title follows both ways.
    let save = library.edit_work(vec![WorkChange::TitleOrder(TitleStart::After(0))]);
    assert_eq!(filed("o registro"), 1);
    assert_eq!(counted("instances", instance), 0);
    library.undo(save);
    assert_eq!((counted("works", work), filed("registro")), (2, 1));
    assert_eq!(counted("instances", instance), 2);

    let save = library.edit_instance(vec![InstanceChange::Title("Outro".to_owned())]);
    assert_eq!(counted("instances", instance), -1);
    library.undo(save);
    assert_eq!(counted("instances", instance), 2);
}

#[test]
fn the_statements_of_a_hub_go_back() {
    let library = Library::new();
    let hub = at(EntityKind::Hub, library.full.hub);
    let before = library.store.statements(hub).unwrap();
    assert!(before.len() > 1, "{before:?}");
    library.describe(hub, before[..1].to_vec());
    let save = library.last();
    let version = library.version("hubs", hub.id);
    assert_eq!(library.undo(save).blocks, [hub]);
    assert_eq!(library.store.statements(hub).unwrap(), before);
    assert_eq!(library.version("hubs", hub.id), version + 1);
}

#[test]
fn a_later_save_or_another_command_keeps_the_block_as_it_is() {
    let library = Library::new();
    let full = library.full;
    let work = at(EntityKind::Work, full.work);
    let first = library.edit_work(vec![WorkChange::Summary(Some("primeiro".to_owned()))]);
    let second = library.edit_work(vec![WorkChange::Summary(Some("segundo".to_owned()))]);
    let version = library.version("works", full.work);
    let left = |by| {
        UndoRefusal::AllLeft(vec![Left {
            block: work,
            why: LeftWhy::Changed(by),
        }])
    };
    assert_eq!(refusal(library.try_undo(first)), left(Some(second)));

    // A merge is not a save, but it changes what the save wrote.
    let save = library.edit_work(vec![WorkChange::Contributions(vec![contribution(
        "Fictício, Autor",
    )])]);
    library
        .write("INSERT INTO agents (id, kind, heading) VALUES (500, 1, 'Fictício, Autor, 1950-');");
    let linked = library.number_of(&format!(
        "SELECT agent_id FROM contributions WHERE work_id = {}",
        full.work
    ));
    library
        .run(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair: MergedPair::Agents {
                from: AgentId(linked),
                into: AgentId(500),
            },
            from_version: library.version("agents", linked),
            into_version: library.version("agents", 500),
        })))
        .unwrap();
    assert_eq!(refusal(library.try_undo(save)), left(Some(library.last())));

    // Refusals wrote nothing.
    assert_eq!(library.version("works", full.work), version + 2);
    let missing = library.last() + 100;
    for not_a_save in [1, missing] {
        assert_eq!(
            refusal(library.try_undo(not_a_save)),
            UndoRefusal::NothingKept(not_a_save)
        );
    }
}

#[test]
fn an_authority_renamed_since_is_the_same_and_a_merged_one_is_the_one_that_stayed() {
    let library = Library::new();
    let agents = library.numbered(
        "SELECT group_concat(agent_id, '|') FROM
         (SELECT agent_id FROM contributions WHERE work_id = {work} ORDER BY position)",
    );
    let read = || -> String {
        library
            .connection()
            .query_row(&agents, [], |row| row.get(0))
            .unwrap()
    };
    let before = read();
    let save = library.edit_work(vec![WorkChange::Contributions(vec![contribution(
        "Outra, Pessoa",
    )])]);
    let author = library.number_of("SELECT id FROM agents WHERE heading = 'Fictício, Autor'");
    let new = library.number_of("SELECT id FROM agents WHERE heading = 'Outra, Pessoa'");
    for agent in [author, new] {
        library
            .run(CatalogCommand::UpdateAgent(Box::new(AgentUpdate {
                agent: AgentId(agent),
                row_version: library.version("agents", agent),
                changes: vec![AgentChange::Heading(format!("Renomeada, {agent}"))],
                works: None,
            })))
            .unwrap();
    }
    let undone = library.undo(save);
    assert_eq!(undone.unfit, []);
    assert_eq!(read(), before);

    // The change again, and its undoing once the author was merged into another.
    let save = library.edit_work(vec![WorkChange::Contributions(vec![contribution(
        "Terceira, Pessoa",
    )])]);
    library.write("INSERT INTO agents (id, kind, heading) VALUES (500, 1, 'Quem ficou');");
    library
        .run(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair: MergedPair::Agents {
                from: AgentId(author),
                into: AgentId(500),
            },
            from_version: library.version("agents", author),
            into_version: library.version("agents", 500),
        })))
        .unwrap();
    let undone = library.undo(save);
    assert_eq!(
        undone.unfit,
        [Unfit::AuthorityMerged {
            was: format!("Renomeada, {author}"),
            now: "Quem ficou".to_owned(),
        }]
    );
    assert_eq!(read(), before.replacen(&author.to_string(), "500", 1));
}

#[test]
fn a_name_corrected_in_one_work_goes_back_there() {
    let library = Library::new();
    let full = library.full;
    let work = at(EntityKind::Work, full.work);
    let subject =
        library.numbered("SELECT min(subject_id) FROM work_subjects WHERE work_id = {work}");
    let subject = library.number_of(&subject);
    let author = library.number_of("SELECT id FROM agents WHERE heading = 'Fictício, Autor'");
    for (authority, heading) in [
        (LinkedAuthority::Agent(AgentId(author)), "Outra, Pessoa"),
        (
            LinkedAuthority::Subject(SubjectId(subject)),
            "Outro assunto -- Cidade Fictícia",
        ),
    ] {
        library
            .run(CatalogCommand::NameInWork(Box::new(NameInWork {
                authority,
                work: UnlinkedWork {
                    work: WorkId(full.work),
                    version: library.version("works", full.work),
                },
                heading: heading.to_owned(),
            })))
            .unwrap();
        let (before, after) = library.last_save(work);
        assert!(!parts(&before, &after).unwrap().is_empty());
        assert_eq!(library.undo(library.last()).unfit, []);
        let (_, now) = library.last_save(work);
        assert!(parts(&before, &now).unwrap().is_empty(), "{now:?}");
    }
    // The person and the subject it created stay, as after any edit.
    let left = library.number_of(
        "SELECT (SELECT count(*) FROM agents WHERE heading = 'Outra, Pessoa')
              + (SELECT count(*) FROM subjects WHERE heading = 'Outro assunto -- Cidade Fictícia')",
    );
    assert_eq!(left, 2);
}

#[test]
fn a_save_that_changes_nothing_keeps_the_one_before_and_a_deletion_ends_it() {
    let library = Library::new();
    let full = library.full;
    let work = at(EntityKind::Work, full.work);
    let save = library.edit_work(vec![WorkChange::Summary(Some("novo".to_owned()))]);
    let repeated = library.edit_work(vec![WorkChange::Summary(Some("novo".to_owned()))]);
    assert_eq!(
        refusal(library.try_undo(repeated)),
        UndoRefusal::NothingKept(repeated)
    );
    assert_eq!(library.undo(save).blocks, [work]);
    let undoing = library.last();

    library.delete_full();
    assert_eq!(
        library.number_of(&library.numbered(
            "SELECT count(*) FROM last_saves
             WHERE (entity_kind = 2 AND entity_id = {work})
                OR (entity_kind = 3 AND entity_id = {instance})
                OR (entity_kind = 4 AND entity_id IN ({item}, {plain}))"
        )),
        0
    );
    assert_eq!(
        refusal(library.try_undo(undoing)),
        UndoRefusal::AllLeft(vec![Left {
            block: work,
            why: LeftWhy::Gone,
        }])
    );
    // Back from the bin, it has no change to undo.
    library.restore(at(EntityKind::Instance, full.instance));
    assert_eq!(
        refusal(library.try_undo(undoing)),
        UndoRefusal::NothingKept(undoing)
    );
}
