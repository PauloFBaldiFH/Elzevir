// SPDX-License-Identifier: GPL-3.0-or-later
//! The digital files of `switch-from-koha`: Koha's public uploaded files that records link
//! to through `opac-retrieve-file.pl` become published deposits
//! (docs/specs/repository/deposit.md, item 28; docs/specs/migration/koha-cutover.md,
//! item 9a).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Arc;

use elzevir_app::catalog::{CatalogCommand, PropertyEdit, PropertyStatements, StatementReader};
use elzevir_app::commands::WriteCommand;
use elzevir_app::koha_migration::{
    KohaPlan, PlannedDeposit, PlannedUpload, UploadLeftover, media_type, upload_addresses,
    without_addresses,
};
use elzevir_app::repository as r;
use elzevir_domain::statement::{EntityKind, EntityRef, Statement};
use elzevir_store::ElzevirStore;
use elzevir_store::repository::MetadataStore;

use crate::institution_repository::{InstitutionRepository, WallClock};
use crate::repository_cli::{new_id, offline_actor};
use crate::repository_fs::{FsObjectStore, MAX_BYTES, MIN_FREE};

/// The properties whose locators a migrated file leaves.
const LOCATOR_PROPERTIES: [&str; 2] = ["electronicLocator", "supplementaryContent"];

/// What the step did, for the report: counts only, never a name or a record.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct UploadsDone {
    /// Deposits published.
    pub(crate) deposits: usize,
    /// Files stored in them.
    pub(crate) files: usize,
    /// Their bytes.
    pub(crate) bytes: u64,
    /// Deposits left as drafts: their record is hidden from the OPAC, or their primary
    /// file could not be stored.
    pub(crate) drafts: usize,
    /// Links left out, by why.
    pub(crate) left: BTreeMap<UploadLeftover, usize>,
}

/// Where the step reads and writes.
pub(crate) struct Uploads<'a> {
    /// The institution's store.
    pub(crate) store: &'a Arc<ElzevirStore>,
    /// The institution's data directory and its lock, for the repository's objects.
    pub(crate) data: (&'a Path, Arc<crate::InstitutionLock>),
    /// Koha's `upload_path` and its temporary directory, as `--koha-uploads` and
    /// `--koha-temporary-uploads` give them.
    pub(crate) koha: KohaFolders<'a>,
}

/// Where Koha kept its uploads.
#[derive(Clone, Copy)]
pub(crate) struct KohaFolders<'a> {
    /// `upload_path`, for the permanent uploads.
    pub(crate) permanent: Option<&'a Path>,
    /// The temporary directory, for the temporary ones.
    pub(crate) temporary: Option<&'a Path>,
}

/// Brings the files, after the catalog and the covers.
pub(crate) fn migrate(at: &Uploads<'_>, plan: &KohaPlan) -> Result<UploadsDone, String> {
    let instance = |id| EntityRef {
        entity: EntityKind::Instance,
        id,
    };
    let mut links = Vec::new();
    for found in at
        .store
        .koha_upload_instances()
        .map_err(|e| e.to_string())?
    {
        let statements = at
            .store
            .statements(instance(found.0))
            .map_err(|e| e.to_string())?;
        links.push((found, upload_addresses(&statements)));
    }
    let planned = plan.uploads_plan(links);
    let mut done = UploadsDone {
        left: planned.left,
        ..UploadsDone::default()
    };
    if planned.deposits.is_empty() {
        return Ok(done);
    }
    let koha = at.koha;
    if koha.permanent.is_none() && koha.temporary.is_none() {
        for file in planned.deposits.iter().flat_map(|d| &d.files) {
            *done.left.entry(unfound(file)).or_default() += 1;
        }
        return Ok(done);
    }
    let (data_dir, lock) = (at.data.0, Arc::clone(&at.data.1));
    let repository = InstitutionRepository {
        metadata: MetadataStore::shared(Arc::clone(at.store)),
        objects: FsObjectStore::new(data_dir, lock, MAX_BYTES, MIN_FREE)
            .map_err(|e| format!("repository: {e}"))?,
        clock: WallClock,
    };
    for deposit in planned.deposits {
        let migrated = bring(&repository, koha, &deposit, &mut done)?;
        if !migrated.is_empty() {
            drop_locators(at.store, deposit.instance.0, &migrated)?;
        }
    }
    Ok(done)
}

/// Stores one Instance's files and publishes its deposit; returns the addresses of the
/// files that came, or none when the deposit stays a draft.
fn bring(
    repository: &InstitutionRepository,
    koha: KohaFolders<'_>,
    deposit: &PlannedDeposit,
    done: &mut UploadsDone,
) -> Result<Vec<String>, String> {
    let readable: Vec<_> = deposit
        .files
        .iter()
        .filter_map(|file| match open(koha, file) {
            Ok(opened) => Some((file, opened)),
            Err(why) => {
                *done.left.entry(why).or_default() += 1;
                None
            }
        })
        .collect();
    if readable.is_empty() {
        return Ok(Vec::new());
    }
    let actor = offline_actor().map_err(|e| e.to_string())?;
    let id = r::DepositId(new_id().map_err(|e| e.to_string())?);
    let not_stored = |done: &mut UploadsDone, count: usize| {
        *done.left.entry(UploadLeftover::NotStored).or_default() += count;
        done.drafts += 1;
    };
    if repository
        .create_draft(actor, id, r::InstanceId(deposit.instance.0))
        .is_err()
    {
        *done.left.entry(UploadLeftover::NotStored).or_default() += readable.len();
        return Ok(Vec::new());
    }
    let mut migrated = Vec::new();
    let mut bytes = 0;
    let total = readable.len();
    for (position, (file, opened)) in readable.into_iter().enumerate() {
        let role = if position == 0 {
            r::FileRole::Primary
        } else {
            r::FileRole::Supplement
        };
        match store(repository, actor, id, (file, role), opened) {
            Ok(size) => {
                migrated.push(file.address.clone());
                bytes += size;
            }
            // Without its primary file the deposit cannot be published: it stays a draft
            // for the staff, and every locator stays on the Instance.
            Err(()) if position == 0 => {
                not_stored(done, total);
                return Ok(Vec::new());
            }
            Err(()) => *done.left.entry(UploadLeftover::NotStored).or_default() += 1,
        }
    }
    if repository.publish(actor, id).is_err() {
        not_stored(done, migrated.len());
        return Ok(Vec::new());
    }
    done.deposits += 1;
    done.files += migrated.len();
    done.bytes += bytes;
    Ok(migrated)
}

/// Why `planned` cannot be read when its folder was not given.
const fn unfound(planned: &PlannedUpload) -> UploadLeftover {
    if planned.upload.permanent {
        UploadLeftover::NoDirectory
    } else {
        UploadLeftover::Temporary
    }
}

/// The file of `planned` under Koha's folder for it, with its size checked against Koha's
/// `filesize` and the repository's limit.
///
/// Koha: `Koha::UploadedFile::full_path`, under `upload_path` or the temporary directory.
fn open(koha: KohaFolders<'_>, planned: &PlannedUpload) -> Result<(File, u64), UploadLeftover> {
    let root = if planned.upload.permanent {
        koha.permanent
    } else {
        koha.temporary
    };
    let path = root.ok_or_else(|| unfound(planned))?.join(&planned.path);
    let file = File::open(&path).map_err(|_| UploadLeftover::Missing)?;
    let metadata = file.metadata().map_err(|_| UploadLeftover::Missing)?;
    if !metadata.is_file() {
        return Err(UploadLeftover::Missing);
    }
    let size = metadata.len();
    if planned
        .upload
        .filesize
        .is_some_and(|expected| expected != size)
    {
        return Err(UploadLeftover::SizeDiffers);
    }
    if size > MAX_BYTES {
        return Err(UploadLeftover::TooBig);
    }
    Ok((file, size))
}

/// Adds one public file and stores its bytes; its media type comes from its first bytes.
fn store(
    repository: &InstitutionRepository,
    actor: r::Operator,
    deposit: r::DepositId,
    (planned, role): (&PlannedUpload, r::FileRole),
    (mut file, size): (File, u64),
) -> Result<u64, ()> {
    let id = r::FileId(new_id().map_err(drop)?);
    let name = planned.upload.filename.clone();
    repository
        .add_file(
            actor,
            deposit,
            r::FileDescription {
                id,
                label: name.clone(),
                role,
                access: r::FileAccess::Public,
            },
        )
        .map_err(drop)?;
    let mut head = Vec::with_capacity(16);
    (&mut file).take(16).read_to_end(&mut head).map_err(drop)?;
    let upload = r::Upload {
        deposit,
        file: id,
        operation: r::OperationId(new_id().map_err(drop)?),
        expected_current_seq: None,
        display_name: name,
        media_type: media_type(&head).to_owned(),
    };
    let mut source = Cursor::new(head).chain(file);
    repository
        .upload(actor, upload, &mut source, None)
        .map_err(drop)?;
    Ok(size)
}

/// Removes the migrated locators from the Instance: its exports derive the deposit's
/// address instead (deposit.md, items 24 and 26).
fn drop_locators(store: &ElzevirStore, instance: i64, migrated: &[String]) -> Result<(), String> {
    let subject = EntityRef {
        entity: EntityKind::Instance,
        id: instance,
    };
    let statements = store.statements(subject).map_err(|e| e.to_string())?;
    let kept = without_addresses(&statements, migrated);
    let row_version = store
        .version(subject)
        .map_err(|e| e.to_string())?
        .ok_or("the Instance went away")?;
    let changes = LOCATOR_PROPERTIES
        .iter()
        .map(|property| PropertyStatements {
            property: (*property).to_owned(),
            statements: kept
                .iter()
                .filter(|statement| statement.property == *property)
                .cloned()
                .collect::<Vec<Statement>>(),
        })
        .collect();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::EditStatements(
            Box::new(PropertyEdit {
                subject,
                row_version,
                changes,
            }),
        )))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    Ok(())
}

const fn reason(why: UploadLeftover) -> &'static str {
    match why {
        UploadLeftover::NotPublic => "not public in Koha",
        UploadLeftover::Temporary => {
            "a temporary upload, and --koha-temporary-uploads was not given"
        }
        UploadLeftover::NoSuchUpload => "no uploaded file with that hash",
        UploadLeftover::UnsafePath => "a directory or file name that leaves the upload path",
        UploadLeftover::NoDirectory => "a permanent upload, and --koha-uploads was not given",
        UploadLeftover::Missing => "no file at its path",
        UploadLeftover::SizeDiffers => "a size other than Koha recorded",
        UploadLeftover::TooBig => "larger than the repository takes",
        UploadLeftover::NotStored => "the repository did not store it",
    }
}

/// The report: counts only (item 28). A link left out stays on its record.
pub(crate) fn report(done: &UploadsDone) -> String {
    let mut text = format!(
        "digital files: {} deposits published with {} files ({} bytes)\n",
        done.deposits, done.files, done.bytes
    );
    // Writing to a String cannot fail.
    if done.drafts > 0 {
        writeln!(
            text,
            "digital files: {} deposits left as drafts (record hidden from the OPAC, or its \
             first file not stored)",
            done.drafts
        )
        .unwrap_or_default();
    }
    for (why, count) in &done.left {
        writeln!(
            text,
            "digital files left out, their link kept on the record: {count}: {}",
            reason(*why)
        )
        .unwrap_or_default();
    }
    text
}
