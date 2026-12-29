// SPDX-License-Identifier: GPL-3.0-or-later
//! The minimal record of the desk, written by the real command handler
//! (docs/specs/circulation/desk-record.md; evolution roadmap item W3-18).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::block_deletion::{BlockDeletion, EmptiedAbove};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal, InstanceChange, InstanceUpdate,
};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionName,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::desk_record::{
    DESK_RECORDS_PER_PAGE, DeskDoubt, DeskDoubtKind, DeskRecord, DeskRecordRefusal,
    DeskRecordReview, WaitingDeskRecords,
};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::quality_rules::QualityRulesStore;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, Reach, StaffProfiles};
use elzevir_domain::catalog::{BranchId, InstanceId, PolicyId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const ISBN: &str = "978-85-359-0277-8";

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    central: BranchId,
    annex: BranchId,
    policy: PolicyId,
    /// Creates minimal records, and nothing else of the catalog.
    desk: StaffId,
    cataloger: StaffId,
    manager: StaffId,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, name) in [
        (CodeTable::Branch, "Central"),
        (CodeTable::Branch, "Anexo"),
        (CodeTable::ItemType, "Livros"),
    ] {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                NamedCode {
                    table,
                    code: name.to_owned(),
                    name: name.to_owned(),
                },
            ])))
            .unwrap()
            .wait()
            .unwrap();
    }
    let account = |login: &str, permission| {
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: String::new(),
                permissions: [Permission::StaffInterface, permission].into(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        let WriteOutput::StaffCreated(id) = created else {
            panic!("expected an account, got {created:?}")
        };
        id
    };
    let (desk, cataloger, manager) = (
        account("balcao", Permission::FastCataloging),
        account("catalogo", Permission::Cataloguing),
        account("gestora", Permission::StaffAccounts),
    );
    let number = |sql: &str| {
        store
            .readers()
            .read(|connection| connection.query_row(sql, [], |row| row.get::<_, i64>(0)))
            .unwrap()
    };
    Library {
        central: BranchId(number("SELECT id FROM branches WHERE name = 'Central'")),
        annex: BranchId(number("SELECT id FROM branches WHERE name = 'Anexo'")),
        policy: PolicyId(number("SELECT id FROM circulation_policies")),
        _dir: dir,
        store,
        desk,
        cataloger,
        manager,
    }
}

impl Library {
    fn typed(&self, barcode: &str, title: &str) -> DeskRecord {
        DeskRecord {
            title: title.to_owned(),
            author: String::new(),
            isbn: String::new(),
            barcode: barcode.to_owned(),
            policy: self.policy,
            branch: self.central,
            on: date(2026, 12, 22),
            confirmed: BTreeSet::new(),
        }
    }

    fn add(&self, record: DeskRecord) -> Result<CatalogOutput, EditFailed> {
        self.store
            .apply(self.desk, Edit::AddDeskRecord(Box::new(record)))
    }

    fn created(&self, record: DeskRecord) -> InstanceId {
        match self.add(record).unwrap() {
            CatalogOutput::Record { instance, .. } => instance,
            other => panic!("expected a record, got {other:?}"),
        }
    }

    /// Why `record` was refused, after checking that nothing was written.
    fn refusal(&self, record: DeskRecord) -> DeskRecordRefusal {
        let written = self.audited();
        let answer = self.add(record);
        assert_eq!(self.audited(), written);
        refused(answer)
    }

    fn review(&self, instance: InstanceId, show: bool) -> Result<CatalogOutput, EditFailed> {
        self.store.apply(
            self.cataloger,
            Edit::ReviewDeskRecord(DeskRecordReview { instance, show }),
        )
    }

    fn list(&self) -> WaitingDeskRecords {
        self.store.desk_records(1).unwrap()
    }

    fn hidden(&self, instance: InstanceId) -> bool {
        self.store.instance(instance).unwrap().unwrap().opac_hidden
    }

    fn number(&self, sql: &str) -> i64 {
        self.store
            .readers()
            .read(|connection| connection.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }

    fn audited(&self) -> i64 {
        self.number("SELECT count(*) FROM audit_log")
    }
}

fn refused(answer: Result<CatalogOutput, EditFailed>) -> DeskRecordRefusal {
    match answer {
        Err(EditFailed::Refused(CatalogRefusal::DeskRecord(refusal))) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn kinds(refusal: &DeskRecordRefusal) -> Vec<DeskDoubtKind> {
    let DeskRecordRefusal::Doubts(doubts) = refusal else {
        panic!("expected findings, got {refusal:?}")
    };
    doubts.iter().map(DeskDoubt::kind).collect()
}

/// Items 2, 3, 11 and 14: one command writes the record, hidden, and puts it on the list.
#[test]
fn a_minimal_record_is_hidden_and_waits_for_the_cataloger() {
    let library = library();
    let instance = library.created(DeskRecord {
        author: "Silva, Ana Fictícia".to_owned(),
        isbn: ISBN.to_owned(),
        ..library.typed(" 0042 ", "Romance Fictício")
    });
    assert!(library.hidden(instance));
    let items = library.store.items(instance).unwrap();
    let [item] = items.as_slice() else {
        panic!("one Item, got {items:?}")
    };
    assert_eq!(item.barcode.as_deref(), Some("0042"));
    assert_eq!(
        library.number("SELECT count(*) FROM opac_hidden_instances"),
        1
    );

    let list = library.list();
    assert_eq!((list.total, list.page), (1, 1));
    let waiting = &list.records[0];
    assert_eq!(waiting.record.instance, instance);
    assert_eq!(waiting.record.title, "Romance Fictício");
    assert_eq!(waiting.barcodes, ["0042"]);
    assert_eq!(waiting.since, date(2026, 12, 22));
    assert_eq!(waiting.created_by.as_deref(), Some("balcao"));
}

/// Item 5: every field at once, the policy among them.
#[test]
fn wrong_fields_are_named_together() {
    let library = library();
    let refusal = library.refusal(DeskRecord {
        policy: PolicyId(99),
        isbn: "978-85-359-0277-0".to_owned(),
        ..library.typed("12 34", "")
    });
    let DeskRecordRefusal::Fields(errors) = refusal else {
        panic!("expected wrong fields, got {refusal:?}")
    };
    let fields: BTreeSet<_> = errors.iter().map(|error| error.field).collect();
    assert_eq!(
        fields,
        BTreeSet::from(["barcode", "identifiers", "policy", "title"])
    );
}

/// Items 6 and 8: a barcode in use is never confirmed, and the same form sent again
/// answers with the record of the first time.
#[test]
fn a_barcode_in_use_is_refused_and_a_repeated_form_is_not() {
    let library = library();
    let first = library.created(library.typed("0042", "Romance Fictício"));
    assert!(matches!(
        library.refusal(library.typed("0042", " Romance Fictício ")),
        DeskRecordRefusal::Repeated { instance, .. } if instance == first
    ));
    let everything = DeskDoubtKind::ALL.into();
    let other = DeskRecord {
        confirmed: everything,
        ..library.typed("0042", "Outro livro")
    };
    assert!(matches!(
        library.refusal(other),
        DeskRecordRefusal::BarcodeTaken(record) if record.instance == first
    ));
    // Once reviewed, it is a record of the collection like any other.
    library.review(first, true).unwrap();
    assert!(matches!(
        library.refusal(library.typed("0042", "Romance Fictício")),
        DeskRecordRefusal::BarcodeTaken(record) if record.instance == first
    ));
}

/// The label is saved as a scan of it is read, so the loan that comes next finds the Item, and
/// a second scan of it finds the barcode in use (checkout.md, item 12a).
#[test]
fn the_barcode_is_saved_as_the_filter_reads_it() {
    let library = library();
    library
        .store
        .submit(WriteCommand::CirculationSettings(
            CirculationSettingsCommand::MigrateKoha {
                values: vec![(
                    Choice(ChoiceKey::BarcodeFilter),
                    ChoiceValue::Option(OptionName("EAN13")),
                )],
            },
        ))
        .unwrap()
        .wait()
        .unwrap();
    let first = library.created(library.typed("036000291452", "Romance Fictício"));
    let items = library.store.items(first).unwrap();
    assert_eq!(items[0].barcode.as_deref(), Some("0036000291452"));
    for scanned in ["036000291452", "0036000291452"] {
        assert!(matches!(
            library.refusal(library.typed(scanned, "Romance Fictício")),
            DeskRecordRefusal::Repeated { instance, .. } if instance == first
        ));
    }
}

/// Item 7: every finding is shown while one of them is new, and confirming goes on.
#[test]
fn findings_stop_the_creation_until_all_are_confirmed() {
    let library = library();
    let stored = library.created(DeskRecord {
        isbn: ISBN.to_owned(),
        ..library.typed("AB-0042", "Romance Fictício")
    });
    let alike = DeskRecord {
        isbn: ISBN.to_owned(),
        ..library.typed("ab0042", "Romance Fictício")
    };
    let refusal = library.refusal(alike.clone());
    assert_eq!(
        kinds(&refusal),
        [DeskDoubtKind::AlikeBarcode, DeskDoubtKind::SameIsbn]
    );
    let DeskRecordRefusal::Doubts(doubts) = refusal else {
        panic!("findings were read above")
    };
    for doubt in &doubts {
        match doubt {
            DeskDoubt::AlikeBarcode { barcode, record } => {
                assert_eq!((barcode.as_str(), record.instance), ("AB-0042", stored));
            }
            DeskDoubt::SameIsbn(record) => assert_eq!(record.instance, stored),
            DeskDoubt::IsbnAsBarcode(isbn) => panic!("the barcode is a label, not {isbn}"),
        }
    }
    // Confirming one of the two is not confirming the other.
    let half = DeskRecord {
        confirmed: [DeskDoubtKind::AlikeBarcode].into(),
        ..alike.clone()
    };
    assert_eq!(kinds(&library.refusal(half)).len(), 2);
    let copy = library.created(DeskRecord {
        confirmed: [DeskDoubtKind::AlikeBarcode, DeskDoubtKind::SameIsbn].into(),
        ..alike
    });
    assert_ne!(copy, stored);
}

/// Item 7: the code of the back cover is on every copy, so it asks before being a label.
#[test]
fn an_isbn_read_as_the_barcode_is_a_finding() {
    let library = library();
    let typed = library.typed("9788535902778", "Romance Fictício");
    let refusal = library.refusal(typed.clone());
    assert_eq!(kinds(&refusal), [DeskDoubtKind::IsbnAsBarcode]);
    library.created(DeskRecord {
        confirmed: [DeskDoubtKind::IsbnAsBarcode].into(),
        ..typed
    });
}

/// Items 10 and 11: the permission is of the command, and the branch is within the reach.
#[test]
fn only_whoever_may_creates_and_only_where_they_work() {
    let library = library();
    let sent = |staff: StaffId, record: DeskRecord| {
        let command = WriteCommand::Catalog(CatalogCommand::AddDeskRecord(Box::new(record)));
        library.store.submit_as(staff.0, command).unwrap().wait()
    };
    assert!(sent(library.manager, library.typed("1", "Primeiro")).is_err());
    sent(library.cataloger, library.typed("1", "Primeiro")).unwrap();
    library
        .store
        .change(
            library.manager,
            ProfileCommand::SetReach {
                staff: library.desk,
                reach: Reach::Only([library.central].into()),
            },
        )
        .unwrap();
    let there = DeskRecord {
        branch: library.annex,
        ..library.typed("2", "Segundo")
    };
    assert!(matches!(
        sent(library.desk, there),
        Err(CommandFailed::Rejected(WriteRefusal::OutOfReach { permission, branch }))
            if permission == Permission::FastCataloging && branch == library.annex
    ));
    sent(library.desk, library.typed("2", "Segundo")).unwrap();
    // Creating is not reviewing.
    let review = WriteCommand::Catalog(CatalogCommand::ReviewDeskRecord(DeskRecordReview {
        instance: library.list().records[0].record.instance,
        show: true,
    }));
    let sent = library.store.submit_as(library.desk.0, review).unwrap();
    assert!(sent.wait().is_err());
    assert_eq!(library.list().total, 2);
}

/// Items 15 and 16: the two reviews, the record's own form, and a record already gone.
#[test]
fn a_record_leaves_the_list_only_when_someone_decides() {
    let library = library();
    let [shown, kept, edited] = ["Primeiro", "Segundo", "Terceiro"]
        .map(|title| library.created(library.typed(title, title)));
    library.review(shown, true).unwrap();
    library.review(kept, false).unwrap();
    assert!(!library.hidden(shown));
    assert!(library.hidden(kept));
    let written = library.audited();
    assert!(matches!(
        refused(library.review(kept, true)),
        DeskRecordRefusal::NotWaiting(instance) if instance == kept
    ));
    assert_eq!(library.audited(), written);
    assert!(library.hidden(kept), "a refused review shows nothing");

    let change = |change| {
        let version = library.store.instance(edited).unwrap().unwrap().version;
        let update = InstanceUpdate {
            instance: edited,
            row_version: version,
            changes: vec![change],
        };
        let command = WriteCommand::Catalog(CatalogCommand::UpdateInstance(Box::new(update)));
        library.store.submit(command).unwrap().wait().unwrap();
    };
    change(InstanceChange::Title("Terceiro livro".to_owned()));
    assert_eq!(library.list().total, 1, "completing it is not showing it");
    change(InstanceChange::OpacHidden(false));
    assert_eq!(library.list().total, 0);
}

/// Item 15: a record in the bin is not waiting, and does not wait again when it comes back.
#[test]
fn a_deleted_record_leaves_the_list() {
    let library = library();
    let instance = library.created(library.typed("0042", "Romance Fictício"));
    let block = EntityRef {
        entity: EntityKind::Instance,
        id: instance.0,
    };
    let preview = library.store.deletion_preview(block).unwrap().unwrap();
    let deletion = BlockDeletion {
        block,
        read: preview.read,
        with_items: true,
        emptied: (!preview.emptied.is_empty()).then_some(EmptiedAbove::Stay),
    };
    let command = WriteCommand::Catalog(CatalogCommand::DeleteBlock(deletion));
    library.store.submit(command).unwrap().wait().unwrap();
    assert_eq!(library.list().total, 0);
}

/// Item 14: the oldest first, and a page past the end is the last one.
#[test]
fn the_list_has_pages() {
    let library = library();
    for number in 0..=DESK_RECORDS_PER_PAGE {
        let label = format!("L{:04}", number + 1);
        library.created(library.typed(&label, &label));
    }
    let first = library.list();
    assert_eq!(first.records.len(), DESK_RECORDS_PER_PAGE);
    assert_eq!(first.records[0].record.title, "L0001");
    let last = library.store.desk_records(99).unwrap();
    assert_eq!((last.page, last.records.len()), (2, 1));
    assert_eq!(
        last.total,
        u64::try_from(DESK_RECORDS_PER_PAGE + 1).unwrap()
    );
}
