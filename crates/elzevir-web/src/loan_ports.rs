// SPDX-License-Identifier: GPL-3.0-or-later
//! What patrons say about their loans: the notes they write
//! (docs/specs/circulation/loan-notes.md) and the books they say they returned
//! (docs/specs/circulation/return-claims.md).

use std::sync::Arc;

use elzevir_app::loan_notes::LoanNotes;
use elzevir_app::return_claims::ReturnClaimReader;

use crate::AppState;

/// The connections to what patrons say about their loans.
#[derive(Clone, Default)]
pub(crate) struct LoanPorts {
    /// The notes patrons write.
    pub notes: Option<Arc<dyn LoanNotes>>,
    /// What patrons say they already returned.
    pub claims: Option<Arc<dyn ReturnClaimReader>>,
}

impl AppState {
    /// Connects the notes patrons write about their loans. Without them the account offers
    /// none and the staff list answers 404.
    #[must_use]
    pub fn with_loan_notes(mut self, notes: Arc<dyn LoanNotes>) -> Self {
        self.loan_words.notes = Some(notes);
        self
    }

    /// Lets the staff hear what patrons say they already returned. Without them the pages
    /// answer 404.
    #[must_use]
    pub fn with_return_claims(mut self, claims: Arc<dyn ReturnClaimReader>) -> Self {
        self.loan_words.claims = Some(claims);
        self
    }
}
