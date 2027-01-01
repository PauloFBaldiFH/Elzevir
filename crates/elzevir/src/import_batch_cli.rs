// SPDX-License-Identifier: GPL-3.0-or-later
//! Local operator interface to staged catalog imports.

use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use elzevir_app::import::batches::BatchPreview;
use elzevir_app::import::batches::{
    BatchCommand, BatchReply, BatchView, FormatChoice, ProposeRequest, SourceInput,
};
use elzevir_app::import::dump_tables::TableChoice;
use elzevir_app::import::independent::Class;
use elzevir_app::import::isis_text::TextCode;
use elzevir_app::import::recipe::confirm::{ConfirmedReport, Standing};
use elzevir_app::import::recipe::propose::Choice;
use elzevir_app::import::recipe::ready::CopiesAt;
use elzevir_app::import_detection::ImportFormat;

use crate::import_batches::{open_path, read_recipe};

use crate::import_harvest_cli::HarvestArgs;

/// `elzevir import`: either a direct ISO 2709 import of `FILE`, or one step of a
/// private batch that is staged, edited, previewed and only then confirmed.
#[derive(Args)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
pub(crate) struct ImportCommand {
    #[command(subcommand)]
    step: Option<Step>,
    // `None` only when a step is given: the direct arguments are required otherwise.
    #[command(flatten)]
    direct: Option<crate::catalog_cli::ImportArgs>,
}

/// The institution and operator that own a batch.
#[derive(Args)]
pub(crate) struct Owner {
    /// Existing institution data directory.
    #[arg(long)]
    data_dir: PathBuf,
    /// Operator identity supplied by the local administrator.
    #[arg(long)]
    operator: u64,
}

impl Owner {
    /// The database of the institution.
    pub(crate) fn database(&self) -> PathBuf {
        self.data_dir.join("elzevir.db")
    }
}

#[derive(Subcommand)]
enum Step {
    /// Stage selected original files from the same installation as one private set.
    StageSet {
        #[command(flatten)]
        owner: Owner,
        #[arg(long)]
        origin: String,
        /// Scope private source access to patrons or authorities.
        #[arg(long)]
        class: Option<Class>,
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Create a private set from numbered entries (starting at 1) in a staged archive.
    ArchiveSet {
        #[command(flatten)]
        owner: Owner,
        #[arg(long)]
        origin: String,
        id: String,
        revision: u64,
        #[arg(required = true)]
        members: Vec<usize>,
    },
    /// List the tables of a database dump in a private set, without any value.
    Tables(DumpArgs),
    /// Create a private set from tables of a database dump in another set.
    TableSet(TableSetArgs),
    /// Explain links between source records in a private set.
    Relations {
        #[command(flatten)]
        owner: Owner,
        id: String,
        revision: u64,
        /// Use the versioned FOLIO structural profile.
        #[arg(long, value_parser=["folio-v1"], required_unless_present="plan", conflicts_with="plan")]
        profile: Option<String>,
        /// Explicit v2 JSON recipe with each dataset bound by inventory SHA-256 or null.
        #[arg(long)]
        plan: Option<PathBuf>,
        /// First one-based child line per relation.
        #[arg(long, default_value_t = 1)]
        from: u64,
    },
    /// Review native patron registrations; confirm by supplying the approved stamp.
    Register(MappedMember),
    /// Review and confirm independent semantic authorities.
    Authorities(MappedMember),
    /// Inspect a source by SHA-256. Key readers compare it with every other table in the set.
    Inspect {
        #[command(flatten)]
        owner: Owner,
        id: String,
        revision: u64,
        #[arg(long)]
        sha256: String,
        #[arg(long,value_parser=["sql-values","marcxml-report","columns-csv","columns-semicolon","columns-tsv","keys-csv","keys-semicolon","keys-tsv","composite-csv","composite-semicolon","composite-tsv","roles-csv","roles-semicolon","roles-tsv","authority-marcxml","authority-iso","authority-mrk"])]
        reader: String,
        /// Review a JSON field plan with a columns reader or a junction plan with a roles reader.
        #[arg(long)]
        plan: Option<PathBuf>,
    },
    /// Check and rehearse an import recipe (JSON) against a staged source set.
    Recipe(RecipeArgs),
    /// Propose a catalog recipe from key discovery on every delimited member.
    Propose(ProposeArgs),
    /// Inventory a `PostgreSQL` dump locally, text COPY or `pg_dump`'s custom
    /// archive, and print aggregate counts as JSON.
    Inventory { file: PathBuf },
    /// Review source-local dependencies in a mixed text COPY dump.
    MixedReview(MixedReview),
    /// Review or confirm patrons and authorities together.
    RegisterBoth(CombinedRegistration),
    /// Select the native classes to review or confirm in one transaction.
    RegisterSelected(CombinedRegistration),
    /// Review or confirm loans and returns from one explicitly mapped private source.
    Movements(MappedMember),
    /// Ask another repository for its records by OAI-PMH, into a new private batch.
    Harvest(HarvestArgs),
    /// Capture the original file into a new private batch.
    Stage {
        #[command(flatten)]
        owner: Owner,
        file: PathBuf,
        /// Choose the tabular reader when the sample is inconclusive.
        #[arg(long)]
        table: bool,
        /// Choose the partial Koha SQL reader when the sample is inconclusive.
        #[arg(long, conflicts_with = "table")]
        koha_sql: bool,
    },
    /// Save a complete recipe for an existing revision of a batch.
    Edit {
        #[command(flatten)]
        owner: Owner,
        id: String,
        revision: u64,
        recipe: PathBuf,
    },
    /// Preview the current revision of a batch and mark it ready when it passes.
    Preview {
        #[command(flatten)]
        owner: Owner,
        id: String,
    },
    /// Explicitly confirm a previously previewed revision of a batch.
    Confirm {
        #[command(flatten)]
        owner: Owner,
        id: String,
        revision: u64,
    },
    /// Take a batch whose confirmation stopped midway back to the review. Undo first what
    /// entered: the preview says under which number.
    Reopen(BatchRevision),
    /// Remove a private batch and its source.
    Cancel {
        #[command(flatten)]
        owner: Owner,
        id: String,
        /// Confirm that the catalog was checked after a possibly partial import.
        #[arg(long)]
        acknowledge_interrupted: bool,
    },
}

/// A batch at the revision the operator last saw.
#[derive(Args)]
struct BatchRevision {
    #[command(flatten)]
    owner: Owner,
    id: String,
    revision: u64,
}

#[derive(Args)]
struct MappedMember {
    #[command(flatten)]
    owner: Owner,
    id: String,
    revision: u64,
    /// Versioned positional mapping bound to one member digest.
    #[arg(long)]
    plan: PathBuf,
    /// Review stamp returned by this command.
    #[arg(long)]
    confirm: Option<String>,
}

impl MappedMember {
    fn movements(self) -> Result<(Owner, BatchCommand), String> {
        let bytes = crate::import_batches::read_manifest_bytes(open_path(&self.plan)?)?;
        let plan = elzevir_app::import::movements::Plan::parse(&bytes)?;
        Ok((
            self.owner,
            BatchCommand::Movements(self.id, self.revision, Box::new(plan), self.confirm),
        ))
    }

    fn registration(self, class: Class) -> Result<(Owner, BatchCommand), String> {
        let bytes = crate::import_batches::read_manifest_bytes(open_path(&self.plan)?)?;
        let plan = class.parse(&bytes)?;
        Ok((
            self.owner,
            BatchCommand::Register(self.id, self.revision, plan, self.confirm),
        ))
    }
}

/// Runs a direct import, or the requested batch step.
pub(crate) fn run(args: ImportCommand) -> Result<(), String> {
    match (args.step, args.direct) {
        (Some(step), _) => run_step(step),
        (None, Some(direct)) => crate::catalog_cli::import(&direct),
        (None, None) => Err("give a MARC file to import or a batch step".into()),
    }
}

fn stage_files(origin: String, files: Vec<PathBuf>, class: Option<Class>) -> BatchCommand {
    BatchCommand::StageSet(
        origin,
        Box::new(files.into_iter().map(|file| source_input(&file))),
        class,
    )
}

fn run_step(step: Step) -> Result<(), String> {
    let (owner, command) = match step {
        Step::StageSet {
            owner,
            origin,
            files,
            class,
        } => (owner, stage_files(origin, files, class)),
        Step::ArchiveSet {
            owner,
            id,
            revision,
            origin,
            members,
        } => (
            owner,
            BatchCommand::ArchiveSet(id, revision, origin, members),
        ),
        Step::Tables(dump) => dump.command(),
        Step::TableSet(tables) => tables.command()?,
        Step::Relations {
            owner,
            id,
            revision,
            plan,
            from,
            ..
        } => {
            let selection = relation_selection(plan.as_deref())?;
            (
                owner,
                BatchCommand::Relations(id, revision, selection, from),
            )
        }
        Step::Register(member) => member.registration(Class::Patrons)?,
        Step::Authorities(member) => member.registration(Class::Authorities)?,
        Step::Inspect {
            owner,
            id,
            revision,
            sha256,
            reader,
            plan,
        } => (
            owner,
            BatchCommand::Inspect(
                id,
                revision,
                sha256,
                inspection_request(&reader, plan.as_deref())?,
            ),
        ),
        Step::Recipe(args) => args.command()?,
        Step::Propose(args) => args.command()?,
        Step::Movements(m) => m.movements()?,
        Step::RegisterBoth(args) => args.command(true)?,
        Step::RegisterSelected(args) => args.command(false)?,
        Step::MixedReview(args) => args.command()?,
        Step::Inventory { file } => return inventory(&file),
        Step::Harvest(args) => return args.run()?.map_or(Ok(()), print_reply),
        Step::Stage {
            owner,
            file,
            table,
            koha_sql,
        } => (
            owner,
            BatchCommand::Stage(
                Box::new(open_path(&file)?),
                table
                    .then_some(ImportFormat::Delimited)
                    .or(koha_sql.then_some(ImportFormat::KohaSqlDump)),
            ),
        ),
        Step::Edit {
            owner,
            id,
            revision,
            recipe,
        } => (
            owner,
            BatchCommand::Edit(id, revision, read_recipe(&recipe)?, FormatChoice::Keep),
        ),
        Step::Preview { owner, id } => (owner, BatchCommand::Preview(id, None, None)),
        Step::Confirm {
            owner,
            id,
            revision,
        } => (owner, BatchCommand::Confirm(id, revision)),
        Step::Reopen(at) => (at.owner, BatchCommand::Reopen(at.id, at.revision)),
        Step::Cancel {
            owner,
            id,
            acknowledge_interrupted,
        } => (
            owner,
            BatchCommand::Cancel(id, None, acknowledge_interrupted),
        ),
    };
    print_reply(execute(&owner, command)?)
}

pub(crate) fn execute(owner: &Owner, command: BatchCommand) -> Result<BatchReply, String> {
    // Staff decides mixed-source access from the signed-in account; the CLI
    // applies the same rule to an existing account (B-03).
    let mixed_access =
        elzevir_store::cli_mixed_import_access(&owner.data_dir.join("elzevir.db"), owner.operator)
            .map_err(|error| error.to_string())?;
    crate::import_service::execute(&owner.data_dir, owner.operator, None, mixed_access, command)
        .map_err(|error| error.to_string())
}

#[derive(Args)]
struct RecipeArgs {
    #[command(flatten)]
    owner: Owner,
    /// Review the next page the recipe writes to the catalog.
    #[arg(long)]
    write: bool,
    /// Review the next page the recipe's patron member writes instead; a
    /// recipe with patrons only always writes patrons.
    #[arg(long, requires = "write", conflicts_with_all = ["create_anyway", "without_barcode"])]
    patrons: bool,
    /// Confirm the reviewed page with the stamp its review printed.
    #[arg(long, requires = "write")]
    approve: Option<String>,
    /// Declare a cleaning step on a source column, as `MEMBER:COLUMN=STEP`
    /// with `none`, `trim`, `identifier`, `date-dmy`, `date-mdy`,
    /// `date-ymd` or `brackets`; the recipe is rehearsed with it.
    #[arg(long = "clean", conflicts_with = "write")]
    clean: Vec<String>,
    #[command(flatten)]
    catalog: CatalogPage,
    id: String,
    revision: u64,
    /// Recipe file, `elzevir-import` version 1 to 4.
    recipe: PathBuf,
}

/// The choices a catalog page takes and a patron page refuses.
#[derive(Args)]
struct CatalogPage {
    /// Identifier that matches rows to stored records; the default is ISBN
    /// when mapped, then ISSN, then none.
    #[arg(
        long = "match",
        requires = "write",
        value_enum,
        default_value = "default"
    )]
    matching: RecipeMatch,
    /// Create a record even when a row matches a stored one.
    #[arg(long, requires = "write")]
    create_anyway: bool,
    /// Review every row that is still to be written; with `--approve`, write
    /// them all. An import that stopped goes on with the same command.
    #[arg(long, requires = "write", conflicts_with = "patrons")]
    all: bool,
    /// Show the rows the last review with `--all` listed after this many; it
    /// shows a hundred of each list.
    #[arg(
        long,
        requires = "all",
        conflicts_with = "approve",
        value_name = "ROWS",
        default_value_t = 0
    )]
    listed_from: u64,
    /// Accept Items without a barcode; they stay without one. The review's
    /// stamp covers this choice, so `--approve` repeats it.
    #[arg(long, requires = "write")]
    without_barcode: bool,
}

impl CatalogPage {
    /// Whether no catalog-only option was given.
    fn is_default(&self) -> bool {
        matches!(self.matching, RecipeMatch::Default)
            && !self.create_anyway
            && !self.without_barcode
            && !self.all
    }
}

/// Matching a recipe page can use.
#[derive(Clone, Copy, clap::ValueEnum)]
enum RecipeMatch {
    Default,
    Isbn,
    Issn,
    None,
}

impl RecipeArgs {
    fn command(self) -> Result<(Owner, BatchCommand), String> {
        use elzevir_app::import::recipe::patron_write::PatronWriteRequest;
        use elzevir_app::import::recipe::write::{Matching, OnMatch, WriteRequest};
        use elzevir_app::import::recipe::{Document, Edit};
        let bytes = crate::import_batches::read_manifest_bytes(open_path(&self.recipe)?)?;
        let mut document = Document::parse(&bytes).map_err(|e| e.to_string())?;
        for text in &self.clean {
            let edit: Edit = text
                .parse()
                .map_err(|error| format!("--clean {text:?}: {error}"))?;
            document
                .declare(edit)
                .map_err(|error| format!("--clean {text:?}: {error}"))?;
        }
        let recipe = match document {
            Document::Patrons(recipe) if !self.write => {
                return Ok((
                    self.owner,
                    BatchCommand::PatronRecipe(self.id, self.revision, Box::new(recipe)),
                ));
            }
            document @ Document::Patrons(_) => Err(document),
            document @ Document::Catalog(_) if self.patrons => Err(document),
            Document::Catalog(recipe) => Ok(recipe),
        };
        let recipe = match recipe {
            Ok(recipe) => recipe,
            Err(document) => {
                if !self.catalog.is_default() {
                    return Err("patron pages take no catalog matching option".into());
                }
                let request = PatronWriteRequest {
                    document,
                    approval: self.approve,
                };
                return Ok((
                    self.owner,
                    BatchCommand::PatronWrite(self.id, self.revision, Box::new(request)),
                ));
            }
        };
        if !self.write {
            return Ok((
                self.owner,
                BatchCommand::Recipe(self.id, self.revision, Box::new(recipe)),
            ));
        }
        let request = WriteRequest {
            recipe,
            matching: match self.catalog.matching {
                RecipeMatch::Default => Matching::Default,
                RecipeMatch::Isbn => Matching::Isbn,
                RecipeMatch::Issn => Matching::Issn,
                RecipeMatch::None => Matching::None,
            },
            on_match: if self.catalog.create_anyway {
                OnMatch::Create
            } else {
                OnMatch::Keep
            },
            approval: self.approve,
            allow_missing_barcode: self.catalog.without_barcode,
        };
        let request = Box::new(request);
        let command = if self.catalog.all {
            BatchCommand::RecipeWhole(self.id, self.revision, request, self.catalog.listed_from)
        } else {
            BatchCommand::RecipeWrite(self.id, self.revision, request)
        };
        Ok((self.owner, command))
    }
}

#[derive(Args)]
struct MixedReview {
    #[command(flatten)]
    owner: Owner,
    id: String,
    revision: u64,
    #[arg(long)]
    sha256: String,
    #[arg(long)]
    plan: PathBuf,
    #[arg(long = "class", required = true)]
    classes: Vec<elzevir_app::import::mixed::Class>,
    #[arg(long)]
    movements: bool,
}

impl MixedReview {
    fn command(self) -> Result<(Owner, BatchCommand), String> {
        let bytes = crate::import_batches::read_manifest_bytes(open_path(&self.plan)?)?;
        let plan = serde_json::from_slice(&bytes).map_err(|_| "invalid mixed plan")?;
        Ok((
            self.owner,
            BatchCommand::MixedReview(
                self.id,
                self.revision,
                self.sha256,
                plan,
                self.classes,
                self.movements,
            ),
        ))
    }
}

/// A database dump that is a member of a private set.
#[derive(Args)]
struct DumpArgs {
    #[command(flatten)]
    owner: Owner,
    /// Position of the dump in the set; not needed when the set has one member.
    #[arg(long)]
    member: Option<usize>,
    id: String,
    revision: u64,
}

impl DumpArgs {
    fn command(self) -> (Owner, BatchCommand) {
        let command = BatchCommand::DumpTables(self.id, self.revision, self.member);
        (self.owner, command)
    }
}

/// Arguments of `elzevir import table-set`.
#[derive(Args)]
struct TableSetArgs {
    #[command(flatten)]
    dump: DumpArgs,
    /// Leave a column out, as `TABLE.COLUMN`; repeat it for more.
    #[arg(long = "leave-out")]
    leave_out: Vec<String>,
    /// How the text of a base of ISIS is written, when it is not as
    /// `elzevir import tables` proposes: cp850, windows1252, utf8 or cp852.
    #[arg(long)]
    text: Option<TextCode>,
    /// Tables, by the names `elzevir import tables` prints.
    #[arg(required = true)]
    tables: Vec<String>,
}

impl TableSetArgs {
    fn command(self) -> Result<(Owner, BatchCommand), String> {
        let mut choices: Vec<_> = self
            .tables
            .into_iter()
            .map(|table| TableChoice {
                table,
                leave_out: Vec::new(),
            })
            .collect();
        for text in &self.leave_out {
            if !text.contains('.') {
                return Err(format!("--leave-out {text:?}: use TABLE.COLUMN"));
            }
            // Both names can have dots: the longest chosen table is meant.
            let column = |table: &str| text.strip_prefix(table)?.strip_prefix('.');
            let (choice, column) = choices
                .iter_mut()
                .filter_map(|choice| Some((column(&choice.table)?, choice)))
                .max_by_key(|(_, choice)| choice.table.len())
                .map(|(column, choice)| (choice, column))
                .ok_or_else(|| format!("--leave-out {text:?}: the table is not chosen"))?;
            choice.leave_out.push(column.to_owned());
        }
        let dump = self.dump;
        let command =
            BatchCommand::TableSet(dump.id, dump.revision, dump.member, choices, self.text);
        Ok((dump.owner, command))
    }
}

fn inventory(file: &Path) -> Result<(), String> {
    let reader = std::io::BufReader::new(open_path(file)?);
    let report =
        elzevir_app::import::postgres::inventory(reader).map_err(|error| error.to_string())?;
    if report.large_objects > 0 {
        eprintln!(
            "elzevir: {} large objects of the archive are not table rows and were not read",
            report.large_objects
        );
    }
    serde_json::to_writer_pretty(std::io::stdout().lock(), &report.tables)
        .map_err(|error| error.to_string())
}

fn source_input(file: &Path) -> Result<SourceInput, String> {
    let name = file
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid source filename")?
        .to_owned();
    Ok(SourceInput {
        name,
        input: Box::new(open_path(file)?),
    })
}

fn inspection_request(
    reader: &str,
    plan: Option<&Path>,
) -> Result<elzevir_app::import::inspection::Request, String> {
    let bytes = plan
        .map(|p| crate::import_batches::read_manifest_bytes(open_path(p)?))
        .transpose()?;
    elzevir_app::import::inspection::Request::parse(reader, bytes.as_deref())
}

fn relation_selection(
    plan: Option<&Path>,
) -> Result<elzevir_app::import::relations::Selection, String> {
    use elzevir_app::import::relations::Selection;
    match plan {
        Some(path) => Selection::parse(&crate::import_batches::read_manifest_bytes(open_path(
            path,
        )?)?),
        None => Ok(Selection::FolioV1),
    }
}

/// Arguments of `elzevir import propose`.
#[derive(Args)]
struct ProposeArgs {
    #[command(flatten)]
    owner: Owner,
    id: String,
    revision: u64,
    /// One-based proposal member whose rows describe the catalog. Left out,
    /// it is the table of titles of a system Elzevir knows, or the first.
    #[arg(long)]
    subject: Option<usize>,
    /// Branch of the copies of a system Elzevir knows, by name.
    #[arg(long, requires = "policy")]
    branch: Option<String>,
    /// Circulation policy of those copies, by name.
    #[arg(long, requires = "branch")]
    policy: Option<String>,
    /// Choose an offered alternative, as `CHILD=PARENT` where each side is
    /// `member:column[+column...]`, for example `3:2=1:1`.
    #[arg(long = "choose")]
    choose: Vec<String>,
}

impl ProposeArgs {
    fn command(self) -> Result<(Owner, BatchCommand), String> {
        let choices = self
            .choose
            .iter()
            .map(|text| {
                text.parse::<Choice>()
                    .map_err(|error| format!("--choose {text:?}: {error}"))
            })
            .collect::<Result<_, _>>()?;
        let request = ProposeRequest {
            subject: self.subject,
            choices,
            copies: self
                .branch
                .zip(self.policy)
                .map(|(branch, policy)| CopiesAt { branch, policy }),
        };
        Ok((
            self.owner,
            BatchCommand::Propose(self.id, self.revision, Box::new(request)),
        ))
    }
}

/// Prints what a confirmed import did. One that did not go to its end fails,
/// so that a script notices.
fn print_confirmed(report: &ConfirmedReport) -> Result<(), String> {
    serde_json::to_writer(std::io::stdout().lock(), report).map_err(|e| e.to_string())?;
    match report.confirmation.standing {
        Standing::Row(_) => {
            Err("a row stopped the import; review everything that is left again".into())
        }
        Standing::Asked => Err("the import was stopped".into()),
        Standing::Writing | Standing::Done => Ok(()),
    }
}

fn print_batch(view: BatchView) -> Result<(), String> {
    println!(
        "batch {} revision {} {:?}",
        view.batch.id, view.batch.revision, view.batch.state
    );
    if let Some(far) = view.interrupted {
        println!(
            "the confirmation stopped: {} of {} records entered",
            far.entered, far.of
        );
        match far.import {
            Some(import) => println!(
                "undo import {} on its page, then run import reopen",
                import.0
            ),
            None => println!("run import reopen to review it again"),
        }
    }
    if let Some(sources) = view.sources {
        println!(
            "{}",
            serde_json::to_string(&sources).map_err(|error| error.to_string())?
        );
    }
    if let Some(inventory) = view.archive {
        for entry in inventory.entries {
            println!(
                "{}",
                serde_json::to_string(&entry).map_err(|error| error.to_string())?
            );
        }
    }
    if let Some(preview) = view.preview {
        return print_preview(&preview, &view.recipe);
    }
    Ok(())
}

fn print_reply(reply: BatchReply) -> Result<(), String> {
    match reply {
        BatchReply::Movements(review) => {
            serde_json::to_writer(std::io::stdout().lock(), &review).map_err(|e| e.to_string())
        }
        BatchReply::Registrations(review) => {
            serde_json::to_writer(std::io::stdout().lock(), &review).map_err(|e| e.to_string())
        }
        BatchReply::Registration(review) => {
            serde_json::to_writer(std::io::stdout().lock(), &review).map_err(|e| e.to_string())
        }
        BatchReply::MixedReview(preview) => {
            serde_json::to_writer(std::io::stdout().lock(), &preview).map_err(|e| e.to_string())
        }
        BatchReply::Recipe(review) => {
            serde_json::to_writer(std::io::stdout().lock(), &review).map_err(|e| e.to_string())
        }
        BatchReply::RecipeWrite(review) => {
            serde_json::to_writer(std::io::stdout().lock(), &review).map_err(|e| e.to_string())
        }
        BatchReply::RecipeWhole(review) => {
            serde_json::to_writer(std::io::stdout().lock(), &review).map_err(|e| e.to_string())
        }
        BatchReply::RecipeConfirmed(report) => print_confirmed(&report),
        BatchReply::PatronRecipe(review) => {
            serde_json::to_writer(std::io::stdout().lock(), &review).map_err(|e| e.to_string())
        }
        BatchReply::Proposal(review) => {
            serde_json::to_writer(std::io::stdout().lock(), &review).map_err(|e| e.to_string())
        }
        BatchReply::PatronWrite(review) => {
            serde_json::to_writer(std::io::stdout().lock(), &review).map_err(|e| e.to_string())
        }
        BatchReply::StoredRecipe(bytes) => {
            std::io::Write::write_all(&mut std::io::stdout(), &bytes).map_err(|e| e.to_string())
        }
        BatchReply::Inspection(preview) => {
            serde_json::to_writer(std::io::stdout().lock(), &preview).map_err(|e| e.to_string())
        }
        BatchReply::DumpTables(tables) => {
            serde_json::to_writer(std::io::stdout().lock(), &tables).map_err(|e| e.to_string())
        }
        BatchReply::Relations(preview) => serde_json::to_writer(std::io::stdout().lock(), &preview)
            .map_err(|error| error.to_string()),
        BatchReply::Batch(view) => print_batch(*view),
        BatchReply::Completed(completion) => {
            for refusal in completion.refusals {
                let (record, offset) = (refusal.record, refusal.offset);
                if let Some(detail) = refusal.detail {
                    eprintln!("elzevir: record {record} (byte {offset}), {detail}");
                } else if let Some(item) = refusal.item {
                    eprintln!("elzevir: record {record} (byte {offset}), item {item} refused");
                } else {
                    eprintln!("elzevir: record {record} (byte {offset}) refused");
                }
            }
            if let Some(receipt) = completion.receipt {
                println!(
                    "{}",
                    serde_json::to_string(&receipt).map_err(|error| error.to_string())?
                );
            }
            // Beside the receipt, which a program reads whole from the standard output.
            if let Some(import) = completion.import {
                eprintln!("elzevir: this is import {}", import.0);
            }
            for line in crate::catalog_cli::left_lines(&completion.left) {
                eprintln!("{line}");
            }
            completion.error.map_or(Ok(()), Err)
        }
        BatchReply::Cancelled
        | BatchReply::List(_)
        | BatchReply::Library(_)
        | BatchReply::LastRecipeWhole(_)
        | BatchReply::RecipeStopping
        | BatchReply::Order(_) => Ok(()),
    }
}

pub(crate) fn model(tsv: bool) -> Result<(), String> {
    use elzevir_app::import::table::{Delimiter, write_model_header};
    let delimiter = if tsv {
        Delimiter::Tab
    } else {
        Delimiter::Comma
    };
    write_model_header(std::io::stdout().lock(), delimiter).map_err(|error| error.to_string())
}

fn print_preview(
    preview: &BatchPreview,
    recipe: &elzevir_app::import::edits::Recipe,
) -> Result<(), String> {
    let BatchPreview {
        rendered, report, ..
    } = preview;
    let matching = if let Some(profile) = &recipe.biblivre {
        format!(
            "Biblivre 001/003 in {} (949$a = inventory number, 949$y = {:?}, home #{}, holding #{}, policy #{})",
            recipe.origin.as_deref().unwrap_or_default(),
            profile.date,
            profile.home_branch.0,
            profile.holding_branch.0,
            profile.policy.0
        )
    } else {
        format!("{:?}", recipe.matching)
    };
    println!(
        "{} original records, {} excluded, {} edited, {} items to submit, matching {matching}",
        rendered.read, rendered.excluded, rendered.changed, report.items
    );
    if rendered.detection.format == ImportFormat::Iso2709 {
        let accents = &rendered.accents;
        println!(
            "character sets: {} UTF-8, {} MARC-8, {} Latin-1",
            accents.utf8, accents.marc8, accents.latin1
        );
        if let Some((record, word)) = &accents.sample {
            eprintln!(
                "elzevir: {} records have words with letters Portuguese does not have, such as {word:?} in record {record}; set \"charset\" in the recipe if the file is in another character set",
                accents.unusual
            );
        }
    }
    if recipe.leave_out_unreadable {
        for failed in &rendered.unreadable {
            eprintln!(
                "elzevir: record {} (byte {}) left out: {}",
                failed.index + 1,
                failed.offset,
                failed.failure
            );
        }
    } else if !rendered.unreadable.is_empty() {
        eprintln!(
            "elzevir: {} records cannot be read; set \"leave_out_unreadable\": true in the recipe to import the others",
            rendered.unreadable.len()
        );
    }
    for sample in &rendered.samples {
        if sample.fields.is_empty() {
            println!("record {}: field order changed", sample.record);
        }
        for field in &sample.fields {
            println!(
                "record {}, field {}: {:?} -> {:?}",
                sample.record, field.tag, field.before, field.after
            );
        }
    }
    crate::catalog_cli::print_preview(report);
    if let Some(import) = &preview.already {
        crate::catalog_cli::print_same_file(import);
    }
    if report.issues.is_empty() {
        Ok(())
    } else {
        Err("preview requires review".into())
    }
}

#[derive(Args)]
struct CombinedRegistration {
    #[command(flatten)]
    owner: Owner,
    id: String,
    revision: u64,
    /// Select patrons with this mapping.
    #[arg(long)]
    plan: Option<PathBuf>,
    /// Select authorities with this mapping.
    #[arg(long)]
    authority_plan: Option<PathBuf>,
    /// Include this bibliographic source-set member in the transaction.
    #[arg(long)]
    catalog_sha256: Option<String>,
    /// JSON mapping for a COPY column or descriptions and external items in COPY or VALUES tables.
    #[arg(
        long = "catalog-mapping",
        visible_alias = "catalog-copy",
        requires = "catalog_sha256"
    )]
    catalog_copy: Option<PathBuf>,
    /// Stamp of the reviewed selection.
    #[arg(long)]
    confirm: Option<String>,
}
impl CombinedRegistration {
    fn command(self, require_both: bool) -> Result<(Owner, BatchCommand), String> {
        use elzevir_app::import::{authority, patron};
        if require_both && (self.plan.is_none() || self.authority_plan.is_none()) {
            return Err("register-both requires --plan and --authority-plan".into());
        }
        let read = |p: &Path| crate::import_batches::read_manifest_bytes(open_path(p)?);
        let plans = elzevir_app::import::independent::RegistrationPlans {
            patrons: self
                .plan
                .as_deref()
                .map(|p| patron::Plan::parse(&read(p)?))
                .transpose()?,
            authorities: self
                .authority_plan
                .as_deref()
                .map(|p| authority::Plan::parse(&read(p)?))
                .transpose()?,
            catalog: elzevir_app::import::independent::CatalogMember::select(
                self.catalog_sha256,
                self.catalog_copy
                    .as_deref()
                    .map(read)
                    .transpose()?
                    .as_deref(),
            )?,
        };
        Ok((
            self.owner,
            BatchCommand::RegisterBoth(self.id, self.revision, Box::new(plans), self.confirm),
        ))
    }
}
