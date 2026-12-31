// SPDX-License-Identifier: GPL-3.0-or-later
//! A write that fails, in each of the seven indexes, and the damage an index opens with.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use elzevir_app::acquisition_search::{AcquisitionBatch, AcquisitionIndex, SuggestionDocument};
use elzevir_app::authority_search::{AuthorityBatch, AuthorityDocument, AuthorityIndex};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::contents::ContentId;
use elzevir_app::lone_works::{LoneWorkBatch, LoneWorkDocument, LoneWorkIndex};
use elzevir_app::page_search::{PageBatch, PageIndex, PageSearchDocument};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::search::{IndexBatch, SearchIndex};
use elzevir_app::subscription_search::{
    SubscriptionBatch, SubscriptionDocument, SubscriptionIndex,
};
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_app::system_health::IndexedDocuments;
use elzevir_domain::catalog::{AgentId, BranchId, InstanceId, WorkId};
use elzevir_domain::suggestion::SuggestionStatus;
use tantivy::directory::error::{DeleteError, OpenWriteError};
use tantivy::directory::{
    Directory, FileHandle, RamDirectory, WatchCallback, WatchHandle, WritePtr,
};

use super::*;
use crate::{
    AcquisitionsIndex, PagesIndex, TantivyAuthorities, TantivyIndex, TantivyLoneWorks,
    TantivySubscriptions,
};

/// A disk that refuses new files while it is full.
#[derive(Debug, Clone, Default)]
struct Disk {
    files: RamDirectory,
    full: Arc<AtomicBool>,
}

impl Directory for Disk {
    fn get_file_handle(&self, path: &Path) -> Result<Arc<dyn FileHandle>, OpenReadError> {
        self.files.get_file_handle(path)
    }

    fn delete(&self, path: &Path) -> Result<(), DeleteError> {
        self.files.delete(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, OpenReadError> {
        self.files.exists(path)
    }

    fn open_write(&self, path: &Path) -> Result<WritePtr, OpenWriteError> {
        if self.full.load(Ordering::Relaxed) {
            let cause = io::Error::from(io::ErrorKind::StorageFull);
            return Err(OpenWriteError::wrap_io_error(cause, path.to_path_buf()));
        }
        self.files.open_write(path)
    }

    fn atomic_read(&self, path: &Path) -> Result<Vec<u8>, OpenReadError> {
        self.files.atomic_read(path)
    }

    fn atomic_write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        self.files.atomic_write(path, data)
    }

    fn sync_directory(&self) -> io::Result<()> {
        self.files.sync_directory()
    }

    fn watch(&self, callback: WatchCallback) -> tantivy::Result<WatchHandle> {
        self.files.watch(callback)
    }
}

/// Puts one document in an index, replaces it while the disk is full, and again once there
/// is room. The document must be there all the time: it is what the search lost before.
fn a_full_disk_costs_nothing<T: IndexedDocuments>(
    schema: Schema,
    start: impl FnOnce(Index) -> T,
    apply: impl Fn(&T, i64) -> Result<(), SearchError>,
) {
    let disk = Disk::default();
    let index = start(Index::create(disk.clone(), schema, IndexSettings::default()).unwrap());
    let held = || (index.last_change().unwrap(), index.documents().unwrap());
    apply(&index, 1).unwrap();
    assert_eq!(held(), (1, 1));

    disk.full.store(true, Ordering::Relaxed);
    for _ in 0..3 {
        apply(&index, 2).unwrap_err();
        assert_eq!(held(), (1, 1), "a failed write changes nothing");
    }

    disk.full.store(false, Ordering::Relaxed);
    for change in 2..5 {
        apply(&index, change).unwrap();
        assert_eq!(held(), (change, 1), "the document is still there");
    }
}

#[test]
fn a_full_disk_costs_the_catalog_nothing() {
    for parallelism in [
        Parallelism::Serial,
        Parallelism::Threads(std::num::NonZeroUsize::new(2).unwrap()),
    ] {
        let (schema, fields) = crate::schema::build();
        a_full_disk_costs_nothing(
            schema,
            |index| TantivyIndex::start(index, fields, parallelism).unwrap(),
            |index, cursor| {
                index.apply(IndexBatch {
                    upserts: vec![crate::tests::document(1, 1, None, &[], &[])],
                    removals: Vec::new(),
                    cursor,
                    unread: Vec::new(),
                })
            },
        );
    }
}

#[test]
fn a_full_disk_costs_the_other_indexes_nothing() {
    let (schema, fields) = crate::lone_works::schema();
    a_full_disk_costs_nothing(
        schema,
        |index| TantivyLoneWorks::start(index, fields).unwrap(),
        |index, cursor| {
            index.apply(LoneWorkBatch {
                upserts: vec![LoneWorkDocument {
                    id: WorkId(1),
                    title: "Obra".to_owned(),
                    title_key: "obra".to_owned(),
                    contributors: Vec::new(),
                }],
                removals: Vec::new(),
                cursor,
            })
        },
    );

    let (schema, fields) = crate::whole::schema();
    a_full_disk_costs_nothing(
        schema,
        |index| PagesIndex::over(crate::whole::WholeIndex::start(index, fields).unwrap()),
        |index, cursor| {
            index.apply(PageBatch {
                pages: Some(vec![PageSearchDocument {
                    id: ContentId(1),
                    title: "Página".to_owned(),
                    text: "Texto".to_owned(),
                }]),
                cursor,
            })
        },
    );

    let (schema, fields) = crate::authorities::schema();
    a_full_disk_costs_nothing(
        schema,
        |index| TantivyAuthorities::start(index, fields).unwrap(),
        |index, cursor| {
            index.apply(AuthorityBatch {
                upserts: vec![AuthorityDocument {
                    authority: LinkedAuthority::Agent(AgentId(1)),
                    heading: "Assis, Machado de".to_owned(),
                    variants: Vec::new(),
                    works: 1,
                }],
                removals: Vec::new(),
                cursor,
            })
        },
    );

    let (schema, fields) = crate::subscriptions::schema();
    a_full_disk_costs_nothing(
        schema,
        |index| TantivySubscriptions::start(index, fields).unwrap(),
        |index, cursor| {
            index.apply(SubscriptionBatch {
                upserts: vec![SubscriptionDocument {
                    id: SubscriptionId(1),
                    instance: InstanceId(1),
                    title: "Revista".to_owned(),
                    title_key: "revista".to_owned(),
                    issns: Vec::new(),
                    call_number: None,
                    branch: BranchId(1),
                    vendor: None,
                    closed: false,
                    end_date: None,
                }],
                removals: Vec::new(),
                cursor,
            })
        },
    );

    let (schema, fields) = crate::acquisitions::schema();
    a_full_disk_costs_nothing(
        schema,
        |index| AcquisitionsIndex::start(index, fields).unwrap(),
        |index, cursor| {
            index.apply(AcquisitionBatch {
                upserts: vec![SuggestionDocument {
                    id: SuggestionId(1),
                    title: "Sugestão".to_owned(),
                    author: None,
                    publisher: None,
                    series: None,
                    isbn: None,
                    status: SuggestionStatus::Pending,
                    branch: None,
                    archived: false,
                }],
                removals: Vec::new(),
                vendors: Vec::new(),
                gone_vendors: Vec::new(),
                lines: Vec::new(),
                gone_lines: Vec::new(),
                invoices: Vec::new(),
                gone_invoices: Vec::new(),
                cursor,
            })
        },
    );
}

/// The first file of the index in `directory` with this extension.
fn segment(directory: &Path, extension: &str) -> PathBuf {
    let files = std::fs::read_dir(directory).unwrap();
    let mut found: Vec<PathBuf> = files
        .map(|file| file.unwrap().path())
        .filter(|path| path.extension().is_some_and(|own| own == extension))
        .collect();
    found.sort();
    found.remove(0)
}

fn scramble(path: &Path) {
    let mut bytes = std::fs::read(path).unwrap();
    for byte in bytes.iter_mut().step_by(7) {
        *byte ^= 0x5a;
    }
    std::fs::write(path, bytes).unwrap();
}

/// A way of damaging the index in a folder, by name.
type Damage = (&'static str, fn(&Path));

const DAMAGE: [Damage; 9] = [
    ("the list of files is empty", |d| {
        std::fs::write(d.join("meta.json"), b"").unwrap();
    }),
    ("the list of files is cut short", |d| {
        let bytes = std::fs::read(d.join("meta.json")).unwrap();
        std::fs::write(d.join("meta.json"), &bytes[..bytes.len() / 2]).unwrap();
    }),
    ("the position is not a number", |d| {
        let text = std::fs::read_to_string(d.join("meta.json")).unwrap();
        let text = text.replace("\"payload\": \"7\"", "\"payload\": \"x\"");
        let text = text.replace("\"payload\":\"7\"", "\"payload\":\"x\"");
        std::fs::write(d.join("meta.json"), text).unwrap();
    }),
    ("the list of kept files is empty", |d| {
        std::fs::write(d.join(".managed.json"), b"").unwrap();
    }),
    ("a file is gone", |d| {
        std::fs::remove_file(segment(d, "store")).unwrap();
    }),
    ("a file is empty", |d| {
        std::fs::write(segment(d, "fast"), b"").unwrap();
    }),
    ("a file is cut short", |d| {
        let path = segment(d, "term");
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(path, &bytes[..bytes.len() / 2]).unwrap();
    }),
    ("the words are scrambled", |d| scramble(&segment(d, "idx"))),
    ("one byte of a document changed", |d| {
        let path = segment(d, "store");
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[0] ^= 1;
        std::fs::write(path, bytes).unwrap();
    }),
];

#[test]
fn damage_is_told_apart_when_the_index_opens() {
    let open = |directory: &Path| TantivyIndex::open(directory, Parallelism::Serial);
    for (damage, hurt) in DAMAGE {
        let folder = tempfile::tempdir().unwrap();
        let index = open(folder.path()).unwrap();
        index
            .apply(IndexBatch {
                upserts: vec![crate::tests::document(1, 1, None, &[], &[])],
                removals: Vec::new(),
                cursor: 7,
                unread: Vec::new(),
            })
            .unwrap();
        drop(index);
        assert_eq!(open(folder.path()).unwrap().cursor().unwrap(), 7);
        hurt(folder.path());
        let refused = open(folder.path()).err();
        assert!(
            matches!(refused, Some(OpenError::Damaged(_))),
            "{damage}: {refused:?}"
        );

        // Set aside, it opens again as a new one, and what was damaged is kept.
        let aside = folder.path().join("damaged").join("records");
        set_aside(folder.path(), &aside).unwrap();
        assert_eq!(open(folder.path()).unwrap().cursor().unwrap(), 0);
        assert!(std::fs::read_dir(&aside).unwrap().count() > 1);
    }
}

#[test]
fn an_index_in_use_is_not_damaged() {
    let folder = tempfile::tempdir().unwrap();
    let _using = PagesIndex::open(folder.path()).unwrap();
    let refused = PagesIndex::open(folder.path()).err();
    assert!(
        matches!(refused, Some(OpenError::Refused(_))),
        "{refused:?}"
    );
}
