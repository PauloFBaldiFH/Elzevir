// SPDX-License-Identifier: GPL-3.0-or-later
//! The added entries of one edition: its publisher, printer, distributor and place of
//! publication (docs/specs/catalog/authorities.md, item 102).

use elzevir_marc::{Field, Record};

use super::{contribution_field, data_field, link_subfield};
use crate::catalog::{NewContribution, NewSubject};
use crate::marc_mapping::text;

/// The relator of a place of publication.
const PLACE_OF_PUBLICATION: &str = "pup";

/// The `700`, `710` or `711` of a contributor that is not a main entry.
pub(crate) fn added_entry(contribution: &NewContribution) -> Field {
    contribution_field(&NewContribution {
        primary: false,
        ..contribution.clone()
    })
}

/// The `751` of a place of publication.
pub(crate) fn place_entry(place: &NewSubject) -> Field {
    let mut subfields = vec![(b'a', place.heading.as_str())];
    subfields.extend(place.identifiers.iter().map(link_subfield));
    subfields.push((b'4', PLACE_OF_PUBLICATION));
    data_field(*b"751", *b"  ", &subfields)
}

/// Whether `record` already has an entry of the same name with the relators of `field`.
pub(crate) fn says_in(record: &Record, field: &Field) -> bool {
    let wanted = name_and_relators(field);
    record
        .fields
        .iter()
        .filter(|present| present.tag() == field.tag())
        .map(name_and_relators)
        .any(|(name, relators)| {
            name == wanted.0 && wanted.1.iter().all(|relator| relators.contains(relator))
        })
}

/// The name of an entry, without the punctuation at the end of its parts, and its `$4`.
fn name_and_relators(field: &Field) -> (Vec<String>, Vec<&[u8]>) {
    let Field::Data { subfields, .. } = field else {
        return (Vec::new(), Vec::new());
    };
    let name = subfields
        .iter()
        .filter(|subfield| subfield.code.is_ascii_alphabetic() && subfield.code != b'e')
        .filter_map(|subfield| text::clean(&subfield.value))
        .collect();
    let relators = subfields
        .iter()
        .filter(|subfield| subfield.code == b'4')
        .map(|subfield| subfield.value.as_slice())
        .collect();
    (name, relators)
}
