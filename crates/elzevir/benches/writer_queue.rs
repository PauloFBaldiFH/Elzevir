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
//! - a change of the end of the enrolment of 20,000 patrons, in slices of 500, again and
//!   again (docs/specs/circulation/patron-batches.md, item 3).
//!
//! Criterion reports the mean wait of a checkout. Each scenario also prints the median, the
//! 95th and 99th percentiles and the maximum over every checkout it timed, and how often the
//! queue was full and the desk was told "The system is busy. Try again.", which is what the
//! budget is about: a 95th percentile under 50 ms with 8 desks and a batch in progress.
//! The results and what they decide are in `docs/performance/t-med-01-writer-queue.md`.
//! Run with `cargo bench -p elzevir --bench writer_queue`, and one load alone with its name
//! at the end, such as `-- "change of 20,000 patrons"`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "benchmark binary: fails loudly"
)]

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use criterion::{Criterion, criterion_group};
use elzevir_app::batch::{ItemSet, ItemsChange};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, NewInstance, NewItem, NewRecord,
    RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::marc_mapping::marc_to_bibframe;
use elzevir_app::parallelism::Parallelism;
use elzevir_app::patron_batches::{MAX_PATRONS, PatronChange, change_all};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronId};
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
/// Copies of the 200-record export in one import: 10,000 records.
const IMPORT_COPIES: usize = 50;
/// How long the desk waits before asking again after "busy".
const RETRY: Duration = Duration::from_millis(10);

/// What runs beside the desks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Load {
    Nothing,
    Batch,
    Import,
    Both,
    Patrons,
}

impl Load {
    const fn name(self) -> &'static str {
        match self {
            Self::Nothing => "nothing else",
            Self::Batch => "batch of 1,000 Items",
            Self::Import => "import of 10,000 records",
            Self::Both => "batch and import",
            Self::Patrons => "change of 20,000 patrons",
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
    readers: Vec<PatronId>,
    clerk: StaffId,
    import: Vec<u8>,
    _directory: TempDir,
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
        Load::Patrons,
    ] {
        let timings = Timings::default();
        let stop = AtomicBool::new(false);
        let changes = AtomicU64::new(0);
        let imported = AtomicU64::new(0);
        let started = Instant::now();
        std::thread::scope(|scope| {
            if matches!(load, Load::Batch | Load::Both) {
                scope.spawn(|| batch_changes(&library, &stop, &changes));
            }
            if matches!(load, Load::Import | Load::Both) {
                scope.spawn(|| imports(&library, &stop, &imported));
            }
            if load == Load::Patrons {
                scope.spawn(|| patron_changes(&library, &stop, &changes));
            }
            group.bench_function(load.name(), |bench| {
                bench.iter_custom(|iterations| desks(&library, iterations, &timings));
            });
            stop.store(true, Ordering::Relaxed);
        });
        report(load, &timings, started.elapsed(), &changes, &imported);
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
        chosen_due: None,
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

/// The 10,000-record import, again and again, until told to stop.
fn imports(library: &Library, stop: &AtomicBool, imported: &AtomicU64) {
    let cores = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
    let options = ImportOptions {
        parallelism: Parallelism::Threads(cores),
        ..ImportOptions::default()
    };
    while !stop.load(Ordering::Relaxed) {
        let report = import_marc21(library.import.as_slice(), &library.store, &options).unwrap();
        imported.fetch_add(report.imported, Ordering::Relaxed);
    }
}

fn report(
    load: Load,
    timings: &Timings,
    wall: Duration,
    changes: &AtomicU64,
    imported: &AtomicU64,
) {
    let mut waits = std::mem::take(&mut *timings.checkouts.lock().unwrap());
    // A load left out by the name given on the command line.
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
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let import = without_barcodes(STAFF_EXPORT).repeat(IMPORT_COPIES);
    create_codes(&store, &import);
    let (desk, other) = desk_codes(&store);
    let clerk = clerk(&store);
    let (patrons, readers) = patrons(&store, desk);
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
    Library {
        store,
        desk,
        other,
        patrons,
        batch,
        readers,
        clerk,
        import,
        _directory: directory,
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
