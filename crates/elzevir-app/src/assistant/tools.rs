// SPDX-License-Identifier: GPL-3.0-or-later
//! The closed list of tools, and the one place that runs them.

use jiff::civil::Date;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::guide::SystemGuide;
use super::{
    Call, Output, Ran, References, Shown, ToolsFailure, deposit, edit, guide, item, name,
    new_report, patron, record, renewal, report, search, subjects,
};
use crate::catalog::CatalogReader;
use crate::listing::CatalogListing;
use crate::search::SearchIndex;
use crate::staff::Permission;

/// A tool the model may ask for. None of them changes anything or reaches the network.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    /// Searches the staff catalog.
    SearchCatalog,
    /// Reads one record of the conversation.
    ReadRecord,
    /// Finds screens of the staff area.
    FindScreen,
    /// Explains choices, terms and procedures.
    Explain,
    /// Says how a patron chosen by the person stands, in numbers and dates.
    PatronSituation,
    /// Reads one Item by its barcode.
    ItemSituation,
    /// Counts what waits for the desk.
    DeskCounts,
    /// Says what the renewal of a patron's loans would give, for the person to confirm.
    PrepareRenewal,
    /// Finds the subjects the library already has.
    FindSubjects,
    /// Says what an edit of a record would change, for the person to confirm.
    PrepareEdit,
    /// Says what more subjects of a Work would change, for the person to confirm.
    PrepareSubjects,
    /// Finds the contributors the library already has.
    FindNames,
    /// Says what the correction of an authority's name would change, for the person to
    /// confirm.
    PrepareNameCorrection,
    /// Says whether the digital files of a record can go public, for the person to confirm.
    PreparePublication,
    /// Finds reports of the Report Studio.
    FindReport,
    /// Leaves a report for the person to open, with answers filled in.
    OpenReport,
    /// Says what a new report can be made of.
    ReportParts,
    /// Writes a new report for the person to check in the editor.
    PrepareReport,
}

/// What of a tool's outcome may return to the model (section 6 of the specification).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Privacy {
    /// Titles, names of contributors, subjects, editions, Items and their availability.
    Bibliographic,
    /// Screens, choices and their values, terms, procedures, and what a report is, never
    /// what it says.
    System,
    /// Anything of a person: only an opaque reference, numbers and dates.
    Patron,
}

/// How a tool is offered to the model.
pub struct ToolOffer {
    /// Its name.
    pub name: &'static str,
    /// What it does and when to use it.
    pub description: &'static str,
    /// The JSON schema of its arguments. It guides the model and proves nothing.
    pub schema: Value,
}

impl Tool {
    /// Every tool.
    pub const ALL: [Self; 18] = [
        Self::SearchCatalog,
        Self::ReadRecord,
        Self::FindScreen,
        Self::Explain,
        Self::PatronSituation,
        Self::ItemSituation,
        Self::DeskCounts,
        Self::PrepareRenewal,
        Self::FindSubjects,
        Self::PrepareEdit,
        Self::PrepareSubjects,
        Self::FindNames,
        Self::PrepareNameCorrection,
        Self::PreparePublication,
        Self::FindReport,
        Self::OpenReport,
        Self::ReportParts,
        Self::PrepareReport,
    ];

    /// The tools of a conversation, with the ones about patrons only when the library
    /// accepts such questions (item 2.12).
    pub fn offered(patrons: bool) -> impl Iterator<Item = Self> {
        Self::ALL
            .into_iter()
            .filter(move |tool| patrons || tool.privacy() != Privacy::Patron)
    }

    /// The name the model uses.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SearchCatalog => "search_catalog",
            Self::ReadRecord => "read_record",
            Self::FindScreen => "find_screen",
            Self::Explain => "explain",
            Self::PatronSituation => "patron_situation",
            Self::ItemSituation => "item_situation",
            Self::DeskCounts => "desk_counts",
            Self::PrepareRenewal => "prepare_renewal",
            Self::FindSubjects => "find_subjects",
            Self::PrepareEdit => "prepare_edit",
            Self::PrepareSubjects => "prepare_subjects",
            Self::FindNames => "find_names",
            Self::PrepareNameCorrection => "prepare_name_correction",
            Self::PreparePublication => "prepare_publication",
            Self::FindReport => "find_report",
            Self::OpenReport => "open_report",
            Self::ReportParts => "report_parts",
            Self::PrepareReport => "prepare_report",
        }
    }

    /// What the account needs, besides the use of the assistant.
    #[must_use]
    pub const fn permission(self) -> Permission {
        match self {
            // The staff catalog opens to every account of the staff interface, and the
            // guide and the counters have only what the account may see. The forms suggest
            // subjects and names to every account too.
            Self::SearchCatalog
            | Self::ReadRecord
            | Self::FindScreen
            | Self::Explain
            | Self::ItemSituation
            | Self::DeskCounts
            | Self::FindSubjects
            | Self::FindNames => Permission::StaffInterface,
            // As the patron's record.
            Self::PatronSituation | Self::PrepareRenewal => Permission::OperateDesk,
            // As the form of the record, the block of the authority and the deposit.
            Self::PrepareEdit
            | Self::PrepareSubjects
            | Self::PrepareNameCorrection
            | Self::PreparePublication => Permission::Cataloguing,
            // As every page of the Studio.
            Self::FindReport | Self::OpenReport | Self::ReportParts | Self::PrepareReport => {
                Permission::ReportStudio
            }
        }
    }

    /// Its privacy class.
    #[must_use]
    pub const fn privacy(self) -> Privacy {
        match self {
            Self::SearchCatalog
            | Self::ReadRecord
            | Self::ItemSituation
            | Self::FindSubjects
            | Self::PrepareEdit
            | Self::PrepareSubjects
            | Self::FindNames
            | Self::PrepareNameCorrection
            | Self::PreparePublication => Privacy::Bibliographic,
            Self::FindScreen
            | Self::Explain
            | Self::DeskCounts
            | Self::FindReport
            | Self::OpenReport
            | Self::ReportParts
            | Self::PrepareReport => Privacy::System,
            Self::PatronSituation | Self::PrepareRenewal => Privacy::Patron,
        }
    }

    /// The tool as the model sees it.
    #[must_use]
    pub fn offer(self) -> ToolOffer {
        let (description, schema) = match self {
            Self::SearchCatalog => (search::DESCRIPTION, search::schema()),
            Self::ReadRecord => (record::DESCRIPTION, record::schema()),
            Self::FindScreen => (guide::FIND_SCREEN, guide::find_schema()),
            Self::Explain => (guide::EXPLAIN, guide::explain_schema()),
            Self::PatronSituation => (patron::DESCRIPTION, patron::schema()),
            Self::ItemSituation => (item::DESCRIPTION, item::schema()),
            Self::DeskCounts => (guide::DESK_COUNTS, guide::desk_schema()),
            Self::PrepareRenewal => (renewal::DESCRIPTION, renewal::schema()),
            Self::FindSubjects => (subjects::SUBJECTS, subjects::schema()),
            Self::PrepareEdit => (edit::EDIT, edit::edit_schema()),
            Self::PrepareSubjects => (edit::SUBJECTS, edit::subjects_schema()),
            Self::FindNames => (subjects::NAMES, subjects::schema()),
            Self::PrepareNameCorrection => (name::DESCRIPTION, name::schema()),
            Self::PreparePublication => (deposit::DESCRIPTION, deposit::schema()),
            Self::FindReport => (report::FIND, report::find_schema()),
            Self::OpenReport => (report::OPEN, report::open_schema()),
            Self::ReportParts => (new_report::PARTS, new_report::parts_schema()),
            Self::PrepareReport => (new_report::PREPARE, new_report::prepare_schema()),
        };
        ToolOffer {
            name: self.name(),
            description,
            schema,
        }
    }
}

/// Why a call was refused. The model reads it and may correct the call.
pub(super) struct Refused(pub Value);

impl Refused {
    pub(super) fn because(reason: &str) -> Self {
        Self(json!({ "error": reason }))
    }
}

pub(super) enum Stopped {
    Refused(Refused),
    Unavailable,
}

impl From<Refused> for Stopped {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

pub(super) type Outcome = Result<(Value, Option<Shown>), Stopped>;

/// The readers the tools use, all of the same institution.
#[derive(Clone, Copy)]
pub struct Toolbox<'a> {
    /// The library's day, for where each Item stands.
    pub today: Date,
    /// The search index.
    pub index: &'a dyn SearchIndex,
    /// The catalog.
    pub catalog: &'a dyn CatalogReader,
    /// The families of the staff listing.
    pub listing: &'a dyn CatalogListing,
    /// What the system knows of itself, for the operator who asks.
    pub guide: &'a dyn SystemGuide,
    /// The patrons, while the library accepts questions about them.
    pub patrons: Option<patron::PatronSide<'a>>,
    /// Where the Items are and their holds, when circulation is in use.
    pub items: Option<item::ItemSide<'a>>,
    /// What the edits of a record need.
    pub editing: edit::EditSide<'a>,
    /// The digital files, in a library that keeps them, for who may manage them.
    pub deposits: Option<deposit::DepositSide<'a>>,
    /// The reports, in a library that has the Studio.
    pub reports: Option<report::ReportSide<'a>>,
}

impl Toolbox<'_> {
    /// Runs the calls in order, from a blocking context. The caller has just checked
    /// [`Tool::permission`] of each one.
    ///
    /// # Errors
    /// When the index or the database cannot be read.
    pub fn run(
        &self,
        references: &mut References,
        calls: Vec<Call>,
    ) -> Result<Vec<Ran>, ToolsFailure> {
        calls
            .into_iter()
            .map(|call| self.one(references, call))
            .collect()
    }

    fn one(&self, references: &mut References, call: Call) -> Result<Ran, ToolsFailure> {
        // The dialogue already refused a name outside the list.
        let tool = Tool::ALL
            .into_iter()
            .find(|tool| tool.name() == call.name)
            .ok_or(ToolsFailure::Unavailable)?;
        let arguments = Value::Object(call.arguments);
        let outcome = match tool {
            Tool::SearchCatalog => {
                decoded(arguments).and_then(|asked| search::run(self, references, &asked))
            }
            Tool::ReadRecord => {
                decoded(arguments).and_then(|asked| record::run(self, references, &asked))
            }
            Tool::FindScreen => {
                decoded(arguments).and_then(|asked| guide::find(self, references, &asked))
            }
            Tool::Explain => {
                decoded(arguments).and_then(|asked| guide::explain(self, references, &asked))
            }
            Tool::PatronSituation => {
                decoded(arguments).and_then(|asked| patron::run(self, references, &asked))
            }
            Tool::ItemSituation => {
                decoded(arguments).and_then(|asked| item::run(self, references, &asked))
            }
            Tool::PrepareRenewal => {
                decoded(arguments).and_then(|asked| renewal::run(self, references, &asked))
            }
            Tool::FindSubjects => {
                decoded(arguments).and_then(|asked| subjects::subjects(self, references, &asked))
            }
            Tool::PrepareEdit => {
                decoded(arguments).and_then(|asked| edit::edit(self, references, &asked))
            }
            Tool::PrepareSubjects => {
                decoded(arguments).and_then(|asked| edit::subjects(self, references, &asked))
            }
            Tool::FindNames => decoded(arguments)
                .and_then(|asked| subjects::contributors(self, references, &asked)),
            Tool::PrepareNameCorrection => {
                decoded(arguments).and_then(|asked| name::run(self, references, &asked))
            }
            Tool::PreparePublication => {
                decoded(arguments).and_then(|asked| deposit::run(self, references, &asked))
            }
            Tool::FindReport => {
                decoded(arguments).and_then(|asked| report::find(self, references, &asked))
            }
            Tool::OpenReport => {
                decoded(arguments).and_then(|asked| report::open(self, references, &asked))
            }
            Tool::ReportParts => {
                decoded(arguments).and_then(|asked| new_report::parts(self, &asked))
            }
            Tool::PrepareReport => {
                decoded(arguments).and_then(|asked| new_report::prepare(self, asked))
            }
            Tool::DeskCounts => decoded(arguments)
                .map(|guide::Nothing {}| guide::desk(self.guide.desk(), references)),
        };
        let (content, refused, shown) = match outcome {
            Ok((content, shown)) => (content, false, shown),
            Err(Stopped::Refused(Refused(reason))) => (reason, true, None),
            Err(Stopped::Unavailable) => return Err(ToolsFailure::Unavailable),
        };
        Ok(Ran {
            tool,
            output: Output {
                call: call.id,
                content: content.to_string(),
                refused,
            },
            shown,
        })
    }
}

fn decoded<T: DeserializeOwned>(arguments: Value) -> Result<T, Stopped> {
    // The reason names a field of the schema and never reaches a log.
    serde_json::from_value(arguments)
        .map_err(|error| Refused(json!({ "error": "arguments", "detail": error.to_string() })))
        .map_err(Stopped::from)
}
