// SPDX-License-Identifier: GPL-3.0-or-later
//! The application boundary for prepared imports.

use std::collections::BTreeSet;
use std::io::Read;

use elzevir_domain::catalog::BatchId;
use serde::{Deserialize, Serialize};

use super::edits::{Recipe, RenderReport};
use super::preview::PreviewReport;
use crate::catalog::CodeLists;
use crate::import_detection::ImportFormat;
use crate::staff::StaffIdentity;

/// Largest accepted recipe and stored manifest, in bytes.
pub const MAX_BATCH_MANIFEST_BYTES: u64 = 1024 * 1024;

/// Upper bound on the number of selected files in a private source set.
pub const MAX_SOURCE_MEMBERS: usize = 64;

/// An operator-selected original. The name is metadata, never a storage path.
pub struct SourceInput {
    /// Logical filename in the export.
    pub name: String,
    /// Original bytes, consumed in order.
    pub input: Box<dyn Read + Send>,
}

/// A fallible stream: premature disconnect must be reported as an error.
pub type SourceInputs = Box<dyn Iterator<Item = Result<SourceInput, String>> + Send>;

/// Immutable inventory of a compatible export selected by the operator.
#[derive(Serialize, Deserialize)]
pub struct SourceSet {
    /// Stable namespace of the producing installation.
    pub origin: String,
    /// Digest of the enclosing original when the members came from an archive
    /// or from a database dump.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_sha256: Option<String>,
    /// Selected originals in submission order.
    pub members: Vec<SourceMember>,
}

/// Address and evidence for one original, scoped to its batch.
#[derive(Serialize, Deserialize)]
pub struct SourceMember {
    /// One-based member identity within the batch.
    pub position: usize,
    /// Original logical filename.
    pub name: String,
    /// Exact member names at each container level, when selected from an archive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_path: Option<Vec<String>>,
    /// Start of the preserved bytes within the private file.
    pub offset: u64,
    /// Exact original length.
    pub bytes: u64,
    /// SHA-256 of this member alone.
    pub sha256: String,
    /// Provisional source family observed from its bounded prefix.
    pub format: ImportFormat,
    /// First position with identical content, if any.
    pub duplicate_of: Option<usize>,
    /// How the member was written, when it is a table of a dump (ADR 0047).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction: Option<super::dump_tables::Extraction>,
}

/// Reproducible evidence from a specific source set and revision.
#[derive(Serialize)]
pub struct SourceReview<T> {
    /// Private batch ID.
    pub batch: String,
    /// Reviewed immutable revision.
    pub revision: u64,
    /// Digest binding origin, original names and ordered member digests.
    pub manifest_sha256: String,
    /// Inventory needed to interpret every row/byte location.
    pub sources: SourceSet,
    /// Structural findings for this invocation.
    pub report: T,
}

/// What a member that is a database dump holds.
#[derive(Serialize)]
pub struct DumpMember {
    /// Position of the member in the set.
    pub member: usize,
    /// Its tables, without any value.
    #[serde(flatten)]
    pub dump: super::dump_tables::DumpTables,
}

/// An import recipe checked and rehearsed against one source set.
#[derive(Serialize)]
pub struct RecipeReview {
    /// The recipe as rehearsed, written canonically when shown or stored.
    pub recipe: super::recipe::Recipe,
    /// Value-free counts from reading every member the recipe needs.
    pub rehearsal: super::recipe::rehearse::Rehearsal,
    /// Whether step 4l may be offered this recipe.
    pub offerable: bool,
}

/// A patron-set recipe checked and rehearsed against one source set (spec
/// `import-recipe.md`, "Writing patrons", point 5).
#[derive(Serialize)]
pub struct PatronRecipeReview {
    /// The recipe as rehearsed, written canonically when shown or stored.
    pub recipe: super::recipe::PatronRecipe,
    /// Value-free counts from reading the patron member.
    pub rehearsal: super::recipe::rehearse::PatronRehearsal,
    /// Whether its patron pages may be written.
    pub offerable: bool,
    /// When the recipe was proposed rather than posted, what the proposal
    /// wrote ("Writing patrons", point 13).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposal: Option<PatronProposalNotes>,
}

/// What the operator asks of a catalog proposal: the subject member and
/// the alternatives chosen (ADR 0036, spec "Choosing among alternatives").
pub struct ProposeRequest {
    /// One-based member, in the proposal's order, whose rows describe the
    /// catalog; `None` for the table of titles of a system Elzevir knows, or
    /// else the first member.
    pub subject: Option<usize>,
    /// Where the copies of a system Elzevir knows are, when they are wanted.
    pub copies: Option<super::recipe::ready::CopiesAt>,
    /// Alternatives the operator chose, applied in order.
    pub choices: Vec<super::recipe::propose::Choice>,
}

/// A catalog proposal for a source set, with the members it numbers.
#[derive(Serialize)]
pub struct CatalogProposal {
    /// The staged position of each proposal member, in proposal order.
    pub positions: Vec<usize>,
    /// The draft and what the operator still chooses.
    pub proposal: super::recipe::propose::Proposal,
    /// The system whose tables these are, when Elzevir knows it and filled
    /// in the decisions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub known: Option<super::recipe::ready::Known>,
}

/// What a proposed patron draft wrote and what the operator may still
/// choose, shown beside its review. Names positions, never a cell.
#[derive(Serialize)]
pub struct PatronProposalNotes {
    /// The targets written into the draft, in position order.
    pub proposed: Vec<super::recipe::propose_patrons::Proposed>,
    /// Every single-column key of the patron member, the kept one first.
    pub primary_candidates: Vec<super::recipe::propose::PrimaryCandidate>,
}

/// Mixed dependency counts and the exact member examined in the enclosing set.
#[derive(Serialize)]
pub struct MixedMember {
    /// Verified digest, distinguishing the selected source within a set.
    pub member_sha256: String,
    /// Value-free dependency counts.
    #[serde(flatten)]
    pub dependencies: super::mixed::Report,
}

/// Reviewed relationships across supplied sources.
pub type RelationPreview = SourceReview<super::relations::Report>;

/// Structural inspection of one preserved member.
#[derive(Serialize)]
pub struct InspectedMember {
    /// Verified content binding used to repeat this inspection.
    pub member_sha256: String,
    /// One-based position in this verified manifest.
    pub member: usize,
    /// Evidence from the selected reader.
    #[serde(flatten)]
    pub inventory: super::inspection::Report,
}

/// Durable state of a private batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchState {
    /// The source has not been captured completely.
    Preparing,
    /// The revision needs review.
    Review,
    /// This revision passed preparation.
    Ready,
    /// Confirmation began and may have stored records.
    Confirming,
    /// Only cleanup can remain.
    Closed,
}

/// Metadata safe to show to the batch owner.
pub struct BatchSummary {
    /// Access scope fixed when the operator captured a single-class batch.
    pub class: Option<super::independent::Class>,
    /// Opaque batch identity.
    pub id: String,
    /// Current recipe revision.
    pub revision: u64,
    /// Current state.
    pub state: BatchState,
    /// Format detected at capture.
    pub format: String,
    /// Format explicitly selected by the operator.
    pub selected: Option<ImportFormat>,
    /// When the daily removal deletes the batch if nobody touches it before then.
    /// `None` once confirmation began, or where no removal runs (the command line).
    pub removal: Option<jiff::Timestamp>,
    /// Titles written and titles there are, when everything was confirmed to be written at
    /// once and there is more to write. `None` on the command line, which does not look.
    pub unfinished: Option<(u64, u64)>,
}

/// How far a confirmation that stopped midway went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterruptedBatch {
    /// Records created or written over.
    pub entered: u64,
    /// Records there were to send.
    pub of: u64,
    /// The import that has to be undone before the batch is reviewed again; `None` when
    /// nothing is in the catalog.
    pub import: Option<BatchId>,
}

/// One operator's staged batch, as the library-wide list shows it.
pub struct LibraryBatch {
    /// The batch, with its removal date.
    pub batch: BatchSummary,
    /// The staff account that staged it.
    pub owner: crate::staff::StaffId,
    /// That account's login, when it still exists.
    pub login: Option<String>,
    /// Bytes the batch takes on disk.
    pub bytes: u64,
    /// When the batch was last worked on.
    pub activity: Option<jiff::Timestamp>,
}

/// The audit entry of a batch removed from the library-wide list: what went and
/// whose it was, never its contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryCancellation {
    /// Opaque batch identity.
    pub batch: String,
    /// The staff account that staged it.
    pub owner: crate::staff::StaffId,
    /// Format detected at capture.
    pub format: String,
    /// Bytes the batch took on disk.
    pub bytes: u64,
}

/// Results of applying the recipe and inspecting a catalog snapshot.
pub struct BatchPreview {
    /// Original positions and edits.
    pub rendered: RenderReport,
    /// Validation and matching predictions.
    pub report: PreviewReport,
    /// The registries read with the preview, to show names in place of identifiers
    /// and edge codes. `None` when the catalog could not be read.
    pub codes: Option<CodeLists>,
    /// The stored records the shown ones match, by their number (record-matching.md, item
    /// 8a). Empty on the command line, which prints the numbers.
    pub found: std::collections::BTreeMap<i64, MatchedRecord>,
    /// The last import that took this same file, unless it was undone (import.md, item 16).
    pub already: Option<super::past::SameFile>,
}

/// A record of the catalog that one of an import would be written over or tied to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedRecord {
    /// Its title, with the number and the name of the part.
    pub title: String,
    /// Its date of publication.
    pub date: Option<String>,
    /// Its place in the catalog.
    pub family: crate::listing::FamilyHead,
}

/// The operator's prepared revision.
pub struct BatchView {
    /// Private source inventory when this is a multi-file batch.
    pub sources: Option<SourceSet>,
    /// Batch metadata.
    pub batch: BatchSummary,
    /// Saved edit and matching choices.
    pub recipe: Recipe,
    /// Validated archive leaves and worksheet names, when applicable.
    pub archive: Option<super::containers::Inventory>,
    /// The selected spreadsheet's header, when the source is a readable sheet.
    pub table: Option<TableSource>,
    /// Preview when requested.
    pub preview: Option<BatchPreview>,
    /// How far its confirmation went, when it stopped midway and that was noted.
    pub interrupted: Option<InterruptedBatch>,
}

/// The header of the selected spreadsheet and the settings that read it, so that
/// a column mapping can be offered for exactly these columns.
pub struct TableSource {
    /// Header cells, in column order.
    pub header: Vec<String>,
    /// Delimiter, encoding, mapping and grouping in effect for this revision.
    pub settings: super::sheet::TableSettings,
}

/// The location of a refusal in the original file.
#[derive(Serialize)]
pub struct Refusal {
    /// One-based record position.
    pub record: u64,
    /// Original byte offset.
    pub offset: u64,
    /// One-based item position, if the refusal affects an item.
    pub item: Option<usize>,
    /// Native item validation detail, with the exact barcode when supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Actual counts from the writer and locations of refusals, without source values.
#[derive(Serialize)]
pub struct Receipt {
    /// Source records read.
    pub read: u64,
    /// Records prepared.
    pub prepared: u64,
    /// Records explicitly excluded.
    pub excluded: u64,
    /// Records left out because they could not be read.
    pub unreadable: usize,
    /// Records not looked for in the catalog by their control number, for not having one of
    /// a named library (MARC 001 and 003).
    pub uncompared: u64,
    /// Records stored.
    pub stored: u64,
    /// Records matched.
    pub matched: usize,
    /// Records replaced.
    pub replaced: u64,
    /// Records skipped.
    pub skipped: u64,
    /// Records refused.
    pub failed: usize,
    /// Items added.
    pub items_stored: u64,
    /// Items replaced.
    pub items_replaced: u64,
    /// Items refused.
    pub items_refused: usize,
}

/// What is known about a completion.
pub struct Completion {
    /// Counts, when the writer returned a report.
    pub receipt: Option<Receipt>,
    /// Refusal locations in original order.
    pub refusals: Vec<Refusal>,
    /// Cleanup or interruption error, if the batch was retained.
    pub error: Option<String>,
    /// The number by which the import can be undone; none when nothing entered
    /// (docs/specs/catalog/undoing-an-import.md, items 4 and 5).
    pub import: Option<BatchId>,
    /// What stayed only in the source records of what was stored.
    pub left: super::left::LeftInSource,
}

/// How an edit changes the source format selection.
#[derive(Clone, Copy)]
pub enum FormatChoice {
    /// Keep the current selection.
    Keep,
    /// Detect from the immutable source again.
    Detect,
    /// Validate the source with the selected reader during preparation.
    Use(ImportFormat),
}

/// Change to, or read of, the current institution's staged imports.
pub enum BatchCommand {
    /// List only this operator's batches.
    List,
    /// Capture the source through the size-limited staging path.
    Stage(Box<dyn Read + Send>, Option<ImportFormat>),
    /// Capture related source files from one installation.
    StageSet(String, SourceInputs, Option<super::independent::Class>),
    /// Load a private source captured specifically for this class.
    ClassList(super::independent::Class),
    /// A reviewed batch of a single entity class.
    ClassView(String, super::independent::Class),
    /// Discard a reviewed private class source.
    ClassCancel(String, super::independent::Class, u64),
    /// Create a separate source set from one-based positions in a reviewed inventory.
    ArchiveSet(String, u64, String, Vec<usize>),
    /// List the tables of a member that is a database dump; the member can be
    /// left out when the set has one (ADR 0047).
    DumpTables(String, u64, Option<usize>),
    /// Create a separate source set from chosen tables of a dump. The text of
    /// a base of ISIS is read as proposed unless another way is given.
    TableSet(
        String,
        u64,
        Option<usize>,
        Vec<super::dump_tables::TableChoice>,
        Option<super::isis_text::TextCode>,
    ),
    /// Inspect one verified original by digest and reader.
    Inspect(String, u64, String, super::inspection::Request),
    /// Check and rehearse an import recipe against a reviewable source set.
    Recipe(String, u64, Box<super::recipe::Recipe>),
    /// Review, or with a stamp confirm, the next page a recipe writes.
    RecipeWrite(String, u64, Box<super::recipe::write::WriteRequest>),
    /// Review every row a recipe has still to write; a number above zero
    /// shows the rows that review listed after that many. With the stamp of
    /// that review, write them all.
    RecipeWhole(String, u64, Box<super::recipe::write::WriteRequest>, u64),
    /// Show the last review of every row, with the rows it listed after that
    /// many, without reading the source.
    LastRecipeWhole(String, u64),
    /// Stop the confirmed import of a recipe before its next part.
    StopRecipe(String),
    /// Check and rehearse a recipe against a set captured for patrons.
    PatronRecipe(String, u64, Box<super::recipe::PatronRecipe>),
    /// Propose a patron draft for a set captured for patrons, then rehearse
    /// and keep it like a posted recipe.
    PatronPropose(String, u64),
    /// Propose a catalog draft from key discovery on every delimited
    /// member, with the operator's choices among alternatives. Nothing is
    /// stored.
    Propose(String, u64, Box<ProposeRequest>),
    /// Review, or with a stamp confirm, the next page a recipe's patron
    /// member writes.
    PatronWrite(
        String,
        u64,
        Box<super::recipe::patron_write::PatronWriteRequest>,
    ),
    /// Read the canonical recipe last rehearsed against a batch.
    StoredRecipe(String),
    /// Review typed source dependencies within a selected member.
    MixedReview(
        String,
        u64,
        String,
        Box<super::mixed::Plan>,
        Vec<super::mixed::Class>,
        bool,
    ),
    /// Review or confirm an explicitly selected circulation member.
    Movements(String, u64, Box<super::movements::Plan>, Option<String>),
    /// Review or atomically confirm patrons and authorities in one source set.
    RegisterBoth(
        String,
        u64,
        Box<super::independent::RegistrationPlans>,
        Option<String>,
    ),
    /// Review or confirm the registrations from one verified member.
    Register(String, u64, super::independent::Plan, Option<String>),
    /// Evaluate private source links from a profile or explicit recipe, starting at a child line.
    Relations(String, u64, super::relations::Selection, u64),
    /// Read a batch and optionally show a page of its preview.
    View(String, Option<u64>),
    /// Replace the recipe if the revision is current.
    Edit(String, u64, Recipe, FormatChoice),
    /// Validate the whole batch and stamp the revision if successful.
    Preview(String, Option<u64>, Option<u64>),
    /// Confirm a previously reviewed revision.
    Confirm(String, u64),
    /// Remove a batch, explicitly acknowledging an interrupted confirmation when applicable.
    Cancel(String, Option<u64>, bool),
    /// Take a batch whose confirmation stopped midway back to the review, once nothing of it
    /// is in the catalog.
    Reopen(String, u64),
    /// Read the records of a reviewed MARC batch for ordering, at its revision
    /// (docs/specs/acquisitions/orders.md, item 15).
    Order(String, u64, OrderPick),
    /// Remember the records whose lines were made, by zero-based position, at the batch's
    /// revision, out of the records its ordering read; they are not ordered again, and a
    /// batch whose every record is ordered closes (orders.md, item 15).
    Ordered(String, u64, BTreeSet<u64>, u64),
    /// Every operator's staged batches, for staff with the source inventory permission
    /// (import-recipe.md, step 4m, point 10).
    Library,
    /// Remove another operator's batch at its revision; the cancellation is audited.
    LibraryCancel(String, u64),
}

/// Which records of a batch ordering reads, by zero-based position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderPick {
    /// `count` records from `from`, for a page.
    Page {
        /// The first position.
        from: u64,
        /// How many.
        count: u64,
    },
    /// These positions, for making their lines.
    Each(BTreeSet<u64>),
}

impl OrderPick {
    /// Whether the record at `index` is read.
    #[must_use]
    pub fn wants(&self, index: u64) -> bool {
        match self {
            Self::Page { from, count } => index >= *from && index - from < *count,
            Self::Each(indexes) => indexes.contains(&index),
        }
    }
}

/// A reviewed MARC batch's records, read for ordering.
pub struct OrderBatch {
    /// The batch.
    pub batch: BatchSummary,
    /// How many records the batch has.
    pub read: u64,
    /// The records picked, in batch order, each with what its line is for; records
    /// already ordered are left out.
    pub sources: Vec<(super::ordering::OrderSource, super::ordering::OrderTarget)>,
    /// The positions of the records already ordered.
    pub ordered: BTreeSet<u64>,
}

/// Result of the requested operation.
pub enum BatchReply {
    /// Inventory of a verified original.
    Inspection(Box<SourceReview<InspectedMember>>),
    /// The tables of a member that is a database dump.
    DumpTables(Box<SourceReview<DumpMember>>),
    /// A recipe's rehearsal against the source set.
    Recipe(Box<SourceReview<RecipeReview>>),
    /// The next page a recipe writes, or the page it just wrote.
    RecipeWrite(Box<super::recipe::write::PageReview>),
    /// Everything a recipe has still to write.
    RecipeWhole(Box<super::recipe::whole::WholeReview>),
    /// The confirmed import was told to stop.
    RecipeStopping,
    /// What the confirmed import of everything did.
    RecipeConfirmed(Box<super::recipe::confirm::ConfirmedReport>),
    /// The last review of everything a recipe had to write.
    LastRecipeWhole(super::recipe::whole::LastReview),
    /// A patron-set recipe's rehearsal against the source set.
    PatronRecipe(Box<SourceReview<PatronRecipeReview>>),
    /// A catalog draft proposed for the source set.
    Proposal(Box<SourceReview<CatalogProposal>>),
    /// The next patron page, or the page just written.
    PatronWrite(Box<super::recipe::patron_write::PatronPageReply>),
    /// Canonical bytes of the recipe last rehearsed against a batch.
    StoredRecipe(Vec<u8>),
    /// Reviewed dependencies of a mixed source.
    MixedReview(Box<SourceReview<MixedMember>>),
    /// Value-free patron registration counts and confirmation token.
    Registration(super::patron::Review),
    /// Open loans, private return dispositions and replays.
    Movements(super::movements::Review),
    /// Separate class counts and the stamp for the entire selection.
    Registrations(super::independent::CombinedReview),
    /// Read-only relation evidence.
    Relations(Box<RelationPreview>),
    /// Visible batch summaries.
    List(Vec<BatchSummary>),
    /// Every operator's staged batches.
    Library(Vec<LibraryBatch>),
    /// The prepared revision, possibly including a preview.
    Batch(Box<BatchView>),
    /// The confirmation status.
    Completed(Completion),
    /// The batch was removed explicitly.
    Cancelled,
    /// The records read for ordering.
    Order(Box<OrderBatch>),
}

/// A request that could not proceed.
#[derive(Debug, thiserror::Error)]
pub enum BatchError {
    /// Missing or inaccessible batch.
    #[error("{0}")]
    Missing(String),
    /// The current state does not allow this action.
    #[error("{0}")]
    Conflict(String),
    /// A recipe or choice the operator can correct on the batch screen.
    #[error(transparent)]
    Refused(#[from] BatchRefusal),
    /// Invalid source or recipe, with a located technical detail.
    #[error("{0}")]
    Invalid(String),
    /// The service could not perform the operation.
    #[error("{0}")]
    Unavailable(String),
}

/// A refusal with a fixed cause, so that each one has its own translated message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BatchRefusal {
    /// The recipe names an archive member, MARC edits or a table mapping that the
    /// detected source cannot use.
    #[error("recipe is incompatible with the selected source format")]
    IncompatibleRecipe,
    /// An archive needs a member, and a worksheet for XLSX or ODS, before preview.
    #[error("choose a member from the inventory and a sheet for XLSX or ODS")]
    ChooseMember,
    /// A table mapping was saved for a member that is not a spreadsheet.
    #[error("table mapping does not apply to this member")]
    MappingNotForMember,
    /// MARC edit rules were saved for a spreadsheet.
    #[error("MARC edits do not apply to a spreadsheet")]
    EditsNotForSpreadsheet,
    /// The archive or the workbook is larger than one import reads.
    #[error("the file is larger than one import reads")]
    SourceTooLarge,
    /// The recipe is larger than its manifest limit.
    #[error("recipe exceeds its byte limit")]
    RecipeTooLarge,
    /// The spreadsheet header needs a column mapping, or no longer matches the saved one.
    #[error("{detail}")]
    ColumnMapping {
        /// What differs, with suggested destinations for the command line.
        detail: String,
    },
    /// A row or cell of the selected spreadsheet was refused.
    #[error("row {row}, column {column}: {reason}")]
    Cell {
        /// One-based logical spreadsheet row.
        row: u64,
        /// One-based column, or 1 for a row-wide problem.
        column: usize,
        /// Why.
        reason: super::sheet::CellReason,
    },
    /// A barcode appears in more than one row of the spreadsheet.
    #[error("row {row}: item barcode {barcode:?} is repeated from row {first}")]
    RepeatedBarcode {
        /// The repeated row.
        row: u64,
        /// The first row with the barcode.
        first: u64,
        /// The exact barcode.
        barcode: String,
    },
    /// The batch is in the catalog already.
    #[error("this batch is already in the catalog: it is import {}", import.0)]
    AlreadyIn {
        /// The number of its import.
        import: BatchId,
    },
    /// Part of the batch is in the catalog and has to be undone before it is confirmed again.
    #[error(
        "{entered} records of this batch are in the catalog, as import {}; undo that import \
         before taking the batch back to the review",
        import.0
    )]
    PartlyIn {
        /// The number of the import that stopped midway.
        import: BatchId,
        /// Records it entered or changed.
        entered: u64,
    },
    /// The root of the XML is that of MARCXML without the address of its namespace.
    #[error(
        "the XML does not say that it is MARCXML: its first element lacks \
         xmlns=\"http://www.loc.gov/MARC21/slim\""
    )]
    XmlWithoutNamespace,
    /// The requested source format is not one of the offered choices.
    #[error("invalid source format")]
    UnknownFormat,
    /// The CLI operator's staff account cannot write what the batch confirms, so the
    /// confirmation is refused before any record is sent (audit finding B-01).
    #[error(
        "operator {operator} cannot confirm this batch: {cause}; nothing was stored and the \
         batch is still ready to confirm"
    )]
    OperatorNotPermitted {
        /// The `--operator` ID.
        operator: u64,
        /// What the account lacks.
        cause: OperatorCause,
    },
}

/// Why a CLI operator's staff account cannot confirm a batch, with the rule it comes
/// from and the next step (docs/specs/operations/staff-profiles.md, items 11 and 14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OperatorCause {
    /// The account is disabled, and a disabled account sends nothing.
    #[error(
        "the staff account is disabled (Staff profiles); enable it, or confirm with the \
         --operator of an enabled account"
    )]
    Disabled,
    /// The account lacks a permission the confirmation's writes need.
    #[error(
        "the staff account lacks the `{}` permission (Staff profiles); grant it, or confirm \
         with the --operator of an account that holds it",
        .0.as_str()
    )]
    Lacks(crate::staff::Permission),
}

/// A prepared-import service bound to one institution.
pub trait BatchPort: Send + Sync {
    /// Runs a read or action as the authenticated operator. This is blocking work.
    ///
    /// # Errors
    /// Refuses unavailable, inaccessible, invalid or stale requests.
    fn execute(
        &self,
        operator: &StaffIdentity,
        command: BatchCommand,
    ) -> Result<BatchReply, BatchError>;
}
