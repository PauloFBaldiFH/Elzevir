// SPDX-License-Identifier: GPL-3.0-or-later
//! Field decisions for a native staff capture preview (catalog/ai-proposals.md).

use std::collections::BTreeMap;

use elzevir_domain::capture::{CaptureFields, StatedText};
use elzevir_domain::catalog::{AgentKind, IdentifierKind};

use crate::capture_review::{CaptureReview, EditionOrigin};
use crate::catalog::{InstanceChange, NewContribution, NewIdentifier, NewRecord, WorkChange};
use crate::creating::new_record;
use crate::editing::FieldError;

/// Explicit decision for one complete property, including its list order.
#[derive(Default)]
pub enum Choice<T> {
    /// Use the photographic transcription.
    Photograph,
    /// Use the selected edition.
    Edition,
    /// Use the validated reply to a gap request for this review.
    Suggestion,
    /// Use a value entered by the operator.
    Replace(T),
    /// Leave the property out.
    #[default]
    Omit,
}

/// The decision of each supported property. One that is not named is left out.
#[derive(Default)]
pub struct FieldChoices {
    /// Preferred Work title.
    pub title: Choice<String>,
    /// Ordered Work contributions.
    pub contributions: Choice<Vec<(AgentKind, String)>>,
    /// Instance ISBNs.
    pub isbns: Choice<Vec<String>>,
    /// The texts that the publication states.
    pub stated: BTreeMap<StatedText, Choice<String>>,
    /// Ordered codes of the Work's languages.
    pub languages: Choice<Vec<String>>,
}

/// Evidence for the value selected by the operator.
#[derive(serde::Serialize, Debug, Eq, PartialEq)]
pub enum Origin<'a> {
    /// Photographic transcription.
    Photograph,
    /// The reviewed edition and its source position or revision.
    Edition(&'a EditionOrigin),
    /// Suggested to fill a gap.
    Suggestion,
    /// Edited by the operator.
    Operator,
}

/// Normalized preview. Confirmation, matching and persistence are separate steps.
pub struct Preview<'a> {
    /// Values built by ordinary catalog creation.
    pub record: NewRecord,
    /// Work title origin.
    pub title: Option<Origin<'a>>,
    /// Origin of the entire contributor sequence.
    pub contributions: Option<Origin<'a>>,
    /// Origin of the entire ISBN sequence.
    pub isbns: Option<Origin<'a>>,
    /// Origin of each stated text that was not left out.
    pub stated: BTreeMap<StatedText, Origin<'a>>,
    /// Origin of the entire language sequence.
    pub languages: Option<Origin<'a>>,
}

impl Preview<'_> {
    /// The origin of every property that has a value.
    pub(crate) fn origins(&self) -> impl Iterator<Item = &Origin<'_>> {
        [
            &self.title,
            &self.contributions,
            &self.isbns,
            &self.languages,
        ]
        .into_iter()
        .flatten()
        .chain(self.stated.values())
    }
}

/// The selection cannot produce a preview.
#[derive(Debug, thiserror::Error)]
pub enum SelectionError {
    /// The chosen source cannot supply this property.
    #[error("unavailable capture evidence for {0}")]
    Unavailable(&'static str),
    /// The normal catalog validator rejected the selected values.
    #[error("invalid catalog fields")]
    Invalid(Vec<FieldError>),
}

impl<T: Clone> Choice<T> {
    fn resolve<'a>(
        self,
        field: &'static str,
        photo: Option<&T>,
        edition: Option<&T>,
        suggestion: Option<&T>,
        origin: &'a EditionOrigin,
    ) -> Result<(Option<T>, Option<Origin<'a>>), SelectionError> {
        let (value, source) = match self {
            Self::Photograph => (photo, Origin::Photograph),
            Self::Edition => (edition, Origin::Edition(origin)),
            Self::Suggestion if photo.is_none() && edition.is_none() => {
                (suggestion, Origin::Suggestion)
            }
            Self::Suggestion => return Err(SelectionError::Unavailable(field)),
            Self::Replace(value) => return Ok((Some(value), Some(Origin::Operator))),
            Self::Omit => return Ok((None, None)),
        };
        Ok((
            Some(value.ok_or(SelectionError::Unavailable(field))?.clone()),
            Some(source),
        ))
    }
}

impl CaptureReview {
    /// Resolve decisions against server-held evidence. The caller supplies only the
    /// validated suggestion retained with this review, when one was requested.
    ///
    /// # Errors
    /// Refuses absent evidence, suggestions outside a gap and invalid catalog values.
    pub fn select_fields(
        &self,
        suggestion: Option<&CaptureFields>,
        choices: FieldChoices,
    ) -> Result<Preview<'_>, SelectionError> {
        let photo = &self.photograph;
        let edition = &self.edition;
        let (title, title_origin) = choices.title.resolve(
            "title",
            observed_title(photo),
            observed_title(edition),
            suggestion.and_then(observed_title),
            &self.origin,
        )?;
        let (contributors, contribution_origin) = choices.contributions.resolve(
            "contributions",
            nonempty(&photo.contributions),
            nonempty(&edition.contributions),
            suggestion.and_then(|s| nonempty(&s.contributions)),
            &self.origin,
        )?;
        let (isbns, isbn_origin) = choices.isbns.resolve(
            "isbns",
            nonempty(&photo.isbns),
            nonempty(&edition.isbns),
            None,
            &self.origin,
        )?;
        let mut work = Vec::new();
        if let Some(title) = title {
            work.push(WorkChange::Title(title));
        }
        if let Some(headings) = contributors {
            work.push(contributions_change(headings)?);
        }
        let mut instance = Vec::new();
        if let Some(values) = isbns {
            instance.push(isbns_change(values)?);
        }
        let mut stated = BTreeMap::new();
        for (text, choice) in choices.stated {
            if let Some((value, origin)) = self.stated_text(text, choice)? {
                instance.push(stated_change(text, value));
                stated.insert(text, origin);
            }
        }
        let (languages, language_origin) = choices.languages.resolve(
            "languages",
            nonempty(&photo.languages),
            nonempty(&edition.languages),
            None,
            &self.origin,
        )?;
        if let Some(codes) = languages {
            if codes.is_empty() {
                return Err(SelectionError::Unavailable("languages"));
            }
            work.push(WorkChange::Languages(codes));
        }
        Ok(Preview {
            record: new_record(work, instance).map_err(SelectionError::Invalid)?,
            title: title_origin,
            contributions: contribution_origin,
            isbns: isbn_origin,
            stated,
            languages: language_origin,
        })
    }

    /// The value and the origin of a stated text, unless it is left out.
    fn stated_text(
        &self,
        text: StatedText,
        choice: Choice<String>,
    ) -> Result<Option<(String, Origin<'_>)>, SelectionError> {
        let (value, origin) = choice.resolve(
            text.name(),
            self.photograph.observed(text),
            self.edition.observed(text),
            None,
            &self.origin,
        )?;
        if value.as_ref().is_some_and(|value| value.trim().is_empty()) {
            return Err(SelectionError::Unavailable(text.name()));
        }
        Ok(value.zip(origin))
    }
}

fn contributions_change(headings: Vec<(AgentKind, String)>) -> Result<WorkChange, SelectionError> {
    if headings.is_empty() || headings.iter().any(|(_, h)| h.trim().is_empty()) {
        return Err(SelectionError::Unavailable("contributions"));
    }
    let contribution = |(kind, heading)| NewContribution {
        kind,
        heading,
        role: None,
        role_term: None,
        primary: false,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    };
    Ok(WorkChange::Contributions(
        headings.into_iter().map(contribution).collect(),
    ))
}

fn isbns_change(values: Vec<String>) -> Result<InstanceChange, SelectionError> {
    if values.is_empty() || values.iter().any(|v| v.trim().is_empty()) {
        return Err(SelectionError::Unavailable("isbns"));
    }
    let identifier = |value| NewIdentifier {
        kind: IdentifierKind::Isbn,
        value,
        qualifier: None,
    };
    Ok(InstanceChange::Identifiers(
        values.into_iter().map(identifier).collect(),
    ))
}

fn stated_change(text: StatedText, value: String) -> InstanceChange {
    let value = Some(value);
    match text {
        StatedText::Edition => InstanceChange::Edition(value),
        StatedText::Place => InstanceChange::Place(value),
        StatedText::Publisher => InstanceChange::Publisher(value),
        StatedText::Date => InstanceChange::Date(value),
        StatedText::Extent => InstanceChange::Extent(value),
        StatedText::Series => InstanceChange::Series(value),
    }
}

fn observed_title(fields: &CaptureFields) -> Option<&String> {
    fields.work_title.as_ref().filter(|s| !s.trim().is_empty())
}

fn nonempty<T>(values: &Vec<T>) -> Option<&Vec<T>> {
    (!values.is_empty()).then_some(values)
}

#[cfg(test)]
mod tests;
