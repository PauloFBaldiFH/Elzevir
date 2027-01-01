// SPDX-License-Identifier: GPL-3.0-or-later
//! The embargo and the licence on the deposit screen
//! (docs/specs/repository/academic-output.md, sections 2 and 3).
use elzevir_app::repository as r;
use elzevir_web_templates::{DepositTerms, EmbargoForm, EmbargoView, I18n, LicenceChoice};
use jiff::civil::Date;
use serde::Deserialize;

use super::{Failure, bad, error};

/// What the two forms send.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct Terms {
    last_day: String,
    reason: String,
    words: String,
    shows_record: Option<String>,
    licence: String,
    confirmed: Option<String>,
    /// What the page had read of what the form changes; empty for a deposit without it.
    read: String,
}

/// A form that was refused: its action, what it sent and why.
pub(super) struct Refused {
    pub(super) action: String,
    pub(super) sent: Terms,
    pub(super) why: Failure,
}

impl Terms {
    /// The embargo asked for, on this day of the library.
    pub(super) fn embargo(&self, today: Date) -> Result<r::DeskEdit, Failure> {
        let last_day = self.last_day.trim().parse().map_err(|_| bad())?;
        let words = r::EmbargoWords::parse(&self.words).map_err(error)?;
        let embargo = r::Embargo {
            last_day,
            reason: r::EmbargoReason::read(&self.reason, words).map_err(error)?,
            shows_record: self.shows_record.as_deref() == Some("yes"),
        };
        Ok(r::DeskEdit::SetEmbargo(embargo, today, self.read()))
    }

    /// The embargo lifted, which always says why.
    pub(super) fn lift(&self) -> Result<r::DeskEdit, Failure> {
        let words = r::EmbargoWords::parse(&self.words).map_err(error)?;
        let words = words.ok_or_else(|| error(r::RepositoryError::ReasonMissing))?;
        Ok(r::DeskEdit::LiftEmbargo(words, self.read()))
    }

    /// The licence chosen, or none.
    pub(super) fn licence(&self) -> Result<r::DeskEdit, Failure> {
        let licence = match self.licence.as_str() {
            "" => None,
            code => Some(r::Licence::read(code).ok_or_else(bad)?),
        };
        Ok(r::DeskEdit::Licence(
            licence,
            self.confirmed.as_deref() == Some("yes"),
            self.read(),
        ))
    }

    fn read(&self) -> r::TermsMark {
        self.read.clone().into()
    }
}

/// The two of `deposit` for its screen, with what was typed in the form that was `refused`.
pub(super) fn view(
    t: &I18n,
    deposit: &r::Deposit,
    today: Date,
    refused: Option<&Refused>,
) -> DepositTerms {
    let typed = |action| {
        refused
            .filter(|one| one.action == action)
            .map(|one| &one.sent)
    };
    let embargo = deposit.embargo.as_ref().map(|embargo| EmbargoView {
        until: crate::patrons::shown(t, embargo.last_day),
        shows_record: embargo.shows_record,
    });
    let (mut form, reason) = match (typed("embargo"), &deposit.embargo) {
        (Some(sent), _) => (
            EmbargoForm {
                last_day: sent.last_day.clone(),
                words: sent.words.clone(),
                shows_record: sent.shows_record.is_some(),
                ..EmbargoForm::default()
            },
            Some(sent.reason.as_str()),
        ),
        (None, Some(embargo)) => {
            let words = embargo.reason.words().map(r::EmbargoWords::as_str);
            (
                EmbargoForm {
                    last_day: embargo.last_day.to_string(),
                    words: words.unwrap_or_default().to_owned(),
                    shows_record: embargo.shows_record,
                    ..EmbargoForm::default()
                },
                Some(embargo.reason.code()),
            )
        }
        (None, None) => (EmbargoForm::default(), None),
    };
    form.lift_words = typed("lift").map_or_else(String::new, |sent| sent.words.clone());
    let chosen = match typed("licence") {
        Some(sent) => r::Licence::read(&sent.licence),
        None => deposit.licence,
    };
    let licences = r::Licence::ALL.into_iter().map(|licence| LicenceChoice {
        code: licence.code(),
        name: name(t, licence),
        chosen: chosen == Some(licence),
    });
    let reasons = [
        ("author", "terms-reason-author"),
        ("publisher", "terms-reason-publisher"),
        ("patent", "terms-reason-patent"),
        ("other", "terms-reason-other"),
    ];
    DepositTerms {
        embargo,
        form,
        refused: refused.map(|one| {
            let why = t.get(&format!("desk-error-{}", one.why.1));
            (one.action.clone(), why)
        }),
        embargo_read: deposit.embargo_mark().as_str().to_owned(),
        licence_read: deposit.licence_mark().as_str().to_owned(),
        reasons: reasons
            .map(|(code, key)| (code, t.get(key), reason == Some(code)))
            .into(),
        today: today.to_string(),
        licences: licences.collect(),
        published: deposit.state == r::DepositState::Published,
    }
}

/// The name of a licence in the language of the page.
pub(crate) fn name(t: &I18n, licence: r::Licence) -> String {
    t.get(match licence {
        r::Licence::Cc0 => "licence-cc0",
        r::Licence::CcBy => "licence-cc-by",
        r::Licence::CcBySa => "licence-cc-by-sa",
        r::Licence::CcByNd => "licence-cc-by-nd",
        r::Licence::CcByNc => "licence-cc-by-nc",
        r::Licence::CcByNcSa => "licence-cc-by-nc-sa",
        r::Licence::CcByNcNd => "licence-cc-by-nc-nd",
        r::Licence::AllRights => "licence-all-rights",
    })
}
