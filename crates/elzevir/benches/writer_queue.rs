// SPDX-License-Identifier: GPL-3.0-or-later
//! How long a checkout at the desk waits in the single writer's queue while a long write is
//! in progress (`T-MED-01` of the evolution roadmap; Pass 3 measurement
//! `p3_measure_writer_queue`). Eight desks lend and take back without pause on the real
//! store while one of these runs alongside:
//!
//! - nothing (the Pass 3 baseline);
//! - a batch change of 1,000 Items, one transaction each, again and again
//!   (`CatalogCommand::ChangeItems`, docs/specs/catalog/batch.md);
//! - a MARC import of 10,000 records, again and again (`import_marc21`, as
//!   `elzevir import` writes it: one command per record, queued as fast as the writer takes
//!   them);
//! - both;
//! - a merge of two records, one of them with 200 Items, and its undoing, again and again
//!   (`CatalogCommand::MergeInstances`, docs/specs/catalog/record-merge.md, item 1);
//! - a change of the end of the enrolment of 20,000 patrons, in slices of 500, again and
//!   again (docs/specs/circulation/patron-batches.md, item 3);
//! - a change of one property in 500 and in 5,000 records, in slices, again and again: a text
//!   of the Instances and a subject of the Works (docs/specs/catalog/record-batches.md,
//!   item 3);
//! - a recipe confirmed whole, title after title with a copy each, in parts of several sizes
//!   (docs/adr/0048-confirming-a-whole-recipe-import.md, item 6);
//! - the list of titles of a package, a file of 30,000 rows read, put in use, and followed by
//!   the one of the next month, again and again
//!   (docs/adr/0044-subscribed-electronic-resources.md, proof required);
//! - ten systems that register patrons by the staff API, each as often as its limit lets it
//!   (docs/specs/operations/staff-api.md, item 16).
//!
//! Criterion reports the mean wait of a checkout. Each scenario also prints the median, the
//! 95th and 99th percentiles and the maximum over every checkout it timed, and how often the
//! queue was full and the desk was told "The system is busy. Try again.", which is what the
//! budget is about: a 95th percentile under 50 ms with 8 desks and a batch in progress.
//! The results and what they decide are in `docs/performance/t-med-01-writer-queue.md`.
//! Run with `cargo bench -p elzevir --bench writer_queue`, and one load alone with its name
//! at the end, such as `-- "change of 20,000 patrons"`. `ELZEVIR_BENCH_WINDOW=1024` runs it
//! with imports free to fill the queue, as they did before `StoreConfig::bulk_window`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "benchmark binary: fails loudly"
)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::num::NonZeroUsize;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use criterion::{Criterion, criterion_group};
use elzevir_app::batch::{ItemSet, ItemsChange};
use elzevir_app::block_deletion::EmptiedAbove;
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, NewInstance, NewItem, NewRecord,
    NewSubject, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::joint_catalog::{Checkpoint, Page as Window};
use elzevir_app::import::recipe::confirm::{
    ConfirmationCommand, Confirmed, Confirming, Said, SaidRow,
};
use elzevir_app::import::recipe::item_write::ItemChoice;
use elzevir_app::import::recipe::project::Projector;
use elzevir_app::import::recipe::write::{Choice, Lineage, Page};
use elzevir_app::import::recipe::{Engine, Recipe};
use elzevir_app::import::register::{ImportSource, ImportWay};
use elzevir_app::import::undoing::{self, undo_import};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::marc_mapping::marc_to_bibframe;
use elzevir_app::modules::{Module, ModuleCommand, ModuleSettings as _};
use elzevir_app::online_collection::packages::{PackageCommand, PackageDetails};
use elzevir_app::online_collection::titles::{self, FileEnd, TitleCommand};
use elzevir_app::online_collection::{OnlineCollection as _, OnlineCommand, OnlineOutput};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::patron_batches::{MAX_PATRONS, PatronChange, change_all};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk as _, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::record_batches::{
    self, Action, BatchProperty, MAX_RECORDS, PropertyValue, RecordChange, SeenRecord,
};
use elzevir_app::record_merge::{InstanceMerge, ReadInstance, UndoMerge};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, ProfileName, Reach, StaffProfiles};
use elzevir_app::system_accounts::{Call, Described, SystemAccountCommand, SystemAccounts, Words};
use elzevir_app::system_requests::{Once, RequestKey, SystemRequests as _};
use elzevir_domain::catalog::{BatchId, BranchId, InstanceId, SubjectKind};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_domain::statement::EntityKind;
use elzevir_marc::{Field, Limits, MarcReader, Record};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, SubmitError};
use jiff::Zoned;
use jiff::civil::date;
use tempfile::TempDir;

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");
/// Desks lending at the same time.
const DESKS: usize = 8;
/// Items each desk lends in turn.
const DESK_ITEMS: usize = 200;
/// Items one batch change reaches.
const BATCH_ITEMS: usize = 1_000;
/// Instances holding them.
const BATCH_INSTANCES: usize = 10;
/// Items of the record a merge absorbs.
const MERGE_ITEMS: usize = 200;
/// Copies of the 200-record export in one import: 10,000 records.
const IMPORT_COPIES: usize = 50;
/// Systems that call the staff API at the same time.
const SYSTEMS: usize = 10;
/// The time between two calls of a system at its limit, 300 a minute.
const SYSTEM_PACE: Duration = Duration::from_millis(200);
/// How long the desk waits before asking again after "busy".
const RETRY: Duration = Duration::from_millis(10);

/// The store's settings, with another `bulk_window` when `ELZEVIR_BENCH_WINDOW` gives one:
/// 1024 is the whole queue, as it was before the window.
fn settings() -> StoreConfig {
    let window = std::env::var("ELZEVIR_BENCH_WINDOW")
        .ok()
        .map(|places| places.parse().unwrap());
    let default = StoreConfig::default();
    StoreConfig {
        bulk_window: window.unwrap_or(default.bulk_window),
        ..default
    }
}

/// What runs beside the desks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Load {
    Nothing,
    Batch,
    Import,
    Both,
    Merge,
    Patrons,
    /// The text of a property in this many Instances.
    Instances(usize),
    /// A subject in this many Works.
    Works(usize),
    /// The undoing of imports of 1,000 records.
    UndoImport,
    /// A confirmed recipe, in parts of this many titles.
    Recipe(usize),
    /// The files of the list of titles of a package.
    Titles,
    /// Other systems that register patrons.
    Systems,
}

impl Load {
    const fn name(self) -> &'static str {
        match self {
            Self::Nothing => "nothing else",
            Self::Batch => "batch of 1,000 Items",
            Self::Import => "import of 10,000 records",
            Self::Both => "batch and import",
            Self::Merge => "merge of 200 Items",
            Self::Patrons => "change of 20,000 patrons",
            Self::Instances(500) => "text in 500 records",
            Self::Instances(_) => "text in 5,000 records",
            Self::Works(500) => "subject in 500 records",
            Self::Works(_) => "subject in 5,000 records",
            Self::UndoImport => "undoing 1,000 records",
            Self::Recipe(16) => "recipe in parts of 16",
            Self::Recipe(32) => "recipe in parts of 32",
            Self::Recipe(64) => "recipe in parts of 64",
            Self::Recipe(128) => "recipe in parts of 128",
            Self::Recipe(_) => "recipe in parts of 256",
            Self::Titles => "package of 30,000 titles",
            Self::Systems => "ten systems at their limit",
        }
    }
}

/// A library with desks, patrons, Items to lend and Items to change in batch.
struct Library {
    store: ElzevirStore,
    desk: BranchId,
    other: BranchId,
    patrons: Vec<PatronId>,
    batch: Vec<InstanceId>,
    /// The record that stays and the one with 200 Items that goes.
    merge: (InstanceId, InstanceId),
    readers: Vec<PatronId>,
    clerk: StaffId,
    systems: Vec<StaffId>,
    import: Vec<u8>,
    directory: TempDir,
}

/// Every checkout timed in one scenario, and how often the queue was full.
#[derive(Default)]
struct Timings {
    checkouts: Mutex<Vec<Duration>>,
    busy: AtomicU64,
}

fn writer_queue(criterion: &mut Criterion) {
    let library = library();
    let mut group = criterion.benchmark_group("checkout wait");
    group.sample_size(10);
    group.warm_up_time(Duration::from_secs(2));
    group.measurement_time(Duration::from_secs(20));
    for load in [
        Load::Nothing,
        Load::Batch,
        Load::Import,
        Load::Both,
        Load::Merge,
        Load::Patrons,
        Load::Instances(500),
        Load::Instances(MAX_RECORDS),
        Load::Works(500),
        Load::Works(MAX_RECORDS),
        Load::UndoImport,
        Load::Recipe(16),
        Load::Recipe(32),
        Load::Recipe(64),
        Load::Recipe(128),
        Load::Recipe(256),
        Load::Titles,
        Load::Systems,
    ] {
        let timings = Timings::default();
        let stop = AtomicBool::new(false);
        let changes = AtomicU64::new(0);
        let imported = AtomicU64::new(0);
        let merges = Mutex::new(Vec::new());
        let batches = Mutex::new(Vec::new());
        let started = Instant::now();
        std::thread::scope(|scope| {
            if matches!(load, Load::Batch | Load::Both) {
                scope.spawn(|| batch_changes(&library, &stop, &changes));
            }
            if matches!(load, Load::Import | Load::Both) {
                scope.spawn(|| imports(&library, &stop, &imported));
            }
            if load == Load::Merge {
                scope.spawn(|| merge_and_undo(&library, &stop, &merges));
            }
            if load == Load::Patrons {
                scope.spawn(|| patron_changes(&library, &stop, &changes));
            }
            if let Load::Instances(count) | Load::Works(count) = load {
                let works = matches!(load, Load::Works(_));
                let (library, stop, batches) = (&library, &stop, &batches);
                scope.spawn(move || record_changes(library, works, count, stop, batches));
            }
            if load == Load::UndoImport {
                let numbers = imports_to_undo(&library);
                scope.spawn(|| undoings(&library, numbers, &stop, &batches));
            }
            if let Load::Recipe(part) = load {
                let (library, stop, imported) = (&library, &stop, &imported);
                scope.spawn(move || recipe_parts(library, part, stop, imported));
            }
            if load == Load::Titles {
                scope.spawn(|| title_lists(&library, &stop, &batches));
            }
            if load == Load::Systems {
                let (library, stop, changes) = (&library, &stop, &changes);
                for &system in &library.systems {
                    scope.spawn(move || registrations(library, system, stop, changes));
                }
            }
            group.bench_function(load.name(), |bench| {
                bench.iter_custom(|iterations| desks(&library, iterations, &timings));
            });
            stop.store(true, Ordering::Relaxed);
        });
        report(load, &timings, started.elapsed(), &changes, &imported);
        report_merges(&mut merges.into_inner().unwrap());
        report_batches(load, &mut batches.into_inner().unwrap());
    }
    group.finish();
}

/// Eight desks lending `iterations` checkouts between them, each followed by its
/// checkin. Returns the summed wait of the checkouts, which Criterion divides by
/// `iterations`: the mean wait of one checkout.
fn desks(library: &Library, iterations: u64, timings: &Timings) -> Duration {
    let per_desk = usize::try_from(iterations).unwrap().div_ceil(DESKS);
    let waits: Vec<Duration> = std::thread::scope(|scope| {
        let desks: Vec<_> = (0..DESKS)
            .map(|desk| {
                scope.spawn(move || {
                    let mut waits = Vec::with_capacity(per_desk);
                    for step in 0..per_desk {
                        let barcode = format!("D{desk}-{:03}", step % DESK_ITEMS);
                        let patron = *library
                            .patrons
                            .get((desk + step) % library.patrons.len())
                            .unwrap();
                        let (wait, busy) =
                            until_done(library, || checkout(library, patron, &barcode));
                        timings.busy.fetch_add(busy, Ordering::Relaxed);
                        waits.push(wait);
                        let (_, busy) = until_done(library, || checkin(library, &barcode));
                        timings.busy.fetch_add(busy, Ordering::Relaxed);
                    }
                    waits
                })
            })
            .collect();
        desks
            .into_iter()
            .flat_map(|desk| desk.join().unwrap())
            .collect()
    });
    let total = waits.iter().sum();
    timings.checkouts.lock().unwrap().extend(waits);
    total
}

/// Submits until the writer takes the command, as an operator who reads "busy" and tries
/// again; the wait counts from the first attempt. Returns it and the "busy" answers.
fn until_done(library: &Library, command: impl Fn() -> WriteCommand) -> (Duration, u64) {
    let started = Instant::now();
    let mut busy = 0;
    loop {
        match library.store.submit(command()) {
            Ok(pending) => {
                pending.wait().unwrap();
                return (started.elapsed(), busy);
            }
            Err(SubmitError::Busy) => {
                busy += 1;
                std::thread::sleep(RETRY);
            }
            Err(SubmitError::Closed) => panic!("the writer stopped"),
        }
    }
}

fn checkout(library: &Library, patron: PatronId, barcode: &str) -> WriteCommand {
    WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
        patron,
        barcode: barcode.to_owned(),
        desk: library.desk,
        on_site: false,
        confirmed: true,
        exception: None,
        keep_loan_period: false,
        later_in_list: false,
        chosen_due: None,
        automatic_renewal: false,
        at: now(),
    }))
}

fn checkin(library: &Library, barcode: &str) -> WriteCommand {
    WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
        barcode: barcode.to_owned(),
        desk: library.desk,
        at: now(),
        returned: None,
        at_desk: false,
        parts_checked: false,
        fill_hold: false,
        branch_desk: None,
    }))
}

/// A fixed moment, so every run lends on the same open day whatever the date.
fn now() -> Zoned {
    "2026-11-19T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap()
}

/// The batch change of every Item of the batch Instances, moving their home branch back
/// and forth, until told to stop.
fn batch_changes(library: &Library, stop: &AtomicBool, changes: &AtomicU64) {
    let mut turn = false;
    while !stop.load(Ordering::Relaxed) {
        turn = !turn;
        let branch = if turn { library.other } else { library.desk };
        let change = ItemsChange {
            instances: library.batch.clone(),
            set: vec![ItemSet::HomeBranch(branch)],
        };
        let command = WriteCommand::Catalog(CatalogCommand::ChangeItems(Box::new(change)));
        library
            .store
            .submit_waiting(command)
            .unwrap()
            .wait()
            .unwrap();
        changes.fetch_add(1, Ordering::Relaxed);
    }
}

/// The change of the enrolment of every patron of the batch, to one day and to another,
/// until told to stop. Counts the patrons changed.
fn patron_changes(library: &Library, stop: &AtomicBool, changes: &AtomicU64) {
    let mut turn = false;
    while !stop.load(Ordering::Relaxed) {
        turn = !turn;
        let day = if turn {
            date(2028, 12, 31)
        } else {
            date(2027, 12, 31)
        };
        change_all(
            &library.store,
            library.clerk,
            &library.readers,
            PatronChange::Expires(day),
            jiff::Timestamp::UNIX_EPOCH,
        )
        .unwrap();
        changes.fetch_add(1, Ordering::Relaxed);
    }
}

/// What one system does at its limit, 300 calls a minute, until told to stop: each registers
/// somebody new and is kept on record. Counts the registrations.
fn registrations(library: &Library, system: StaffId, stop: &AtomicBool, made: &AtomicU64) {
    let first = library.patrons.first().copied().unwrap();
    let model = library.store.patron(first).unwrap().unwrap().fields;
    let run = made.load(Ordering::Relaxed);
    let started = Instant::now();
    for number in 0_u32.. {
        let next = started + SYSTEM_PACE * number;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let card = format!("S{run}-{}-{number}", system.0);
        let at = jiff::Timestamp::now();
        let fields = PatronFields {
            cardnumber: card.clone(),
            ..model.clone()
        };
        let once = Once {
            by: system,
            key: RequestKey::read(&card).unwrap(),
            content: "0".repeat(64),
            at,
            command: WriteCommand::Patrons(PatronCommand::Add(Box::new(fields))),
        };
        library.store.write(once).unwrap();
        let call = Call {
            at,
            caller: None,
            origin: None,
            method: "POST".to_owned(),
            path: "/api/v1/staff/patrons".to_owned(),
            status: 201,
            took_ms: 5,
            patrons: Vec::new(),
            busy_before: 0,
        };
        library.store.record(call).unwrap();
        made.fetch_add(1, Ordering::Relaxed);
    }
}

/// The change of one property of `count` records, to one value and to another, until told to
/// stop. Keeps how long each whole batch took.
fn record_changes(
    library: &Library,
    works: bool,
    count: usize,
    stop: &AtomicBool,
    batches: &Mutex<Vec<Duration>>,
) {
    let reader = rusqlite::Connection::open(library.directory.path().join("elzevir.db")).unwrap();
    let mut read = reader
        .prepare(if works {
            "SELECT id, row_version FROM works ORDER BY id LIMIT ?1"
        } else {
            "SELECT id, row_version FROM instances ORDER BY id LIMIT ?1"
        })
        .unwrap();
    let (entity, name) = if works {
        (EntityKind::Work, "subject")
    } else {
        (EntityKind::Instance, "seriesStatement")
    };
    let property = BatchProperty::new(entity, name).unwrap();
    let mut turn = false;
    while !stop.load(Ordering::Relaxed) {
        turn = !turn;
        let text = if turn {
            "Primeiro lote"
        } else {
            "Segundo lote"
        };
        let action = match (works, turn) {
            (true, true) => Action::Add(batch_subject()),
            (true, false) => Action::Remove(batch_subject()),
            (false, _) => Action::Set(vec![PropertyValue::Text(text.to_owned())]),
        };
        let records: Vec<SeenRecord> = read
            .query_map([i64::try_from(count).unwrap()], |row| {
                Ok(SeenRecord {
                    id: row.get(0)?,
                    row_version: row.get(1)?,
                })
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let started = Instant::now();
        let done = record_batches::change_all(
            &library.store,
            library.clerk,
            &records,
            RecordChange::Property {
                property,
                action: Box::new(action),
            },
            jiff::Timestamp::UNIX_EPOCH,
        )
        .unwrap();
        // The load before this one left some records at one of the two values.
        assert_eq!(done.changed + done.right, count);
        batches.lock().unwrap().push(started.elapsed());
    }
}

/// How many imports of 1,000 records wait to be undone: more than the desks see undone.
const UNDOINGS: usize = 20;

/// The numbers of imports of 1,000 records each, written before the desks start.
fn imports_to_undo(library: &Library) -> Vec<BatchId> {
    let file = without_barcodes(STAFF_EXPORT).repeat(5);
    let at = jiff::Timestamp::UNIX_EPOCH;
    (0..UNDOINGS)
        .map(|_| {
            let source = ImportSource::new(ImportWay::File, None, None);
            let numbered = library.store.open_import(None, source, at).unwrap();
            let options = ImportOptions::default();
            let report = import_marc21(file.as_slice(), &numbered, &options).unwrap();
            assert_eq!(report.imported, 1_000);
            numbered.close(report.read, at).unwrap().unwrap()
        })
        .collect()
}

/// Undoes the imports one after the other, until told to stop. Keeps how long each took.
fn undoings(
    library: &Library,
    numbers: Vec<BatchId>,
    stop: &AtomicBool,
    batches: &Mutex<Vec<Duration>>,
) {
    for batch in numbers {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let started = Instant::now();
        let at = jiff::Timestamp::UNIX_EPOCH;
        let done = undo_import(&library.store, library.clerk, batch, at).unwrap();
        assert_eq!((done.back, done.left), (1_000, 0));
        batches.lock().unwrap().push(started.elapsed());
    }
    // Fewer than the desks needed would measure them beside nothing.
    assert!(
        stop.load(Ordering::Relaxed),
        "every import was undone too soon"
    );
}

fn batch_subject() -> PropertyValue {
    PropertyValue::Subject(NewSubject {
        kind: SubjectKind::Topic,
        heading: "Assunto de lote".to_owned(),
        thesaurus: None,
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    })
}

/// How many batches of records ran, and the median and the longest of them.
fn report_batches(load: Load, batches: &mut [Duration]) {
    batches.sort_unstable();
    let (Some(middle), Some(longest)) = (batches.get(batches.len() / 2), batches.last()) else {
        return;
    };
    let (item, slice) = match load {
        Load::UndoImport => ("W3-06", undoing::SLICE),
        Load::Titles => ("W7-04", titles::SLICE),
        _ => ("W3-05", record_batches::SLICE),
    };
    println!(
        "{item}\t{}\tslice={slice}\tbatches={}\tp50_ms={}\tmax_ms={}",
        load.name(),
        batches.len(),
        middle.as_millis(),
        longest.as_millis(),
    );
}

/// Rows of each file of the package.
const PACKAGE_TITLES: usize = 30_000;

/// The file of a month: 500 titles come in, 500 leave, and the first 500 of those that stay
/// change their last day.
fn month(number: usize) -> Vec<titles::KeyedTitle> {
    let mut file = "publication_title\tonline_identifier\tdate_first_issue_online\t\
                    date_last_issue_online\ttitle_url\ttitle_id\n"
        .to_owned();
    let first = number * 500;
    for title in first..first + PACKAGE_TITLES {
        let last = if title < first + 500 {
            "2026-12-31"
        } else {
            ""
        };
        writeln!(
            file,
            "Revista Inventada {title}\t\t2001-01-01\t{last}\t\
             https://revistas.example.org/{title}\tR{title}"
        )
        .unwrap();
    }
    titles::keyed(titles::read_file(file.as_bytes()).unwrap().titles)
}

/// Reads and puts in use the file of one month after the other, until told to stop. Keeps
/// how long each took.
fn title_lists(library: &Library, stop: &AtomicBool, batches: &Mutex<Vec<Duration>>) {
    let module = Module::ElectronicResources;
    let kept = library.store.modules().unwrap();
    let state = kept.iter().find(|state| state.module == module).unwrap();
    let row_version = state.row_version;
    let on = ModuleCommand::Switch {
        module,
        on: true,
        row_version,
    };
    library.store.change_module(library.clerk, on).unwrap();
    let send = |command: OnlineCommand| library.store.change_online(library.clerk, command);
    let details = PackageDetails {
        name: "Pacote inventado".to_owned(),
        in_use: true,
        ..PackageDetails::default()
    };
    let added = send(OnlineCommand::Package(PackageCommand::Add(details))).unwrap();
    let OnlineOutput::Package(package) = added else {
        panic!("expected a package, got {added:?}")
    };
    let on = date(2026, 11, 19);
    let titled = |command: TitleCommand| match send(OnlineCommand::Titles(command)).unwrap() {
        OnlineOutput::Titles(done) => done,
        other => panic!("expected an answer about titles, got {other:?}"),
    };
    for number in 0.. {
        let rows = month(number);
        let started = Instant::now();
        let list = titled(TitleCommand::Begin {
            package,
            file: format!("mes-{number}.txt"),
            total: u64::try_from(rows.len()).unwrap(),
            on,
        })
        .list
        .unwrap();
        let mut slices = rows.chunks(titles::SLICE).peekable();
        while let Some(slice) = slices.next() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            titled(TitleCommand::Read {
                list,
                rows: slice.to_vec(),
                end: slices.peek().is_none().then(|| FileEnd::of(Vec::new())),
            });
        }
        let apply = TitleCommand::Apply {
            list,
            on,
            many_leave: false,
        };
        while !titled(apply.clone()).is_finished {
            if stop.load(Ordering::Relaxed) {
                return;
            }
        }
        batches.lock().unwrap().push(started.elapsed());
    }
}

/// Titles of the recipe confirmed beside the desks: more than they see written.
const RECIPE_TITLES: usize = 1_000_000;

/// A recipe for titles with a copy each, on the same row.
fn title_recipe() -> Recipe {
    let targets = [
        ("id", "preserve"),
        ("titulo", "Work.title"),
        ("barcode", "Item.catalog.barcode"),
        ("casa", "Item.catalog.home_branch"),
        ("acervo", "Item.catalog.holding_branch"),
        ("politica", "Item.catalog.policy"),
    ];
    let numbered = |make: &dyn Fn(usize, (&str, &str)) -> serde_json::Value| {
        (1..)
            .zip(targets)
            .map(|(position, column)| make(position, column))
            .collect::<Vec<_>>()
    };
    serde_json::from_value(serde_json::json!({
        "recipe": "elzevir-import",
        "version": 2,
        "engine": Engine::current(),
        "source": {"members": [{
            "sha256": "a".repeat(64),
            "reader": "columns-csv",
            "columns": numbered(&|position, (header, _)| {
                serde_json::json!({"position": position, "header": header})
            }),
            "primary_key": [1],
        }]},
        "mapping": {"subject": 1, "columns": numbered(&|position, (_, target)| {
            serde_json::json!({"position": position, "target": target})
        })},
    }))
    .unwrap()
}

/// A recipe confirmed whole, written in parts of `size` titles with only one part in the
/// queue at a time, until told to stop.
fn recipe_parts(library: &Library, size: usize, stop: &AtomicBool, imported: &AtomicU64) {
    let recipe = title_recipe();
    let projector = Projector::new(&recipe).unwrap();
    let staged = format!("bench-{size}");
    let submit = |command| {
        library
            .store
            .submit_as(library.clerk.0, command)
            .unwrap()
            .wait()
            .unwrap()
    };
    let confirming = Confirming {
        staged: staged.clone(),
        selection: "bench".to_owned(),
        stamp: "bench".to_owned(),
        first: 0,
        total: RECIPE_TITLES,
    };
    let confirm = ConfirmationCommand::Confirm(Box::new(confirming));
    let WriteOutput::RecipeConfirmed(confirmation) = submit(WriteCommand::ConfirmRecipe(confirm))
    else {
        panic!("no confirmation");
    };
    let targets = projector.targets().to_vec();
    let mut committed = 0;
    while !stop.load(Ordering::Relaxed) {
        let end = committed + size;
        let rows: Vec<_> = (committed..end)
            .map(|title| {
                let cells = [
                    title.to_string(),
                    format!("Obra {title}"),
                    format!("R{size}-{title}"),
                    "Central".to_owned(),
                    "Central".to_owned(),
                    "Livros".to_owned(),
                ];
                let row = u64::try_from(title).unwrap() + 2;
                projector.project(row, &cells).unwrap().unwrap()
            })
            .collect();
        let said = SaidRow {
            title: Said::New,
            items: vec![Said::New],
        };
        let page = Page {
            origin: "bench".to_owned() + &staged,
            choice: Choice::default_for(targets.iter().map(String::as_str)),
            targets: targets.clone(),
            confirmed: Some(Confirmed {
                confirmation,
                said: vec![said; rows.len()],
            }),
            rows,
            checkpoint: Checkpoint {
                batch: staged.clone(),
                selection: "bench".to_owned(),
                page: Window {
                    committed,
                    end,
                    total: RECIPE_TITLES,
                    source_without_barcode: None,
                },
            },
            stamp: String::new(),
            lineage: Lineage {
                kind: "source_set".to_owned(),
                member_sha256: "a".repeat(64),
                recipe_sha256: projector.recipe_sha256().to_owned(),
                engine: "{}".to_owned(),
                at: "2026-11-19T10:00:00Z".to_owned(),
            },
            items: Some(ItemChoice {
                mapped: projector.item_fields(),
                allow_missing_barcode: false,
                member_sha256: None,
            }),
        };
        let written = submit(WriteCommand::ImportRecipe(Box::new(page)));
        let WriteOutput::RecipeImported { created, .. } = written else {
            panic!("the part was not written: {written:?}");
        };
        imported.fetch_add(u64::try_from(created).unwrap(), Ordering::Relaxed);
        committed = end;
    }
}

/// The 10,000-record import, again and again, until told to stop.
fn imports(library: &Library, stop: &AtomicBool, imported: &AtomicU64) {
    let cores = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
    let options = ImportOptions {
        parallelism: Parallelism::Threads(cores),
        ..ImportOptions::default()
    };
    while !stop.load(Ordering::Relaxed) {
        // Under a number, as every way in imports: what it did is kept in the same transaction.
        let source = ImportSource::new(ImportWay::File, None, None);
        let at = jiff::Timestamp::UNIX_EPOCH;
        let numbered = library.store.open_import(None, source, at).unwrap();
        let report = import_marc21(library.import.as_slice(), &numbered, &options).unwrap();
        numbered.close(report.read, at).unwrap();
        imported.fetch_add(report.imported, Ordering::Relaxed);
    }
}

/// The merge of the record with 200 Items into the other and its undoing, until told to
/// stop. Keeps how long each merge and each undoing took, from its request to its answer.
fn merge_and_undo(
    library: &Library,
    stop: &AtomicBool,
    timings: &Mutex<Vec<(Duration, Duration)>>,
) {
    let versions = rusqlite::Connection::open(library.directory.path().join("elzevir.db")).unwrap();
    let read = |instance: InstanceId| ReadInstance {
        id: instance,
        version: versions
            .query_row(
                "SELECT row_version FROM instances WHERE id = ?1",
                [instance.0],
                |row| row.get(0),
            )
            .unwrap(),
    };
    let (kept, absorbed) = library.merge;
    while !stop.load(Ordering::Relaxed) {
        let merge = CatalogCommand::MergeInstances(InstanceMerge {
            kept: read(kept),
            absorbed: read(absorbed),
            decisions: Vec::new(),
            emptied: Some(EmptiedAbove::Hub),
        });
        let started = Instant::now();
        let WriteOutput::Catalog(CatalogOutput::Merged(merged)) =
            submit(&library.store, WriteCommand::Catalog(merge))
        else {
            panic!("no merge");
        };
        let merging = started.elapsed();
        assert_eq!(merged.moved.len(), MERGE_ITEMS);
        let undo = CatalogCommand::UndoMerge(UndoMerge {
            batch: merged.batch,
        });
        let started = Instant::now();
        submit(&library.store, WriteCommand::Catalog(undo));
        timings.lock().unwrap().push((merging, started.elapsed()));
    }
}

/// How many merges ran, and the median and the longest of the merges and of the undoings.
fn report_merges(timings: &mut Vec<(Duration, Duration)>) {
    if timings.is_empty() {
        return;
    }
    let (mut merging, mut undoing): (Vec<_>, Vec<_>) = timings.drain(..).unzip();
    let middle_and_last = |waits: &mut Vec<Duration>| {
        waits.sort_unstable();
        (
            waits.get(waits.len() / 2).unwrap().as_micros(),
            waits.last().unwrap().as_micros(),
        )
    };
    let count = merging.len();
    let (merge_p50, merge_max) = middle_and_last(&mut merging);
    let (undo_p50, undo_max) = middle_and_last(&mut undoing);
    println!(
        "W3-04\tmerges={count}\tmerge_p50_us={merge_p50}\tmerge_max_us={merge_max}\
         \tundo_p50_us={undo_p50}\tundo_max_us={undo_max}",
    );
}

fn report(
    load: Load,
    timings: &Timings,
    wall: Duration,
    changes: &AtomicU64,
    imported: &AtomicU64,
) {
    let mut waits = std::mem::take(&mut *timings.checkouts.lock().unwrap());
    // A filter on the command line left this load out.
    if waits.is_empty() {
        return;
    }
    waits.sort_unstable();
    // The wait at `per_mille` of the sorted waits, in microseconds.
    let at = |per_mille: usize| {
        let place = (waits.len() * per_mille / 1000).min(waits.len() - 1);
        waits.get(place).unwrap().as_micros()
    };
    println!(
        "T-MED-01\t{}\tcheckouts={}\tp50_us={}\tp95_us={}\tp99_us={}\tmax_us={}\
         \tbusy={}\tbatch_changes={}\trecords_imported={}\twall_s={}",
        load.name(),
        waits.len(),
        at(500),
        at(950),
        at(990),
        at(1000),
        timings.busy.load(Ordering::Relaxed),
        changes.load(Ordering::Relaxed),
        imported.load(Ordering::Relaxed),
        wall.as_secs(),
    );
}

fn library() -> Library {
    let directory = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &directory.path().join("elzevir.db"),
        &settings(),
        ElzevirHandler,
    )
    .unwrap();
    let import = without_barcodes(STAFF_EXPORT).repeat(IMPORT_COPIES);
    create_codes(&store, &import);
    let (desk, other) = desk_codes(&store);
    let clerk = clerk(&store);
    let calls = ModuleCommand::Switch {
        module: Module::StaffApi,
        on: true,
        row_version: 0,
    };
    store.change_module(clerk, calls).unwrap();
    let systems = systems(&store, clerk);
    let (patrons, readers) = patrons(&store, desk);
    // Real descriptions for the batches of records, before any other record.
    let described = without_barcodes(STAFF_EXPORT).repeat(MAX_RECORDS / 200);
    let report = import_marc21(described.as_slice(), &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, u64::try_from(MAX_RECORDS).unwrap());
    let lent = record(&store, "Desk copies".to_owned());
    for desk in 0..DESKS {
        for number in 0..DESK_ITEMS {
            item(&store, lent, format!("D{desk}-{number:03}"));
        }
    }
    let batch: Vec<InstanceId> = (0..BATCH_INSTANCES)
        .map(|number| record(&store, format!("Batch title {number}")))
        .collect();
    for (place, &instance) in batch.iter().enumerate() {
        for number in 0..BATCH_ITEMS / BATCH_INSTANCES {
            item(&store, instance, format!("L{place}-{number:03}"));
        }
    }
    // Two records that say the same, so that nothing in the merge asks for a choice.
    let merge = (
        record(&store, "Merged title".to_owned()),
        record(&store, "Merged title".to_owned()),
    );
    for number in 0..MERGE_ITEMS {
        item(&store, merge.1, format!("M-{number:03}"));
    }
    Library {
        store,
        desk,
        other,
        patrons,
        batch,
        merge,
        readers,
        clerk,
        systems,
        import,
        directory,
    }
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit_waiting(command).unwrap().wait().unwrap()
}

/// Two branches, the desk's and another, an item type, and rules that let a patron
/// borrow many Items.
fn desk_codes(store: &ElzevirStore) -> (BranchId, BranchId) {
    let named = |table, code: &str, name: &str| NamedCode {
        table,
        code: code.to_owned(),
        name: name.to_owned(),
    };
    for code in [
        named(CodeTable::Branch, "B1", "Central"),
        named(CodeTable::Branch, "B2", "Anexo"),
        named(CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![code])),
        );
    }
    let codes = store.codes().unwrap();
    let branch = |name: &str| {
        codes
            .branches
            .iter()
            .find(|branch| branch.name == name)
            .unwrap()
            .id
    };
    submit(
        store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [("maxissueqty", "1000"), ("issuelength", "14")]
                .into_iter()
                .map(|(rule, value)| (rule.to_owned(), Some(value.to_owned())))
                .collect(),
        })),
    );
    (branch("Central"), branch("Anexo"))
}

/// The staff account that changes patrons, the first of the library.
fn clerk(store: &ElzevirStore) -> StaffId {
    submit(
        store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "clerk".to_owned(),
            password_hash: "disabled".to_owned(),
            permissions: Permission::ALL.into_iter().collect(),
        }),
    );
    StaffId(1)
}

/// The accounts of the systems that register patrons, on one profile.
fn systems(store: &ElzevirStore, clerk: StaffId) -> Vec<StaffId> {
    let profile = ProfileCommand::Save {
        profile: None,
        name: ProfileName::new("Systems").unwrap(),
        permissions: [Permission::SeePatrons, Permission::EditPatrons].into(),
        read: None,
        second_factor: None,
    };
    let saved = StaffProfiles::change(store, clerk, profile).unwrap();
    let profile = saved.created.unwrap();
    let open = |number| {
        let command = SystemAccountCommand::Open {
            login: format!("system-{number}"),
            described: Described {
                purpose: Words::new("Registers who enrolled").unwrap(),
                responsible: Words::new("IT office").unwrap(),
                networks: Vec::new(),
            },
            profile,
            reach: Reach::Everywhere,
        };
        SystemAccounts::change(store, clerk, command).unwrap()
    };
    (0..SYSTEMS).map(open).collect()
}

/// Fictional patrons of one category, enrolled at `branch`: 64 who borrow, and the 20,000
/// of a batch.
fn patrons(store: &ElzevirStore, branch: BranchId) -> (Vec<PatronId>, Vec<PatronId>) {
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2027, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let pending: Vec<_> = (0..64 + MAX_PATRONS)
        .map(|number| {
            let fields = PatronFields {
                cardnumber: format!("P{number:05}"),
                surname: format!("Leitor {number}"),
                first_name: None,
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch,
                category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            };
            store
                .submit_waiting(WriteCommand::Patrons(PatronCommand::Add(Box::new(fields))))
                .unwrap()
        })
        .collect();
    let mut added: Vec<PatronId> = pending
        .into_iter()
        .map(|pending| {
            let WriteOutput::Patrons(PatronOutput::Added(patron)) = pending.wait().unwrap() else {
                panic!("no patron");
            };
            patron
        })
        .collect();
    let readers = added.split_off(64);
    (added, readers)
}

/// A Work and Instance titled `title`, without Items.
fn record(store: &ElzevirStore, title: String) -> InstanceId {
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: title.clone(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title,
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    instance
}

/// An Item of `instance` at the desk's branch.
fn item(store: &ElzevirStore, instance: InstanceId, barcode: String) {
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: ItemData {
                barcode: Some(barcode),
                ..ItemData::new("B1", "P1")
            },
        }))),
    );
}

/// The export without `952$p`, so that its copies do not collide on barcodes.
fn without_barcodes(file: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut reader = MarcReader::new(file, Limits::default());
    while let Some(record) = reader.next_record() {
        let mut record = Record::from_ref(&record.unwrap());
        for field in &mut record.fields {
            if let Field::Data { tag, subfields, .. } = field
                && tag.as_bytes() == b"952"
            {
                subfields.retain(|subfield| subfield.code != b'p');
            }
        }
        record.write_iso2709(&mut out).unwrap();
    }
    out
}

/// Creates the branches and item types the export refers to.
fn create_codes(store: &ElzevirStore, file: &[u8]) {
    let mut branches = BTreeSet::new();
    let mut item_types = BTreeSet::new();
    let mut reader = MarcReader::new(file, Limits::default());
    while let Some(record) = reader.next_record() {
        let mut record = Record::from_ref(&record.unwrap());
        record.marc21_to_utf8();
        for item in marc_to_bibframe(&record, None).unwrap().items.into_marc() {
            branches.insert(item.home_branch);
            branches.insert(item.holding_branch);
            item_types.insert(item.item_type);
        }
    }
    let named = |table, codes: BTreeSet<String>| {
        codes.into_iter().map(move |code| NamedCode {
            table,
            name: code.clone(),
            code,
        })
    };
    let codes = named(CodeTable::Branch, branches)
        .chain(named(CodeTable::ItemType, item_types))
        .collect();
    store
        .submit_waiting(WriteCommand::Catalog(CatalogCommand::NameCodes(codes)))
        .unwrap()
        .wait()
        .unwrap();
}

criterion_group!(benches, writer_queue);

fn main() {
    // Cargo passes --bench for measurements. Discovery must not run the workload.
    if !std::env::args().any(|argument| argument == "--bench") {
        return;
    }
    benches();
    Criterion::default().configure_from_args().final_summary();
}
