// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages of the works sent say.

use elzevir_app::repository::RepositoryError;
use elzevir_app::submissions::review::{MAX_ANSWER, ReceivedWork, ReviewRefusal};
use elzevir_app::submissions::{
    FileRefusal, MAX_DRAFTS, MAX_SUPPLEMENTS, SendBar, SubmissionError, SubmissionRefusal,
    SubmissionState, WorkProblem,
};
use elzevir_web_templates::I18n;

use crate::patrons::shown;

/// The kinds of work of a library that wrote none, by the name each keeps in the database.
pub(super) const FACTORY_KINDS: [&str; 5] = [
    "doctoral-thesis",
    "masters-dissertation",
    "final-paper",
    "article",
    "report",
];

/// A kind in the language of the page; one the library wrote is said as it is.
pub(super) fn kind(t: &I18n, kind: &str) -> String {
    if FACTORY_KINDS.contains(&kind) {
        t.get(&format!("works-kind-{kind}"))
    } else {
        kind.to_owned()
    }
}

/// Where a work is, and the class of its chip.
pub(super) fn state(t: &I18n, state: SubmissionState) -> (String, &'static str) {
    let (key, class) = match state {
        SubmissionState::Draft => ("works-state-draft", "status-draft"),
        SubmissionState::Waiting => ("works-state-waiting", "status-scheduled"),
        SubmissionState::Withdrawn => ("works-state-withdrawn", "status-expired"),
        SubmissionState::ToCorrect => ("works-state-to-correct", "status-draft"),
        SubmissionState::Approved => ("works-state-approved", "status-published"),
        SubmissionState::Refused => ("works-state-refused", "status-expired"),
    };
    (t.get(key), class)
}

/// Why a patron does not begin a work.
pub(super) fn bar(t: &I18n, bar: SendBar) -> String {
    match bar {
        SendBar::Category => t.get("works-bar-category"),
        SendBar::Expired(day) => t.get_with("works-bar-expired", "day", &shown(t, day)),
        SendBar::Restricted => t.get("works-bar-restricted"),
    }
}

/// The name of a field of the form.
fn field(t: &I18n, name: &str) -> String {
    t.get(match name {
        "kind" => "works-kind",
        "title" => "works-work-title",
        "authors" => "works-authors",
        "advisors" => "works-advisors",
        "degree" => "works-degree",
        "institution" => "works-institution",
        "summary" => "works-summary",
        "keywords" => "works-keywords",
        "language" => "works-language",
        "year" => "works-year",
        "licence" => "works-licence",
        "embargo_words" => "works-embargo-words",
        _ => "works-embargo-until",
    })
}

/// What is wrong with a field, in a sentence that names it.
pub(super) fn problem(t: &I18n, problem: WorkProblem) -> String {
    let counted = |key, name: &str, most: usize| {
        t.get_texts(
            key,
            &[("field", &field(t, name)), ("most", &most.to_string())],
        )
    };
    match problem {
        WorkProblem::Missing(name) => t.get_with("works-missing", "field", &field(t, name)),
        WorkProblem::TooLong(name, most) => counted("works-too-long", name, most),
        WorkProblem::TooMany(name, most) => counted("works-too-many", name, most),
        WorkProblem::Year => t.get("works-wrong-year"),
        WorkProblem::Language => t.get("works-wrong-language"),
        WorkProblem::Kind => t.get("works-wrong-kind"),
        WorkProblem::Licence => t.get("works-wrong-licence"),
        WorkProblem::EmbargoDay => t.get("works-wrong-day"),
        WorkProblem::EmbargoPast => t.get("works-embargo-past"),
        WorkProblem::EmbargoTooLong { months, until } => t.get_texts(
            "works-embargo-too-long",
            &[("months", &months.to_string()), ("day", &shown(t, until))],
        ),
        WorkProblem::EmbargoNotAsked => t.get("works-embargo-not-asked"),
        WorkProblem::EmbargoReason => t.get("works-embargo-reason-missing"),
    }
}

/// Every problem, one after another.
pub(super) fn problems(t: &I18n, all: &[WorkProblem]) -> String {
    all.iter()
        .map(|one| problem(t, *one))
        .collect::<Vec<_>>()
        .join(" ")
}

fn refusal(t: &I18n, refusal: &SubmissionRefusal) -> String {
    match refusal {
        SubmissionRefusal::MayNotSend(why) => bar(t, *why),
        // The caller answers this one with no page.
        SubmissionRefusal::Unknown => t.get("works-gone"),
        SubmissionRefusal::NotNow(at) => t.get_with("works-not-now", "state", &state(t, *at).0),
        SubmissionRefusal::Changed => t.get("works-changed"),
        SubmissionRefusal::TooManyDrafts => {
            t.get_with("works-too-many-drafts", "most", &MAX_DRAFTS.to_string())
        }
        SubmissionRefusal::Work(all) => problems(t, all),
        SubmissionRefusal::NoMainFile => t.get("works-no-main-file"),
        SubmissionRefusal::TooManySupplements => t.get_with(
            "works-too-many-supplements",
            "most",
            &MAX_SUPPLEMENTS.to_string(),
        ),
        SubmissionRefusal::Declaration => t.get("works-declaration-missing"),
    }
}

/// Why something was not done.
pub(super) fn why(t: &I18n, error: &SubmissionError) -> String {
    match error {
        SubmissionError::Refused(why) => refusal(t, why),
        SubmissionError::File(why) => match why {
            FileRefusal::Empty => t.get("works-file-empty"),
            FileRefusal::TooLarge(most) => {
                t.get_with("works-file-too-large", "most", &most.to_string())
            }
            FileRefusal::OnlyPdf => t.get("works-file-only-pdf"),
            FileRefusal::Type => t.get("works-file-type"),
            FileRefusal::Content => t.get("works-file-content"),
        },
        SubmissionError::Kept(RepositoryError::InsufficientSpace) => t.get("works-file-no-room"),
        SubmissionError::Kept(RepositoryError::ObjectUnavailable) => t.get("works-file-damaged"),
        SubmissionError::Kept(_) | SubmissionError::Unavailable(_) => t.get("works-file-stopped"),
    }
}

/// Why nothing was decided, with who decided before when somebody did.
pub(super) fn review(t: &I18n, refusal: &ReviewRefusal, found: &ReceivedWork) -> String {
    match refusal {
        // The caller answers this one with no page.
        ReviewRefusal::Unknown => t.get("works-gone"),
        ReviewRefusal::Decided(at) => {
            let by = found.decisions.first().and_then(|last| last.by.as_deref());
            match by {
                Some(by) => t.get_texts(
                    "received-work-decided-by",
                    &[("state", &state(t, *at).0), ("by", by)],
                ),
                None => t.get_with("works-not-now", "state", &state(t, *at).0),
            }
        }
        ReviewRefusal::Changed => t.get("received-work-changed"),
        ReviewRefusal::Own => t.get("received-work-own"),
        ReviewRefusal::NoWords => t.get("received-work-no-words"),
        ReviewRefusal::LongWords => {
            t.get_with("received-work-long-words", "most", &MAX_ANSWER.to_string())
        }
        ReviewRefusal::Work(all) => problems(t, all),
        ReviewRefusal::Catalog(errors) => errors
            .iter()
            .map(|error| t.get(error.message_key))
            .collect::<Vec<_>>()
            .join(" "),
        ReviewRefusal::Repository(RepositoryError::DepositAlreadyExists) => {
            t.get("received-work-has-deposit")
        }
        ReviewRefusal::Repository(RepositoryError::InstanceNotFound) => {
            t.get("received-work-no-record")
        }
        ReviewRefusal::Repository(_) => t.get("works-file-damaged"),
    }
}
