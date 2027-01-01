// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library decides about a work that was sent
//! (docs/specs/repository/academic-output.md, section 6).

use elzevir_domain::catalog::{AgentKind, InstanceId, SubjectKind};
use elzevir_domain::patron::PatronId;
use elzevir_domain::statement::{Resource, Statement, Value};
use jiff::Timestamp;
use jiff::civil::Date;

use super::{SendRules, SentFile, SentWork, Submission, SubmissionError, SubmissionId};
use super::{SubmissionFileId, SubmissionState, WorkProblem};
use crate::catalog::{
    ClassChoice, InstanceChange, NewContribution, NewRecord, NewSubject, WorkChange,
};
use crate::editing::FieldError;
use crate::repository::{DepositId, FileId, OperationId, Operator, RepositoryError};

/// The most characters of what the library says to the author.
pub const MAX_ANSWER: usize = 2000;

/// How many days the files of what was refused or taken back stay (item 27).
pub const FILES_DAYS: i64 = 30;

/// How many works the worklist shows at a time.
pub const PER_PAGE: u32 = 50;

/// What the library decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It goes to the repository.
    Approved,
    /// The author changes it.
    ToCorrect,
    /// It does not go.
    Refused,
}

impl Verdict {
    /// Every one.
    pub const ALL: [Self; 3] = [Self::Approved, Self::ToCorrect, Self::Refused];

    /// The state of the work after it.
    #[must_use]
    pub const fn state(self) -> SubmissionState {
        match self {
            Self::Approved => SubmissionState::Approved,
            Self::ToCorrect => SubmissionState::ToCorrect,
            Self::Refused => SubmissionState::Refused,
        }
    }
}

/// A decision, as it was taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// What.
    pub verdict: Verdict,
    /// What the library said to the author.
    pub words: String,
    /// The login of who decided; `None` once the account is gone.
    pub by: Option<String>,
    /// When.
    pub at: Timestamp,
    /// The work as it was approved, when the library changed it.
    pub changed: Option<SentWork>,
    /// The record it became, when it is still there.
    pub record: Option<InstanceId>,
    /// Its deposit there.
    pub deposit: Option<DepositId>,
    /// Whether the public sees that record now.
    pub shows: bool,
}

/// A work in the worklist (item 23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedRow {
    /// Its number.
    pub id: SubmissionId,
    /// Where it stands.
    pub state: SubmissionState,
    /// What was written.
    pub work: SentWork,
    /// The day it was first sent.
    pub sent_on: Date,
    /// Whether it comes back from a correction.
    pub again: bool,
}

/// One page of the worklist.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Received {
    /// The works, the first sent first.
    pub rows: Vec<ReceivedRow>,
    /// How many there are in all.
    pub total: u64,
}

/// What the page of a work shows to who decides (item 24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedWork {
    /// The work, with its files.
    pub submission: Submission,
    /// Who sent it.
    pub author: PatronId,
    /// Their name.
    pub author_name: String,
    /// Their card.
    pub author_card: String,
    /// What was decided so far, the last first.
    pub decisions: Vec<Decision>,
    /// Whether who asks is who sent it (item 29).
    pub own: bool,
}

/// The numbers of one file in the deposit, which come from outside as every random one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileKeys {
    /// The file sent.
    pub of: SubmissionFileId,
    /// Its number in the deposit.
    pub file: FileId,
    /// The number of the operation that keeps it.
    pub operation: OperationId,
}

/// Approving (item 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    /// The work as it goes to the catalog.
    pub work: SentWork,
    /// Its kind in the words of the library.
    pub kind: String,
    /// The record it goes to; `None` for a new one.
    pub record: Option<InstanceId>,
    /// Whether the record shows during the embargo (item 3).
    pub shows_record: bool,
    /// What the library says to the author.
    pub words: String,
    /// The number of the deposit.
    pub deposit: DepositId,
    /// The numbers of its files, one for each file sent.
    pub files: Vec<FileKeys>,
}

/// What who decides does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewAction {
    /// Opens it, which is on record.
    Open,
    /// Puts it in the catalog.
    Approve(Box<Approval>),
    /// Sends it back.
    Correct(String),
    /// Refuses it.
    Refuse(String),
}

/// A step of the review of the work `id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewCommand {
    /// Who.
    pub actor: Operator,
    /// Which work.
    pub id: SubmissionId,
    /// Who sent it.
    pub author: PatronId,
    /// The change of it they had in front of them.
    pub version: i64,
    /// What they do.
    pub action: ReviewAction,
    /// When.
    pub at: Timestamp,
    /// The day, in the time zone of the library.
    pub today: Date,
}

impl ReviewCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self.action {
            ReviewAction::Open => "submissions.open",
            ReviewAction::Approve(_) => "submissions.approve",
            ReviewAction::Correct(_) => "submissions.correct",
            ReviewAction::Refuse(_) => "submissions.refuse",
        }
    }

    /// What the log keeps: which work, and not a word of it nor of the answer (item 22).
    #[must_use]
    pub fn audit_payload(&self) -> serde_json::Value {
        use serde_json::json;
        match &self.action {
            ReviewAction::Approve(approval) => json!({
                "submission": self.id.0,
                "deposit": format!("{:032x}", approval.deposit.0),
                "record": approval.record.map(|record| record.0),
            }),
            _ => json!({"submission": self.id.0}),
        }
    }
}

/// Why a decision was refused (item 31).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReviewRefusal {
    /// There is no such work, or its author gave it up before sending it.
    #[error("there is no such work")]
    Unknown,
    /// It does not wait any more: somebody decided, or its author took it back.
    #[error("the work does not wait: it is {0:?}")]
    Decided(SubmissionState),
    /// It changed since the page was opened.
    #[error("the work changed meanwhile")]
    Changed,
    /// It is theirs.
    #[error("nobody decides about their own work")]
    Own,
    /// The library says nothing to the author, and has to.
    #[error("the author has to be told why")]
    NoWords,
    /// What it says is too long.
    #[error("the words are over {MAX_ANSWER} characters")]
    LongWords,
    /// The work does not go to the catalog as it is.
    #[error("the work is not complete: {0:?}")]
    Work(Vec<WorkProblem>),
    /// The catalog does not take a field of it.
    #[error("the catalog refused {} fields", .0.len())]
    Catalog(Vec<FieldError>),
    /// The repository refused the deposit, as in a record that has one.
    #[error("the repository refused it: {}", .0.code())]
    Repository(RepositoryError),
}

/// Why nothing was decided.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReviewError {
    /// A rule refused it.
    #[error(transparent)]
    Refused(#[from] ReviewRefusal),
    /// Who asks does not decide.
    #[error("the account does not decide about the works sent")]
    Denied,
    /// The storage did not answer.
    #[error("the works sent are unavailable: {0}")]
    Unavailable(String),
}

/// `text` as the author reads it, when it goes.
///
/// # Errors
/// Empty while `needed`, or too long.
pub fn answer(text: &str, needed: bool) -> Result<String, ReviewRefusal> {
    let text = text.trim();
    if needed && text.is_empty() {
        return Err(ReviewRefusal::NoWords);
    }
    if text.chars().count() > MAX_ANSWER {
        return Err(ReviewRefusal::LongWords);
    }
    Ok(text.to_owned())
}

/// What keeps `work` from the catalog. The limits of what an author may ask for do not hold
/// for the library, which answers for what it changes (item 25).
#[must_use]
pub fn problems(work: &SentWork, today: Date) -> Vec<WorkProblem> {
    let rules = SendRules {
        kinds: vec![work.kind.clone()],
        embargo_months: u32::MAX,
        file_megabytes: 0,
        only_pdf: false,
        declaration: String::new(),
    };
    work.problems(&rules, today)
}

fn person(name: &str, role: &str, primary: bool) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: name.to_owned(),
        role: Some(role.to_owned()),
        role_term: None,
        primary,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

/// A keyword as the author wrote it, from no list.
fn keyword(word: &str) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Topic,
        heading: word.to_owned(),
        thesaurus: None,
        uncontrolled: true,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn concept(property: &str, scheme: &str, code: &str) -> Vec<Statement> {
    vec![Statement {
        property: property.to_owned(),
        value: Value::Concept {
            scheme: scheme.to_owned(),
            code: code.to_owned(),
        },
    }]
}

/// The degree of `work` as the catalog keeps it (docs/specs/catalog/thesis.md); `None` for a
/// work that says of none.
fn dissertation(work: &SentWork) -> Option<Statement> {
    if work.degree.is_empty() && work.institution.is_empty() {
        return None;
    }
    let literal = |property: &str, text: &str| Statement {
        property: property.to_owned(),
        value: Value::Literal {
            text: text.to_owned(),
            language: None,
        },
    };
    let mut statements = Vec::new();
    if !work.degree.is_empty() {
        statements.push(literal("degree", &work.degree));
    }
    if !work.institution.is_empty() {
        statements.push(Statement {
            property: "grantingInstitution".to_owned(),
            value: Value::Resource(Resource {
                class: "Agent".to_owned(),
                label: Some(work.institution.clone()),
                statements: Vec::new(),
            }),
        });
    }
    if let Some(year) = work.year {
        statements.push(literal("date", &year.to_string()));
    }
    Some(Statement {
        property: "dissertation".to_owned(),
        value: Value::Resource(Resource {
            class: "Dissertation".to_owned(),
            label: None,
            statements,
        }),
    })
}

/// The record a work becomes: a text online, by its authors and advisors, about its keywords
/// as they were written, with its `kind` as the form of the work.
///
/// # Errors
/// Every field the catalog does not take as written.
pub fn record(work: &SentWork, kind: &str) -> Result<NewRecord, Vec<FieldError>> {
    let authors = work.authors.iter().enumerate();
    let mut people: Vec<_> = authors
        .map(|(place, name)| person(name, "aut", place == 0))
        .collect();
    people.extend(work.advisors.iter().map(|name| person(name, "ths", false)));
    let form = Statement {
        property: "genreForm".to_owned(),
        value: Value::Resource(Resource {
            class: "GenreForm".to_owned(),
            label: Some(kind.to_owned()),
            statements: Vec::new(),
        }),
    };
    let mut about = vec![
        WorkChange::Title(work.title.clone()),
        WorkChange::Classes(vec![ClassChoice {
            class: "Text".to_owned(),
        }]),
        WorkChange::Languages(vec![work.language.clone()]),
        WorkChange::Contributions(people),
        WorkChange::Subjects(work.keywords.iter().map(|word| keyword(word)).collect()),
        WorkChange::Statements {
            property: "genreForm".to_owned(),
            statements: vec![form],
        },
        WorkChange::Statements {
            property: "content".to_owned(),
            statements: concept("content", "contentTypes", "txt"),
        },
    ];
    if !work.summary.is_empty() {
        about.push(WorkChange::Summary(Some(work.summary.clone())));
    }
    if let Some(degree) = dissertation(work) {
        about.push(WorkChange::Statements {
            property: degree.property.clone(),
            statements: vec![degree],
        });
    }
    let online = vec![
        InstanceChange::Classes(vec![ClassChoice {
            class: "Electronic".to_owned(),
        }]),
        InstanceChange::Date(work.year.map(|year| year.to_string())),
        InstanceChange::Statements {
            property: "media".to_owned(),
            statements: concept("media", "mediaTypes", "c"),
        },
        InstanceChange::Statements {
            property: "carrier".to_owned(),
            statements: concept("carrier", "carriers", "cr"),
        },
    ];
    crate::creating::new_record(about, online)
}

/// Port: what the library reads and decides. The store implements it.
pub trait SubmissionReview: Send + Sync {
    /// The works that wait, or all of them, from `page`, which starts at zero.
    ///
    /// # Errors
    /// [`ReviewError::Unavailable`] when storage fails.
    fn received(&self, all: bool, page: u32) -> Result<Received, ReviewError>;

    /// The work `id`, which was sent, as `actor` sees it. Opening it is on record in the
    /// History of its author. Blocking.
    ///
    /// # Errors
    /// [`ReviewError::Unavailable`] when storage fails, or the opening was not recorded.
    fn open_received(
        &self,
        actor: Operator,
        id: SubmissionId,
        now: &jiff::Zoned,
    ) -> Result<Option<ReceivedWork>, ReviewError>;

    /// Applies `command`, and gives the record of an approval. Blocking.
    ///
    /// # Errors
    /// Why it was refused, or that it could not be written.
    fn decide(&self, command: ReviewCommand) -> Result<Option<InstanceId>, ReviewError>;

    /// The decisions about the work `id` of `patron`, the last first, for its author.
    ///
    /// # Errors
    /// [`SubmissionError::Unavailable`] when storage fails.
    fn decisions(
        &self,
        patron: PatronId,
        id: SubmissionId,
    ) -> Result<Vec<Decision>, SubmissionError>;
}

/// Whether `state` waits for the library, and why it does not.
///
/// # Errors
/// [`ReviewRefusal::Decided`].
pub const fn waits(state: SubmissionState) -> Result<(), ReviewRefusal> {
    match state {
        SubmissionState::Waiting => Ok(()),
        other => Err(ReviewRefusal::Decided(other)),
    }
}

/// The main file goes first, as the deposit shows it.
#[must_use]
pub fn main_first(files: &[SentFile]) -> Vec<&SentFile> {
    let (main, others): (Vec<_>, Vec<_>) = files
        .iter()
        .partition(|file| file.role == super::SentRole::Main);
    main.into_iter().chain(others).collect()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn work() -> SentWork {
        SentWork {
            kind: "doctoral-thesis".to_owned(),
            title: "Winds of nowhere".to_owned(),
            authors: vec!["Silva, Ana".to_owned(), "Souza, Rui".to_owned()],
            advisors: vec!["Prado, Lia".to_owned()],
            degree: "Doctorate in winds".to_owned(),
            institution: "University of nowhere".to_owned(),
            summary: "About winds.".to_owned(),
            keywords: vec!["winds".to_owned()],
            language: "por".to_owned(),
            year: Some(2026),
            licence: "CC BY 4.0".to_owned(),
            embargo: None,
        }
    }

    #[test]
    fn a_work_becomes_a_record_with_its_people_and_their_roles() {
        let record = record(&work(), "Doctoral thesis").unwrap();
        assert_eq!(record.work_title, "Winds of nowhere");
        assert_eq!(record.instance.title, "Winds of nowhere");
        let people: Vec<_> = record
            .contributions
            .iter()
            .map(|one| (&*one.heading, one.role.as_deref(), one.primary))
            .collect();
        assert_eq!(
            people,
            [
                ("Silva, Ana", Some("aut"), true),
                ("Souza, Rui", Some("aut"), false),
                ("Prado, Lia", Some("ths"), false),
            ]
        );
        assert!(record.subjects.iter().all(|subject| subject.uncontrolled));
        let forms: Vec<_> = record
            .work_description
            .statements
            .iter()
            .filter(|one| one.property == "genreForm")
            .collect();
        assert_eq!(forms.len(), 1);
    }

    #[test]
    fn the_degree_leaves_in_the_thesis_note_and_an_article_has_none() {
        let of = |work: &SentWork| {
            let record = record(work, "Doctoral thesis").unwrap();
            let all = record.work_description.statements;
            all.into_iter().find(|one| one.property == "dissertation")
        };
        let thesis = of(&work()).unwrap();
        let Value::Resource(thesis) = thesis.value else {
            panic!("not a resource");
        };
        let said: Vec<_> = (thesis.statements.iter())
            .map(|one| match &one.value {
                Value::Literal { text, .. } => (&*one.property, text.as_str()),
                Value::Resource(one_of) => (&*one.property, one_of.label.as_deref().unwrap()),
                _ => panic!("another value"),
            })
            .collect();
        assert_eq!(
            said,
            [
                ("degree", "Doctorate in winds"),
                ("grantingInstitution", "University of nowhere"),
                ("date", "2026"),
            ]
        );
        let article = SentWork {
            degree: String::new(),
            institution: String::new(),
            ..work()
        };
        assert_eq!(of(&article), None);
    }

    #[test]
    fn the_library_goes_past_the_limit_of_the_author_and_not_past_the_day() {
        let mut long = work();
        long.licence = crate::repository::Licence::CcBy.code().to_owned();
        let asked = |day| super::super::AskedEmbargo::new(day, &author_reason());
        long.embargo = Some(asked(date(2040, 1, 1)));
        assert_eq!(problems(&long, date(2027, 1, 4)), []);
        long.embargo = Some(asked(date(2027, 1, 3)));
        assert_eq!(
            problems(&long, date(2027, 1, 4)),
            [WorkProblem::EmbargoPast]
        );
    }

    fn author_reason() -> crate::repository::EmbargoReason {
        crate::repository::EmbargoReason::Author(None)
    }

    #[test]
    fn a_correction_needs_words_and_an_approval_does_not() {
        assert_eq!(answer("  ", true), Err(ReviewRefusal::NoWords));
        assert_eq!(answer("  ", false), Ok(String::new()));
        assert_eq!(answer(" The year. ", true), Ok("The year.".to_owned()));
        let long = "a".repeat(MAX_ANSWER + 1);
        assert_eq!(answer(&long, false), Err(ReviewRefusal::LongWords));
    }
}
