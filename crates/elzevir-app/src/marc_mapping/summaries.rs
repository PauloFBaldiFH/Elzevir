// SPDX-License-Identifier: GPL-3.0-or-later
//! The summaries after the first (docs/specs/catalog/marc21-mapping.md, section 1.3). The
//! first `520` is the summary of the Work, a field of its own; each other one, content
//! advice aside, is a `bf:summary` statement, as in the Library of Congress conversion.

use elzevir_domain::statement::{Resource, Statement, Value};

use super::{DataField, Marc};

/// Whether a `520` is a summary: first indicator `4` is content advice, a note.
pub(super) const fn is_summary(indicators: [u8; 2]) -> bool {
    indicators[0] != b'4'
}

/// The summaries of the Work after the first, in record order.
pub(super) fn of_work(marc: &Marc<'_>) -> Vec<Statement> {
    marc.data(b"520")
        .filter(|field| is_summary(field.indicators))
        .skip(1)
        .filter_map(statement)
        .collect()
}

/// The statement one of those fields gives.
pub(super) fn statement(field: DataField<'_>) -> Option<Statement> {
    Some(Statement {
        property: "summary".to_owned(),
        value: Value::Resource(Resource {
            class: "Summary".to_owned(),
            label: Some(field.raw_joined(b"abc")?),
            statements: Vec::new(),
        }),
    })
}
