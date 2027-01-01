// SPDX-License-Identifier: GPL-3.0-or-later
//! Who contributed to one edition alone, on the real store (docs/specs/catalog/
//! authorities.md, items 90 to 97): an agent only an edition names goes through renaming,
//! merging, undoing, unlinking, the lists of unused ones, deleting and the exports.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_impact::ImpactScope;
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::{AuthorityUnlink, LinkedAuthority, UnlinkedEdition};
use elzevir_app::authority_unmerge::UndoAuthorityMerge;
use elzevir_app::authority_unused::{AuthorityDeletion, DeletedAuthority};
use elzevir_app::block_deletion::{BlockDeletion, BlockVersion};
use elzevir_app::catalog::{
    AgentChange, AgentUpdate, AuthorityLink, AuthorityRole, CatalogCommand, CatalogOutput,
    CatalogRefusal, NewContribution, NewInstance, NewInstanceOfWork, NewRecord, RecordItems,
    WorkAuthority,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::cords::{Block, CordEnd, CordReader, Relation};
use elzevir_app::export::{ExportOptions, RecordFormat, left_out_of};
use elzevir_app::listing::{CatalogListing, FamilyHead};
use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf};
use elzevir_app::record_bin::RestoreDeletion;
use elzevir_app::record_merge::{Decision, InstanceMerge, ReadInstance, Side, UndoMerge};
use elzevir_app::undo::{InstancePart, UndoSave};
use elzevir_domain::catalog::{AgentId, AgentKind, AuthorityLinkKind, InstanceId, WorkId};
use elzevir_domain::statement::{Description, EntityKind, EntityRef};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const TRANSLATOR: &str = "Ramos, Ana";

/// A Work by Assis with two editions.
struct World {
    store: ElzevirStore,
    work: WorkId,
    first: InstanceId,
    second: InstanceId,
    _dir: tempfile::TempDir,
}

fn contribution(heading: &str, role: &str, primary: bool) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: heading.to_owned(),
        role: Some(role.to_owned()),
        role_term: None,
        primary,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let edition = |date: &str| NewInstance {
        title: "Dom Casmurro".to_owned(),
        date: Some(date.to_owned()),
        ..NewInstance::default()
    };
    let record = NewRecord {
        work_title: "Dom Casmurro".to_owned(),
        work_description: Description::default(),
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions: vec![contribution("Assis, Machado de", "aut", true)],
        subjects: Vec::new(),
        items: RecordItems::default(),
        source: None,
        instance: edition("1899"),
    };
    let run = |command| store.submit(WriteCommand::Catalog(command)).unwrap().wait();
    let added = run(CatalogCommand::AddRecord(Box::new(record)));
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { work, instance, .. })) = added else {
        panic!("{added:?}")
    };
    let added = run(CatalogCommand::AddInstance(Box::new(NewInstanceOfWork {
        work,
        instance: edition("2020"),
        source: None,
    })));
    let Ok(WriteOutput::Catalog(CatalogOutput::InstanceAdded {
        instance: second, ..
    })) = added
    else {
        panic!("{added:?}")
    };
    World {
        store,
        work,
        first: instance,
        second,
        _dir: dir,
    }
}

impl World {
    fn submit(&self, command: CatalogCommand) -> Result<CatalogOutput, CatalogRefusal> {
        match self
            .store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
        {
            Ok(WriteOutput::Catalog(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn run(&self, command: CatalogCommand) -> CatalogOutput {
        self.submit(command).unwrap()
    }

    fn link_to(
        &self,
        instance: InstanceId,
        heading: &str,
        relator: &str,
    ) -> Result<CatalogOutput, CatalogRefusal> {
        self.submit(CatalogCommand::LinkAuthority(Box::new(WorkAuthority {
            work: self.work,
            role: AuthorityRole::EditionContribution {
                instance,
                kind: AgentKind::Person,
                heading: heading.to_owned(),
                relator: Some(relator.to_owned()),
                identifier: Some("http://viaf.org/viaf/1".to_owned()),
            },
        })))
    }

    /// The translator of the second edition.
    fn translator(&self) -> AgentId {
        self.link_to(self.second, TRANSLATOR, "trl").unwrap();
        self.agent(TRANSLATOR)
    }

    fn number(&self, sql: &str, id: i64) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [id], |row| row.get(0)))
            .unwrap()
    }

    fn agent(&self, heading: &str) -> AgentId {
        self.store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT id FROM agents WHERE heading = ?1",
                    [heading],
                    |row| row.get(0).map(AgentId),
                )
            })
            .unwrap()
    }

    fn version(&self, instance: InstanceId) -> i64 {
        self.number(
            "SELECT row_version FROM instances WHERE id = ?1",
            instance.0,
        )
    }

    fn work_version(&self) -> i64 {
        self.number("SELECT row_version FROM works WHERE id = ?1", self.work.0)
    }

    fn agent_version(&self, agent: AgentId) -> i64 {
        self.number("SELECT row_version FROM agents WHERE id = ?1", agent.0)
    }

    fn last(&self) -> i64 {
        self.number("SELECT max(seq) FROM audit_log WHERE seq > ?1", 0)
    }

    /// Who contributed to `instance` alone, each with its roles, as the canvas shows them.
    fn named(&self, instance: InstanceId) -> Vec<(String, Vec<String>)> {
        let families = self.store.families(&[FamilyHead::Work(self.work)]).unwrap();
        families
            .iter()
            .flat_map(|family| &family.works)
            .flat_map(|work| &work.instances)
            .filter(|shown| shown.id == instance)
            .flat_map(|shown| &shown.agents)
            .map(|agent| (agent.heading.clone(), agent.roles.clone()))
            .collect()
    }

    fn rename(&self, agent: AgentId, heading: &str) {
        self.run(CatalogCommand::UpdateAgent(Box::new(AgentUpdate {
            agent,
            row_version: self.agent_version(agent),
            changes: vec![AgentChange::Heading(heading.to_owned())],
            works: Some(1),
        })));
    }

    fn merge(&self, from: AgentId, into: AgentId) {
        self.run(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair: MergedPair::Agents { from, into },
            from_version: self.agent_version(from),
            into_version: self.agent_version(into),
        })));
    }

    fn delete(&self, agent: AgentId) -> Result<CatalogOutput, CatalogRefusal> {
        let deletion = AuthorityDeletion::new(vec![DeletedAuthority {
            authority: LinkedAuthority::Agent(agent),
            version: self.agent_version(agent),
            heading: TRANSLATOR.to_owned(),
        }]);
        self.submit(CatalogCommand::DeleteAuthorities(Box::new(
            deletion.unwrap(),
        )))
    }
}

fn one(heading: &str) -> Vec<(String, Vec<String>)> {
    vec![(heading.to_owned(), vec!["trl".to_owned()])]
}

/// Items 90 to 92: the edition alone names it and gets a new version; the Work and the other
/// edition stay as they were.
#[test]
fn the_link_belongs_to_the_one_edition() {
    let world = world();
    let (first, second) = (world.version(world.first), world.version(world.second));
    let work = world.work_version();
    let linked = world.link_to(world.second, TRANSLATOR, "trl").unwrap();
    assert_eq!(
        linked,
        CatalogOutput::InstanceUpdated {
            instance: world.second,
            row_version: second + 1,
        }
    );
    assert_eq!(world.named(world.second), one(TRANSLATOR));
    assert!(world.named(world.first).is_empty());
    assert_eq!(world.version(world.first), first);
    assert_eq!(world.work_version(), work);
    // The Work still has its author alone.
    assert_eq!(
        world.number(
            "SELECT count(*) FROM contributions WHERE work_id = ?1",
            world.work.0
        ),
        1
    );

    assert!(matches!(
        world.link_to(world.second, TRANSLATOR, "trl"),
        Err(CatalogRefusal::AlreadyLinked(heading)) if heading == TRANSLATOR
    ));
    assert!(matches!(
        world.link_to(InstanceId(9999), TRANSLATOR, "trl"),
        Err(CatalogRefusal::UnknownInstance(InstanceId(9999)))
    ));
    // A second role is a second contribution of the same block.
    world.link_to(world.second, TRANSLATOR, "ill").unwrap();
    assert_eq!(
        world.named(world.second),
        vec![(
            TRANSLATOR.to_owned(),
            vec!["trl".to_owned(), "ill".to_owned()]
        )]
    );
}

/// Item 94: the reach counts its Work, and of the records only the edition.
#[test]
fn the_reach_and_the_lists_count_the_edition() {
    let world = world();
    let agent = world.translator();
    let authority = LinkedAuthority::Agent(agent);
    let impact = AuthorityReader::impact(&world.store, authority, ImpactScope::Correction).unwrap();
    let impact = impact.unwrap();
    assert_eq!((impact.works, impact.instances), (1, 1));
    let view = world.store.agent(agent).unwrap().unwrap();
    assert_eq!(view.identifiers.len(), 1);

    let works = world.store.works_of(authority).unwrap().unwrap();
    assert_eq!(works.total, 1);
    let work = &works.works.first().unwrap().work;
    assert!(!work.named);
    assert_eq!(work.editions.first().unwrap().instance, world.second);
    assert_eq!(work.editions.first().unwrap().roles, ["trl"]);
}

/// A new name reaches the edition, which gets a new version, and no other record.
#[test]
fn renaming_reaches_only_the_edition() {
    let world = world();
    let agent = world.translator();
    let (first, second) = (world.version(world.first), world.version(world.second));
    let work = world.work_version();
    world.rename(agent, "Ramos, Ana Maria");
    assert_eq!(world.named(world.second), one("Ramos, Ana Maria"));
    assert_eq!(world.version(world.second), second + 1);
    assert_eq!(world.version(world.first), first);
    assert_eq!(world.work_version(), work);
}

/// The one removed is named by an edition alone, and undoing gives the edition back to it.
#[test]
fn merging_moves_the_link_and_undoing_brings_it_back() {
    let world = world();
    let from = world.translator();
    world.link_to(world.first, "Ramos, A.", "trl").unwrap();
    let into = world.agent("Ramos, A.");
    world.merge(from, into);
    let merge = world.last();
    assert_eq!(world.named(world.second), one("Ramos, A."));
    assert_eq!(
        world.number("SELECT count(*) FROM agents WHERE id = ?1", from.0),
        0
    );

    world.run(CatalogCommand::UndoAuthorityMerge(UndoAuthorityMerge {
        merge,
        removed: LinkedAuthority::Agent(from),
    }));
    assert_eq!(world.named(world.second), one(TRANSLATOR));
    assert_eq!(world.named(world.first), one("Ramos, A."));
    // Its identifier came back with it.
    assert_eq!(
        world.number(
            "SELECT count(*) FROM instance_contribution_identifiers WHERE instance_id = ?1",
            world.second.0
        ),
        1
    );
}

/// An edition that names both keeps one contribution in each role.
#[test]
fn merging_two_of_the_same_edition_keeps_one_per_role() {
    let world = world();
    let from = world.translator();
    world.link_to(world.second, "Ramos, A.", "trl").unwrap();
    world.link_to(world.second, "Ramos, A.", "ill").unwrap();
    world.merge(from, world.agent("Ramos, A."));
    assert_eq!(
        world.named(world.second),
        vec![(
            "Ramos, A.".to_owned(),
            vec!["trl".to_owned(), "ill".to_owned()]
        )]
    );
    assert_eq!(
        world.number(
            "SELECT count(*) FROM instance_contributions WHERE instance_id = ?1",
            world.second.0
        ),
        2
    );
}

/// Items 94 and 95: it is not among the unused until the edition lets it go, and only then
/// can it be deleted.
#[test]
fn it_is_in_use_until_the_edition_is_unlinked() {
    let world = world();
    let agent = world.translator();
    assert!(world.delete(agent).is_err());
    assert_eq!(world.named(world.second), one(TRANSLATOR));

    let unlink = |version| {
        world.submit(CatalogCommand::UnlinkAuthority(Box::new(AuthorityUnlink {
            authority: LinkedAuthority::Agent(agent),
            works: Vec::new(),
            editions: vec![UnlinkedEdition {
                instance: world.second,
                version,
            }],
        })))
    };
    let version = world.version(world.second);
    assert!(matches!(
        unlink(version - 1),
        Err(CatalogRefusal::Stale { .. })
    ));
    assert_eq!(
        unlink(version).unwrap(),
        CatalogOutput::AuthorityUnlinked {
            works: Vec::new(),
            editions: vec![world.second],
        }
    );
    assert!(matches!(
        unlink(version + 1),
        Err(CatalogRefusal::NotLinked(work)) if work == world.work
    ));
    assert!(world.named(world.second).is_empty());
    world.delete(agent).unwrap();
}

/// Item 92: undoing the save takes the link away, and undoing that puts it back.
#[test]
fn undoing_the_save_takes_the_link_away() {
    let world = world();
    world.translator();
    let save = world.last();
    world.run(CatalogCommand::UndoSave(UndoSave { save }));
    assert!(world.named(world.second).is_empty());
    let save = world.last();
    world.run(CatalogCommand::UndoSave(UndoSave { save }));
    assert_eq!(world.named(world.second), one(TRANSLATOR));
}

/// Item 96: the bin keeps the contributors of each edition, renamed meanwhile or not.
#[test]
fn the_bin_gives_the_contributors_back() {
    let world = world();
    let agent = world.translator();
    let block = |entity, id| EntityRef { entity, id };
    let read = [world.first, world.second].map(|id| BlockVersion {
        block: block(EntityKind::Instance, id.0),
        version: world.version(id),
    });
    let work = BlockVersion {
        block: block(EntityKind::Work, world.work.0),
        version: world.work_version(),
    };
    world.run(CatalogCommand::DeleteBlock(BlockDeletion {
        block: work.block,
        read: std::iter::once(work).chain(read).collect(),
        with_items: false,
        emptied: None,
    }));
    let deletion = world.last();
    world.run(CatalogCommand::UpdateAgent(Box::new(AgentUpdate {
        agent,
        row_version: world.agent_version(agent),
        changes: vec![AgentChange::Heading("Ramos, Ana Maria".to_owned())],
        works: None,
    })));
    world.run(CatalogCommand::RestoreDeletion(RestoreDeletion {
        deletion,
        records: true,
    }));
    assert_eq!(world.named(world.second), one("Ramos, Ana Maria"));
}

/// Merging two editions keeps the contributors of both, and undoing parts them again.
#[test]
fn merging_two_editions_keeps_who_contributed_to_each() {
    let world = world();
    world.translator();
    world.link_to(world.first, "Lima, Rui", "ill").unwrap();
    let read = |id| ReadInstance {
        id,
        version: world.version(id),
    };
    world.run(CatalogCommand::MergeInstances(InstanceMerge {
        kept: read(world.first),
        absorbed: read(world.second),
        decisions: vec![Decision {
            part: InstancePart::Date,
            side: Side::Kept,
        }],
        emptied: None,
    }));
    let merge = world.number("SELECT max(id) FROM operation_batches WHERE id > ?1", 0);
    let rui = ("Lima, Rui".to_owned(), vec!["ill".to_owned()]);
    let mut both = vec![rui.clone()];
    both.extend(one(TRANSLATOR));
    assert_eq!(world.named(world.first), both);

    world.run(CatalogCommand::UndoMerge(UndoMerge {
        batch: elzevir_domain::catalog::BatchId(merge),
    }));
    assert_eq!(world.named(world.first), vec![rui]);
    assert_eq!(world.named(world.second), one(TRANSLATOR));
}

/// Item 93: the lines of the edition and of the authority tell each other.
#[test]
fn the_edition_and_the_authority_list_their_line() {
    let world = world();
    let agent = world.translator();
    let list = |block| world.store.cords(block, 0, 20).unwrap().unwrap().cords;
    let of_edition = list(Block::Instance(world.second));
    let line = of_edition
        .iter()
        .find(|cord| cord.relation == Relation::Contribution)
        .unwrap();
    assert_eq!(line.roles, ["trl"]);
    assert!(matches!(&line.to, CordEnd::Agent(..)));
    let of_agent = list(Block::Agent(agent));
    assert_eq!(of_agent.len(), 1);
    let line = of_agent.first().unwrap();
    assert_eq!(line.relation, Relation::ContributesTo);
    assert_eq!(line.roles, ["trl"]);
    assert!(line.contribution.is_none());
}

/// Item 97: BIBFRAME has it under the Instance; MARC does not have it yet, and says so.
#[test]
fn bibframe_has_it_under_the_instance_and_marc_tells_that_it_stays() {
    let world = world();
    world.translator();
    let base = IriBase::new("https://example.org");
    let turtle = |instance| {
        export_rdf(&world.store, instance, RdfFormat::Turtle, &base)
            .unwrap()
            .unwrap()
    };
    assert!(turtle(world.second).contains(TRANSLATOR));
    assert!(!turtle(world.first).contains(TRANSLATOR));

    let left = |instance| {
        let limits = ExportOptions::default().limits;
        left_out_of(&world.store, instance, RecordFormat::Marc21, &limits)
            .unwrap()
            .unwrap()
            .edition_contributions
    };
    assert!(left(world.first).is_empty());
    let left = left(world.second);
    let kept = left.first().unwrap();
    assert_eq!(kept.heading, TRANSLATOR);
    assert_eq!(
        kept.identifiers,
        vec![AuthorityLink {
            kind: AuthorityLinkKind::AuthorityRecord,
            value: "http://viaf.org/viaf/1".to_owned(),
        }]
    );
}
