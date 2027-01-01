// SPDX-License-Identifier: GPL-3.0-or-later
//! The embargo and the licence on the deposit screen
//! (docs/specs/repository/academic-output.md, sections 2 and 3).
use elzevir_app::repository as r;
use elzevir_web_templates::{DepositTerms, EmbargoView, I18n, LicenceChoice};
use jiff::civil::Date;
use serde::Deserialize;

use super::{Failure, bad, error};

/// What the two forms send.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Terms {
    last_day: String,
    reason: String,
    words: String,
    shows_record: Option<String>,
    licence: String,
    confirmed: Option<String>,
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
        Ok(r::DeskEdit::SetEmbargo(embargo, today))
    }

    /// The embargo lifted, which always says why.
    pub(super) fn lift(&self) -> Result<r::DeskEdit, Failure> {
        let words = r::EmbargoWords::parse(&self.words).map_err(error)?;
        let words = words.ok_or_else(|| error(r::RepositoryError::ReasonMissing))?;
        Ok(r::DeskEdit::LiftEmbargo(words))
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
        ))
    }
}

/// The two of `deposit` for its screen.
pub(super) fn view(t: &I18n, deposit: &r::Deposit, today: Date) -> DepositTerms {
    let embargo = deposit.embargo.as_ref().map(|embargo| EmbargoView {
        until: crate::patrons::shown(t, embargo.last_day),
        last_day: embargo.last_day.to_string(),
        words: embargo
            .reason
            .words()
            .map(|words| words.as_str().to_owned()),
        shows_record: embargo.shows_record,
    });
    let licences = r::Licence::ALL.into_iter().map(|licence| LicenceChoice {
        code: licence.code(),
        name: name(t, licence),
        chosen: deposit.licence == Some(licence),
    });
    let chosen = deposit.embargo.as_ref().map(|one| one.reason.code());
    let reasons = [
        ("author", "terms-reason-author"),
        ("publisher", "terms-reason-publisher"),
        ("patent", "terms-reason-patent"),
        ("other", "terms-reason-other"),
    ];
    DepositTerms {
        embargo,
        reasons: reasons
            .map(|(code, key)| (code, t.get(key), chosen == Some(code)))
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
