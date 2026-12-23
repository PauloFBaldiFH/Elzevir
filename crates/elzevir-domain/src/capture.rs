// SPDX-License-Identifier: GPL-3.0-or-later
//! Native fields shared by bibliographic capture and catalog review.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::catalog::AgentKind;

/// A property of the Instance that the publication states as one text.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StatedText {
    /// Edition statement.
    Edition,
    /// Place of publication.
    Place,
    /// Publisher.
    Publisher,
    /// Date of publication.
    Date,
    /// Extent.
    Extent,
    /// Series statement.
    Series,
}

impl StatedText {
    /// All of them, in the order of the record form.
    pub const ALL: [Self; 6] = [
        Self::Edition,
        Self::Place,
        Self::Publisher,
        Self::Date,
        Self::Extent,
        Self::Series,
    ];

    /// Its stable name, the one it serializes to.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Edition => "edition",
            Self::Place => "place",
            Self::Publisher => "publisher",
            Self::Date => "date",
            Self::Extent => "extent",
            Self::Series => "series",
        }
    }
}

/// Descriptive evidence about one Work and Instance, without local identifiers or commands.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct CaptureFields {
    /// Preferred Work title, if observed.
    pub work_title: Option<String>,
    /// Work contributors in evidence order, with their native agent classes.
    pub contributions: Vec<(AgentKind, String)>,
    /// Instance ISBNs as supplied by this stage.
    pub isbns: Vec<String>,
    /// What the publication states about the Instance, each as one text.
    pub stated: BTreeMap<StatedText, String>,
    /// Codes of the Work's languages, in order.
    pub languages: Vec<String>,
}

/// Canonical ISBN of bibliographic capture evidence. Check the bounded input
/// before applying the domain ISBN check-digit and ISBN-10 conversion rules.
#[must_use]
pub fn capture_isbn(value: &str) -> Option<String> {
    if value.len() > 256
        || !value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'X' | b'x' | b' ' | b'-'))
    {
        return None;
    }
    crate::catalog::isbn13(value)
}

impl CaptureFields {
    /// Work title used for evidence comparison, excluding surrounding whitespace.
    #[must_use]
    pub fn observed_title(&self) -> Option<&str> {
        self.work_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// What was observed of a stated text, when it is not blank.
    #[must_use]
    pub fn observed(&self, text: StatedText) -> Option<&String> {
        self.stated.get(&text).filter(|s| !s.trim().is_empty())
    }

    /// Whether an observed ISBN is equivalent to the canonical selected key.
    #[must_use]
    pub fn contains_isbn(&self, canonical: &str) -> bool {
        self.isbns
            .iter()
            .any(|v| capture_isbn(v).as_deref() == Some(canonical))
    }
}

/// Nonempty set of Work properties missing from both sides of a capture review.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MissingWorkFields {
    /// Preferred Work title.
    Title,
    /// Ordered agent headings.
    Contributions,
    /// Both supported Work properties.
    TitleAndContributions,
}

/// Minimal input for one optional suggestion. Built from matching evidence;
/// it carries no institution identifiers, headings, photos or source text.
pub struct GapRequest {
    isbn: String,
    fields: MissingWorkFields,
}

impl GapRequest {
    /// Returns a request only when the selected ISBN belongs to both records and
    /// they both lack at least one supported Work property.
    #[must_use]
    pub fn from_evidence(
        selected_isbn: &str,
        photograph: &CaptureFields,
        edition: &CaptureFields,
    ) -> Option<Self> {
        let fields = match (
            photograph.observed_title().is_none() && edition.observed_title().is_none(),
            photograph.contributions.is_empty() && edition.contributions.is_empty(),
        ) {
            (true, true) => MissingWorkFields::TitleAndContributions,
            (true, false) => MissingWorkFields::Title,
            (false, true) => MissingWorkFields::Contributions,
            (false, false) => return None,
        };
        let isbn = capture_isbn(selected_isbn)?;
        (photograph.contains_isbn(&isbn) && edition.contains_isbn(&isbn))
            .then_some(Self { isbn, fields })
    }

    /// Canonical, shared ISBN-13 used as the provider's only bibliographic evidence.
    #[must_use]
    pub fn isbn(&self) -> &str {
        &self.isbn
    }

    /// Work properties that may receive suggested values.
    #[must_use]
    pub fn fields(&self) -> MissingWorkFields {
        self.fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gap_identity_requires_a_valid_selected_isbn_on_both_sides() {
        let photo = CaptureFields {
            isbns: vec!["0-306-40615-2".into()],
            ..Default::default()
        };
        let edition = CaptureFields {
            work_title: Some("  ".into()),
            isbns: vec!["9780306406157".into()],
            ..Default::default()
        };
        let request = GapRequest::from_evidence("0-306-40615-2", &photo, &edition).unwrap();
        assert_eq!(request.isbn(), "9780306406157");
        assert_eq!(request.fields(), MissingWorkFields::TitleAndContributions);
        for key in [
            "9780306406158",
            "private text 9780306406157",
            "9788560342013",
        ] {
            assert!(GapRequest::from_evidence(key, &photo, &edition).is_none());
        }
        assert!(
            GapRequest::from_evidence(request.isbn(), &photo, &CaptureFields::default()).is_none()
        );
        assert!(
            GapRequest::from_evidence(request.isbn(), &CaptureFields::default(), &edition)
                .is_none()
        );
    }
}
