// SPDX-License-Identifier: GPL-3.0-or-later
//! Field decisions for a native staff capture preview (catalog/ai-proposals.md).

use elzevir_domain::capture::CaptureFields;
use elzevir_domain::catalog::{AgentKind, IdentifierKind};

use crate::capture_review::{CaptureReview, EditionOrigin};
use crate::catalog::{InstanceChange, NewContribution, NewIdentifier, NewRecord, WorkChange};
use crate::creating::new_record;
use crate::editing::FieldError;

/// Explicit decision for one complete property, including its list order.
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
    Omit,
}

/// Every supported property must have exactly one decision.
pub struct FieldChoices {
    /// Preferred Work title.
    pub title: Choice<String>,
    /// Ordered Work contributions.
    pub contributions: Choice<Vec<(AgentKind, String)>>,
    /// Instance ISBNs.
    pub isbns: Choice<Vec<String>>,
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
            if headings.is_empty() || headings.iter().any(|(_, h)| h.trim().is_empty()) {
                return Err(SelectionError::Unavailable("contributions"));
            }
            work.push(WorkChange::Contributions(
                headings
                    .into_iter()
                    .map(|(kind, heading)| NewContribution {
                        kind,
                        heading,
                        role: None,
                        role_term: None,
                        primary: false,
                        name_parts: Vec::new(),
                        identifiers: Vec::new(),
                        authority: None,
                    })
                    .collect(),
            ));
        }
        let mut instance = Vec::new();
        if let Some(values) = isbns {
            if values.is_empty() || values.iter().any(|v| v.trim().is_empty()) {
                return Err(SelectionError::Unavailable("isbns"));
            }
            instance.push(InstanceChange::Identifiers(
                values
                    .into_iter()
                    .map(|value| NewIdentifier {
                        kind: IdentifierKind::Isbn,
                        value,
                        qualifier: None,
                    })
                    .collect(),
            ));
        }
        Ok(Preview {
            record: new_record(work, instance).map_err(SelectionError::Invalid)?,
            title: title_origin,
            contributions: contribution_origin,
            isbns: isbn_origin,
        })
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
