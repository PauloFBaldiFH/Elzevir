// SPDX-License-Identifier: GPL-3.0-or-later
//! Which documents each scope finds (docs/specs/catalog/opac-visibility.md, items 7, 12,
//! 13 and 27).

use std::sync::atomic::Ordering as AtomicOrdering;

use elzevir_app::opac_rules::OpacSight;
use elzevir_app::search::{Finders, SearchError, SearchScope};
use tantivy::Term;
use tantivy::query::{BooleanQuery, Occur, Query, TermQuery, TermSetQuery};
use tantivy::schema::IndexRecordOption;

use crate::{TantivyIndex, id};

/// Who finds a document, in the field `opac_hidden` (docs/specs/catalog/
/// opac-visibility.md, items 7 and 12).
pub(crate) const fn audience(finders: Finders) -> u64 {
    match finders {
        Finders::Everyone => 0,
        Finders::Staff => 1,
        Finders::Public => 2,
        Finders::StaffAndExempt => 3,
    }
}

/// What a scope leaves out, read before the searcher it applies to
/// (docs/specs/catalog/opac-visibility.md, item 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seen {
    /// The staff see every Instance, each through its fuller document.
    Everything,
    /// The public: the documents the index marks hidden, and the Instances the database
    /// hides whose change the index may not hold yet.
    Public(Vec<u64>),
    /// A patron the rules do not hold for: the same, for the Instances hidden by their own
    /// flag (item 27).
    Exempt(Vec<u64>),
}

impl Seen {
    /// Whether the index alone decides, so counts kept by searcher generation still hold.
    pub(crate) fn index_decides(&self) -> bool {
        match self {
            Self::Everything => true,
            Self::Public(pending) | Self::Exempt(pending) => pending.is_empty(),
        }
    }
}

impl TantivyIndex {
    /// What `scope` leaves out (docs/specs/catalog/opac-visibility.md, item 7). Read it
    /// **before** the searcher it applies to: the searcher then holds at least the
    /// changes up to the cursor the database was asked from.
    ///
    /// # Errors
    ///
    /// When the database cannot be read: the public sees nothing rather than a record the
    /// staff hid.
    pub(crate) fn seen(&self, scope: SearchScope) -> Result<Seen, SearchError> {
        let (sight, seen): (_, fn(Vec<u64>) -> Seen) = match scope {
            SearchScope::Staff => return Ok(Seen::Everything),
            SearchScope::Public => (OpacSight::Public, Seen::Public),
            SearchScope::Exempt => (OpacSight::Exempt, Seen::Exempt),
        };
        let Some(database) = &self.visibility else {
            return Ok(seen(Vec::new()));
        };
        let cursor = self.searchable.load(AtomicOrdering::Acquire);
        let hidden = database.hidden_after(cursor, sight)?;
        Ok(seen(
            hidden.into_iter().map(|instance| id(instance.0)).collect(),
        ))
    }

    /// `query` over the documents that `seen` finds.
    pub(crate) fn scoped(&self, query: Box<dyn Query>, seen: &Seen) -> Box<dyn Query> {
        let of = |finders| Term::from_field_u64(self.fields.opac_hidden, audience(finders));
        let without = |finders| -> (Occur, Box<dyn Query>) {
            let term = TermQuery::new(of(finders), IndexRecordOption::Basic);
            (Occur::MustNot, Box::new(term))
        };
        let (pending, other) = match seen {
            Seen::Public(pending) => (pending, Finders::StaffAndExempt),
            Seen::Exempt(pending) => (pending, Finders::Public),
            Seen::Everything => {
                // Few catalogs have such documents; without any, the staff's searches keep
                // the plain query. A count that fails counts as some.
                let public_only = self
                    .reader
                    .searcher()
                    .doc_freq(&of(Finders::Public))
                    .unwrap_or(1);
                if public_only == 0 {
                    return query;
                }
                return Box::new(BooleanQuery::new(vec![
                    (Occur::Must, query),
                    without(Finders::Public),
                ]));
            }
        };
        let mut clauses: Vec<(Occur, Box<dyn Query>)> = vec![
            (Occur::Must, query),
            without(Finders::Staff),
            without(other),
        ];
        if !pending.is_empty() {
            let pending = TermSetQuery::new(
                pending
                    .iter()
                    .map(|&instance| Term::from_field_u64(self.fields.instance, instance)),
            );
            clauses.push((Occur::MustNot, Box::new(pending)));
        }
        Box::new(BooleanQuery::new(clauses))
    }
}
