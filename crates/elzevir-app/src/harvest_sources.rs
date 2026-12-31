// SPDX-License-Identifier: GPL-3.0-or-later
//! The repositories a library harvests by OAI-PMH, and each harvest of them
//! (docs/specs/catalog/oai-harvesting.md, section 3).
//!
//! Koha: `Koha::OAIServer` and `Koha::OAI::Client::Harvester`.

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::import::harvest::{
    ChangedThere, HarvestError, HarvestRequest, Harvested, LeftOut, Numbered, RequestProblem,
};
use crate::staff::StaffId;

/// The most repositories a library keeps.
pub const MAX_SOURCES: usize = 200;
/// The longest name, in characters.
pub const MAX_SOURCE_NAME: usize = 200;
/// How many harvests the page of a repository shows; its heading (`repositories-runs`) says
/// the number.
pub const RUNS_SHOWN: usize = 20;
/// How many deleted records the page of a repository shows at once.
pub const DELETED_SHOWN: usize = 100;
/// How many batches of the daily harvests are looked at for the ones that still wait.
pub const BATCHES_ASKED: usize = 100;
/// How many of the records that did not enter a harvest names; all are counted.
pub const LEFT_NAMED: usize = 500;
/// The format of simple Dublin Core, which every repository has and which says nothing of
/// authorities.
const DUBLIN_CORE: &str = "oai_dc";
/// How many records one command keeps, so that no desk waits for a large harvest.
pub const RECORDS_PER_COMMAND: usize = 2_000;

/// A repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct HarvestSourceId(pub i64);

/// One harvest of a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct HarvestRunId(pub i64);

/// What a repository holds (Koha: `oai_servers.recordtype`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    /// Records of documents.
    #[default]
    Records,
    /// Authorities.
    Authorities,
}

impl Holds {
    /// Its stable name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Records => "records",
            Self::Authorities => "authorities",
        }
    }

    /// The one with this name; records for any other.
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        if name == Self::Authorities.as_str() {
            Self::Authorities
        } else {
            Self::Records
        }
    }
}

/// What the library says of a repository (Koha: `oai_servers`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarvestSourceFields {
    /// Its name.
    pub name: String,
    /// Its address, without arguments.
    pub address: String,
    /// What it holds.
    #[serde(default)]
    pub holds: Holds,
    /// The format to ask for.
    pub format: String,
    /// The set to ask for; none for the whole repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<String>,
    /// Whether it may be inside the library's own network.
    #[serde(default)]
    pub own_network: bool,
    /// Whether it is out of use for now.
    #[serde(default)]
    pub paused: bool,
    /// Whether the server harvests it every day (item 19).
    #[serde(default)]
    pub daily: bool,
    /// Who hears by e-mail how each daily harvest went (item 20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_to: Option<String>,
}

impl HarvestSourceFields {
    /// The fields trimmed, or why they are refused.
    ///
    /// # Errors
    ///
    /// [`HarvestSourceRefusal`] naming the first field that cannot be kept.
    pub fn checked(&self) -> Result<Self, HarvestSourceRefusal> {
        let name = self.name.trim();
        if name.is_empty()
            || name.chars().count() > MAX_SOURCE_NAME
            || name.chars().any(char::is_control)
        {
            return Err(HarvestSourceRefusal::BadName);
        }
        let set = self
            .set
            .as_deref()
            .map(str::trim)
            .filter(|set| !set.is_empty());
        let fields = Self {
            name: name.to_owned(),
            address: self.address.trim().to_owned(),
            format: self.format.trim().to_owned(),
            set: set.map(str::to_owned),
            report_to: address_of(self.report_to.as_deref())?,
            ..self.clone()
        };
        fields.request(None)?;
        if fields.holds == Holds::Authorities && fields.format.eq_ignore_ascii_case(DUBLIN_CORE) {
            return Err(HarvestSourceRefusal::NoAuthorities);
        }
        Ok(fields)
    }

    /// What is asked of it for the records changed since `from`.
    ///
    /// # Errors
    ///
    /// [`RequestProblem`] when it cannot be asked.
    pub fn request(&self, from: Option<Date>) -> Result<HarvestRequest, RequestProblem> {
        HarvestRequest::new(&self.address, &self.format, self.set.as_deref(), from)
    }
}

/// The e-mail address typed, when one was.
fn address_of(typed: Option<&str>) -> Result<Option<String>, HarvestSourceRefusal> {
    let Some(typed) = typed.map(str::trim).filter(|typed| !typed.is_empty()) else {
        return Ok(None);
    };
    if typed.chars().count() > crate::patrons::MAX_EMAIL
        || !elzevir_domain::acquisitions::vendor::is_email(typed)
    {
        return Err(HarvestSourceRefusal::BadMail);
    }
    Ok(Some(typed.to_owned()))
}

/// A repository as the database holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarvestSource {
    /// Which one.
    pub id: HarvestSourceId,
    /// What the library says of it.
    pub fields: HarvestSourceFields,
    /// Its version.
    pub row_version: i64,
    /// When the last harvest that ended well was asked for, since what is asked last
    /// changed.
    pub last_done: Option<Timestamp>,
    /// The account whose batches the daily harvests make: whoever turned them on.
    pub daily_by: Option<DailyOperator>,
}

/// Whose the batches of the daily harvests of a repository are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyOperator {
    /// The account.
    pub id: StaffId,
    /// Its login, while it exists.
    pub login: Option<String>,
}

impl HarvestSource {
    /// Whether the server harvests it every day now.
    #[must_use]
    pub const fn is_daily(&self) -> bool {
        self.fields.daily && !self.fields.paused
    }

    /// The first day the next harvest proposes (item 15): the day before the last one that
    /// ended well was asked for, because the clocks of the two sides differ. None when
    /// everything is still to come.
    #[must_use]
    pub fn proposed_day(&self) -> Option<Date> {
        // The protocol counts its days in UTC.
        let last = self.last_done?.to_zoned(jiff::tz::TimeZone::UTC).date();
        last.yesterday().ok()
    }
}

/// How far a harvest went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarvestState {
    /// Asked for, and not started yet.
    Waiting,
    /// Going on.
    Running,
    /// Everything came.
    Done,
    /// It stopped by itself; nothing was kept.
    Failed,
    /// A person stopped it; nothing was kept.
    Stopped,
}

impl HarvestState {
    const NAMES: [(Self, &'static str); 5] = [
        (Self::Waiting, "waiting"),
        (Self::Running, "running"),
        (Self::Done, "done"),
        (Self::Failed, "failed"),
        (Self::Stopped, "stopped"),
    ];

    /// Its stable name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        Self::NAMES
            .iter()
            .find(|(state, _)| *state == self)
            .map_or("", |(_, name)| name)
    }

    /// The one with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .find(|(_, known)| *known == name)
            .map(|(state, _)| *state)
    }

    /// Whether it is still to end.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Waiting | Self::Running)
    }
}

/// What a harvest brought, in numbers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarvestCounts {
    /// Pages of the repository.
    pub pages: usize,
    /// Records in the batch.
    pub brought: usize,
    /// Records equal to what the catalog has, which stayed out (item 16).
    pub unchanged: usize,
    /// Records the repository deleted.
    pub deleted: usize,
    /// Authorities that changed there and stayed here as they are (item 18e).
    #[serde(default)]
    pub changed: usize,
    /// Records that could not enter, the ones without an identifier among them.
    pub refused: usize,
    /// Earlier copies of records that came again.
    pub repeated: usize,
}

impl HarvestCounts {
    /// The numbers of `harvested`.
    #[must_use]
    pub fn of(harvested: &Harvested) -> Self {
        let deleted = harvested
            .left_out
            .iter()
            .filter(|(_, reason)| *reason == LeftOut::Deleted)
            .count();
        Self {
            pages: harvested.pages,
            brought: harvested.brought,
            unchanged: harvested.unchanged,
            deleted,
            changed: harvested.changed.len(),
            refused: harvested.left_out.len() - deleted + harvested.unidentified,
            repeated: harvested.repeated,
        }
    }
}

/// Why a harvest stopped by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarvestProblem {
    /// Not everything came.
    Harvest(HarvestError),
    /// The repository can no longer be asked as it is kept.
    Request,
    /// Everything came, and the batch could not be made.
    Batch,
    /// The account the daily harvests are of is gone, or may no longer import (item 19).
    Operator,
}

/// What became of the message that says how a daily harvest went (item 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarvestMail {
    /// It goes when the harvest ends.
    Waiting,
    /// It went.
    Sent,
    /// The mail server refused it, or there is none.
    NotSent,
}

impl HarvestMail {
    /// Its stable name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Sent => "sent",
            Self::NotSent => "not_sent",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Waiting, Self::Sent, Self::NotSent]
            .into_iter()
            .find(|mail| mail.as_str() == name)
    }
}

/// A harvest as the database holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarvestRun {
    /// Which one.
    pub id: HarvestRunId,
    /// Of which repository.
    pub source: HarvestSourceId,
    /// Who asked for it: the batch is theirs.
    pub operator: StaffId,
    /// The login of that account, while it exists.
    pub login: Option<String>,
    /// When it was asked for.
    pub asked: Timestamp,
    /// The first day it asks for; none for everything.
    pub from: Option<Date>,
    /// Whether records equal to the ones of the catalog come too.
    pub again: bool,
    /// What it asks for.
    pub holds: Holds,
    /// How far it went.
    pub state: HarvestState,
    /// When it ended.
    pub ended: Option<Timestamp>,
    /// What it brought so far.
    pub counts: HarvestCounts,
    /// The batch it made.
    pub batch: Option<String>,
    /// Why it stopped by itself.
    pub problem: Option<HarvestProblem>,
    /// The first of the records that could not enter, by identifier, with the reason.
    pub refused: Vec<(String, LeftOut)>,
    /// Whether the server asked for it by itself, as it does every day.
    pub automatic: bool,
    /// What became of the message about it, when one was to go.
    pub mail: Option<HarvestMail>,
}

/// A record of a harvest that a later one, or the list of deleted records, asks about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeenRecord {
    /// It came with this number.
    Numbered(Numbered),
    /// The repository deleted the one with this identifier.
    Deleted(String),
    /// It is an authority that is here saying another thing.
    Changed(ChangedThere),
}

/// What of `harvested` is kept for the next harvests, in parts of [`RECORDS_PER_COMMAND`].
#[must_use]
pub fn seen(harvested: &mut Harvested) -> Vec<Vec<SeenRecord>> {
    let deleted = harvested
        .left_out
        .iter()
        .filter(|(_, reason)| *reason == LeftOut::Deleted)
        .map(|(identifier, _)| SeenRecord::Deleted(identifier.clone()));
    let changed = harvested.changed.iter().cloned().map(SeenRecord::Changed);
    let all: Vec<SeenRecord> = std::mem::take(&mut harvested.numbers)
        .into_iter()
        .map(SeenRecord::Numbered)
        .chain(changed)
        .chain(deleted)
        .collect();
    all.chunks(RECORDS_PER_COMMAND).map(<[_]>::to_vec).collect()
}

/// How a harvest ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarvestEnd {
    /// Which one.
    pub run: HarvestRunId,
    /// What it brought.
    pub counts: HarvestCounts,
    /// The batch it made, when it brought something.
    pub batch: Option<String>,
    /// The digests of the files of authorities in the batch, which the import keeps once each
    /// is confirmed.
    #[serde(default)]
    pub files: Vec<String>,
    /// Why it stopped; none when everything came.
    pub problem: Option<HarvestProblem>,
    /// The first of the records that could not enter.
    pub refused: Vec<(String, LeftOut)>,
}

impl HarvestEnd {
    /// The end of a harvest that brought `harvested`, in `batch`.
    #[must_use]
    pub fn done(run: HarvestRunId, harvested: Harvested, batch: Option<String>) -> Self {
        let counts = HarvestCounts::of(&harvested);
        Self {
            run,
            counts,
            batch,
            files: Vec::new(),
            problem: None,
            refused: harvested
                .left_out
                .into_iter()
                .filter(|(_, reason)| *reason != LeftOut::Deleted)
                .take(LEFT_NAMED)
                .collect(),
        }
    }

    /// The end of a harvest that stopped because of `problem`.
    #[must_use]
    pub fn failed(run: HarvestRunId, problem: HarvestProblem) -> Self {
        Self {
            run,
            counts: HarvestCounts::default(),
            batch: None,
            files: Vec::new(),
            problem: Some(problem),
            refused: Vec::new(),
        }
    }
}

/// A change of the repositories or of a harvest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarvestSourceCommand {
    /// A new repository.
    Add(HarvestSourceFields),
    /// A repository said another way.
    Change {
        /// Which one.
        source: HarvestSourceId,
        /// The version the person read.
        row_version: i64,
        /// What the library says of it now.
        fields: HarvestSourceFields,
    },
    /// A repository out of the list, with its harvests. What came from it stays.
    Delete {
        /// Which one.
        source: HarvestSourceId,
        /// The version the person read.
        row_version: i64,
        /// The name the person read, for the History.
        name: String,
    },
    /// Asks for a harvest (item 14).
    Start {
        /// Of which repository.
        source: HarvestSourceId,
        /// Its name, for the History.
        name: String,
        /// The first day; none for everything.
        from: Option<Date>,
        /// Whether records equal to the ones of the catalog come too.
        again: bool,
        /// When.
        at: Timestamp,
    },
    /// Stops the harvest of a repository.
    Stop {
        /// Of which repository.
        source: HarvestSourceId,
        /// Its name, for the History.
        name: String,
        /// When.
        at: Timestamp,
    },
    /// Keeps here, as it is, a record the repository deleted or changed (items 17 and 18e).
    Keep {
        /// Of which repository.
        source: HarvestSourceId,
        /// Its name, for the History.
        name: String,
        /// The record's identifier there.
        identifier: String,
    },
    /// Asks for the daily harvest of a repository, for whoever turned it on (item 19). Only
    /// the server sends it, as the ones below.
    Daily {
        /// Of which repository.
        source: HarvestSourceId,
        /// The first day; none for everything.
        from: Option<Date>,
        /// When.
        at: Timestamp,
    },
    /// How far a harvest is.
    Progress {
        /// Which one.
        run: HarvestRunId,
        /// Pages that came.
        pages: usize,
        /// Records in them.
        records: usize,
    },
    /// What came in it.
    Seen {
        /// Which one.
        run: HarvestRunId,
        /// At most [`RECORDS_PER_COMMAND`].
        records: Vec<SeenRecord>,
        /// When.
        at: Timestamp,
    },
    /// It ended.
    End {
        /// How.
        end: HarvestEnd,
        /// When.
        at: Timestamp,
    },
    /// What became of the message about it.
    Told {
        /// Which one.
        run: HarvestRunId,
        /// Whether it went.
        mail: HarvestMail,
    },
}

impl HarvestSourceCommand {
    /// Stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "harvest.add_source",
            Self::Change { .. } => "harvest.change_source",
            Self::Delete { .. } => "harvest.delete_source",
            Self::Start { .. } => "harvest.start",
            Self::Stop { .. } => "harvest.stop",
            Self::Keep { .. } => "harvest.keep_record",
            Self::Progress { .. } => "harvest.progress",
            Self::Seen { .. } => "harvest.seen",
            Self::End { .. } => "harvest.end",
            Self::Daily { .. } => "harvest.daily",
            Self::Told { .. } => "harvest.told",
        }
    }

    /// The harvest and how many records it speaks of, when it is a step that only the
    /// server records.
    #[must_use]
    pub fn step(&self) -> Option<(i64, usize)> {
        match self {
            Self::Progress { run, records, .. } => Some((run.0, *records)),
            Self::Seen { run, records, .. } => Some((run.0, records.len())),
            Self::End { end, .. } => Some((end.run.0, end.counts.brought)),
            Self::Told { run, .. } => Some((run.0, 0)),
            Self::Daily { .. } => Some((0, 0)),
            Self::Add(_)
            | Self::Change { .. }
            | Self::Delete { .. }
            | Self::Start { .. }
            | Self::Stop { .. }
            | Self::Keep { .. } => None,
        }
    }

    /// Whether it changes the list itself, which asks for another permission than a harvest.
    #[must_use]
    pub const fn changes_list(&self) -> bool {
        matches!(
            self,
            Self::Add(_) | Self::Change { .. } | Self::Delete { .. }
        )
    }

    /// The name of the repository a person changed or asked, for the History.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Add(fields) | Self::Change { fields, .. } => Some(fields.name.trim()),
            Self::Delete { name, .. }
            | Self::Start { name, .. }
            | Self::Stop { name, .. }
            | Self::Keep { name, .. } => Some(name),
            Self::Daily { .. }
            | Self::Progress { .. }
            | Self::Seen { .. }
            | Self::End { .. }
            | Self::Told { .. } => None,
        }
    }
}

/// Why a change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HarvestSourceRefusal {
    /// The name is empty or too long.
    #[error("a repository has a name of 1 to {MAX_SOURCE_NAME} characters")]
    BadName,
    /// What was typed for the report is not an e-mail address.
    #[error("the address of the report is not an e-mail address")]
    BadMail,
    /// The format says nothing of authorities.
    #[error("simple Dublin Core has no authorities")]
    NoAuthorities,
    /// Another repository has this name.
    #[error("another repository has this name")]
    NameTaken,
    /// It cannot be asked as said.
    #[error(transparent)]
    Request(#[from] RequestProblem),
    /// The library has as many as it may.
    #[error("the library already has {MAX_SOURCES} repositories")]
    TooMany,
    /// No repository has this number.
    #[error("no such repository")]
    Unknown,
    /// Somebody else changed it meanwhile.
    #[error("the repository changed meanwhile")]
    Stale,
    /// It is out of use.
    #[error("the repository is paused")]
    Paused,
    /// A harvest of it is waiting or going on.
    #[error("a harvest of this repository is going on")]
    GoingOn,
    /// There is no harvest to stop, or no such deleted record.
    #[error("there is nothing to stop or to keep")]
    Nothing,
}

/// Why something about the repositories did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HarvestSourceError {
    /// It was refused.
    #[error(transparent)]
    Refused(#[from] HarvestSourceRefusal),
    /// The person may not do it.
    #[error("the person may not change the repositories")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("storage failed: {0}")]
    Unavailable(String),
}

/// A record of the catalog that its repository deleted (item 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletedThere {
    /// Its identifier in the repository.
    pub identifier: String,
    /// The Instance here.
    pub instance: elzevir_domain::catalog::InstanceId,
    /// Its title here.
    pub title: String,
    /// How many copies it has here.
    pub copies: usize,
    /// When a harvest brought the word.
    pub since: Timestamp,
}

/// An authority of this library that its repository changed or deleted (item 18e).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityThere {
    /// Its identifier in the repository.
    pub identifier: String,
    /// Its heading here.
    pub heading: String,
    /// Whether it is the name of somebody or of a body, and not a subject only.
    pub agent: bool,
    /// Its heading there now; none when the repository deleted it.
    pub there: Option<String>,
    /// How many Works here have it.
    pub works: usize,
    /// When a harvest brought the word.
    pub since: Timestamp,
}

/// What the daily harvests of an operator left for them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DailyResults {
    /// The batches of records, by identifier.
    pub batches: Vec<String>,
    /// The batches of authorities with a file that was not confirmed, by identifier.
    pub authorities: Vec<String>,
    /// How many repositories have a last daily harvest that failed.
    pub failed: usize,
}

/// Port: the repositories and their harvests. The store implements it.
pub trait HarvestSources: Send + Sync {
    /// Every repository, by name.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn harvest_sources(&self) -> Result<Vec<HarvestSource>, HarvestSourceError>;

    /// The last [`RUNS_SHOWN`] harvests of a repository, newest first.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn harvest_runs(&self, source: HarvestSourceId) -> Result<Vec<HarvestRun>, HarvestSourceError>;

    /// The harvest to do now, the oldest that has not ended.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn open_harvest(&self) -> Result<Option<HarvestRun>, HarvestSourceError>;

    /// The oldest harvest that ended and whose message still waits (item 20).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn harvest_to_tell(&self) -> Result<Option<HarvestRun>, HarvestSourceError>;

    /// What the daily harvests left for `operator` (item 19): the last [`BATCHES_ASKED`]
    /// batches, whether or not they were confirmed since, and how many repositories failed at
    /// the last one.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn daily_results(&self, operator: StaffId) -> Result<DailyResults, HarvestSourceError>;

    /// The records of the catalog that `source` deleted and nobody chose to keep: the first
    /// [`DELETED_SHOWN`], by title, and how many there are.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn deleted_there(
        &self,
        source: HarvestSourceId,
    ) -> Result<(Vec<DeletedThere>, usize), HarvestSourceError>;

    /// The authorities that came from `origin` and that `source` changed or deleted, and
    /// nobody looked at: the first [`DELETED_SHOWN`], by heading, and how many there are.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn authorities_there(
        &self,
        source: HarvestSourceId,
        origin: &str,
    ) -> Result<(Vec<AuthorityThere>, usize), HarvestSourceError>;

    /// The record, in ISO 2709, that the Instance with this control number came from.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn record_numbered(
        &self,
        number: &str,
        agency: &str,
    ) -> Result<Option<Vec<u8>>, HarvestSourceError>;

    /// Applies `command` as `actor`, or as the server, waiting for the writer.
    ///
    /// # Errors
    ///
    /// [`HarvestSourceError`].
    fn change_harvest(
        &self,
        actor: Option<StaffId>,
        command: HarvestSourceCommand,
    ) -> Result<HarvestSourceId, HarvestSourceError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> HarvestSourceFields {
        HarvestSourceFields {
            name: " Repositório da rede ".to_owned(),
            address: " https://repositorio.example/oai ".to_owned(),
            holds: Holds::Records,
            format: " oai_dc".to_owned(),
            set: Some("  ".to_owned()),
            own_network: false,
            paused: false,
            daily: false,
            report_to: Some(" ".to_owned()),
        }
    }

    #[test]
    fn fields_are_trimmed_or_refused_by_name() {
        let kept = fields().checked().unwrap();
        assert_eq!(kept.name, "Repositório da rede");
        assert_eq!(kept.address, "https://repositorio.example/oai");
        assert_eq!((kept.format.as_str(), kept.set), ("oai_dc", None));
        assert_eq!(kept.report_to, None);
        let refused = |change: fn(&mut HarvestSourceFields)| {
            let mut fields = fields();
            change(&mut fields);
            fields.checked().unwrap_err()
        };
        assert_eq!(
            refused(|f| f.name = " ".to_owned()),
            HarvestSourceRefusal::BadName
        );
        assert_eq!(
            refused(|f| f.report_to = Some("catalogação".to_owned())),
            HarvestSourceRefusal::BadMail
        );
        assert_eq!(
            refused(|f| f.holds = Holds::Authorities),
            HarvestSourceRefusal::NoAuthorities
        );
        assert_eq!(
            refused(|f| f.format.clear()),
            HarvestSourceRefusal::Request(RequestProblem::Format)
        );
        assert_eq!(
            refused(|f| f.address = "https://repositorio.example/oai?verb=Identify".to_owned()),
            HarvestSourceRefusal::Request(RequestProblem::Query)
        );
    }

    #[test]
    fn the_next_harvest_starts_the_day_before_the_last_that_ended_well() {
        let after = |last_done: Option<&str>| {
            HarvestSource {
                id: HarvestSourceId(1),
                fields: fields(),
                row_version: 1,
                last_done: last_done.map(|at| at.parse().unwrap()),
                daily_by: None,
            }
            .proposed_day()
        };
        assert_eq!(after(None), None);
        assert_eq!(
            after(Some("2026-12-20T00:30:00Z")),
            Some("2026-12-19".parse().unwrap())
        );
    }

    #[test]
    fn every_state_has_a_name() {
        for (state, name) in HarvestState::NAMES {
            assert_eq!(HarvestState::from_name(name), Some(state));
            assert_eq!(state.as_str(), name);
        }
    }
}
