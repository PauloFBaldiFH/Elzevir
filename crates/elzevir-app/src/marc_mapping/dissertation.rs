// SPDX-License-Identifier: GPL-3.0-or-later
//! The thesis note, `502`, as `bf:dissertation` of the Work
//! (docs/specs/catalog/thesis.md), after the Library of Congress conversion
//! (`ConvSpec-5XX`): the note in words is the label, and the degree, the institution, the
//! year, other information and the identifier are statements.

use elzevir_domain::statement::{Resource, Statement, Value};

use super::titles::Owner;
use super::{DataField, Marc, text};

/// The only field of a thesis.
pub(super) const TAGS: [&[u8; 3]; 1] = [b"502"];

/// The theses of the Work, in record order.
pub(super) fn of_work(marc: &Marc<'_>) -> Vec<Statement> {
    marc.data(b"502")
        .filter_map(|field| of_field(*b"502", field))
        .map(|(_, statement)| statement)
        .collect()
}

/// The thesis one `502` gives; `None` when it says nothing.
pub(super) fn of_field(_: [u8; 3], field: DataField<'_>) -> Option<(Owner, Statement)> {
    let literal = |property: &str, code: u8| {
        field.text(code).map(|text| Statement {
            property: property.to_owned(),
            value: Value::Literal {
                text,
                language: None,
            },
        })
    };
    let labelled = |property: &str, class: &str, label: String| Statement {
        property: property.to_owned(),
        value: Value::Resource(Resource {
            class: class.to_owned(),
            label: Some(label),
            statements: Vec::new(),
        }),
    };
    let mut statements = Vec::new();
    statements.extend(literal("degree", b'b'));
    statements
        .extend((field.text(b'c')).map(|name| labelled("grantingInstitution", "Agent", name)));
    statements.extend(literal("date", b'd'));
    statements.extend(
        (field.values(b'g').filter_map(text::trimmed)).map(|note| labelled("note", "Note", note)),
    );
    statements.extend(
        (field.values(b'o').filter_map(text::trimmed))
            .map(|number| labelled("identifiedBy", "DissertationIdentifier", number)),
    );
    let label = field.raw(b'a');
    if label.is_none() && statements.is_empty() {
        return None;
    }
    let thesis = Resource {
        class: "Dissertation".to_owned(),
        label,
        statements,
    };
    Some((
        Owner::Work,
        Statement {
            property: "dissertation".to_owned(),
            value: Value::Resource(thesis),
        },
    ))
}
