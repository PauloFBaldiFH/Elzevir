// SPDX-License-Identifier: GPL-3.0-or-later
//! The cancelled and wrong numbers of a record (`020 $z`, `022 $y` and `$z`;
//! docs/specs/catalog/cancelled-numbers.md), after the Library of Congress conversions
//! (`marc2bibframe2`: `ConvSpec-010-048.xsl`; `bibframe2marc`: `02-010-048.xml`).
//!
//! Each becomes a `bf:identifiedBy` of the Instance, a `bf:Isbn` or `bf:Issn` labelled with
//! the number as written and with a `bf:status` of the `mstatus` list. They are statements
//! and never identifiers: a number that is wrong names no publication, and must not match,
//! print or cover as one.

use elzevir_domain::catalog::IdentifierKind;
use elzevir_domain::statement::{Description, Resource, Statement, Value};

use super::{Marc, text};

/// Where each number is: the tag, the subfield, the kind and the code of its status.
const PLACES: [([u8; 3], u8, IdentifierKind, &str); 3] = [
    (*b"020", b'z', IdentifierKind::Isbn, "cancinv"),
    (*b"022", b'y', IdentifierKind::Issn, "incorrect"),
    (*b"022", b'z', IdentifierKind::Issn, "cancinv"),
];

/// The statement that the subfield `code` of a field `tag` gives; `None` for any other
/// subfield and for one without a value.
pub(super) fn of_subfield(tag: [u8; 3], code: u8, value: &[u8]) -> Option<Statement> {
    let (_, _, kind, status) = PLACES
        .iter()
        .find(|(of, at, ..)| *of == tag && *at == code)?;
    Some(Statement {
        property: "identifiedBy".to_owned(),
        value: Value::Resource(Resource {
            class: kind.bibframe_class().to_owned(),
            label: Some(text::trimmed(value)?),
            statements: vec![Statement {
                property: "status".to_owned(),
                value: Value::Concept {
                    scheme: "mstatus".to_owned(),
                    code: (*status).to_owned(),
                },
            }],
        }),
    })
}

/// The statements of the Instance, in record order.
pub(super) fn of_instance(marc: &Marc<'_>) -> Vec<Statement> {
    marc.data_in(&[b"020", b"022"])
        .flat_map(|(tag, field)| {
            (field.subfields.iter())
                .filter_map(|subfield| of_subfield(*tag, subfield.code, &subfield.value))
        })
        .collect()
}

/// The number a statement says is cancelled or wrong, with the tag and the subfield it is
/// written in; `None` for any other statement.
pub(super) fn place_of(statement: &Statement) -> Option<([u8; 3], u8, &str)> {
    let Value::Resource(number) = &statement.value else {
        return None;
    };
    if statement.property != "identifiedBy" {
        return None;
    }
    let status = number.statements.iter().find_map(|s| match &s.value {
        Value::Concept { scheme, code } if s.property == "status" && scheme == "mstatus" => {
            Some(code.as_str())
        }
        _ => None,
    })?;
    let (tag, code, ..) = PLACES
        .iter()
        .find(|(_, _, kind, of)| kind.bibframe_class() == number.class && *of == status)?;
    Some((*tag, *code, number.label.as_deref()?))
}

/// The cancelled and wrong numbers of an Instance, in order, as written.
#[must_use]
pub fn cancelled_numbers(instance: &Description) -> Vec<(IdentifierKind, String)> {
    instance
        .statements
        .iter()
        .filter_map(place_of)
        .map(|(tag, _, number)| {
            let kind = if tag == *b"020" {
                IdentifierKind::Isbn
            } else {
                IdentifierKind::Issn
            };
            (kind, number.to_owned())
        })
        .collect()
}
