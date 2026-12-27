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
        Finders::StaffAndInside => 4,
        Finders::StaffAndInsideExempt => 5,
        Finders::Inside => 6,
    }
}

/// What a scope leaves out, read before the searcher it applies to
/// (docs/specs/catalog/opac-visibility.md, item 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seen {
    /// The staff see every Instance, each through its fuller document.
    Everything,
    /// A reader of the OPAC: the documents the index marks as not theirs, and the Instances
    /// the database hides from them whose change the index may not hold yet (item 27).
    Reader(OpacSight, Vec<u64>),
}

impl Seen {
    /// Whether the index alone decides, so counts kept by searcher generation still hold.
    pub(crate) fn index_decides(&self) -> bool {
        match self {
            Self::Everything => true,
            Self::Reader(_, pending) => pending.is_empty(),
        }
    }
}

/// The documents that are not for a reader who has this sight.
const fn left_out(sight: OpacSight) -> &'static [Finders] {
    use Finders::{
        Inside, Public, Staff, StaffAndExempt, StaffAndInside, StaffAndInsideExempt,
    };
    match sight {
        OpacSight::Public => &[
            Staff,
            StaffAndExempt,
            StaffAndInside,
            StaffAndInsideExempt,
            Inside,
        ],
        OpacSight::Exempt => &[Staff, Public, StaffAndInside, StaffAndInsideExempt, Inside],
        OpacSight::Inside => &[Staff, StaffAndExempt, StaffAndInsideExempt],
        OpacSight::InsideExempt => &[Staff, Public, Inside],
    }
}

/// The place of the counts of the whole catalog for `scope` among those kept.
pub(crate) const fn place_of(scope: SearchScope) -> usize {
    match scope {
        SearchScope::Public => 0,
        SearchScope::Exempt => 1,
        SearchScope::Staff => 2,
        SearchScope::Inside => 3,
        SearchScope::InsideExempt => 4,
    }
}

/// The documents that are not for the staff, who have a fuller one of the same Instance.
const REDUCED: [Finders; 2] = [Finders::Public, Finders::Inside];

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
        let sight = match scope {
            SearchScope::Staff => return Ok(Seen::Everything),
            SearchScope::Public => OpacSight::Public,
            SearchScope::Exempt => OpacSight::Exempt,
            SearchScope::Inside => OpacSight::Inside,
            SearchScope::InsideExempt => OpacSight::InsideExempt,
        };
        let Some(database) = &self.visibility else {
            return Ok(Seen::Reader(sight, Vec::new()));
        };
        let cursor = self.searchable.load(AtomicOrdering::Acquire);
        let hidden = database.hidden_after(cursor, sight)?;
        Ok(Seen::Reader(
            sight,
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
        let (sight, pending) = match seen {
            Seen::Reader(sight, pending) => (*sight, pending),
            Seen::Everything => {
                // Few catalogs have such documents; without any, the staff's searches keep
                // the plain query. A count that fails counts as some.
                let searcher = self.reader.searcher();
                let mut clauses: Vec<(Occur, Box<dyn Query>)> = REDUCED
                    .into_iter()
                    .filter(|finders| searcher.doc_freq(&of(*finders)).unwrap_or(1) > 0)
                    .map(without)
                    .collect();
                if clauses.is_empty() {
                    return query;
                }
                clauses.push((Occur::Must, query));
                return Box::new(BooleanQuery::new(clauses));
            }
        };
        let mut clauses: Vec<(Occur, Box<dyn Query>)> = vec![(Occur::Must, query)];
        clauses.extend(left_out(sight).iter().copied().map(without));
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
