// SPDX-License-Identifier: GPL-3.0-or-later
//! Complete-cell recognition shared by inference and explicit description review.
use elzevir_domain::{capture::capture_isbn, catalog::IdentifierKind};

/// Native identifiers that the inspector can rehearse from plain text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scheme {
    /// Book number.
    Isbn,
    /// Serial number.
    Issn,
    /// Bare digital object identifier.
    Doi,
    /// Printed music number, stored as the source gives it (Paulo,
    /// 2026-12-18). [`Self::recognize`] never returns it.
    Ismn,
    /// Library of Congress Control Number, stored as the source gives it
    /// (Paulo, 2026-12-18). [`Self::recognize`] never returns it.
    Lccn,
    /// International Article Number (EAN-13), stored as the source gives it
    /// (Paulo, 2026-12-18). [`Self::recognize`] never returns it.
    Ean,
    /// OCLC number, stored as the source gives it (Paulo, 2026-12-18).
    /// [`Self::recognize`] never returns it.
    Oclc,
}

impl Scheme {
    /// Order candidates consistently even when their first occurrence changes.
    pub(super) const ALL: [Self; 7] = [
        Self::Isbn,
        Self::Issn,
        Self::Doi,
        Self::Ismn,
        Self::Lccn,
        Self::Ean,
        Self::Oclc,
    ];

    /// The qualified destination in a private description plan.
    pub(super) fn target(self) -> &'static str {
        match self {
            Self::Isbn => "Instance.catalog.isbn",
            Self::Issn => "Instance.catalog.issn",
            Self::Doi => "Instance.catalog.doi",
            Self::Ismn => "Instance.catalog.ismn",
            Self::Lccn => "Instance.catalog.lccn",
            Self::Ean => "Instance.catalog.ean",
            Self::Oclc => "Instance.catalog.oclc",
        }
    }

    /// Recognize only exact destination names in submitted plans.
    pub(super) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.target() == name)
    }

    /// The native Instance identifier kind.
    pub(super) fn kind(self) -> IdentifierKind {
        match self {
            Self::Isbn => IdentifierKind::Isbn,
            Self::Issn => IdentifierKind::Issn,
            Self::Doi => IdentifierKind::Doi,
            Self::Ismn => IdentifierKind::Ismn,
            Self::Lccn => IdentifierKind::Lccn,
            Self::Ean => IdentifierKind::Ean,
            Self::Oclc => IdentifierKind::OclcNumber,
        }
    }

    /// Whether a description may write the whole trimmed cell under this
    /// scheme. ISMN, LCCN, EAN and OCLC take any value; the others must
    /// read as themselves.
    pub(super) fn admits(self, text: &str) -> bool {
        matches!(self, Self::Ismn | Self::Lccn | Self::Ean | Self::Oclc)
            || Self::recognize(text).is_some_and(|(found, _)| found == self)
    }

    /// Recognize the whole trimmed cell. The comparison key stays out of the draft.
    pub(super) fn recognize(text: &str) -> Option<(Self, String)> {
        if text.starts_with("10.") {
            doi(text).then(|| (Self::Doi, text.to_ascii_lowercase()))
        } else if matches!(text.len(), 8 | 9) {
            issn(text).map(|key| (Self::Issn, key))
        } else if text.len() >= 10 {
            capture_isbn(text).map(|key| (Self::Isbn, key))
        } else {
            None
        }
    }
}

fn issn(text: &str) -> Option<String> {
    if !text.is_ascii() || !text.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut compact = text.to_ascii_uppercase();
    if compact.len() == 9 && matches!(compact.as_bytes().get(4), Some(b'-' | b' ')) {
        compact.remove(4);
    }
    (compact != "00000000" && crate::editing::is_issn(&compact)).then_some(compact)
}

// Restrict recognition to a conservative subset. Do not strip URL wrappers,
// trailing punctuation or annotations, or contact a resolver.
fn doi(text: &str) -> bool {
    if text.len() > 256 {
        return false;
    }
    let Some((prefix, suffix)) = text.strip_prefix("10.").and_then(|s| s.split_once('/')) else {
        return false;
    };
    (4..=9).contains(&prefix.len())
        && prefix.bytes().all(|b| b.is_ascii_digit())
        && suffix
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && suffix
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
        && !suffix.contains("//")
        && suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/'))
}
