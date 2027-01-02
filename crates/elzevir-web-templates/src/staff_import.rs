// SPDX-License-Identifier: GPL-3.0-or-later
//! Prepared import views, with plain-text source data escaped by Askama.

use askama::Template;

use crate::I18n;

/// The authenticated import workspace.
#[derive(Template)]
#[template(path = "staff_import.html")]
pub struct ImportPage<'a> {
    /// Translation bundle.
    pub t: &'a I18n,
    /// Session-bound form token.
    pub csrf: &'a str,
    /// Page body.
    pub view: ImportView,
    /// Message key for a failed request, when applicable.
    pub notice: Option<&'static str>,
    /// What else the operator needs to know about the failure.
    pub detail: Option<ImportDetail>,
}

/// More about a failed request, escaped as text.
pub enum ImportDetail {
    /// A translated sentence, such as the row and column of a refused cell.
    Explained(String),
    /// A located technical message from a reader, shown collapsed.
    Technical(String),
}

/// Review-only mapping and its correspondence with this source set.
pub struct JunctionMapping {
    /// Localized result of inspecting the current evidence.
    pub status: String,
    /// JSON for copying to another inspection.
    pub plan: Option<String>,
    /// Current source names in canonical plan order.
    pub members: Vec<String>,
}

/// Decisions and counts for one private description rehearsal.
pub struct FieldMapping {
    /// Current revision.
    pub revision: u64,
    /// Verified source member.
    pub digest: String,
    /// Column reader selected by the operator.
    pub reader: &'static str,
    /// Exact inspection to which choices apply.
    pub binding: String,
    /// Localized rehearsal result.
    pub status: String,
    /// Review counts and first refusal.
    pub counts: Vec<(String, u64)>,
    /// One-based position, suggestions and current decision.
    pub choices: Vec<(usize, String, String)>,
    /// Supported description fields.
    pub targets: Vec<String>,
    /// Value-free plan for use in the CLI.
    pub plan: String,
}

/// Contents of the import workspace.
pub enum ImportView {
    /// Review or receipt for the complete registration selection.
    Combined {
        /// Source set identifier.
        id: String,
        /// Reviewed revision.
        revision: u64,
        /// Patron mapping.
        patron_plan: String,
        /// Authority mapping.
        authority_plan: String,
        /// Optional bibliographic member digest.
        catalog_sha256: String,
        /// Operator-provided table and column binding.
        catalog_copy: String,
        /// Joint review stamp.
        stamp: String,
        /// Translated count keys and observed totals.
        counts: Vec<(&'static str, usize)>,
        /// Offer the next window with the same source and mapping.
        next_page: bool,
        /// Whether both writes committed.
        confirmed: bool,
    },
    /// Reviewed movement selection or committed receipt.
    Movements {
        /// Whether the source still contains unresolved events.
        pending: bool,
        /// Whether a new confirmation is available.
        can_confirm: bool,
        /// Batch whose private bytes were verified.
        id: String,
        /// Current revision.
        revision: u64,
        /// Reviewed column bindings.
        plan: String,
        /// Stamp that binds staging and native observations.
        stamp: String,
        /// Whether confirmation succeeded.
        confirmed: bool,
        /// Translated labels and value-free counts.
        counts: Vec<(&'static str, usize)>,
    },
    /// Single-class capture and previously staged batches.
    ClassHome(String, Vec<String>),
    /// Selected members and their digests for an independent review.
    ClassMember(String, String, u64, Vec<(String, String)>, DumpSources),
    /// The tables of a dump, to choose the ones a new set takes.
    DumpTables(Box<DumpTablesView>),
    /// A member that no dump reader takes, with the page of its set.
    DumpUnread(String),
    /// Private aggregate review or receipt for native patron enrolment.
    Registration {
        /// Selects authority or registration copy and the matching confirmation action.
        authorities: bool,
        /// Class-bound destination for confirmation.
        action: String,
        /// Reviewed source members.
        back: String,
        /// Reviewed source-set revision.
        revision: u64,
        /// Canonical plan with only mapping settings.
        plan: String,
        /// Current review stamp.
        stamp: String,
        /// Translated count keys and observed totals.
        counts: Vec<(&'static str, usize)>,
        /// Whether the operator has already confirmed.
        confirmed: bool,
    },
    /// Upload and list of the operator's drafts.
    Home(Vec<ImportBatchLink>, Vec<String>, ImportUpload, bool),
    /// Every operator's staged batches, for staff with the source inventory permission.
    Library(Vec<LibraryBatchRow>),
    /// Scoped member identities in a private batch.
    /// Then the localized removal notice, when the daily removal runs, what the
    /// set has to do with a dump, and how far an import that did not end went.
    Sources(
        String,
        u64,
        String,
        Option<String>,
        Vec<SourceMemberRow>,
        Option<String>,
        DumpSources,
        Option<UnfinishedImport>,
    ),
    /// Structural counts for a preserved source with its complete evidence.
    Inspection {
        /// Private batch identifier.
        batch: String,
        /// Selected original name.
        member: String,
        /// Source installation.
        origin: String,
        /// Rows per table or per structural finding.
        counts: Vec<(String, u64)>,
        /// Localized labels for the per-layout or per-record evidence.
        headers: Vec<String>,
        /// Up to fifty source locations and their structural evidence.
        rows: Vec<Vec<String>>,
        /// Read-only proposal or reason for withholding it.
        mapping: Option<Box<JunctionMapping>>,
        /// Explicit choices for each inspected column.
        fields: Option<Box<FieldMapping>>,
        /// Complete located evidence shared with the CLI.
        json: String,
    },
    /// Private relation preview and inspectable evidence.
    Relations(Box<RelationsView>),
    /// An import recipe checked and rehearsed against one source set.
    Recipe(Box<RecipeView>),
    /// A catalog recipe proposed for one source set, with the references
    /// in doubt for the operator to choose (ADR 0036, 5a).
    Proposal(Box<ProposalView>),
    /// The review of the next recipe page, or what writing it did.
    RecipeWrite(Box<RecipeWriteView>),
    /// The review of everything a recipe has still to write.
    RecipeWhole(RecipeWholeView),
    /// A recipe for a set captured for patrons, checked and rehearsed.
    PatronRecipe(Box<PatronRecipeView>),
    /// The review of the next patron page, or what writing it did.
    PatronWrite(Box<PatronWriteView>),
    /// Structural counts for a private `PostgreSQL` upload, and the large
    /// objects of an archive, which were not read.
    Postgres(Vec<PostgresTable>, u64),
    /// A draft or review page.
    Draft(Box<ImportDraft>),
    /// The writer's outcome.
    Result(ImportReceipt),
    /// A refusal without a batch view.
    Error,
}

impl ImportView {
    /// Whether the page is about one batch or its answer, and so starts by its title: the
    /// lists of batches start by the form that sends a file.
    #[must_use]
    pub const fn is_about_one(&self) -> bool {
        !matches!(self, Self::Home(..) | Self::ClassHome(..))
    }
}

/// Source roles, counts and exact coordinates for a relation review.
pub struct RelationsView {
    /// Batch ID for review and navigation.
    pub batch: String,
    /// Stable installation namespace.
    pub origin: String,
    /// Method that supplied the recipe.
    pub evidence: String,
    /// Dataset labels, member positions and row counts.
    pub datasets: Vec<(String, Option<usize>, u64)>,
    /// Directed joins in execution order.
    pub edges: Vec<RelationView>,
    /// Complete private evidence with field paths, digest and record positions.
    pub json: String,
}

/// A proposed catalog recipe and the references in doubt, without cell values.
pub struct ProposalView {
    /// Batch ID for the forms and the way back.
    pub batch: String,
    /// Reviewed revision.
    pub revision: u64,
    /// Proposal number, staged position and file name of each table.
    pub members: Vec<(usize, usize, String)>,
    /// Proposal number of the table that describes the titles.
    pub subject: usize,
    /// Set when Elzevir knows these tables and filled in the draft.
    pub known: Option<KnownTablesView>,
    /// Primary keys of the draft, all declared by the source.
    pub primary: Vec<String>,
    /// Child and parent of each reference written into the draft, and the
    /// message that says who decided it.
    pub written: Vec<(String, String, &'static str)>,
    /// References for which the source declares one table and its values
    /// point to another.
    pub disagreements: Vec<AlternativesView>,
    /// Child, parent, orphan rows and distinct orphan values of each
    /// reference with orphans listed apart (ADR 0022).
    pub with_orphans: Vec<(String, String, u64, u64)>,
    /// The references in doubt, each with the tables it may refer to.
    pub alternatives: Vec<AlternativesView>,
    /// Canonical draft, sent to the recipe review.
    pub canonical: String,
}

/// Tables of a system Elzevir knows, and where its copies are.
pub struct KnownTablesView {
    /// Name of the system.
    pub name: &'static str,
    /// Names of the branches on offer.
    pub branches: Vec<String>,
    /// Names of the circulation policies on offer.
    pub policies: Vec<String>,
    /// The branch of the copies, empty when none was chosen.
    pub branch: String,
    /// Their circulation policy, empty when none was chosen.
    pub policy: String,
}

/// One child key in doubt and the parents on offer.
pub struct AlternativesView {
    /// Form field of its choice.
    pub field: String,
    /// The child key, as table and column names.
    pub child: String,
    /// Child rows with a value.
    pub nonblank: u64,
    /// Distinct child values.
    pub distinct: u64,
    /// Whether no parent is chosen.
    pub undecided: bool,
    /// The parents on offer, heaviest first.
    pub options: Vec<AlternativeOption>,
}

/// One parent a child key may refer to, with the inventory's numbers.
pub struct AlternativeOption {
    /// Form value of the choice.
    pub value: String,
    /// The parent key, as table and column names.
    pub parent: String,
    /// Whether the source declares it; then there are no numbers to show.
    pub declared: bool,
    /// Child rows whose value one parent row holds.
    pub matched: u64,
    /// Child rows whose value no parent row holds.
    pub orphans: u64,
    /// Overlap weight in centibits.
    pub weight: u64,
    /// Whether other tables hold the same values.
    pub competing: bool,
    /// Whether the operator chose it.
    pub chosen: bool,
}

/// Value-free rehearsal of an import recipe and its canonical text.
pub struct RecipeView {
    /// Batch ID for review and navigation.
    pub batch: String,
    /// Reviewed revision.
    pub revision: u64,
    /// Digest of the canonical recipe.
    pub sha256: String,
    /// Whether every decision is made and the Work title is mapped.
    pub complete: bool,
    /// Translated row count keys and totals: valid, invalid and blank rows.
    pub counts: Vec<(&'static str, u64)>,
    /// First failing logical row, counting the header as 1.
    pub first_invalid: Option<u64>,
    /// Rows without a usable title, and what the recipe does with them.
    pub untitled: Option<RecipeUntitledView>,
    /// Member position, blank keys and duplicate keys per declared primary key.
    pub keys: Vec<(usize, u64, u64)>,
    /// Member position, reference number, blank and unresolved references,
    /// and whether the recipe leaves orphan rows out (ADR 0022).
    pub references: Vec<(usize, usize, u64, u64, bool)>,
    /// Position and header of each `preserve` column refused as personal data.
    pub personal: Vec<(usize, String)>,
    /// Whether step 4l may be offered this recipe.
    pub offerable: bool,
    /// Canonical recipe, editable and sent back for a new rehearsal.
    pub canonical: String,
    /// The choices of each subject column.
    pub columns: Vec<RecipeSubjectColumn>,
    /// The links a subject column can give, by name.
    pub own_links: Vec<OwnLinkView>,
    /// What identifies each row, when it can be chosen here.
    pub key: Option<Vec<RecipeKeyOption>>,
    /// Native targets a column can take besides `pending` and `preserve`.
    pub targets: Vec<String>,
    /// What the recipe says about Items, when it maps them.
    pub items: Option<RecipeItemsView>,
    /// The `Item.catalog.*` targets a column of the item member can take.
    pub item_targets: Vec<String>,
    /// The recipe's link mappings, in order.
    pub links: Vec<RecipeLinkView>,
    /// The patron member of a mixed set, when the recipe maps one.
    pub patrons: Option<PatronPartView>,
    /// What keeps the values of each column from their destination.
    pub diagnosis: Vec<RecipeColumnView>,
}

/// A column of the titles' table, with what a person chooses for it.
pub struct RecipeSubjectColumn {
    /// 1-based column.
    pub position: usize,
    /// Its header.
    pub header: String,
    /// The chosen target, a link by its name.
    pub target: String,
    /// The link it gives, in words.
    pub link: Option<OwnLinkView>,
    /// What separates several values in a cell; empty for one value.
    pub separator: String,
}

/// A link a column can give (spec `import-recipe.md`, "Writing links",
/// point 11).
pub struct OwnLinkView {
    /// The name the form sends.
    pub name: String,
    /// The translated keys that say it.
    pub words: Vec<&'static str>,
    /// The code of a list of subjects that has no words of its own.
    pub list: Option<String>,
}

/// A column, or the recipe's own group of columns, that can identify a row.
pub struct RecipeKeyOption {
    /// What the form sends: the positions, joined with `+`.
    pub value: String,
    /// The headers.
    pub headers: String,
    /// Whether the recipe has it.
    pub chosen: bool,
}

/// The rows without a usable title (spec `import-recipe.md`, "Values for every
/// copy and rows left out", point 3).
pub struct RecipeUntitledView {
    /// Translated reason keys and row counts.
    pub counts: Vec<(&'static str, u64)>,
    /// The first of them, counting the header as 1.
    pub first: Option<u64>,
    /// Whether the recipe leaves them out.
    pub left_out: bool,
}

/// Something counted in a column: its Fluent key, how often it was seen and
/// the first logical row, counting the header as 1.
pub type RecipeFinding = (&'static str, u64, u64);

/// The diagnosis of one column (spec `import-recipe.md`, "Column diagnosis
/// and declared cleaning"). No cell value.
pub struct RecipeColumnView {
    /// 1-based member.
    pub member: usize,
    /// 1-based column of that member.
    pub position: usize,
    /// The column's header; left out on a patron member.
    pub header: Option<String>,
    /// The destination, when the column has one besides being in a key.
    pub target: Option<String>,
    /// Nonblank values.
    pub values: u64,
    /// What was counted, the refusals first.
    pub findings: Vec<RecipeFinding>,
    /// The cleaning steps the column can take.
    pub steps: Vec<RecipeStepView>,
}

/// One cleaning step on offer.
pub struct RecipeStepView {
    /// Value of the form field.
    pub name: &'static str,
    /// Fluent key of what it does.
    pub label: &'static str,
    /// Whether the recipe declares it.
    pub declared: bool,
    /// Refused values it would leave, when the rehearsal worked it out.
    pub left: Option<u64>,
}

/// A refused link row: its 1-based member, its logical row, counting the
/// header as 1, and the translated key of why it is refused.
pub type RefusedLinkRow = (usize, u64, &'static str);

/// A title a page cannot write: its logical row, the translated key of the
/// reason when one is given, and the refused link row behind it.
pub type RefusedTitle = (u64, Option<&'static str>, Option<RefusedLinkRow>);

/// One link mapping of a recipe: where its headings are read and what the
/// rehearsal counted for it (spec `import-recipe.md`, Writing links,
/// point 9).
pub struct RecipeLinkView {
    /// 1-based place in `mapping.links`.
    pub index: usize,
    /// Translated key of the role: contribution, subject or place.
    pub role: &'static str,
    /// Translated key of the shape: on the subject, one parent or a junction.
    pub shape: &'static str,
    /// 1-based member that holds the headings.
    pub member: usize,
    /// 1-based junction member, for the junction shape.
    pub via: Option<usize>,
    /// Translated key of each column's use, then its member, position and
    /// header.
    pub columns: Vec<(&'static str, usize, usize, String)>,
    /// Links, blank headings and refused link rows, once rehearsed.
    pub counts: Option<(u64, u64, u64)>,
    /// The first refused link row: member, logical row and translated key
    /// of the reason.
    pub first_refused: Option<RefusedLinkRow>,
}

/// The Items part of a recipe review: where the Items are read and how many
/// rows describe one.
pub struct RecipeItemsView {
    /// 1-based member whose rows describe the Items.
    pub member: usize,
    /// Whether that member is the subject: the Item columns are then among
    /// the subject's columns.
    pub on_subject: bool,
    /// Translated row count keys and totals: valid, invalid and blank rows.
    pub counts: Vec<(&'static str, u64)>,
    /// First failing logical row of that member, counting the header as 1.
    pub first_invalid: Option<u64>,
    /// Position, header and chosen target of each column of the item
    /// member; empty when the Items are on the subject.
    pub columns: Vec<(usize, String, String)>,
    /// The branch of every copy, unless columns give it.
    pub branch: Option<CopyChoiceView>,
    /// The circulation policy of every copy, unless a column gives it.
    pub policy: Option<CopyChoiceView>,
    /// Whether a copy still lacks a branch or a policy.
    pub lack_place: bool,
}

impl RecipeItemsView {
    /// Whether a list has no name to choose: a library just installed has no
    /// branch and no policy.
    #[must_use]
    pub fn nothing_to_choose(&self) -> bool {
        let lists = self.branch.iter().chain(&self.policy);
        lists.into_iter().any(|list| list.names.is_empty())
    }
}

/// A list to choose one name for every copy.
pub struct CopyChoiceView {
    /// The names, the chosen one included.
    pub names: Vec<String>,
    /// The chosen one; empty while none is.
    pub chosen: String,
}

/// The review of one recipe page before it is written, or after.
pub struct RecipeWriteView {
    /// Batch ID for the forms and navigation.
    pub batch: String,
    /// Reviewed revision.
    pub revision: u64,
    /// Canonical recipe, sent back with every confirmation.
    pub canonical: String,
    /// The operator's matching pick: `default`, `isbn`, `issn` or `none`.
    pub matching: &'static str,
    /// Whether a match creates a new record anyway.
    pub create: bool,
    /// Translated key of the matching rule in force.
    pub rule: &'static str,
    /// Rows written before this page, the page's end and the member's total.
    pub committed: usize,
    /// Exclusive end of this page.
    pub end: usize,
    /// Data rows in the subject member.
    pub total: usize,
    /// Translated outcome keys and counts.
    pub counts: Vec<(&'static str, u64)>,
    /// Logical rows already imported whose values differ, with the targets
    /// and the translated key of which side changed, when known.
    pub differs: Vec<(u64, String, Option<&'static str>)>,
    /// Titles that cannot be written, with their reasons.
    pub refused: Vec<RefusedTitle>,
    /// Rows left out for having no usable title, with the translated keys of
    /// the reasons.
    pub untitled: Vec<(u64, &'static str)>,
    /// Headers of the `preserve` columns with the cells this page keeps.
    pub preserved: Vec<(String, u64)>,
    /// Work titles of the first records the page creates.
    pub sample: Vec<String>,
    /// Stamp the confirmation must carry.
    pub stamp: String,
    /// Records created and identities bound, once the page is written.
    pub written: Option<(usize, usize)>,
    /// Whether staff accept Items without a barcode; the stamp covers it.
    pub without_barcode: bool,
    /// What the page does to Items, for a recipe that maps them.
    pub items: Option<RecipeWriteItems>,
    /// Per link mapping: its 1-based place, the translated key of its role,
    /// the links the page's titles carry for it and the link rows left out
    /// for a confirmed orphan reference.
    pub links: Vec<(usize, &'static str, u64, u64)>,
    /// Whether the recipe maps patrons, written after the catalog pages.
    pub patrons: bool,
    /// How much of the source it is of.
    pub extent: ReviewExtent,
}

/// How much of a source a review went through.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReviewExtent {
    /// The next page.
    Page,
    /// Everything that is left.
    Whole,
}

/// The review of everything a recipe has still to write (ADR 0048).
pub struct RecipeWholeView {
    /// Batch ID, for navigation.
    pub batch: String,
    /// The address of this page.
    pub url: String,
    /// How it stands.
    pub state: RecipeWholeState,
}

impl RecipeWholeView {
    /// Whether the page is read again until the review ends.
    #[must_use]
    pub const fn going_on(&self) -> bool {
        matches!(
            self.state,
            RecipeWholeState::GoingOn { .. } | RecipeWholeState::Writing(_)
        )
    }
}

/// How a review of everything stands.
pub enum RecipeWholeState {
    /// It goes on.
    GoingOn {
        /// Rows gone through.
        done: u64,
        /// Rows in all; zero while the source is still being checked.
        of: u64,
    },
    /// It stopped before its end.
    Interrupted,
    /// It was confirmed, and is being written.
    Writing(WholeWriting),
    /// It was confirmed, and is no longer being written.
    Confirmed(Box<WholeConfirmed>),
    /// Rows were written, or the set changed, since it was made.
    Stale,
    /// It ended.
    Ended(Box<RecipeWholeEnded>),
}

/// A confirmed import that is being written.
pub struct WholeWriting {
    /// Rows written.
    pub done: u64,
    /// Rows in all.
    pub of: u64,
}

/// What a form sends to go on with a recipe: the same recipe and choices.
pub struct RecipeAgain {
    /// Reviewed revision.
    pub revision: u64,
    /// Canonical recipe.
    pub canonical: String,
    /// The operator's matching pick.
    pub matching: &'static str,
    /// Whether a match creates a new record anyway.
    pub create: bool,
    /// Whether staff accept Items without a barcode.
    pub without_barcode: bool,
    /// The stamp of the review.
    pub stamp: String,
}

/// A confirmed import that ended or stopped.
pub struct WholeConfirmed {
    /// How it stands, in words.
    pub standing: String,
    /// Whether it went to its end.
    pub done: bool,
    /// Whether the same confirmation goes on.
    pub goes_on: bool,
    /// Whether the rest has to be reviewed again.
    pub review_again: bool,
    /// The number and the page of the import.
    pub import: Option<(i64, String)>,
    /// How many titles and copies were not what the review said, in words.
    pub changed: Option<String>,
    /// Those rows: of the title, of the copy, and the translated keys of what
    /// the review said and of what each one was.
    pub changes: Vec<(u64, Option<u64>, &'static str, &'static str)>,
    /// How many rows were left out for having no usable title, in words.
    pub left_out: Option<String>,
    /// Those rows, with the translated keys of the reasons.
    pub untitled: Vec<(u64, &'static str)>,
    /// What the forms send.
    pub again: RecipeAgain,
    /// Which rows are shown, when there are more.
    pub shown: Option<String>,
    /// The page of the list before this one.
    pub previous_url: Option<String>,
    /// The page of the list after this one.
    pub next_url: Option<String>,
}

/// What a review of everything found.
pub struct RecipeWholeEnded {
    /// The review, shaped as that of one page.
    pub write: RecipeWriteView,
    /// Whether everything can be written, in words.
    pub verdict: String,
    /// The button that writes everything, when it may be pressed.
    pub confirm: Option<String>,
    /// When the last backup was made, or that there is none.
    pub backup: Option<String>,
    /// Which rows of each list are shown, when there are more.
    pub shown: Option<String>,
    /// Rows and titles of new records from all over the source.
    pub spread: Vec<(u64, String)>,
    /// The page of the lists before this one.
    pub previous_url: Option<String>,
    /// The page of the lists after this one.
    pub next_url: Option<String>,
}

/// The Items part of one page review.
pub struct RecipeWriteItems {
    /// Translated outcome keys and counts.
    pub counts: Vec<(&'static str, u64)>,
    /// Logical rows of Items already imported whose values differ, with the
    /// differing fields.
    pub differs: Vec<(u64, String)>,
    /// Logical rows of Items that cannot be written, with the translated key
    /// of the reason.
    pub refused: Vec<(u64, &'static str)>,
    /// Barcode and call number of the first Items the page creates.
    pub sample: Vec<(Option<String>, Option<String>)>,
    /// Item rows of the whole member left out for a confirmed orphan
    /// reference: their count and first logical rows.
    pub left_out: Option<(u64, String)>,
    /// Items created and Item rows bound to stored Items, once the page is
    /// written.
    pub written: Option<(usize, usize)>,
}

impl RecipeView {
    /// Whether a column of the titles may describe a copy: no other table
    /// holds the copies.
    #[must_use]
    pub fn copies_on_subject(&self) -> bool {
        self.items.as_ref().is_none_or(|items| items.on_subject)
    }
}

impl RecipeWriteView {
    /// Whether this is everything that is left, and not one page.
    #[must_use]
    pub fn whole(&self) -> bool {
        self.extent == ReviewExtent::Whole
    }

    /// Whether the reviewed page may be confirmed.
    #[must_use]
    pub fn confirmable(&self) -> bool {
        self.written.is_none()
            && self.refused.is_empty()
            && self
                .items
                .as_ref()
                .is_none_or(|items| items.refused.is_empty())
    }

    /// Whether another page follows the one just written.
    #[must_use]
    pub fn more(&self) -> bool {
        self.written.is_some() && self.committed < self.total
    }

    /// Whether the last catalog page is written and patron pages follow.
    #[must_use]
    pub fn patrons_next(&self) -> bool {
        self.patrons && self.written.is_some() && self.committed >= self.total
    }
}

/// How a patron recipe picks the branch or the category of each row.
pub enum PatronChoiceView {
    /// Not chosen yet.
    Pending,
    /// One native id for every row.
    Fixed(i64),
    /// A column of the patron member, read through a map of this many
    /// values; the values themselves are not shown.
    Mapped(usize, usize),
}

/// The patron member of a recipe and what its rehearsal counted (spec
/// `import-recipe.md`, "Writing patrons", point 12). It holds counts and
/// decisions, never a cell or a value of a map.
pub struct PatronPartView {
    /// 1-based patron member.
    pub member: usize,
    /// Source system of the external ids, once chosen.
    pub agency: Option<String>,
    /// Enrolment date of every row, once chosen.
    pub enrolled: Option<String>,
    /// The home branch of the rows.
    pub branch: PatronChoiceView,
    /// The category of the rows.
    pub category: PatronChoiceView,
    /// Position and decision of each column of the patron member.
    pub decisions: Vec<(usize, String)>,
    /// Decisions a column can take, for the form's suggestions.
    pub targets: Vec<&'static str>,
    /// Translated row count keys and totals; empty when nothing was counted.
    pub counts: Vec<(&'static str, u64)>,
    /// Translated refusal reason keys and the rows refused for each.
    pub reasons: Vec<(&'static str, u64)>,
    /// First refused logical row and the translated key of its reason.
    pub first_refused: Option<(u64, &'static str)>,
}

/// A recipe captured for patrons, rehearsed against its source set.
pub struct PatronRecipeView {
    /// Root of the class routes, for the forms and navigation.
    pub root: String,
    /// Batch ID.
    pub batch: String,
    /// Reviewed revision.
    pub revision: u64,
    /// Digest of the canonical recipe.
    pub sha256: String,
    /// Whether every decision is made.
    pub complete: bool,
    /// Whether its patron pages may be written.
    pub offerable: bool,
    /// The patron member and its counts.
    pub part: PatronPartView,
    /// What keeps the values of each column from their destination.
    pub diagnosis: Vec<RecipeColumnView>,
    /// Canonical recipe, editable and sent back for a new rehearsal.
    pub canonical: String,
    /// When the recipe was proposed, what the proposal wrote.
    pub proposal: Option<PatronProposalView>,
}

/// What a proposed patron draft wrote (spec `import-recipe.md`, "Writing
/// patrons", point 13). Names positions and fields, never a cell.
pub struct PatronProposalView {
    /// Each written target: its column, the patron field and the Fluent key
    /// of what it was read from.
    pub proposed: Vec<(usize, String, &'static str)>,
    /// Columns of the patron member the operator can keep as the key
    /// instead of the one the draft uses.
    pub other_keys: Vec<usize>,
}

/// The review of one patron page before it is written, or after.
pub struct PatronWriteView {
    /// Page of the source set, for navigation.
    pub back: String,
    /// Route that reviews and writes the patron pages.
    pub action: String,
    /// Reviewed revision.
    pub revision: u64,
    /// Canonical recipe, sent back with every confirmation.
    pub canonical: String,
    /// Rows written before this page.
    pub committed: usize,
    /// Exclusive end of this page.
    pub end: usize,
    /// Data rows in the patron member.
    pub total: usize,
    /// Translated outcome keys and counts.
    pub counts: Vec<(&'static str, u64)>,
    /// Logical rows that are not written, with the translated key of why.
    pub refused: Vec<(u64, &'static str)>,
    /// Stamp the confirmation must carry.
    pub stamp: String,
    /// Patrons created, once the page is written.
    pub created: Option<usize>,
}

impl PatronWriteView {
    /// Whether another page follows the one just written.
    #[must_use]
    pub fn more(&self) -> bool {
        self.created.is_some() && self.end < self.total
    }
}

/// Summary of one directed join.
pub struct RelationView {
    /// Child fields and parent fields used for equality.
    pub binding: String,
    /// Localized expected cardinality.
    pub cardinality: String,
    /// Outcome and complete count.
    pub counts: Vec<(String, u64)>,
    /// Child coordinate, decision, parent coordinates and ancestor chain on this page.
    pub page: Vec<(String, String, String, String)>,
    /// Resolved target count and maximum incoming degree.
    pub parents: usize,
    /// Maximum observed resolved children per target.
    pub max_children: u32,
}

/// Source identity and size shown to a permitted operator.
pub struct SourceMemberRow {
    /// Position within this batch.
    pub position: usize,
    /// Logical filename.
    pub name: String,
    /// Source byte length.
    pub bytes: u64,
    /// SHA-256 of the original.
    pub sha256: String,
    /// Localized format hint.
    pub format: String,
    /// Position of the first identical original.
    pub duplicate_of: Option<usize>,
}

/// What a source set has to do with database dumps.
#[derive(Default)]
pub struct DumpSources {
    /// Position and name of the members that may be a dump.
    pub candidates: Vec<(usize, String)>,
    /// The dump the set's tables came from, still staged.
    pub offer: Option<DumpOffer>,
}

/// A dump that can be removed now that its tables are a set.
pub struct DumpOffer {
    /// Batch that holds it.
    pub batch: String,
    /// Its current revision.
    pub revision: u64,
    /// Every file the removal deletes.
    pub files: Vec<String>,
    /// Localized notice of the daily removal.
    pub removal: Option<String>,
}

/// The tables of a dump and what the operator marked.
pub struct DumpTablesView {
    /// Where the choice is sent.
    pub action: String,
    /// The set that holds the dump.
    pub back: String,
    /// Reviewed revision.
    pub revision: u64,
    /// Position of the dump in its set.
    pub member: usize,
    /// Its file name.
    pub name: String,
    /// Whether the form was refused and holds what was marked.
    pub typed: bool,
    /// Large objects of an archive, which are not table rows.
    pub large_objects: u64,
    /// How the text of a base of ISIS is read.
    pub text: Option<DumpText>,
    /// The tables, by name.
    pub tables: Vec<DumpTableRow>,
}

/// How the text of a base of ISIS is read.
pub struct DumpText {
    /// Every way it can be read.
    pub codes: Vec<DumpTextChoice>,
    /// What stands between the values of one cell.
    pub separator: char,
}

/// One way to read text.
pub struct DumpTextChoice {
    /// Its value in the form.
    pub name: &'static str,
    /// Fluent key of its name.
    pub label: &'static str,
    /// Whether it is the one marked.
    pub chosen: bool,
}

/// One table of a dump.
pub struct DumpTableRow {
    /// Name as the dump writes it.
    pub name: String,
    /// Field that leaves out one of its columns.
    pub field: String,
    /// Rows of data.
    pub rows: u64,
    /// Rows the source system had deleted, which are left out.
    pub deleted: u64,
    /// Whether it is marked.
    pub chosen: bool,
    /// Whether the dump gives its rows no column names, so it cannot be used.
    pub unnamed: bool,
    /// Columns marked to be left out.
    pub left_out: usize,
    /// Its columns, in dump order.
    pub columns: Vec<DumpColumnRow>,
}

/// One column of a dump's table.
pub struct DumpColumnRow {
    /// Name as the dump writes it.
    pub name: String,
    /// Whether it is marked to be left out.
    pub left_out: bool,
    /// Whether some rows do not state it.
    pub partial: bool,
    /// Whether some cell holds several values.
    pub list: bool,
}

/// Displayable source metadata and aggregate counts.
pub struct PostgresTable {
    /// Qualified source table.
    pub name: String,
    /// COPY columns in source order.
    pub columns: String,
    /// Number of complete rows.
    pub rows: u64,
    /// Number of null fields.
    pub nulls: u64,
    /// Number of empty fields.
    pub empty: u64,
}

/// Source initially selected in the upload form.
#[derive(Clone, Copy)]
pub enum ImportUpload {
    /// Choose from the source evidence.
    Auto,
    /// Load a table or download a model.
    Table,
    /// Prepare a partial Koha SQL dump.
    KohaSql,
    /// Inventory compressed input or a workbook.
    Archive,
}

impl ImportUpload {
    /// Option sent by the form.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Table => "table",
            Self::KohaSql => "sql",
            Self::Archive => "archive",
        }
    }

    /// Fluent key for the format and size guidance.
    #[must_use]
    pub const fn limit(self) -> &'static str {
        match self {
            Self::Auto => "import-limit",
            Self::Table => "import-table-limit",
            Self::KohaSql => "import-sql-limit",
            Self::Archive => "import-archive-limit",
        }
    }
}

/// One visible batch.
pub struct ImportBatchLink {
    /// Opaque batch id.
    pub id: String,
    /// Localized format and state.
    pub label: String,
    /// Localized day the daily removal deletes the batch, when one runs.
    pub removal: Option<String>,
    /// How far an import of everything that did not end went, and where it goes on.
    pub unfinished: Option<UnfinishedImport>,
}

/// An import of everything that has more to write.
pub struct UnfinishedImport {
    /// Localized count of what was written and of what there is.
    pub text: String,
    /// The page that says how it stands and goes on with it.
    pub url: String,
}

/// One operator's staged batch in the library-wide list.
pub struct LibraryBatchRow {
    /// Opaque batch id.
    pub id: String,
    /// Revision the removal form checks.
    pub revision: u64,
    /// Login of the operator who staged it, or a localized note when the account is gone.
    pub owner: String,
    /// Localized format and state.
    pub label: String,
    /// Localized size on disk.
    pub size: String,
    /// Localized moment of the last work on it.
    pub activity: Option<String>,
    /// Localized day the daily removal deletes it, when one runs.
    pub removal: Option<String>,
    /// Whether it can be removed here: an interrupted confirmation is its operator's.
    pub removable: bool,
}

/// Editable batch revision.
pub struct ImportDraft {
    /// Batch link.
    pub link: ImportBatchLink,
    /// Current revision.
    pub revision: u64,
    /// Saved recipe JSON or text retained after a refusal.
    pub recipe: String,
    /// Currently selected format or automatic detection.
    pub format: &'static str,
    /// Whether the recipe can be edited.
    pub editable: bool,
    /// Whether the displayed current revision can be confirmed.
    pub ready: bool,
    /// Whether cancellation requires checking the catalog.
    pub interrupted: bool,
    /// How far a confirmation that stopped midway went, when that was noted.
    pub stopped: Option<ImportStopped>,
    /// Validation of the whole batch and the selected page.
    pub preview: Option<ImportPreview>,
    /// Selectable archive members and worksheets, for an archive source.
    pub archive: Option<Vec<ImportChoice>>,
    /// Whole members available for a private source set.
    pub archive_members: Vec<(usize, String)>,
    /// Column mapping of the selected spreadsheet, when it needs one.
    pub columns: Option<ImportColumns>,
    /// Saved MARC edit rules, in application order, or `None` when the source is
    /// a spreadsheet and edit rules do not apply.
    pub rules: Option<Vec<ImportRule>>,
    /// Saved matching choices.
    pub matching: ImportMatching,
    /// Explicit Biblivre mapping when 949 holdings are available for review.
    pub biblivre: Option<BiblivreForm>,
    /// Source installation supplied by the operator.
    pub origin: String,
    /// Access policy for incoming local notes.
    pub local_notes: &'static str,
    /// One-based records excluded from the batch.
    pub excluded: Vec<u64>,
}

/// Native registries and the saved 949 interpretation shown to staff.
pub struct BiblivreForm {
    /// ID and display name of each branch.
    pub branches: Vec<(i64, String)>,
    /// ID and display name of each circulation policy.
    pub policies: Vec<(i64, String)>,
    /// Saved home branch, holding branch and policy, or zero before selection.
    pub selected: (i64, i64, i64),
    /// Saved date interpretation, or empty before selection.
    pub date: &'static str,
}

/// One saved MARC edit rule.
pub struct ImportRule {
    /// Position in the recipe, used to remove it.
    pub index: usize,
    /// One-based record, or the whole batch.
    pub record: Option<u64>,
    /// MARC tag, such as `245`.
    pub tag: String,
    /// Message key of the operation.
    pub op_key: &'static str,
    /// Subfields or text the rule writes, in the mnemonic form cataloguers type, such as `$aTitle`.
    pub detail: String,
}

/// The saved matching choices, as select values.
pub struct ImportMatching {
    /// `none`, `isbn`, `issn` or `koha`.
    pub rule: &'static str,
    /// `ignore`, `create` or `replace`.
    pub on_match: &'static str,
    /// `create` or `ignore`.
    pub on_no_match: &'static str,
    /// `always`, `matches`, `new`, `replace` or `ignore`.
    pub items: &'static str,
}

/// One selectable archive member, or one worksheet of a workbook member.
pub struct ImportChoice {
    /// Position in the inventory, as `entry` or `entry/sheet`.
    pub value: String,
    /// Member path, worksheet and format, for display.
    pub label: String,
    /// Whether the saved revision uses it.
    pub selected: bool,
}

/// The column mapping form of a custom spreadsheet.
pub struct ImportColumns {
    /// Every column of the sheet, in order.
    pub columns: Vec<ImportColumn>,
    /// Every accepted destination, offered as a list.
    pub targets: Vec<String>,
    /// `none`, `isbn` or `title`.
    pub group_by: &'static str,
}

/// One spreadsheet column and its chosen or suggested destination.
pub struct ImportColumn {
    /// One-based column.
    pub position: usize,
    /// Exact header.
    pub header: String,
    /// Saved or suggested destination, empty when there is no suggestion.
    pub target: String,
    /// Whether surrounding whitespace is trimmed.
    pub trim: bool,
}

/// Review results for one page.
pub struct ImportPreview {
    /// Localized count summary.
    pub counts: String,
    /// Localized detection evidence.
    pub evidence: String,
    /// Whether the selected matching action can replace existing items.
    pub replace_items: bool,
    /// Selected source records and their prepared descriptions.
    pub records: Vec<ImportSample>,
    /// Diagnostics for this page with their destination.
    pub diagnostics: Vec<(Option<String>, String, Option<String>)>,
    /// Previous and next links for records.
    pub record_pages: (Option<String>, Option<String>),
    /// Previous and next links for diagnostics.
    pub diagnostic_pages: (Option<String>, Option<String>),
    /// What will stay only in the source records, when they are MARC.
    pub left: Option<ImportLeft>,
    /// The records that cannot be read.
    pub unreadable: Option<ImportUnreadable>,
    /// How many records were not looked for in the catalog by their control number.
    pub uncompared: Option<String>,
    /// The character set of an ISO 2709 file.
    pub accents: Option<ImportAccents>,
    /// The import that took this same file before: what is said of it, and its page.
    pub already: Option<(String, String, String)>,
}

/// The records of the file that cannot be read.
pub struct ImportUnreadable {
    /// How many there are, and what becomes of them.
    pub text: String,
    /// Whether they are left out.
    pub left_out: bool,
    /// The first ones left out, each with its reason.
    pub records: Vec<String>,
    /// Whether there are others.
    pub more: bool,
}

/// How the accents of an ISO 2709 file were read.
pub struct ImportAccents {
    /// How many records were read in each character set.
    pub text: String,
    /// That some words came out with letters Portuguese does not have.
    pub warning: Option<String>,
    /// `auto`, `utf8`, `marc8` or `latin1`.
    pub chosen: &'static str,
}

/// How far a confirmation that stopped midway went.
pub struct ImportStopped {
    /// How many records entered, of how many.
    pub text: String,
    /// The import to undo before the batch is reviewed again, by name and address; `None`
    /// when nothing entered.
    pub undo: Option<(String, String)>,
}

/// One record on the review screen.
pub struct ImportSample {
    /// One-based source position.
    pub record: u64,
    /// The prepared Work, Instance and Items.
    pub blocks: Option<RecordBlocks>,
    /// Possible stored match.
    pub candidate: Option<ImportMatch>,
    /// Catalog rows affected by this decision.
    pub scope: Option<String>,
    /// Original MARC.
    pub before: String,
    /// MARC after an edit.
    pub after: Option<String>,
}

/// The stored record that one of the file matches.
pub struct ImportMatch {
    /// Its title with the volume, and its date; its number when it could not be read.
    pub title: String,
    /// Its page in the catalog.
    pub url: Option<String>,
    /// That the title or the volume is another, localized.
    pub differs: Option<String>,
}

/// A prepared record in the blocks of the catalog (UI spec §21.1, step 4).
pub struct RecordBlocks {
    /// The Work's filled fields, rendered with the catalog's field markup.
    pub work: String,
    /// The Instance's filled fields, rendered with the same markup.
    pub instance: String,
    /// The Items table, when the record has Items and the registries were read.
    pub items: Option<String>,
    /// How many Items the record carries.
    pub item_count: usize,
}

/// What stayed only in the source records (docs/specs/catalog/marc-coverage.md).
pub struct ImportLeft {
    /// Everything was read.
    pub nothing: bool,
    /// Fields, by what happens to them.
    pub groups: Vec<ImportLeftGroup>,
    /// How many Items have a price that was not understood.
    pub prices: Option<String>,
    /// Where the first of them are.
    pub priced: Vec<String>,
    /// That only the first ones are listed.
    pub more: Option<String>,
    /// How many Items stay without a call number.
    pub unnumbered: Option<String>,
    /// How many records are in a format that is not measured.
    pub unmeasured: Option<String>,
}

/// Fields to which the same thing happens.
pub struct ImportLeftGroup {
    /// What happens to them.
    pub heading: String,
    /// The fields, by tag.
    pub fields: Vec<ImportLeftField>,
}

/// One field that stayed in the source, in whole or in part.
pub struct ImportLeftField {
    /// The three digits.
    pub tag: String,
    /// Its name, and the part that stayed.
    pub name: String,
    /// How many records have it.
    pub records: u64,
}

/// Actual write report for the operator.
pub struct ImportReceipt {
    /// "This is import 12.", and its page, when something entered.
    pub import: Option<(String, String)>,
    /// Download endpoint.
    pub download: String,
    /// Label and count pairs.
    pub counts: Vec<(&'static str, u64)>,
    /// Localized refusal locations.
    pub refusals: Vec<String>,
    /// More refusal locations are available in the download.
    pub more: bool,
    /// Whether the source and recipe were removed.
    pub removed: bool,
    /// What stayed only in the source records, when they were MARC.
    pub left: Option<ImportLeft>,
}
