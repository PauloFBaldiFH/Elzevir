// SPDX-License-Identifier: GPL-3.0-or-later
//! What a MARC 21 export says of the authorities of one edition: its publisher, printer and
//! distributor, and its places of publication (docs/specs/catalog/authorities.md, items 102
//! and 103). `264` has no `$0`, so each goes in an added entry with its relator.

use elzevir_marc::{Field, Record};

use super::StoredRecord;
use crate::catalog::{NewContribution, NewSubject};
use crate::marc_mapping::{added_entry, insert_in_tag_order, place_entry, says_in};

/// The relators of who publishes, prints and distributes: what a `710` can say of an edition
/// and no one takes for an author.
const OF_THE_IMPRINT: [&str; 3] = ["pbl", "prt", "dst"];

/// The links that go, in order.
#[derive(Debug, Clone, Default)]
pub(super) struct EditionLinks {
    contributions: Vec<NewContribution>,
    places: Vec<NewSubject>,
}

/// Whether `contribution` goes out with its edition.
pub(super) fn goes(contribution: &NewContribution) -> bool {
    contribution
        .role
        .as_deref()
        .is_some_and(|role| OF_THE_IMPRINT.contains(&role))
}

impl EditionLinks {
    pub(super) fn of(stored: &StoredRecord) -> Self {
        Self {
            contributions: stored
                .edition_contributions
                .iter()
                .filter(|contribution| goes(contribution))
                .cloned()
                .collect(),
            places: stored.edition_places.clone(),
        }
    }

    pub(super) const fn is_empty(&self) -> bool {
        self.contributions.is_empty() && self.places.is_empty()
    }

    /// Adds the fields, but for those the record came with.
    pub(super) fn place(&self, record: &mut Record) {
        let fields: Vec<Field> = self
            .contributions
            .iter()
            .map(added_entry)
            .chain(self.places.iter().map(place_entry))
            .filter(|field| !says_in(record, field))
            .collect();
        insert_in_tag_order(record, fields);
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{AgentKind, AuthorityLinkKind, SubjectKind};
    use elzevir_marc::{Field, Record};

    use super::EditionLinks;
    use crate::catalog::{AuthorityLink, NewContribution, NewSubject};

    /// What the recording sent to Koha, by field.
    const RECORDING: &str = include_str!("../../tests/data/koha-edition-links-oracle.tsv");

    fn link(value: &str) -> Vec<AuthorityLink> {
        vec![AuthorityLink {
            kind: AuthorityLinkKind::AuthorityRecord,
            value: value.to_owned(),
        }]
    }

    fn links() -> EditionLinks {
        EditionLinks {
            contributions: vec![NewContribution {
                kind: AgentKind::Organization,
                heading: "Companhia do Exemplo Ficticia".into(),
                role: Some("pbl".into()),
                role_term: None,
                primary: false,
                name_parts: Vec::new(),
                identifiers: link("(XX-Ex)n1"),
                authority: None,
            }],
            places: vec![NewSubject {
                kind: SubjectKind::Place,
                heading: "Exemplopolis Ficticia (XX)".into(),
                thesaurus: None,
                uncontrolled: false,
                subdivisions: Vec::new(),
                name_parts: Vec::new(),
                identifiers: link("(XX-Ex)sh1"),
                authority: None,
            }],
        }
    }

    fn written(field: &Field) -> String {
        let Field::Data {
            tag,
            indicators,
            subfields,
        } = field
        else {
            panic!("a data field");
        };
        let of = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace(' ', "_");
        let mut line = format!("{}\t{}", of(tag.as_bytes()), of(indicators));
        for subfield in subfields {
            line.push_str(" $");
            line.push(char::from(subfield.code));
            line.push(' ');
            line.push_str(&String::from_utf8_lossy(&subfield.value));
        }
        line
    }

    #[test]
    fn the_fields_are_the_ones_the_recording_gave_to_koha() {
        let mut record = Record {
            leader: *b"00000nam a2200000 i 4500",
            fields: Vec::new(),
        };
        links().place(&mut record);
        assert_eq!(record.fields.len(), 2);
        for field in &record.fields {
            let line = written(field);
            assert!(RECORDING.contains(&format!("\t{line}\t")), "{line}");
        }
    }

    #[test]
    fn a_field_the_record_came_with_is_not_written_twice() {
        let mut record = Record {
            leader: *b"00000nam a2200000 i 4500",
            fields: Vec::new(),
        };
        links().place(&mut record);
        let once = record.clone();
        links().place(&mut record);
        assert_eq!(record.fields, once.fields);
    }
}
