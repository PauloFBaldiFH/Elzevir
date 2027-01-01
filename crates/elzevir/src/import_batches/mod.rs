// SPDX-License-Identifier: GPL-3.0-or-later
//! Private, revisioned staging and the on-disk confirmation boundary.

use std::collections::BTreeSet;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Seek, Write};
use std::path::Path;

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, DirBuilder, OpenOptions};
use elzevir_app::import::batches::{
    BatchError, BatchRefusal, BatchState as State, BatchSummary, MAX_BATCH_MANIFEST_BYTES,
    SourceInputs, SourceSet,
};
use elzevir_app::import::containers::{self, Inventory};
use elzevir_app::import::edits::{Recipe, RenderReport, render_page};
use elzevir_app::import::preview::{MAX_IMPORT_FILE_BYTES, PreviewError};
use elzevir_app::import::sheet::TableSettings;
use elzevir_app::import::table::{Delimiter, Encoding};
use elzevir_app::import_detection::{
    Detection, Evidence, ImportFormat, MAX_DETECTION_BYTES, detect_format, select_prepared,
    table_delimiter,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod expiry;
mod item_index;
mod link_index;
mod relations;
mod row_index;
mod scratch;
mod source_set;
mod table_set;
mod whole_review;
pub(crate) use relations::Part;
pub(crate) use whole_review::Last;

// Staging limits (docs/specs/catalog/import-recipe.md, Keeping preserved cells and
// lineage, point 11): each operator may hold 10 batches and 4 GiB, and the library as a
// whole 16 GiB; one batch holds at most 1 GiB.
const MAX_STAGED_BATCHES: usize = 10;
const MAX_STAGED_BATCH_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_OPERATOR_BYTES: u64 = 4 * MAX_STAGED_BATCH_BYTES;
const MAX_LIBRARY_BYTES: u64 = 16 * MAX_STAGED_BATCH_BYTES;
const MANIFEST_RESERVATION: u64 = 2 * MAX_BATCH_MANIFEST_BYTES;
// Every batch reserves its manifest slots, so the library ceiling bounds the batches too.
const MAX_LIBRARY_BATCHES: u64 = MAX_LIBRARY_BYTES / MANIFEST_RESERVATION;
const VERSION: u32 = 1;
const ROOT: &str = "imports";
const LOCK: &str = ".lock";
const RELATION_LOCK: &str = "import-relations.lock";
const READER_LOCK: &str = "review.lock";
const CANCEL_READ: &str = "review.cancel";
const SOURCE: &str = "original";
const MANIFEST: &str = "manifest.json";
const NEXT: &str = "manifest.next";
const RECIPE: &str = "recipe.json";
const RECIPE_NEXT: &str = "recipe.next";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Batch {
    version: u32,
    institution: String,
    operator: u64,
    pub(crate) id: String,
    format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selected: Option<ImportFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) class: Option<elzevir_app::import::independent::Class>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    table_separator: Option<Delimiter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) archive: Option<Inventory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sources: Option<SourceSet>,
    sha256: String,
    pub(crate) revision: u64,
    pub(crate) state: State,
    pub(crate) recipe: Recipe,
    pub(crate) preview_sha256: Option<String>,
    pub(crate) receipt: Option<serde_json::Value>,
    /// Records the confirmation began to send, so that one that stops midway says how far it
    /// went (docs/specs/catalog/import.md, item 13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sent: Option<u64>,
    /// The records whose order lines were made, by zero-based position
    /// (docs/specs/acquisitions/orders.md, item 15).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) ordered: BTreeSet<u64>,
}

pub(crate) struct Batches {
    data: Dir,
    root: Dir,
    _lock: std::fs::File,
    institution: String,
    operator: u64,
    /// Set where the daily removal runs, so summaries carry its date.
    retention: Option<crate::import_config::ImportRetention>,
}

impl Batches {
    pub(crate) fn open(data: &Path, operator: u64, create: bool) -> Result<Self, String> {
        if operator == 0 {
            return Err(
                "an existing institution directory and positive operator are required".into(),
            );
        }
        Self::open_as(data, operator, create)
    }

    /// Opens the batches as `operator`, 0 for the daily removal, which owns none.
    fn open_as(data: &Path, operator: u64, create: bool) -> Result<Self, String> {
        if !std::fs::symlink_metadata(data).is_ok_and(|meta| meta.is_dir()) {
            return Err(
                "an existing institution directory and positive operator are required".into(),
            );
        }
        let absolute = data.canonicalize().map_err(io_error)?;
        let institution = format!(
            "{:x}",
            Sha256::digest(absolute.as_os_str().as_encoded_bytes())
        );
        let parent = absolute
            .parent()
            .ok_or("institution directory needs a parent")?;
        let name = absolute
            .file_name()
            .ok_or("institution directory needs a name")?;
        let parent =
            Dir::open_ambient_dir(parent, cap_std::ambient_authority()).map_err(io_error)?;
        let data = parent.open_dir_nofollow(name).map_err(io_error)?;
        if create {
            match create_dir(&data, ROOT) {
                Ok(()) => sync_dir(&data)?,
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(io_error(error)),
            }
        }
        let root = open_private_dir(&data, ROOT)?;
        let lock = lock_file(&root, LOCK)?;
        let batches = Self {
            data,
            root,
            _lock: lock,
            institution,
            operator,
            retention: None,
        };
        batches.sweep_scratch();
        Ok(batches)
    }

    /// Removes key scratch left by a crash, unless an analysis is running now.
    ///
    /// Best effort: a batch whose scratch cannot be removed here still counts
    /// it against the quota, and its next analysis or cleanup removes it.
    fn sweep_scratch(&self) {
        // A busy relation lock means a live analysis owns its scratch.
        let Ok(_analysis) = lock_file(&self.data, RELATION_LOCK) else {
            return;
        };
        let Ok(entries) = self.root.entries() else {
            return;
        };
        for name in entries.filter_map(|entry| entry.ok().map(|e| e.file_name())) {
            if let Some(Ok(dir)) = name
                .to_str()
                .filter(|id| valid_id(id))
                .map(|id| self.batch_dir(id))
            {
                // Ignored on purpose, as the doc comment explains.
                scratch::remove(&dir).ok();
            }
        }
    }

    /// Spill budget for one key inspection: never more than the quota left.
    fn spill_limit(&self) -> Result<u64, String> {
        Ok(scratch::MAX_KEY_SPILL_BYTES.min(self.usage()?.left()))
    }

    /// Stages one original. `mixed_access` says whether the operator may hold
    /// mixed sources; without it, a SQL dump must declare catalog tables only.
    pub(crate) fn stage(
        &self,
        source: impl Read,
        selected: Option<ImportFormat>,
        mixed_access: bool,
    ) -> Result<Batch, SourceFailure> {
        self.stage_with("", |batch, dir, available| {
            let mut output = create_file(dir, SOURCE)?;
            let mut source = HashInput::new(source);
            copy_bounded(&mut source, &mut output, available)?;
            output.sync_all().map_err(io_error)?;
            drop(output);
            self.choose_format(batch, selected, mixed_access)?;
            batch.sha256 = source.digest();
            Ok(())
        })
    }

    #[cfg(test)]
    pub(crate) fn stage_set(&self, origin: String, inputs: SourceInputs) -> Result<Batch, String> {
        self.stage_sources(origin, inputs, None, None)
    }

    pub(crate) fn stage_archive_set(
        &self,
        batch: &Batch,
        origin: String,
        positions: &[usize],
    ) -> Result<Batch, String> {
        use elzevir_app::import::batches::{MAX_SOURCE_MEMBERS, SourceInput};
        let entries = &batch
            .archive
            .as_ref()
            .ok_or("expected an archive inventory")?
            .entries;
        if positions.is_empty() || positions.len() > MAX_SOURCE_MEMBERS {
            return Err("invalid number of selected archive members".into());
        }
        let paths = positions
            .iter()
            .map(|n| {
                n.checked_sub(1)
                    .and_then(|i| entries.get(i))
                    .map(|entry| entry.member.clone())
                    .ok_or("unknown archive member")
            })
            .collect::<Result<Vec<_>, _>>()?;
        let files = containers::selected_files(&self.archive_source(batch)?, &paths)
            .map_err(|err| err.to_string())?;
        let inputs: Vec<_> = files
            .into_iter()
            .zip(&paths)
            .map(|(bytes, path)| {
                let name = path
                    .last()
                    .and_then(|part| part.rsplit('/').next())
                    .ok_or("missing archive member name")?
                    .to_owned();
                Ok(SourceInput {
                    name,
                    input: Box::new(io::Cursor::new(bytes)),
                })
            })
            .collect();
        self.stage_sources(
            origin,
            Box::new(inputs.into_iter()),
            Some((&batch.sha256, paths)),
            None,
        )
    }

    pub(crate) fn stage_sources(
        &self,
        origin: String,
        inputs: SourceInputs,
        archive: Option<(&str, Vec<Vec<String>>)>,
        class: Option<elzevir_app::import::independent::Class>,
    ) -> Result<Batch, String> {
        self.stage_with("SourceSet", |batch, dir, available| {
            let mut file = create_file(dir, SOURCE)?;
            let mut set = source_set::capture(origin, inputs, &mut file, available)?;
            if let Some((digest, paths)) = archive {
                set.archive_sha256 = Some(digest.to_owned());
                for (member, path) in set.members.iter_mut().zip(paths) {
                    member.archive_path = Some(path);
                }
            }
            file.sync_all().map_err(io_error)?;
            batch.sha256 = source_set::stamp(&set)?;
            batch.sources = Some(set);
            batch.class = class;
            Ok(())
        })
    }

    pub(crate) fn verify_set(&self, batch: &Batch, set: &SourceSet) -> Result<(), String> {
        if source_set::stamp(set)? != batch.sha256 {
            return Err("source set manifest changed".into());
        }
        source_set::verify(set, read_file(&self.batch_dir(&batch.id)?, SOURCE)?)
    }

    fn stage_with<E: From<String> + std::fmt::Display>(
        &self,
        format: &str,
        capture: impl FnOnce(&mut Batch, &Dir, u64) -> Result<(), E>,
    ) -> Result<Batch, E> {
        self.usage()?.room_for_a_batch()?;
        let id = crate::backup_archive::identifier()?;
        create_dir(&self.root, &id).map_err(io_error)?;
        let captured = sync_dir(&self.root).map_err(E::from);
        match captured.and_then(|()| self.capture(&id, format, capture)) {
            Ok(batch) => Ok(batch),
            Err(error) => {
                self.root
                    .remove_dir_all(&id)
                    .map_err(|_| format!("{error}. Private batch {id} requires cleanup"))?;
                Err(error)
            }
        }
    }

    fn capture<E: From<String>>(
        &self,
        id: &str,
        format: &str,
        capture: impl FnOnce(&mut Batch, &Dir, u64) -> Result<(), E>,
    ) -> Result<Batch, E> {
        let mut batch = Batch {
            version: VERSION,
            institution: self.institution.clone(),
            operator: self.operator,
            id: id.into(),
            format: format.to_owned(),
            sources: None,
            class: None,
            selected: None,
            table_separator: None,
            archive: None,
            sha256: String::new(),
            revision: 1,
            state: State::Preparing,
            recipe: Recipe::default(),
            preview_sha256: None,
            receipt: None,
            sent: None,
            ordered: BTreeSet::new(),
        };
        self.save(&batch)?;
        let dir = self.batch_dir(id)?;
        let available = self.available(&dir)?.min(MAX_IMPORT_FILE_BYTES as u64);
        capture(&mut batch, &dir, available)?;
        batch.state = State::Review;
        self.save(&batch)?;
        Ok(batch)
    }

    pub(crate) fn choose_format(
        &self,
        batch: &mut Batch,
        selected: Option<ImportFormat>,
        mixed_access: bool,
    ) -> Result<(), SourceFailure> {
        let input = read_file(&self.batch_dir(&batch.id)?, SOURCE)?;
        let mut prefix = Vec::new();
        input
            .take(MAX_DETECTION_BYTES as u64)
            .read_to_end(&mut prefix)
            .map_err(io_error)?;
        let detected = detect_format(&prefix);
        if matches!(
            detected.evidence,
            Evidence::ZipSignature | Evidence::GzipSignature
        ) {
            if selected.is_some_and(|format| format != ImportFormat::Archive) {
                return Err(SourceFailure::Other(
                    "select the member from the container inventory before choosing its reader"
                        .to_owned(),
                ));
            }
            let input = read_file(&self.batch_dir(&batch.id)?, SOURCE)?;
            batch.archive = Some(containers::inspect(&read_archive(input)?)?);
            batch.format = "Archive".into();
            batch.selected = selected;
            batch.table_separator = None;
            return Ok(());
        }
        if detected.format == ImportFormat::KohaFullBackup {
            let problem = elzevir_app::import::koha_sql::DumpProblem::FullBackup;
            return Err(problem.to_string().into());
        }
        let table = is_delimited(detected, selected);
        let format = if table {
            ImportFormat::Delimited
        } else {
            if detected.evidence == Evidence::MarcXmlWithoutNamespace {
                return Err(SourceFailure::Refused(BatchRefusal::XmlWithoutNamespace));
            }
            select_prepared(detected, selected)
                .ok_or_else(|| {
                    format!("unsupported or inconclusive input: {:?}", detected.evidence)
                })?
                .format
        };
        if format == ImportFormat::KohaSqlDump && !mixed_access {
            self.require_catalog_tables(batch)?;
        }
        batch.format = format!("{format:?}");
        batch.archive = None;
        batch.selected = selected;
        batch.table_separator = table
            .then(|| {
                table_delimiter(&prefix).or_else(|| {
                    (detected.evidence == Evidence::EmptyInput).then_some(Delimiter::Comma)
                })
            })
            .flatten();
        Ok(())
    }

    /// Refuses a partial SQL dump that declares a table outside the catalog, or that
    /// cannot be read far enough to tell (B-04): staff with cataloguing alone must
    /// not hold patron rows in a private batch.
    fn require_catalog_tables(&self, batch: &Batch) -> Result<(), String> {
        let input = BufReader::new(read_file(&self.batch_dir(&batch.id)?, SOURCE)?);
        match elzevir_app::import::koha_sql::declares_only_catalog_tables(input) {
            Ok(true) => Ok(()),
            Ok(false) | Err(_) => Err(
                "this SQL dump declares tables outside the catalog; stage it as a source set \
                 with permission for patrons and circulation"
                    .into(),
            ),
        }
    }

    pub(crate) fn load(&self, id: &str) -> Result<Batch, String> {
        let dir = self.batch_dir(id)?;
        let batch: Batch = load_json(read_file(&dir, MANIFEST)?)?;
        if batch.version != VERSION
            || batch.id != id
            || batch.operator != self.operator
            || batch.institution != self.institution
            || batch.revision == 0
        {
            return Err("incompatible batch or operator".into());
        }
        Ok(batch)
    }

    pub(crate) fn list(&self) -> Result<Vec<BatchSummary>, String> {
        self.usage()?;
        let mut batches = Vec::new();
        for entry in self.root.entries().map_err(io_error)? {
            let name = entry.map_err(io_error)?.file_name();
            // An incomplete manifest or another operator's batch is not visible.
            if let Some(id) = name.to_str()
                && let Ok(batch) = self.load(id)
            {
                batches.push(self.summary(&batch));
            }
        }
        batches.sort_unstable_by(|left, right| left.id.cmp(&right.id));
        Ok(batches)
    }

    pub(crate) fn save(&self, batch: &Batch) -> Result<(), String> {
        self.save_reserved(batch, 0)
    }

    pub(crate) fn save_reserved(&self, batch: &Batch, reserved: u64) -> Result<(), String> {
        let dir = self.batch_dir(&batch.id)?;
        remove_if_present(&dir, NEXT)?;
        let bytes = serde_json::to_vec(batch).map_err(|_| "cannot encode batch manifest")?;
        if bytes.len() as u64 > MAX_BATCH_MANIFEST_BYTES || reserved > self.available(&dir)? {
            return Err("batch manifest exceeds the available import quota".into());
        }
        let mut file = create_file(&dir, NEXT)?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(io_error)?;
        drop(file);
        dir.rename(NEXT, &dir, MANIFEST).map_err(io_error)?;
        sync_dir(&dir)
    }

    pub(crate) fn render(
        &self,
        batch: &Batch,
        from: Option<u64>,
    ) -> Result<(std::fs::File, RenderReport, String), BatchError> {
        let dir = self.batch_dir(&batch.id).map_err(BatchError::Invalid)?;
        let source = read_file(&dir, SOURCE).map_err(BatchError::Invalid)?;
        if source.metadata().map_err(invalid)?.len() > MAX_IMPORT_FILE_BYTES as u64 {
            return Err(BatchError::Invalid(
                "original exceeds the import file limit".into(),
            ));
        }
        let source = HashInput::new(source);
        let mut input = BufReader::new(source);
        let result = self.render_member(batch, from, &mut input, batch.selected)?;
        if input.into_inner().digest() != batch.sha256
            || format!("{:?}", result.1.detection.format) != batch.format
        {
            return Err(BatchError::Invalid("original identity changed".into()));
        }
        Ok(result)
    }

    pub(crate) fn render_member(
        &self,
        batch: &Batch,
        from: Option<u64>,
        input: impl BufRead,
        selected: Option<ImportFormat>,
    ) -> Result<(std::fs::File, RenderReport, String), BatchError> {
        let dir = self.batch_dir(&batch.id).map_err(BatchError::Invalid)?;
        let mut output = HashInput::new(tempfile::tempfile().map_err(invalid)?);
        let recipe = serde_json::to_vec(&(&batch.sha256, batch.revision, &batch.recipe))
            .map_err(|_| BatchError::Invalid("cannot encode preview identity".into()))?;
        output.hash.update(recipe);
        let limit = usize::try_from(self.available(&dir).map_err(BatchError::Invalid)?)
            .unwrap_or(usize::MAX)
            .min(MAX_IMPORT_FILE_BYTES);
        let report = render_page(input, &mut output, &batch.recipe, limit, from, selected)
            .map_err(|error| match error {
                PreviewError::Format(Detection {
                    evidence: Evidence::MarcXmlWithoutNamespace,
                    ..
                }) => BatchRefusal::XmlWithoutNamespace.into(),
                error => BatchError::Invalid(error.to_string()),
            })?;
        let stamp = format!("{:x}", output.hash.finalize());
        output.input.rewind().map_err(invalid)?;
        Ok((output.input, report, stamp))
    }

    /// SHA-256 of what was sent, by which the same file is known again.
    pub(crate) fn sent_sha256(batch: &Batch) -> String {
        batch.sha256.clone()
    }

    pub(crate) fn archive_source(&self, batch: &Batch) -> Result<Vec<u8>, String> {
        self.with_source(batch, |input| read_archive(input))
    }

    pub(crate) fn with_source<T>(
        &self,
        batch: &Batch,
        read: impl FnOnce(&mut dyn BufRead) -> Result<T, String>,
    ) -> Result<T, String> {
        let source = read_file(&self.batch_dir(&batch.id)?, SOURCE)?;
        if source.metadata().map_err(io_error)?.len() > MAX_IMPORT_FILE_BYTES as u64 {
            return Err("original exceeds the import file limit".into());
        }
        let mut input = BufReader::new(HashInput::new(source));
        let value = read(&mut input)?;
        if input.into_inner().digest() != batch.sha256 {
            return Err("original identity changed".into());
        }
        Ok(value)
    }

    pub(crate) fn table_stamp(
        batch: &Batch,
        prepared: &elzevir_app::import::sheet::PreparedTable,
    ) -> Result<String, String> {
        let mut output = HashInput::new(io::sink());
        serde_json::to_writer(
            &mut output,
            &("table", &batch.sha256, batch.revision, &batch.recipe),
        )
        .map_err(|error| error.to_string())?;
        for row in prepared.records() {
            serde_json::to_writer(&mut output, &(row.row, &row.record))
                .map_err(|error| error.to_string())?;
        }
        Ok(output.digest())
    }

    pub(crate) fn clean(&self, batch: &Batch) -> Result<(), String> {
        let dir = self.batch_dir(&batch.id)?;
        if batch.is_source_set() {
            remove_if_present(&dir, READER_LOCK)?;
            remove_if_present(&dir, CANCEL_READ)?;
        }
        remove_if_present(&dir, SOURCE)?;
        remove_if_present(&dir, NEXT)?;
        remove_if_present(&dir, RECIPE)?;
        remove_if_present(&dir, RECIPE_NEXT)?;
        scratch::remove(&dir)?;
        item_index::remove(&dir)?;
        link_index::remove(&dir)?;
        row_index::remove(&dir)?;
        whole_review::remove(&dir)?;
        if dir.entries().map_err(io_error)?.count() != 1 {
            return Err("unexpected batch files prevented cleanup".into());
        }
        dir.remove_file(MANIFEST).map_err(io_error)?;
        drop(dir);
        if let Err(error) = self.root.remove_dir(&batch.id) {
            self.save(batch)?;
            return Err(io_error(error));
        }
        sync_dir(&self.root)
    }

    fn batch_dir(&self, id: &str) -> Result<Dir, String> {
        if !valid_id(id) {
            return Err("invalid batch identity".into());
        }
        open_private_dir(&self.root, id)
    }

    /// What this operator's batches and the whole library's hold. A batch whose manifest
    /// cannot be read counts for the library only.
    fn usage(&self) -> Result<Usage, String> {
        let mut usage = Usage::default();
        let mut entries = 0_u64;
        for entry in self.root.entries().map_err(io_error)? {
            let name = entry.map_err(io_error)?.file_name();
            if name == LOCK {
                continue;
            }
            let id = name.to_str().ok_or("invalid import directory entry")?;
            entries += 1;
            if entries > MAX_LIBRARY_BATCHES {
                return Err(LIBRARY_FULL.into());
            }
            let dir = self.batch_dir(id)?;
            let bytes = size(&dir)?;
            usage.library = usage.library.saturating_add(bytes);
            if owner(&dir) == Some(self.operator) {
                usage.batches += 1;
                usage.operator = usage.operator.saturating_add(bytes);
            }
        }
        Ok(usage)
    }

    fn available(&self, dir: &Dir) -> Result<u64, String> {
        Ok(MAX_STAGED_BATCH_BYTES
            .saturating_sub(size(dir)?)
            .min(self.usage()?.left()))
    }
}

const LIBRARY_FULL: &str =
    "no import quota available for a new batch: the library holds 16 GiB of staged batches";

/// The staged bytes of one operator and of the library, and the operator's batches.
#[derive(Default)]
struct Usage {
    batches: usize,
    operator: u64,
    library: u64,
}

impl Usage {
    /// The bytes either limit still leaves.
    fn left(&self) -> u64 {
        MAX_OPERATOR_BYTES
            .saturating_sub(self.operator)
            .min(MAX_LIBRARY_BYTES.saturating_sub(self.library))
    }

    /// Refuses a new batch past either limit, naming it.
    fn room_for_a_batch(&self) -> Result<(), String> {
        if self.batches >= MAX_STAGED_BATCHES {
            return Err("import batch count limit exceeded: 10 staged batches per operator".into());
        }
        if self.operator > MAX_OPERATOR_BYTES - MANIFEST_RESERVATION {
            return Err(
                "no import quota available for a new batch: 4 GiB of staged batches per operator"
                    .into(),
            );
        }
        if self.library > MAX_LIBRARY_BYTES - MANIFEST_RESERVATION {
            return Err(LIBRARY_FULL.into());
        }
        Ok(())
    }
}

/// The operator a batch's manifest names; `None` when it cannot be read.
fn owner(dir: &Dir) -> Option<u64> {
    #[derive(Deserialize)]
    struct Owner {
        operator: u64,
    }
    read_file(dir, MANIFEST)
        .ok()
        .and_then(|file| load_json::<Owner>(file).ok())
        .map(|owner| owner.operator)
}

impl Batch {
    pub(crate) fn is_table(&self) -> bool {
        self.format == "Delimited"
    }

    pub(crate) fn table_settings(&self) -> Result<TableSettings, String> {
        self.settings_for(self.table_separator)
    }

    pub(crate) fn settings_for(
        &self,
        delimiter: Option<Delimiter>,
    ) -> Result<TableSettings, String> {
        if let Some(settings) = &self.recipe.table {
            return Ok(settings.clone());
        }
        let delimiter = delimiter.ok_or("choose a spreadsheet separator in the recipe")?;
        Ok(TableSettings {
            delimiter,
            encoding: Encoding::Utf8,
            profile: None,
            group_by: None,
        })
    }

    pub(crate) fn summary(&self) -> BatchSummary {
        BatchSummary {
            class: self.class,
            id: self.id.clone(),
            revision: self.revision,
            state: self.state,
            format: self.format.clone(),
            selected: self.selected,
            removal: None,
            unfinished: None,
        }
    }

    pub(crate) fn is_source_set(&self) -> bool {
        self.sources.is_some() || self.format == "SourceSet"
    }

    pub(crate) fn check_review(&self) -> Result<(), String> {
        if self.is_source_set() {
            return Err("source sets are inventory only".into());
        }
        if matches!(self.state, State::Review | State::Ready) {
            return Ok(());
        }
        Err(format!(
            "batch is {:?} and cannot be edited or previewed",
            self.state
        ))
    }
}

pub(crate) fn is_delimited(detected: Detection, selected: Option<ImportFormat>) -> bool {
    selected.is_none() && detected.format == ImportFormat::Delimited
        || selected == Some(ImportFormat::Delimited)
            && matches!(
                detected.evidence,
                Evidence::DelimitedRows
                    | Evidence::AmbiguousDelimiter
                    | Evidence::Inconclusive
                    | Evidence::EmptyInput
            )
}

pub(crate) fn read_recipe(path: &Path) -> Result<Recipe, String> {
    let bytes = read_manifest_bytes(open_path(path)?)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "import recipe must be UTF-8")?;
    Recipe::parse(text).map_err(|error| error.to_string())
}

pub(crate) fn read_manifest_bytes(file: std::fs::File) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    file.take(MAX_BATCH_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > MAX_BATCH_MANIFEST_BYTES {
        return Err("batch JSON or recipe exceeds its byte limit".into());
    }
    Ok(bytes)
}

fn load_json<T: serde::de::DeserializeOwned>(file: std::fs::File) -> Result<T, String> {
    let bytes = read_manifest_bytes(file)?;
    serde_json::from_slice(&bytes).map_err(|error| {
        format!(
            "invalid batch JSON at line {}, column {}",
            error.line(),
            error.column()
        )
    })
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Why a source could not be staged or read: too large, which the screen explains, or
/// something else, with its technical detail.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SourceFailure {
    #[error(transparent)]
    Refused(BatchRefusal),
    #[error("{0}")]
    Other(String),
}

impl From<String> for SourceFailure {
    fn from(detail: String) -> Self {
        Self::Other(detail)
    }
}

impl From<containers::Error> for SourceFailure {
    fn from(error: containers::Error) -> Self {
        match error {
            containers::Error::Limit(_) => Self::Refused(BatchRefusal::SourceTooLarge),
            other => Self::Other(other.to_string()),
        }
    }
}

impl From<SourceFailure> for BatchError {
    fn from(failure: SourceFailure) -> Self {
        match failure {
            SourceFailure::Refused(refusal) => Self::Refused(refusal),
            SourceFailure::Other(detail) => Self::Invalid(detail),
        }
    }
}

fn invalid(error: impl std::fmt::Display) -> BatchError {
    BatchError::Invalid(io_error(error))
}

fn io_error(error: impl std::fmt::Display) -> String {
    format!("cannot access private import files: {error}")
}

fn read_archive(input: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    input
        .take(MAX_IMPORT_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() > MAX_IMPORT_FILE_BYTES {
        return Err("archive exceeds the import file limit".into());
    }
    Ok(bytes)
}

fn copy_bounded(input: &mut impl Read, output: &mut impl Write, limit: u64) -> Result<u64, String> {
    let bytes = io::copy(&mut (&mut *input).take(limit), output).map_err(io_error)?;
    if input.read(&mut [0]).map_err(io_error)? != 0 {
        return Err(
            "source exceeds the available import quota: 1 GiB per batch, 4 GiB of \
             staged batches per operator and 16 GiB for the library"
                .into(),
        );
    }
    Ok(bytes)
}

fn size(dir: &Dir) -> Result<u64, String> {
    // Reserve both manifest slots even when they are empty so cancellation can still write.
    let mut length = MANIFEST_RESERVATION;
    for entry in dir.entries().map_err(io_error)? {
        let name = entry.map_err(io_error)?.file_name();
        if name == scratch::SCRATCH {
            length = length.saturating_add(scratch::size(dir)?);
            continue;
        }
        if name == item_index::DIRECTORY {
            length = length.saturating_add(item_index::size(dir)?);
            continue;
        }
        if name == link_index::DIRECTORY {
            length = length.saturating_add(link_index::size(dir)?);
            continue;
        }
        if name == whole_review::DIRECTORY {
            length = length.saturating_add(whole_review::size(dir)?);
            continue;
        }
        if let Some(index) = row_index::named(&name) {
            length = length.saturating_add(row_index::size(dir, index)?);
            continue;
        }
        let review_file = name == READER_LOCK || name == CANCEL_READ;
        let recipe = name == RECIPE || name == RECIPE_NEXT;
        if !review_file && !recipe && name != SOURCE && name != MANIFEST && name != NEXT {
            return Err("unrecognized file in an import batch".into());
        }
        let metadata = dir.symlink_metadata(&name).map_err(io_error)?;
        if !metadata.is_file() {
            return Err("import batch entries must be regular files".into());
        }
        if review_file && metadata.len() != 0 {
            return Err("batch review files must be empty".into());
        }
        if name == SOURCE {
            length = length.saturating_add(metadata.len());
        } else if recipe {
            if metadata.len() > elzevir_app::import::recipe::MAX_BYTES as u64 {
                return Err("batch recipe exceeds its byte limit".into());
            }
            length = length.saturating_add(metadata.len());
        } else if metadata.len() > MAX_BATCH_MANIFEST_BYTES {
            return Err("batch manifest exceeds its byte limit".into());
        }
    }
    Ok(length)
}

fn create_dir(parent: &Dir, name: &str) -> io::Result<()> {
    #[cfg(unix)]
    let mut options = DirBuilder::new();
    #[cfg(not(unix))]
    let options = DirBuilder::new();
    #[cfg(unix)]
    {
        use cap_std::fs::DirBuilderExt as _;
        options.mode(0o700);
    }
    parent.create_dir_with(name, &options)
}

fn open_private_dir(parent: &Dir, name: &str) -> Result<Dir, String> {
    let dir = parent.open_dir_nofollow(name).map_err(io_error)?;
    #[cfg(unix)]
    {
        use cap_std::fs::PermissionsExt as _;
        if dir.dir_metadata().map_err(io_error)?.permissions().mode() & 0o077 != 0 {
            return Err("batch directory must be private".into());
        }
    }
    Ok(dir)
}

fn lock_file(root: &Dir, name: &str) -> Result<std::fs::File, String> {
    let mut options = private_options();
    options.read(true).write(true).create(true);
    let lock = root.open_with(name, &options).map_err(io_error)?.into_std();
    if !lock.metadata().map_err(io_error)?.is_file() {
        return Err("import lock must be a regular file".into());
    }
    lock.try_lock()
        .map_err(|_| "import batches are busy or cannot be locked")?;
    Ok(lock)
}

fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options
}

fn create_file(dir: &Dir, name: &str) -> Result<std::fs::File, String> {
    let mut options = private_options();
    options.write(true).create_new(true);
    dir.open_with(name, &options)
        .map(cap_std::fs::File::into_std)
        .map_err(io_error)
}

fn read_file(dir: &Dir, name: impl AsRef<Path>) -> Result<std::fs::File, String> {
    if !dir.symlink_metadata(&name).map_err(io_error)?.is_file() {
        return Err("import input must be a regular file".into());
    }
    let mut options = private_options();
    options.read(true);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt as _;
        options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits().cast_signed());
    }
    let file = dir.open_with(name, &options).map_err(io_error)?.into_std();
    if !file.metadata().map_err(io_error)?.is_file() {
        return Err("import input must be a regular file".into());
    }
    Ok(file)
}

pub(crate) fn open_path(path: &Path) -> Result<std::fs::File, String> {
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path.file_name().ok_or("input needs a filename")?;
    let parent = Dir::open_ambient_dir(parent, cap_std::ambient_authority()).map_err(io_error)?;
    read_file(&parent, name)
}

fn remove_if_present(dir: &Dir, name: &str) -> Result<(), String> {
    match dir.symlink_metadata(name) {
        Ok(meta) if meta.is_file() => dir.remove_file(name).map_err(io_error),
        Ok(_) => Err("batch cleanup requires regular files".into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(error)),
    }
}

#[cfg(unix)]
fn sync_dir(dir: &Dir) -> Result<(), String> {
    dir.open(".")
        .and_then(|file| file.sync_all())
        .map_err(io_error)
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Dir) -> Result<(), String> {
    Ok(())
}

struct HashInput<R> {
    input: R,
    hash: Sha256,
}

impl<R> HashInput<R> {
    fn new(input: R) -> Self {
        Self {
            input,
            hash: Sha256::new(),
        }
    }
    fn digest(self) -> String {
        format!("{:x}", self.hash.finalize())
    }
}

impl<R: Read> Read for HashInput<R> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let count = self.input.read(output)?;
        self.hash.update(
            output
                .get(..count)
                .ok_or_else(|| io::Error::other("invalid read count"))?,
        );
        Ok(count)
    }
}

impl<W: Write> Write for HashInput<W> {
    fn write(&mut self, input: &[u8]) -> io::Result<usize> {
        let count = self.input.write(input)?;
        self.hash.update(
            input
                .get(..count)
                .ok_or_else(|| io::Error::other("invalid write count"))?,
        );
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.input.flush()
    }
}

#[cfg(test)]
mod quota_tests {
    use super::{
        MANIFEST_RESERVATION, MAX_LIBRARY_BYTES, MAX_OPERATOR_BYTES, MAX_STAGED_BATCHES, Usage,
    };

    #[test]
    fn a_new_batch_is_refused_past_each_limit_with_its_name() {
        let room = Usage::default();
        assert!(room.room_for_a_batch().is_ok());
        assert_eq!(room.left(), MAX_OPERATOR_BYTES);
        let full_count = Usage {
            batches: MAX_STAGED_BATCHES,
            ..Usage::default()
        };
        assert!(
            full_count
                .room_for_a_batch()
                .unwrap_err()
                .contains("10 staged batches per operator")
        );
        let full_operator = Usage {
            operator: MAX_OPERATOR_BYTES,
            library: MAX_OPERATOR_BYTES,
            ..Usage::default()
        };
        assert!(
            full_operator
                .room_for_a_batch()
                .unwrap_err()
                .contains("4 GiB of staged batches per operator")
        );
        assert_eq!(full_operator.left(), 0);
        let full_library = Usage {
            library: MAX_LIBRARY_BYTES - MANIFEST_RESERVATION + 1,
            ..Usage::default()
        };
        assert!(
            full_library
                .room_for_a_batch()
                .unwrap_err()
                .contains("the library holds 16 GiB")
        );
        assert_eq!(full_library.left(), MANIFEST_RESERVATION - 1);
    }
}
