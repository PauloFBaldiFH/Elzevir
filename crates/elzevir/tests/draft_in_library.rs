// SPDX-License-Identifier: GPL-3.0-or-later
//! What the catalog has of a record found elsewhere, and its Instance under a stored Work
//! (docs/specs/catalog/copy-cataloging.md, items 26 to 28; roadmap card CC4-02).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::num::NonZeroUsize;

use elzevir_app::block_deletion::{BlockDeletion, BlockVersion};
use elzevir_app::catalog::{
    AgentChange, AgentUpdate, CatalogOutput, CatalogReader, CatalogRefusal, NewInstanceOfWork,
    NewRecord, WorkChange, WorkUpdate,
};
use elzevir_app::draft_comparison::{Block, Part, compare, work_completion};
use elzevir_app::drafts::{Draft, DraftSummary, approved};
use elzevir_app::duplicates::{Creating, Sources, candidates};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::export::stored_record;
use elzevir_app::history::HistoryReader;
use elzevir_app::history::{Change, entry};
use elzevir_app::in_library::{InLibrary, Tie, in_library};
use elzevir_app::instance_move::{EmptiedWork, InstanceMove};
use elzevir_app::lone_works::{LoneWorkIndex, index_lone_works_until};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{Effect, EffectLog, IndexOptions, index_pending};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{AgentId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_search::{TantivyIndex, TantivyLoneWorks};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

/// The record found in `source`, as approving it leaves it. Each field is
/// `"<tag> $<code><text>..."`, or `"<tag> <text>"` for a control field.
fn found(source: &str, fields: &[&str]) -> NewRecord {
    let field = |text: &&str| {
        let (tag, rest) = text.split_once(' ').unwrap();
        let tag = Tag::new(tag.as_bytes().try_into().unwrap());
        if tag.is_control() {
            return Field::Control {
                tag,
                value: rest.into(),
            };
        }
        let subfields = rest.split('$').skip(1).map(|part| Subfield {
            code: *part.as_bytes().first().unwrap(),
            value: part.bytes().skip(1).collect(),
        });
        Field::Data {
            tag,
            indicators: *b"  ",
            subfields: subfields.collect(),
        }
    };
    let record = Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: fields.iter().map(field).collect(),
    }
    .into();
    approved(&Draft {
        origin: format!("sru:{source}"),
        summary: DraftSummary::of(&record).unwrap(),
        record,
        original: None,
    })
    .unwrap()
}

const MACHADO: &str = "100 $aAssis, Machado de";
const CASMURRO: &str = "245 $aDom Casmurro";
const PORTUGUESE: &str = "041 $apor";

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    index: TantivyIndex,
    lone: TantivyLoneWorks,
}

impl Library {
    fn new(records: &[NewRecord]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config = StoreConfig::default();
        let path = dir.path().join("elzevir.db");
        let library = Self {
            store: ElzevirStore::open(&path, &config, ElzevirHandler).unwrap(),
            index: TantivyIndex::in_memory(Parallelism::Serial).unwrap(),
            lone: TantivyLoneWorks::in_memory().unwrap(),
            _dir: dir,
        };
        for record in records {
            library.apply(Edit::NewRecord(Box::new(record.clone())));
        }
        library
    }

    fn apply(&self, edit: Edit) -> CatalogOutput {
        let output = self.store.apply(StaffId(7), edit).unwrap();
        let options = IndexOptions {
            parallelism: Parallelism::Serial,
            batch: NonZeroUsize::new(16).unwrap(),
        };
        index_pending(&self.store, &self.store, &self.index, &options).unwrap();
        let (store, batch) = (&self.store, options.batch);
        index_lone_works_until(store, store, &self.lone, batch, || false).unwrap();
        output
    }

    fn sources(&self) -> Sources<'_> {
        Sources {
            listing: &self.store,
            index: &self.index,
            catalog: &self.store,
            lone: Some(&self.lone),
        }
    }

    fn has(&self, record: &NewRecord) -> Vec<InLibrary> {
        in_library(self.sources(), record).unwrap()
    }

    /// The Works with no Instance that have every word of `text`.
    fn lone(&self, text: &str) -> Vec<WorkId> {
        self.lone.search(text, 8).unwrap().works
    }

    /// How many effects ever asked for a Work with no Instance to be read.
    fn lone_effects(&self) -> usize {
        let effects = self.store.after(0, 1000).unwrap();
        let asks = |effect| matches!(effect, Effect::ReindexLoneWork(_));
        effects.iter().filter(|logged| asks(logged.effect)).count()
    }

    fn move_to(&self, instance: i64, to: WorkId, emptied: EmptiedWork) {
        let instance = InstanceId(instance);
        let version = self.store.instance(instance).unwrap().unwrap().version;
        self.apply(Edit::MoveInstance(InstanceMove {
            instance,
            version,
            to,
            emptied,
        }));
    }

    /// Why each stored record is listed, and its Work.
    fn ties(&self, record: &NewRecord) -> Vec<(Tie, WorkId)> {
        let has = self.has(record);
        has.into_iter()
            .map(|found| (found.tie, found.work.id))
            .collect()
    }

    fn work_of(&self, instance: i64) -> WorkId {
        self.store
            .instance(InstanceId(instance))
            .unwrap()
            .unwrap()
            .work
    }
}

#[test]
fn each_tie_says_why_and_a_namesake_is_not_one() {
    let library = Library::new(&[
        found("Casa", &[MACHADO, CASMURRO, PORTUGUESE]),
        // Another author's book of the same title.
        found("Casa", &["100 $aPires, Ana", CASMURRO, PORTUGUESE]),
        // One that names nobody.
        found("Casa", &[CASMURRO, PORTUGUESE]),
    ]);
    let (machado, nobody) = (library.work_of(1), library.work_of(3));
    let same = found("Outra", &["100 $aAssis, M. de", CASMURRO, PORTUGUESE]);
    assert_eq!(
        library.ties(&same),
        [(Tie::SameWork, machado), (Tie::TitleOnly, nobody)]
    );
    let translated = found("Outra", &[MACHADO, CASMURRO, "041 $aeng$hpor"]);
    assert_eq!(
        library.ties(&translated),
        [(Tie::OtherLanguage, machado), (Tie::TitleOnly, nobody)]
    );
    for unsaid in [
        found("Outra", &[MACHADO, CASMURRO]),
        found("Outra", &[MACHADO, CASMURRO, "041 $aund"]),
    ] {
        let ties = library.ties(&unsaid);
        assert_eq!(ties.first(), Some(&(Tie::LanguageUnsaid, machado)));
    }
    let other = found("Outra", &["100 $aLobo, Rui", CASMURRO, PORTUGUESE]);
    assert_eq!(library.ties(&other), [(Tie::TitleOnly, nobody)]);
    let title_only = library.ties(&found("Outra", &[CASMURRO, PORTUGUESE]));
    assert_eq!(title_only.len(), 3);
    assert!(title_only.iter().all(|(tie, _)| *tie == Tie::TitleOnly));
    assert_eq!(library.ties(&found("Outra", &["245 $aHelena"])), []);
}

#[test]
fn the_instance_itself_is_found_by_its_numbers() {
    let library = Library::new(&[
        found("Casa", &["020 $a9788535910667", MACHADO, CASMURRO]),
        found("Casa", &["022 $a1234-5679", "245 $aRevista do lar"]),
        found("Casa", &["001 77", "003 XX", "245 $aHelena"]),
    ]);
    let instance = |record: &NewRecord| {
        let has = library.has(record);
        assert!(has.iter().all(|found| found.tie == Tie::SameInstance));
        has.iter()
            .map(|found| found.instance.unwrap().0)
            .collect::<Vec<_>>()
    };
    // The ten digits of the same ISBN. The Work is not suggested too.
    let ten = found("Outra", &["020 $a8535910662", MACHADO, CASMURRO]);
    assert_eq!(instance(&ten), [1]);
    let issn = found("Outra", &["022 $a12345679", "245 $aRevista"]);
    assert_eq!(instance(&issn), [2]);
    // A control number counts for the source it came from.
    let own = ["001 77", "003 XX", "245 $aIaiá Garcia"];
    assert_eq!(instance(&found("Casa", &own)), [3]);
    assert_eq!(library.ties(&found("Outra", &own)), []);
}

#[test]
fn only_the_instance_goes_under_the_work_and_the_work_does_not_change() {
    let library = Library::new(&[found("Casa", &[MACHADO, CASMURRO, PORTUGUESE])]);
    let work = library.work_of(1);
    let before = library.store.instance(InstanceId(1)).unwrap().unwrap();
    let copied = found(
        "Outra",
        &[
            "001 88",
            "003 YY",
            "020 $a9788535910667",
            MACHADO,
            "245 $aDom Casmurro",
            "250 $a2. ed.",
            "650 $aCiúme",
        ],
    );
    let output = library.apply(Edit::NewInstance(Box::new(NewInstanceOfWork {
        work,
        instance: copied.instance.clone(),
        source: copied.source.clone(),
    })));
    let CatalogOutput::InstanceAdded { work: of, instance } = output else {
        panic!("a new Instance answers with its number");
    };
    assert_eq!(of, work);
    let after = library.store.instance(InstanceId(1)).unwrap().unwrap();
    assert_eq!((after.work_version, &after), (before.work_version, &before));
    // The record it came from is kept as it was received, with its origin.
    let kept: (Vec<u8>, String) = library
        .store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT record, origin FROM source_records
                 JOIN instance_origins USING (instance_id) WHERE instance_id = ?1",
                [instance.0],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap();
    assert_eq!(kept, (copied.source.clone().unwrap(), "sru:Outra".into()));
    // Found again in the same source, it is this Instance.
    let again = found("Outra", &["001 88", "003 YY", "245 $aDom Casmurro"]);
    assert_eq!(library.ties(&again), [(Tie::SameInstance, work)]);
}

/// docs/specs/catalog/moving.md, items 28 and 31.
#[test]
fn a_work_with_no_instance_is_found_until_it_has_one() {
    let library = Library::new(&[
        found("Casa", &[MACHADO, CASMURRO, PORTUGUESE]),
        found("Casa", &[MACHADO, "245 $aHelena", PORTUGUESE]),
    ]);
    let (casmurro, helena) = (library.work_of(1), library.work_of(2));
    // A Work stored with its Instance asks for nothing.
    assert_eq!((library.lone("assis"), library.lone_effects()), (vec![], 0));

    library.move_to(1, helena, EmptiedWork::Keep);
    assert_eq!(library.lone("casmurro assis"), [casmurro]);
    let same = found("Outra", &["100 $aAssis, M. de", CASMURRO, PORTUGUESE]);
    // The book that moved kept its title, so its Instance is listed too.
    let lone = |record: &NewRecord| {
        let has = library.has(record).into_iter();
        has.filter(|has| has.instance.is_none())
            .map(|has| (has.tie, has.work.id))
            .collect::<Vec<_>>()
    };
    assert_eq!(lone(&same), [(Tie::SameWork, casmurro)]);
    let translated = found("Outra", &[MACHADO, CASMURRO, "041 $aeng"]);
    assert_eq!(lone(&translated), [(Tie::OtherLanguage, casmurro)]);
    let repeats = candidates(library.sources(), Creating::Family(&same)).unwrap();
    let repeats: Vec<_> = repeats
        .iter()
        .filter(|repeat| repeat.instance.is_none())
        .map(|repeat| repeat.work.id)
        .collect();
    assert_eq!(repeats, [casmurro]);

    // A new title and a corrected name are read again.
    let version = |sql: &str| -> i64 {
        let read = |c: &rusqlite::Connection| c.query_row(sql, [], |row| row.get(0));
        library.store.readers().read(read).unwrap()
    };
    library.apply(Edit::Work(WorkUpdate {
        work: casmurro,
        row_version: version("SELECT row_version FROM works WHERE title = 'Dom Casmurro'"),
        changes: vec![WorkChange::Title("Dom Casmurro : romance".to_owned())],
    }));
    library.apply(Edit::Agent(Box::new(AgentUpdate {
        agent: AgentId(version("SELECT id FROM agents")),
        row_version: version("SELECT row_version FROM agents"),
        changes: vec![AgentChange::Heading("Machado de Assis, J. M.".to_owned())],
        works: None,
    })));
    assert_eq!(library.lone("romance machado j"), [casmurro]);

    // Its first Instance takes it out, and so does its deletion.
    library.move_to(1, casmurro, EmptiedWork::Keep);
    assert_eq!(library.lone("machado"), []);
    library.move_to(1, helena, EmptiedWork::Keep);
    assert_eq!(library.lone("machado"), [casmurro]);
    let block = EntityRef {
        entity: EntityKind::Work,
        id: casmurro.0,
    };
    let version = version("SELECT row_version FROM works WHERE title LIKE 'Dom Casmurro%'");
    library.apply(Edit::DeleteBlock(BlockDeletion {
        block,
        read: vec![BlockVersion { block, version }],
        with_items: false,
        emptied: None,
    }));
    assert_eq!(library.lone("machado"), []);
}

/// Item 29: completing goes by the command of the Work, over the catalog as it is stored.
#[test]
fn completing_a_work_adds_what_is_marked_and_respects_its_version() {
    let library = Library::new(&[found(
        "Casa",
        &[
            MACHADO,
            CASMURRO,
            "520 $aBentinho recorda Capitu.",
            "650 $aAdultério",
        ],
    )]);
    let other = found(
        "Outra",
        &[
            "100 $aAssis, M. de",
            CASMURRO,
            PORTUGUESE,
            "520 $aRomance.",
            "650 $aAdulterio.",
            "650 $aCiúme",
            "700 $aCandido, Antonio",
        ],
    );
    let stored = || {
        stored_record(&library.store, InstanceId(1))
            .unwrap()
            .unwrap()
            .record
    };
    let before = library.store.instance(InstanceId(1)).unwrap().unwrap();
    let marked = ["contributions", "languages", "subjects", "summary"];
    let marked = marked
        .iter()
        .map(|name| Part::named(name).unwrap())
        .collect();
    let update = |row_version| {
        Edit::Work(WorkUpdate {
            work: before.work,
            row_version,
            changes: work_completion(&stored(), &other, &marked),
        })
    };
    library.apply(update(before.work_version));
    let after = stored();
    let names = |record: &NewRecord| {
        let names = record.contributions.iter();
        names
            .map(|who| (who.heading.clone(), who.primary))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&after),
        [
            ("Assis, Machado de".to_owned(), true),
            ("Candido, Antonio".to_owned(), false)
        ]
    );
    let subjects: Vec<_> = after
        .subjects
        .iter()
        .map(|subject| &subject.heading)
        .collect();
    assert_eq!(subjects, ["Adultério", "Ciúme"]);
    assert_eq!(after.languages, ["por"]);
    assert_eq!(after.summary.as_deref(), Some("Bentinho recorda Capitu"));
    let left = compare(Block::Work, &after, &other);
    assert!(left.iter().all(|part| part.adds.is_empty()), "{left:?}");

    // Read before that change, a completion is refused and changes nothing.
    let stale = library.store.apply(StaffId(7), update(before.work_version));
    let Err(EditFailed::Refused(CatalogRefusal::Stale { .. })) = stale else {
        panic!("{stale:?}");
    };
    assert_eq!(stored(), after);
}

/// Items 27e and 30: only the Work is stored, it is found until its book comes, and the
/// History says where it came from.
#[test]
fn only_the_work_is_brought_before_the_book_comes() {
    let library = Library::new(&[]);
    let record = found(
        "Casa",
        &[MACHADO, CASMURRO, PORTUGUESE, "020 $a9788535910667"],
    );
    let CatalogOutput::WorkAdded { work } = library.apply(Edit::NewWork(Box::new(record.clone())))
    else {
        panic!("no Work");
    };
    assert!(library.store.instance(InstanceId(1)).unwrap().is_none());
    assert_eq!(library.lone("casmurro"), [work]);
    // Another copy of the record is said to be of this Work, and has no Instance to compare.
    let has = library.has(&record);
    assert_eq!(library.ties(&record), [(Tie::SameWork, work)]);
    assert!(has.iter().all(|found| found.instance.is_none()));

    let entity = EntityRef {
        entity: EntityKind::Work,
        id: work.0,
    };
    let history = library.store.history(entity, 10).unwrap();
    let changes = history.into_iter().map(|write| entry(write).change);
    assert_eq!(
        changes.collect::<Vec<_>>(),
        [Change::Copied("Casa".to_owned())]
    );
}
