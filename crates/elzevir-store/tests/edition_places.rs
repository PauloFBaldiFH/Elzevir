// SPDX-License-Identifier: GPL-3.0-or-later
//! Who published, printed or distributed one edition, and where, on the real store
//! (docs/specs/catalog/authorities.md, items 98 to 104): the authority stands beside the
//! text of the book, which never changes, and a place only an edition names goes through
//! renaming, merging, undoing, unlinking, deleting and the exports.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_impact::{ImpactRoleName, ImpactScope};
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::{AuthorityUnlink, LinkedAuthority, UnlinkedEdition};
use elzevir_app::authority_unmerge::UndoAuthorityMerge;
use elzevir_app::authority_unused::{AuthorityDeletion, DeletedAuthority};
use elzevir_app::block_deletion::{BlockDeletion, BlockVersion};
use elzevir_app::catalog::{
    AgentChange, AuthorityRole, CatalogCommand, CatalogOutput, CatalogRefusal, NewInstance,
    NewInstanceOfWork, NewRecord, SubjectUpdate, WorkAuthority,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::cords::{Block, CordReader, Relation};
use elzevir_app::export::{ExportOptions, RecordFormat, export_record, left_out_of};
use elzevir_app::listing::{CatalogListing, FamilyHead};
use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf};
use elzevir_app::record_bin::RestoreDeletion;
use elzevir_app::record_merge::{Decision, InstanceMerge, ReadInstance, Side, UndoMerge};
use elzevir_app::undo::{InstancePart, UndoSave};
use elzevir_domain::catalog::{AgentKind, BatchId, InstanceId, SubjectId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_marc::{Field, Limits, MarcReader, Record};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const PLACE: &str = "Exemplópolis (XX)";
const OTHER: &str = "Exemplópolis, XX";

/// A Work with two editions of the same text.
struct World {
    store: ElzevirStore,
    work: WorkId,
    first: InstanceId,
    second: InstanceId,
    _dir: tempfile::TempDir,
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
        place: Some("Exemplópolis ; Vila Nova".to_owned()),
        publisher: Some("Cia. do Exemplo".to_owned()),
        date: Some(date.to_owned()),
        ..NewInstance::default()
    };
    let run = |command| store.submit(WriteCommand::Catalog(command)).unwrap().wait();
    let added = run(CatalogCommand::AddRecord(Box::new(NewRecord {
        work_title: "Dom Casmurro".to_owned(),
        instance: edition("1899"),
        ..NewRecord::default()
    })));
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
        let command = WriteCommand::Catalog(command);
        match self.store.submit(command).unwrap().wait() {
            Ok(WriteOutput::Catalog(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn run(&self, command: CatalogCommand) -> CatalogOutput {
        self.submit(command).unwrap()
    }

    fn give(&self, role: AuthorityRole) -> Result<CatalogOutput, CatalogRefusal> {
        let work = self.work;
        self.submit(CatalogCommand::LinkAuthority(Box::new(WorkAuthority {
            work,
            role,
        })))
    }

    fn place_at(
        &self,
        instance: InstanceId,
        heading: &str,
    ) -> Result<CatalogOutput, CatalogRefusal> {
        self.give(AuthorityRole::PublicationPlace {
            instance,
            heading: heading.to_owned(),
            identifier: Some("(XX-Ex)sh1".to_owned()),
        })
    }

    /// The place of publication of the second edition.
    fn place(&self) -> SubjectId {
        self.place_at(self.second, PLACE).unwrap();
        self.subject(PLACE)
    }

    fn number(&self, sql: &str, id: i64) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [id], |row| row.get(0)))
            .unwrap()
    }

    fn subject(&self, heading: &str) -> SubjectId {
        const SQL: &str = "SELECT id FROM subjects WHERE heading = ?1";
        self.store
            .readers()
            .read(|c| c.query_row(SQL, [heading], |row| row.get(0).map(SubjectId)))
            .unwrap()
    }

    fn version(&self, instance: InstanceId) -> i64 {
        const SQL: &str = "SELECT row_version FROM instances WHERE id = ?1";
        self.number(SQL, instance.0)
    }

    fn work_version(&self) -> i64 {
        self.number("SELECT row_version FROM works WHERE id = ?1", self.work.0)
    }

    fn subject_version(&self, subject: SubjectId) -> i64 {
        self.number("SELECT row_version FROM subjects WHERE id = ?1", subject.0)
    }

    fn last(&self) -> i64 {
        self.number("SELECT max(seq) FROM audit_log WHERE seq > ?1", 0)
    }

    /// The places of publication of `instance`, as the canvas shows them.
    fn places(&self, instance: InstanceId) -> Vec<String> {
        let families = self.store.families(&[FamilyHead::Work(self.work)]).unwrap();
        families
            .iter()
            .flat_map(|family| &family.works)
            .flat_map(|work| &work.instances)
            .filter(|shown| shown.id == instance)
            .flat_map(|shown| &shown.places)
            .map(|place| place.heading.clone())
            .collect()
    }

    /// What the book says: its place and its publisher, as typed.
    fn stated(&self, instance: InstanceId) -> (Option<String>, Option<String>) {
        const SQL: &str = "SELECT place, publisher FROM instances WHERE id = ?1";
        self.store
            .readers()
            .read(|c| c.query_row(SQL, [instance.0], |row| Ok((row.get(0)?, row.get(1)?))))
            .unwrap()
    }

    fn rename(&self, subject: SubjectId, heading: &str) {
        self.run(CatalogCommand::UpdateSubject(Box::new(SubjectUpdate {
            subject,
            row_version: self.subject_version(subject),
            changes: vec![AgentChange::Heading(heading.to_owned())],
            works: None,
        })));
    }

    fn marc(&self, instance: InstanceId) -> Record {
        let limits = Limits::default();
        let bytes = export_record(&self.store, instance, RecordFormat::Marc21, &limits)
            .unwrap()
            .unwrap();
        let mut reader = MarcReader::new(bytes.as_slice(), Limits::default());
        Record::from_ref(&reader.next_record().unwrap().unwrap())
    }
}

/// The fields of `tag`, each as `$a text$4 code`.
fn fields(record: &Record, tag: &str) -> Vec<String> {
    record
        .fields
        .iter()
        .filter(|field| field.tag().to_string() == tag)
        .filter_map(|field| match field {
            Field::Data { subfields, .. } => Some(subfields),
            Field::Control { .. } => None,
        })
        .map(|subfields| {
            subfields
                .iter()
                .map(|part| {
                    let code = char::from(part.code);
                    format!("${code} {}", String::from_utf8_lossy(&part.value))
                })
                .collect::<Vec<_>>()
                .concat()
        })
        .collect()
}

/// Items 99 and 100: the link is the edition's, and what the book says stays as typed.
#[test]
fn the_link_stands_beside_the_text_of_the_book() {
    let world = world();
    let (stated, first) = (world.stated(world.second), world.version(world.first));
    let (second, work) = (world.version(world.second), world.work_version());
    assert_eq!(
        world.place_at(world.second, PLACE).unwrap(),
        CatalogOutput::InstanceUpdated {
            instance: world.second,
            row_version: second + 1,
        }
    );
    assert_eq!(world.places(world.second), [PLACE]);
    assert!(world.places(world.first).is_empty());
    assert_eq!(world.stated(world.second), stated);
    assert_eq!(
        (world.version(world.first), world.work_version()),
        (first, work)
    );
    assert!(matches!(
        world.place_at(world.second, PLACE),
        Err(CatalogRefusal::AlreadyLinked(heading)) if heading == PLACE
    ));
    assert!(matches!(
        world.place_at(InstanceId(9999), PLACE),
        Err(CatalogRefusal::UnknownInstance(InstanceId(9999)))
    ));
    world.place_at(world.second, "Vila Nova (XX)").unwrap();
    assert_eq!(world.places(world.second), [PLACE, "Vila Nova (XX)"]);

    world.rename(world.subject(PLACE), OTHER);
    assert_eq!(world.places(world.second), [OTHER, "Vila Nova (XX)"]);
    assert_eq!(world.stated(world.second), stated);
}

/// Item 101: the reach counts its Work, and of the records only the edition; its lines tell
/// each other.
#[test]
fn the_reach_and_the_lines_count_the_edition() {
    let world = world();
    let place = world.place();
    let authority = LinkedAuthority::Subject(place);
    let impact = AuthorityReader::impact(&world.store, authority, ImpactScope::Correction).unwrap();
    let impact = impact.unwrap();
    assert_eq!((impact.works, impact.instances), (1, 1));
    let roles: Vec<_> = impact.roles.iter().map(|role| &role.role).collect();
    assert_eq!(roles, [&ImpactRoleName::PlaceOfPublication]);
    let view = world.store.subject(place).unwrap().unwrap();
    assert_eq!((view.works, view.instances), (1, 1));
    assert_eq!(view.identifiers.len(), 1);

    let works = world.store.works_of(authority).unwrap().unwrap();
    let work = &works.works.first().unwrap().work;
    assert!(!work.named);
    assert_eq!(work.editions.first().unwrap().instance, world.second);

    let relations = |block| -> Vec<Relation> {
        let list = world.store.cords(block, 0, 20).unwrap().unwrap();
        list.cords.iter().map(|cord| cord.relation).collect()
    };
    assert!(relations(Block::Instance(world.second)).contains(&Relation::PublishedIn));
    assert_eq!(
        relations(Block::Subject(place)),
        [Relation::PlaceOfPublicationOf]
    );
}

/// A merge moves the link, once in an edition that names both, and undoing parts them.
#[test]
fn merging_moves_the_place_and_undoing_brings_it_back() {
    let world = world();
    let from = world.place();
    world.place_at(world.first, PLACE).unwrap();
    world.place_at(world.first, OTHER).unwrap();
    let into = world.subject(OTHER);
    world.run(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
        pair: MergedPair::Subjects { from, into },
        from_version: world.subject_version(from),
        into_version: world.subject_version(into),
    })));
    let merge = world.last();
    assert_eq!(world.places(world.second), [OTHER]);
    assert_eq!(world.places(world.first), [OTHER]);

    world.run(CatalogCommand::UndoAuthorityMerge(UndoAuthorityMerge {
        merge,
        removed: LinkedAuthority::Subject(from),
    }));
    assert_eq!(world.places(world.second), [PLACE]);
    assert_eq!(world.places(world.first), [PLACE, OTHER]);
    let kept = "SELECT count(*) FROM instance_place_identifiers WHERE instance_id = ?1";
    assert_eq!(world.number(kept, world.first.0), 2);
}

/// It is in use until the edition lets it go, and only then can it be deleted.
#[test]
fn it_is_in_use_until_the_edition_is_unlinked() {
    let world = world();
    let place = world.place();
    let delete = || {
        let deletion = AuthorityDeletion::new(vec![DeletedAuthority {
            authority: LinkedAuthority::Subject(place),
            version: world.subject_version(place),
            heading: PLACE.to_owned(),
        }]);
        world.submit(CatalogCommand::DeleteAuthorities(Box::new(
            deletion.unwrap(),
        )))
    };
    assert!(delete().is_err());
    let unlink = |version| {
        world.submit(CatalogCommand::UnlinkAuthority(Box::new(AuthorityUnlink {
            authority: LinkedAuthority::Subject(place),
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
    unlink(version).unwrap();
    assert!(matches!(
        unlink(version + 1),
        Err(CatalogRefusal::NotLinked(work)) if work == world.work
    ));
    assert!(world.places(world.second).is_empty());
    delete().unwrap();
}

/// Undoing the save takes the link away and puts it back; the bin and a merge of the two
/// editions keep it.
#[test]
fn undoing_the_bin_and_merging_keep_the_places() {
    let world = world();
    world.place();
    for left in [0, 1] {
        let save = world.last();
        world.run(CatalogCommand::UndoSave(UndoSave { save }));
        assert_eq!(world.places(world.second).len(), left);
    }

    world.place_at(world.first, OTHER).unwrap();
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
    let batch = world.number("SELECT max(id) FROM operation_batches WHERE id > ?1", 0);
    assert_eq!(world.places(world.first), [OTHER, PLACE]);
    world.run(CatalogCommand::UndoMerge(UndoMerge {
        batch: BatchId(batch),
    }));
    assert_eq!(world.places(world.first), [OTHER]);
    assert_eq!(world.places(world.second), [PLACE]);

    let block = |entity, id, version| BlockVersion {
        block: EntityRef { entity, id },
        version,
    };
    let work = block(EntityKind::Work, world.work.0, world.work_version());
    let editions =
        [world.first, world.second].map(|id| block(EntityKind::Instance, id.0, world.version(id)));
    world.run(CatalogCommand::DeleteBlock(BlockDeletion {
        block: work.block,
        read: std::iter::once(work).chain(editions).collect(),
        with_items: false,
        emptied: None,
    }));
    world.run(CatalogCommand::RestoreDeletion(RestoreDeletion {
        deletion: world.last(),
        records: true,
    }));
    assert_eq!(world.places(world.second), [PLACE]);
}

/// Items 98, 102 and 104: each link leaves in its own added entry, of that record alone,
/// and the publication in the words of the book.
#[test]
fn the_exports_have_each_link_beside_the_text() {
    let world = world();
    let before = fields(&world.marc(world.second), "264");
    world.place();
    for (relator, heading) in [
        ("pbl", "Companhia do Exemplo"),
        ("prt", "Gráfica do Exemplo"),
        ("dst", "Distribuidora do Exemplo"),
        ("bkd", "Capista do Exemplo"),
    ] {
        world
            .give(AuthorityRole::EditionContribution {
                instance: world.second,
                kind: AgentKind::Organization,
                heading: heading.to_owned(),
                relator: Some(relator.to_owned()),
                identifier: Some("(XX-Ex)n1".to_owned()),
            })
            .unwrap();
    }
    let record = world.marc(world.second);
    assert_eq!(
        fields(&record, "710"),
        [
            "$a Companhia do Exemplo$0 (XX-Ex)n1$4 pbl",
            "$a Gráfica do Exemplo$0 (XX-Ex)n1$4 prt",
            "$a Distribuidora do Exemplo$0 (XX-Ex)n1$4 dst",
        ]
    );
    assert_eq!(
        fields(&record, "751"),
        [format!("$a {PLACE}$0 (XX-Ex)sh1$4 pup")]
    );
    assert_eq!(fields(&record, "264"), before);
    let other = world.marc(world.first);
    assert!(fields(&other, "710").is_empty() && fields(&other, "751").is_empty());

    let limits = ExportOptions::default().limits;
    let left = |format| {
        let left = left_out_of(&world.store, world.second, format, &limits);
        let left = left.unwrap().unwrap();
        (left.edition_contributions.len(), left.edition_places.len())
    };
    // The designer of the cover waits for the roles a librarian settles (item 97).
    assert_eq!(left(RecordFormat::Marc21), (1, 0));
    assert_eq!(left(RecordFormat::Unimarc), (4, 1));

    let base = IriBase::new("https://example.org");
    let turtle = export_rdf(&world.store, world.second, RdfFormat::Turtle, &base);
    let turtle = turtle.unwrap().unwrap();
    assert!(turtle.contains(PLACE) && turtle.contains("Exemplópolis ; Vila Nova"));
}
