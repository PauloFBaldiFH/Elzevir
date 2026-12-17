// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only evidence for selected families (docs/specs/catalog/batch.md, `IA9a`).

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
