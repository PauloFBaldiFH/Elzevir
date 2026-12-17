// SPDX-License-Identifier: GPL-3.0-or-later
//! Review and verified transcriptions for selected families (docs/specs/catalog/batch.md).

use elzevir_domain::catalog::{IdentifierKind, InstanceId};

use crate::catalog::{CatalogReadError, CatalogReader};
use crate::editing::{IsbnCheck, IsbnReview, IssnReview, check_isbn, review_isbn, review_issn};
use crate::listing::{CatalogListing, FamilyCursor, FamilyHead};

/// Counts include valid entries. Only findings carry individual evidence.
#[derive(Debug, Default)]
pub struct Review {
    /// Instances examined, including those without identifiers.
    pub instances: usize,
    /// ISBN and ISSN rows examined.
    pub checked: usize,
    /// Findings in selection, edition and identifier order.
    pub findings: Vec<Finding>,
}

/// A row in the revision read, never a command to apply.
#[derive(Debug)]
pub struct Finding {
    /// Location in the staff listing.
    pub family: FamilyCursor,
    /// Instance title for display.
    pub title: String,
    /// Edition that carries this identifier.
    pub instance: InstanceId,
    /// Revision at the time of review.
    pub version: i64,
    /// One-based position among all Instance identifiers.
    pub position: usize,
    /// Field evidence, without arbitrary input.
    pub issue: Issue,
}

/// An unsupported value needs manual inspection.
#[derive(Debug)]
pub enum Issue {
    /// Invalid ISBN with a conditional comparison when available.
    Isbn(Option<IsbnReview>),
    /// ISSN requiring attention.
    Issn(IssnReview),
}

/// A failed review never returns partial findings.
#[derive(Debug, thiserror::Error)]
pub enum ReviewError {
    /// Missing or malformed family names.
    #[error("invalid selection")]
    Invalid,
    /// Selection or report exceeds the interactive budget.
    #[error("review too large")]
    TooLarge,
    /// A family disappeared or an edition changed between reads.
    #[error("selection changed")]
    Stale,
    /// Storage failed.
    #[error("catalog unavailable")]
    Catalog(#[from] CatalogReadError),
}

/// Review stored identifiers using the same checks as the Instance form.
///
/// # Errors
///
/// Returns a [`ReviewError`] if the complete selection cannot be checked.
pub fn review(
    listing: &dyn CatalogListing,
    catalog: &dyn CatalogReader,
    names: &[String],
) -> Result<Review, ReviewError> {
    use ReviewError::{Invalid, Stale, TooLarge};

    if names.len() > 30 {
        return Err(TooLarge);
    }
    if names.is_empty()
        || names.iter().any(|name| {
            FamilyHead::from_name(name)
                .is_none_or(|head| head.name() != *name || matches!(name.as_str(), "h0" | "w0"))
        })
    {
        return Err(Invalid);
    }
    let heads = super::selection(names.iter().map(String::as_str));
    let families = listing.families(&heads)?;
    if !families.iter().map(|family| family.cursor.head).eq(heads) {
        return Err(Stale);
    }
    let mut result = Review::default();
    let mut rows = 0;
    for family in families {
        for work in family.works {
            for edition in work.instances {
                result.instances += 1;
                if result.instances > 60 {
                    return Err(TooLarge);
                }
                let view = catalog.instance(edition.id)?.ok_or(Stale)?;
                let head = view
                    .hub
                    .map_or(FamilyHead::Work(view.work), FamilyHead::Hub);
                if head != family.cursor.head
                    || view.work != work.id
                    || view.id != edition.id
                    || view.version != edition.version
                {
                    return Err(Stale);
                }
                rows += view.identifiers.len();
                if rows > 1_000 {
                    return Err(TooLarge);
                }
                for (index, (kind, value)) in view.identifiers.iter().enumerate() {
                    let issue = match kind {
                        IdentifierKind::Isbn => {
                            result.checked += 1;
                            if check_isbn(value) != IsbnCheck::Invalid {
                                continue;
                            }
                            Issue::Isbn(review_isbn(value))
                        }
                        IdentifierKind::Issn => {
                            result.checked += 1;
                            match review_issn(value) {
                                IssnReview::Clear => continue,
                                other => Issue::Issn(other),
                            }
                        }
                        _ => continue,
                    };
                    if result.findings.len() >= 100 {
                        return Err(TooLarge);
                    }
                    result.findings.push(Finding {
                        family: family.cursor.clone(),
                        title: view.title.chars().take(180).collect(),
                        instance: view.id,
                        version: view.version,
                        position: index + 1,
                        issue,
                    });
                }
            }
        }
    }
    Ok(result)
}

/// One operator transcription, bound to an exact Instance identifier for audit.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Correction {
    /// Operator who verified the publication.
    pub actor: crate::staff::StaffId,
    /// Edition under review.
    pub instance: InstanceId,
    /// Reviewed record version.
    pub version: i64,
    /// One-based position among all identifiers.
    pub position: usize,
    /// Identifier scheme, unchanged.
    pub kind: IdentifierKind,
    /// Exact stored symbols including separators.
    pub before: String,
    /// Verified value in catalog storage form.
    pub after: String,
    /// Exclusive deadline in Unix seconds.
    pub expires: i64,
}

/// Only supported checksum mismatches admit a transcription.
fn replacement(kind: IdentifierKind, before: &str, typed: &str) -> Option<String> {
    if typed.len() > 64 || !crate::editing::review_symbols(typed) {
        return None;
    }
    match kind {
        IdentifierKind::Isbn if review_isbn(before).is_some() => {}
        IdentifierKind::Issn if matches!(review_issn(before), IssnReview::Mismatch { .. }) => {}
        _ => return None,
    }
    let mut new = crate::catalog::NewIdentifier {
        kind,
        value: typed.to_owned(),
        qualifier: None,
    };
    // An invalid transcription cannot produce a comparison.
    crate::editing::normalize_identifier(&mut new).ok()?;
    (!matches!(new.value.as_str(), "0000-0000" | "0000000000")).then_some(new.value)
}

impl Correction {
    /// Prepare a comparison from a current edition and the operator's own transcription.
    #[must_use]
    pub fn prepare(
        view: &crate::catalog::InstanceView,
        position: usize,
        typed: &str,
        actor: crate::staff::StaffId,
        expires: i64,
    ) -> Option<Self> {
        let (kind, before) = view.identifiers.get(position.checked_sub(1)?)?;
        Some(Self {
            actor,
            instance: view.id,
            version: view.version,
            position,
            kind: *kind,
            after: replacement(*kind, before, typed)?,
            before: before.clone(),
            expires,
        })
    }

    /// Recheck the exact stored row and normalization inside the writer.
    #[must_use]
    pub fn matches(&self, row: &crate::catalog::NewIdentifier) -> bool {
        row.kind == self.kind
            && row.value == self.before
            && replacement(row.kind, &row.value, &self.after).as_ref() == Some(&self.after)
    }
}

/// Bound interactive comparisons and writer time per approval.
pub const MAX_CORRECTIONS: usize = 5;

/// Each edition gets one revision. The same operator and deadline cover the entire decision.
#[must_use]
pub fn valid_selection(changes: &[Correction]) -> bool {
    let Some(first) = changes.first() else {
        return false;
    };
    let mut seen = std::collections::BTreeSet::new();
    changes.len() <= MAX_CORRECTIONS
        && changes.iter().all(|change| {
            change.actor == first.actor
                && change.expires == first.expires
                && seen.insert(change.instance.0)
        })
}
