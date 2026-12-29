// SPDX-License-Identifier: GPL-3.0-or-later
//! Parts and host (docs/specs/catalog/parts-and-host.md): how a host entry of an Instance
//! looks among its statements, the control numbers that link it, and the rule that chooses
//! the host a control number names.
//!
//! A host entry is a `bf:relation` of the Instance whose `bf:relationship` is `partof`
//! ("contained in") and whose `bf:associatedResource` is a `bf:Instance` described in
//! place (items 1 and 2). The link to a host of this catalog is not a statement: the store
//! derives it from the control numbers of the description (items 7, 8 and 11), so the
//! description, which MARC round-trips, is the only source.

use elzevir_domain::statement::{Resource, Statement, Value};

use crate::listing::sort_key;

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

/// How the title an entry gives the record it names agrees with that record's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleFit {
    /// The entry gives no title.
    Unsaid,
    /// The two are the same, or one begins with the other.
    Same,
    /// They have a word in common, whole or abbreviated (`Rev.` and `Revista`).
    Near,
    /// They have none.
    Other,
}

/// Compares the title an entry gives with the one of the record its number found.
#[must_use]
pub fn title_fit(said: Option<&str>, stored: &str) -> TitleFit {
    let Some(said) = said.map(sort_key).filter(|said| !said.is_empty()) else {
        return TitleFit::Unsaid;
    };
    let stored = sort_key(stored);
    let begins = |whole: &str, start: &str| {
        whole
            .strip_prefix(start)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    if begins(&said, &stored) || begins(&stored, &said) {
        return TitleFit::Same;
    }
    let words = |title: &str| -> Vec<String> {
        title
            .split(' ')
            .filter(|word| word.chars().count() > 2)
            .map(str::to_owned)
            .collect()
    };
    let near = words(&said).iter().any(|one| {
        words(&stored)
            .iter()
            .any(|other| one.starts_with(other.as_str()) || other.starts_with(one.as_str()))
    });
    if near {
        TitleFit::Near
    } else {
        TitleFit::Other
    }
}

/// The host that `keys` name (item 8); the first key that names one record wins. A key with
/// an agency names the record with that number and that agency, or the one with that number
/// and no agency when the agency is `own`, the library's. A key without one names a record
/// that has none or has `own`, unless `fit` says that the titles differ; any other record of
/// that number only when the titles are the same. While the library has no code (`own` is
/// empty), any agency may be its own: a key without one names the record of any agency
/// unless the titles differ, and a key with one a record that has none when the titles are
/// the same. `find` gives at most two records for a number and, when given, an agency,
/// empty for a record that has none.
///
/// Koha: `Koha::Biblio::get_marc_host`, which takes a `$w` with the library's own code or
/// with none, and drops only its own code to search again.
///
/// # Errors
/// Whatever `find` or `fit` returns.
pub fn resolve<E>(
    keys: &[ControlNumber],
    own: &str,
    mut find: impl FnMut(&str, Option<&str>) -> Result<Vec<i64>, E>,
    mut fit: impl FnMut(i64) -> Result<TitleFit, E>,
) -> Result<Option<i64>, E> {
    let own_code = Some(own).filter(|own| !own.is_empty());
    for key in keys {
        if let Some(agency) = key.agency.as_deref() {
            if let [only] = find(&key.number, Some(agency))?.as_slice() {
                return Ok(Some(*only));
            }
            if (own_code.is_none() || own_code == Some(agency))
                && let [only] = find(&key.number, Some(""))?.as_slice()
                && (own_code.is_some() || fit(*only)? == TitleFit::Same)
            {
                return Ok(Some(*only));
            }
            continue;
        }
        for agency in [Some(""), own_code].into_iter().flatten() {
            if let [only] = find(&key.number, Some(agency))?.as_slice()
                && fit(*only)? != TitleFit::Other
            {
                return Ok(Some(*only));
            }
        }
        if let [only] = find(&key.number, None)?.as_slice() {
            let fit = fit(*only)?;
            if fit == TitleFit::Same || (own_code.is_none() && fit != TitleFit::Other) {
                return Ok(Some(*only));
            }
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
    fn a_number_names_a_record_of_its_own_agency_only() {
        // Records: 10 is (A)1, 11 is (B)1, 12 is (A)2, 13 is 3 with no agency, 14 is (OWN)4.
        let stored = [
            (10, "1", "A"),
            (11, "1", "B"),
            (12, "2", "A"),
            (13, "3", ""),
            (14, "4", "OWN"),
        ];
        let find = |n: &str, a: Option<&str>| -> Result<Vec<i64>, ()> {
            Ok(stored
                .iter()
                .filter(|(_, number, agency)| *number == n && a.is_none_or(|a| a == *agency))
                .map(|(id, _, _)| *id)
                .take(2)
                .collect())
        };
        let resolved = |keys: &[ControlNumber], titles: TitleFit| {
            resolve(keys, "OWN", find, |_| Ok(titles)).unwrap()
        };
        let without_code = |keys: &[ControlNumber], titles: TitleFit| {
            resolve(keys, "", find, |_| Ok(titles)).unwrap()
        };
        let any = TitleFit::Unsaid;
        assert_eq!(resolved(&[number("1", Some("B"))], any), Some(11));
        // Another catalog's number is not the number here, whatever the titles.
        assert_eq!(resolved(&[number("2", Some("Z"))], TitleFit::Same), None);
        assert_eq!(resolved(&[number("3", Some("Z"))], TitleFit::Same), None);
        // The library's own code is the same as none, both ways.
        assert_eq!(resolved(&[number("3", Some("OWN"))], any), Some(13));
        assert_eq!(resolved(&[number("4", None)], any), Some(14));
        // Without an agency, a record from elsewhere needs the same title, and one from here
        // a title that is not another.
        assert_eq!(resolved(&[number("2", None)], any), None);
        assert_eq!(resolved(&[number("2", None)], TitleFit::Near), None);
        assert_eq!(resolved(&[number("2", None)], TitleFit::Same), Some(12));
        assert_eq!(resolved(&[number("3", None)], TitleFit::Near), Some(13));
        assert_eq!(resolved(&[number("3", None)], TitleFit::Other), None);
        // While the library has no code, any agency may be its own, but not by the number alone
        // when the titles say otherwise.
        assert_eq!(without_code(&[number("2", None)], any), Some(12));
        assert_eq!(without_code(&[number("2", None)], TitleFit::Other), None);
        assert_eq!(
            without_code(&[number("2", Some("Z"))], TitleFit::Same),
            None
        );
        assert_eq!(without_code(&[number("3", Some("Z"))], any), None);
        assert_eq!(
            without_code(&[number("3", Some("Z"))], TitleFit::Same),
            Some(13)
        );
        // "1" alone names two records: no host, as Koha's search with two hits.
        assert_eq!(resolved(&[number("1", None)], TitleFit::Same), None);
        // The first key that finds nothing gives way to the next.
        assert_eq!(
            resolved(&[number("9", Some("A")), number("1", Some("A"))], any),
            Some(10)
        );
        assert_eq!(resolved(&[], any), None);
    }

    #[test]
    fn titles_agree_whole_abbreviated_or_not_at_all() {
        let fit = |said: &str, stored: &str| title_fit(Some(said), stored);
        assert_eq!(
            fit("Revista de História.", "Revista de história"),
            TitleFit::Same
        );
        assert_eq!(
            fit("Revista de história", "Revista de história (USP)"),
            TitleFit::Same
        );
        assert_eq!(fit("Rev. hist.", "Revista de história"), TitleFit::Near);
        assert_eq!(
            fit("Revista de história", "Culinária paranaense"),
            TitleFit::Other
        );
        assert_eq!(title_fit(None, "Culinária"), TitleFit::Unsaid);
        assert_eq!(title_fit(Some(" . "), "Culinária"), TitleFit::Unsaid);
    }
}
