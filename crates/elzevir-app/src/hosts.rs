// SPDX-License-Identifier: GPL-3.0-or-later
//! Parts and host (docs/specs/catalog/parts-and-host.md): how a host entry of an Instance
//! looks among its statements, the control numbers that link it, and Koha's rule for
//! choosing the host a control number names.
//!
//! A host entry is a `bf:relation` of the Instance whose `bf:relationship` is `partof`
//! ("contained in") and whose `bf:associatedResource` is a `bf:Instance` described in
//! place (items 1 and 2). The link to a host of this catalog is not a statement: the store
//! derives it from the control numbers of the description (items 7, 8 and 11), so the
//! description, which MARC round-trips, is the only source.

use elzevir_domain::statement::{Resource, Statement, Value};

/// The `bf:relationship` of a host entry, from the LC relationship list.
pub const PART_OF: &str = "partof";

/// The `bf:relationship` of a part that a host names (`774`), "contains".
pub const HAS_PART: &str = "part";

/// The LC vocabulary of [`PART_OF`] and [`HAS_PART`].
pub const RELATIONSHIP_SCHEME: &str = "relationship";

/// Most host entries of one Instance (item 3).
pub const MAX_HOSTS: usize = 20;

/// The control number of a record (`001` with its agency in `003`), or one that a `773 $w`
/// names (items 7 and 8).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ControlNumber {
    /// The number, such as `616839804`.
    pub number: String,
    /// The agency that assigned it (MARC organization code), when known.
    pub agency: Option<String>,
}

impl ControlNumber {
    /// Reads a `$w`: `(AGENCY)NUMBER` or `NUMBER`, with spaces around either part ignored.
    /// `None` when no number is left.
    ///
    /// Koha: `Koha::Biblio::get_marc_host` (the `$w` pattern).
    #[must_use]
    pub fn parse(written: &str) -> Option<Self> {
        let written = written.trim();
        let (agency, number) = match written.strip_prefix('(').and_then(|r| r.split_once(')')) {
            Some((agency, number)) => (Some(agency.trim()).filter(|a| !a.is_empty()), number),
            None => (None, written),
        };
        let number = number.trim();
        (!number.is_empty()).then(|| Self {
            number: number.to_owned(),
            agency: agency.map(str::to_owned),
        })
    }

    /// As a `$w` writes it: `(AGENCY)NUMBER`, or the number alone.
    #[must_use]
    pub fn written(&self) -> String {
        match &self.agency {
            Some(agency) => format!("({agency}){}", self.number),
            None => self.number.clone(),
        }
    }

    /// The `bf:identifiedBy` of a described host: a `bf:Local` labelled with the number,
    /// its agency as the `bf:assigner`, as the record's own `001` is described.
    #[must_use]
    pub fn statement(&self) -> Statement {
        let statements = self
            .agency
            .iter()
            .map(|agency| Statement {
                property: "assigner".to_owned(),
                value: Value::Resource(Resource {
                    class: "Agent".to_owned(),
                    label: None,
                    statements: vec![Statement {
                        property: "code".to_owned(),
                        value: Value::Literal {
                            text: agency.clone(),
                            language: None,
                        },
                    }],
                }),
            })
            .collect();
        Statement {
            property: "identifiedBy".to_owned(),
            value: Value::Resource(Resource {
                class: "Local".to_owned(),
                label: Some(self.number.clone()),
                statements,
            }),
        }
    }

    /// The control number a `bf:Local` describes; `None` for any other resource.
    fn of_local(resource: &Resource) -> Option<Self> {
        if resource.class != "Local" {
            return None;
        }
        let number = resource.label.as_deref()?.trim();
        let agency = resource.statements.iter().find_map(|s| match &s.value {
            Value::Resource(agent) if s.property == "assigner" => {
                agent.statements.iter().find_map(|code| match &code.value {
                    Value::Literal { text, .. } if code.property == "code" => {
                        Some(text.trim().to_owned()).filter(|t| !t.is_empty())
                    }
                    _ => None,
                })
            }
            _ => None,
        });
        (!number.is_empty()).then(|| Self {
            number: number.to_owned(),
            agency,
        })
    }
}

/// The described host of `statement` when it is a host entry (item 2).
#[must_use]
pub fn described_host(statement: &Statement) -> Option<&Resource> {
    described(statement, PART_OF)
}

/// The described part of `statement` when it is a part a host names (item 12).
#[must_use]
pub fn described_part(statement: &Statement) -> Option<&Resource> {
    described(statement, HAS_PART)
}

/// The `bf:Instance` a relation of `relationship` describes.
fn described<'a>(statement: &'a Statement, relationship: &str) -> Option<&'a Resource> {
    let Value::Resource(relation) = &statement.value else {
        return None;
    };
    if statement.property != "relation" || relation.class != "Relation" {
        return None;
    }
    let wanted = relation.statements.iter().any(|s| {
        s.property == "relationship"
            && matches!(&s.value, Value::Concept { scheme, code }
                if scheme == RELATIONSHIP_SCHEME && code == relationship)
    });
    if !wanted {
        return None;
    }
    relation.statements.iter().find_map(|s| match &s.value {
        Value::Resource(host) if s.property == "associatedResource" && host.class == "Instance" => {
            Some(host)
        }
        _ => None,
    })
}

/// The control numbers each host entry of an Instance names, one list per entry, in the
/// order of its statements.
#[must_use]
pub fn host_keys(statements: &[Statement]) -> Vec<Vec<ControlNumber>> {
    statements
        .iter()
        .filter_map(described_host)
        .map(keys_of)
        .collect()
}

/// The control numbers each part a host names (`774`) gives, one list per part, in the
/// order of its statements (item 12).
#[must_use]
pub fn part_keys(statements: &[Statement]) -> Vec<Vec<ControlNumber>> {
    statements
        .iter()
        .filter_map(described_part)
        .map(keys_of)
        .collect()
}

/// The control numbers that identify a described Instance.
#[must_use]
pub fn keys_of(described: &Resource) -> Vec<ControlNumber> {
    described
        .statements
        .iter()
        .filter(|s| s.property == "identifiedBy")
        .filter_map(|s| match &s.value {
            Value::Resource(local) => ControlNumber::of_local(local),
            _ => None,
        })
        .collect()
}

/// The Instance's own control number: the `bf:Local` of its administrative metadata, which
/// the import reads from `001` and `003` (item 7).
#[must_use]
pub fn own_control_number(statements: &[Statement]) -> Option<ControlNumber> {
    statements
        .iter()
        .filter_map(|s| match &s.value {
            Value::Resource(admin) if s.property == "adminMetadata" => Some(admin),
            _ => None,
        })
        .flat_map(|admin| admin.statements.iter())
        .find_map(|s| match &s.value {
            Value::Resource(local) if s.property == "identifiedBy" => {
                ControlNumber::of_local(local)
            }
            _ => None,
        })
}

/// The host that `keys` name (item 8): for each key in order, the one record with that
/// number and agency, else the one record with that number whatever its agency; the first
/// key that finds exactly one wins. `find` gives at most two records for a number and, when
/// given, an agency.
///
/// Koha: `Koha::Biblio::get_marc_host` (the search by `Control-number` and its second try
/// without the agency).
///
/// # Errors
/// Whatever `find` returns.
pub fn resolve<E>(
    keys: &[ControlNumber],
    mut find: impl FnMut(&str, Option<&str>) -> Result<Vec<i64>, E>,
) -> Result<Option<i64>, E> {
    for key in keys {
        if let Some(agency) = key.agency.as_deref()
            && let [only] = find(&key.number, Some(agency))?.as_slice()
        {
            return Ok(Some(*only));
        }
        if let [only] = find(&key.number, None)?.as_slice() {
            return Ok(Some(*only));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(number: &str, agency: Option<&str>) -> ControlNumber {
        ControlNumber {
            number: number.to_owned(),
            agency: agency.map(str::to_owned),
        }
    }

    #[test]
    fn a_dollar_w_reads_with_or_without_its_agency() {
        assert_eq!(
            ControlNumber::parse("(XX-Ficticia)616"),
            Some(number("616", Some("XX-Ficticia")))
        );
        assert_eq!(
            ControlNumber::parse(" ( XX ) 616 "),
            Some(number("616", Some("XX")))
        );
        assert_eq!(ControlNumber::parse("616"), Some(number("616", None)));
        assert_eq!(ControlNumber::parse("()616"), Some(number("616", None)));
        assert_eq!(ControlNumber::parse("(XX)"), None);
        assert_eq!(ControlNumber::parse("  "), None);
        assert_eq!(number("616", Some("XX")).written(), "(XX)616");
        assert_eq!(number("616", None).written(), "616");
    }

    #[test]
    fn a_control_number_comes_back_from_its_statement() {
        for key in [number("1", Some("XX")), number("2", None)] {
            let Value::Resource(local) = key.statement().value else {
                panic!("a control number is a resource");
            };
            assert_eq!(ControlNumber::of_local(&local), Some(key));
        }
    }

    #[test]
    fn the_first_key_that_names_one_record_wins() {
        // Records: 10 is (A)1, 11 is (B)1, 12 is (A)2, 13 is 3 with no agency.
        let stored = [
            (10, "1", Some("A")),
            (11, "1", Some("B")),
            (12, "2", Some("A")),
            (13, "3", None),
        ];
        let find = |n: &str, a: Option<&str>| -> Result<Vec<i64>, ()> {
            Ok(stored
                .iter()
                .filter(|(_, number, agency)| *number == n && (a.is_none() || *agency == a))
                .map(|(id, _, _)| *id)
                .take(2)
                .collect())
        };
        let resolved = |keys: &[ControlNumber]| resolve(keys, find).unwrap();
        assert_eq!(resolved(&[number("1", Some("B"))]), Some(11));
        // "1" alone names two records: no host, as Koha's search with two hits.
        assert_eq!(resolved(&[number("1", None)]), None);
        // An unknown agency falls back to the number alone (Koha's second try).
        assert_eq!(resolved(&[number("2", Some("Z"))]), Some(12));
        assert_eq!(resolved(&[number("3", Some("Z"))]), Some(13));
        // The first key that finds nothing gives way to the next.
        assert_eq!(
            resolved(&[number("9", Some("A")), number("1", Some("A"))]),
            Some(10)
        );
        assert_eq!(resolved(&[]), None);
    }
}
