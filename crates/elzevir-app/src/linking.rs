// SPDX-License-Identifier: GPL-3.0-or-later
//! The linking entries of a record as relations to other records of the catalog, and the
//! chain of a resource that changed its title: what came before it and what came after
//! (docs/specs/catalog/linking-entries.md, items 3, 12 and 13 to 18).
//!
//! The description is the only source. The numbers it gives the other resource are indexed
//! by the store, and what they name is found each time it is read, so nothing has to be
//! linked again when a record arrives, leaves or comes back.

use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use elzevir_domain::statement::{Description, Resource, Statement, Value};

use crate::catalog::CatalogReadError;
use crate::host_view::{DescribedHost, LinkedInstance, ShownHost};
use crate::hosts::{ControlNumber, RELATIONSHIP_SCHEME, keys_of};
use crate::matching::{MatchKey, identifier_key};

/// What a resource says of an earlier one, in the order of the second indicator of `780`.
pub const EARLIER: [&str; 8] = [
    "continuationof",
    "continuedinpart",
    "replacementof",
    "replacementinpartof",
    "mergerof",
    "absorptionof",
    "absorptioninpartof",
    "separatedfrom",
];

/// An earlier resource, with no more said.
pub const PRECEDED_BY: &str = "precededby";

/// What a resource says of a later one, in the order of the second indicator of `785`.
pub const LATER: [&str; 8] = [
    "continuedby",
    "continuedinpartby",
    "replacedby",
    "replacedinpartby",
    "absorbedby",
    "absorbedinpartby",
    "splitinto",
    "mergedtoform",
];

/// A later resource, with no more said.
pub const SUCCEEDED_BY: &str = "succeededby";

/// The relationships a linking entry says and the one the other record would say of this
/// (item 15). Hosts, parts and series have specifications of their own.
const INVERSES: [(&str, &str); 25] = [
    ("continuationof", "continuedby"),
    ("continuedinpart", "continuedinpartby"),
    ("replacementof", "replacedby"),
    ("replacementinpartof", "replacedinpartby"),
    ("mergerof", "mergedtoform"),
    ("absorptionof", "absorbedby"),
    ("absorptioninpartof", "absorbedinpartby"),
    ("separatedfrom", "splitinto"),
    (PRECEDED_BY, SUCCEEDED_BY),
    ("continuedby", "continuationof"),
    ("continuedinpartby", "continuedinpart"),
    ("replacedby", "replacementof"),
    ("replacedinpartby", "replacementinpartof"),
    ("mergedtoform", "mergerof"),
    ("absorbedby", "absorptionof"),
    ("absorbedinpartby", "absorptioninpartof"),
    ("splitinto", "separatedfrom"),
    (SUCCEEDED_BY, PRECEDED_BY),
    ("translationof", "translatedas"),
    ("translatedas", "translationof"),
    ("supplement", "supplementto"),
    ("supplementto", "supplement"),
    ("otherphysicalformat", "otherphysicalformat"),
    ("issuedwith", "issuedwith"),
    ("otheredition", "otheredition"),
];

/// The relationships that say no more the other way round than that there is one.
const PLAIN: [&str; 2] = [RELATED, "datasource"];

/// A related Work, with no more said.
const RELATED: &str = "relatedwork";

/// Every relationship a linking entry says, the changes of title first.
pub fn relationships() -> impl Iterator<Item = &'static str> {
    INVERSES.iter().map(|(one, _)| *one).chain(PLAIN)
}

/// The relationship of a stored name.
#[must_use]
pub fn relationship_of(name: &str) -> Option<&'static str> {
    relationships().find(|known| *known == name)
}

/// Most titles a chain shows (item 17).
pub const MAX_CHAIN: usize = 100;

/// Where the other resource stands in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    /// It came before.
    Earlier,
    /// It came after.
    Later,
}

/// Where the resource that `relationship` names stands; `None` when the relationship says
/// nothing of time.
#[must_use]
pub fn side(relationship: &str) -> Option<Side> {
    if EARLIER.contains(&relationship) || relationship == PRECEDED_BY {
        Some(Side::Earlier)
    } else if LATER.contains(&relationship) || relationship == SUCCEEDED_BY {
        Some(Side::Later)
    } else {
        None
    }
}

/// The relationship the other record has to this one when this one says `relationship`.
#[must_use]
pub fn inverse(relationship: &str) -> &'static str {
    INVERSES
        .iter()
        .find(|(one, _)| *one == relationship)
        .map_or(RELATED, |(_, other)| *other)
}

/// A number by which an entry names the other resource (item 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkKey {
    /// The control number of its record (`$w`).
    Control(ControlNumber),
    /// Its ISSN or ISBN, as records are matched by it.
    Identifier(MatchKey),
}

/// One linking entry of an entity, in the order of its statements: the index numbers them
/// so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkEntry {
    /// The LC relationship.
    pub relationship: &'static str,
    /// The entry's own words for it (`$i`).
    pub text: Option<String>,
    /// The related parts (`$g`), joined with "; ".
    pub place: Option<String>,
    /// The other resource as the entry describes it.
    pub described: DescribedHost,
    /// The numbers that name it, control numbers first.
    pub keys: Vec<LinkKey>,
}

/// The linking entries among `statements`, those of a Work or of an Instance.
#[must_use]
pub fn link_entries(statements: &[Statement]) -> Vec<LinkEntry> {
    statements
        .iter()
        .filter(|statement| statement.property == "relation")
        .filter_map(|statement| match &statement.value {
            Value::Resource(relation) => entry_of(relation),
            _ => None,
        })
        .collect()
}

/// Whether `statement` is a linking entry, which the screens show as a line of its own.
#[must_use]
pub fn is_link(statement: &Statement) -> bool {
    !link_entries(std::slice::from_ref(statement)).is_empty()
}

fn entry_of(relation: &Resource) -> Option<LinkEntry> {
    let relationship = relation.statements.iter().find_map(|s| match &s.value {
        Value::Concept { scheme, code }
            if s.property == "relationship" && scheme == RELATIONSHIP_SCHEME =>
        {
            relationship_of(code)
        }
        _ => None,
    })?;
    let other = resources(relation, "associatedResource").next()?;
    let places: Vec<&str> = literals(relation, "part").collect();
    Some(LinkEntry {
        relationship,
        text: resources(relation, "note").find_map(|note| note.label.clone()),
        place: (!places.is_empty()).then(|| places.join("; ")),
        described: describe(other),
        keys: keys(other),
    })
}

/// The other resource and the Instance a described Work has: a title and an author are on
/// the first, the publication and the numbers on either.
fn levels(other: &Resource) -> impl Iterator<Item = &Resource> {
    std::iter::once(other).chain(resources(other, "hasInstance"))
}

fn describe(other: &Resource) -> DescribedHost {
    let author = resources(other, "contribution")
        .flat_map(|contribution| resources(contribution, "agent"))
        .find_map(|agent| agent.label.clone())
        .or_else(|| {
            literals(other, "responsibilityStatement")
                .next()
                .map(str::to_owned)
        });
    DescribedHost {
        title: resources(other, "title")
            .flat_map(|title| literals(title, "mainTitle"))
            .next()
            .map(str::to_owned),
        author,
        publication: levels(other)
            .flat_map(|level| literals(level, "provisionActivityStatement"))
            .next()
            .map(str::to_owned),
        numbers: control_numbers(other)
            .iter()
            .map(ControlNumber::written)
            .chain(["Issn", "Isbn"].into_iter().flat_map(|class| {
                levels(other)
                    .flat_map(|level| resources(level, "identifiedBy"))
                    .filter(move |identifier| identifier.class == class)
                    .filter_map(|identifier| identifier.label.clone())
            }))
            .collect(),
    }
}

/// The control numbers of a described resource. One written whole in the label, agency
/// included, is read as `$w` is.
fn control_numbers(other: &Resource) -> Vec<ControlNumber> {
    levels(other)
        .flat_map(keys_of)
        .filter_map(|key| match key.agency {
            Some(_) => Some(key),
            None => ControlNumber::parse(&key.number),
        })
        .collect()
}

fn keys(other: &Resource) -> Vec<LinkKey> {
    let mut found: Vec<LinkKey> = control_numbers(other)
        .into_iter()
        .map(LinkKey::Control)
        .collect();
    for (class, kind) in [
        ("Issn", IdentifierKind::Issn),
        ("Isbn", IdentifierKind::Isbn),
    ] {
        found.extend(
            levels(other)
                .flat_map(|level| resources(level, "identifiedBy"))
                .filter(|identifier| identifier.class == class)
                .filter_map(|identifier| identifier_key(kind, identifier.label.as_deref()?))
                .map(LinkKey::Identifier),
        );
    }
    found
}

/// A relation to another resource, as a record of the catalog or only described.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The LC relationship, seen from the record it is listed with.
    pub relationship: &'static str,
    /// The entry's own words for it, when this record says it.
    pub text: Option<String>,
    /// The related parts.
    pub place: Option<String>,
    /// The other resource.
    pub other: ShownHost,
}

/// The links of a record, by the entity that has them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordLinks {
    /// Its Work's.
    pub work: Vec<Link>,
    /// Its own.
    pub instance: Vec<Link>,
}

/// One title of a chain (item 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainTitle {
    /// Before or after the record the chain was asked for; `None` for the record itself.
    pub side: Option<Side>,
    /// What the title nearer to that record says of this one; `None` for the record itself.
    pub relationship: Option<&'static str>,
    /// The title.
    pub other: ShownHost,
}

/// Port: reads the linking entries as links. The store implements it.
pub trait LinkReader: Send + Sync {
    /// The links of `instance` and of its Work: those the record says, then those other
    /// records say of it (item 15).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn links_of(&self, instance: InstanceId) -> Result<RecordLinks, CatalogReadError>;

    /// The titles before and after `instance`, the earliest first and itself among them;
    /// empty when it never changed its title or there is no such Instance.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn chain_of(&self, instance: InstanceId) -> Result<Vec<ChainTitle>, CatalogReadError>;
}

/// `other` as the OPAC names it: a record hidden from it, by its title alone, as text.
#[must_use]
pub fn public(other: ShownHost) -> ShownHost {
    match other {
        ShownHost::Linked(LinkedInstance {
            title,
            opac_hidden: true,
            ..
        }) => ShownHost::Described(DescribedHost {
            title: Some(title),
            ..DescribedHost::default()
        }),
        shown => shown,
    }
}

/// What a relation says of a resource whose title is looked for when this Work is wanted: the
/// original of a translation and its translations, another edition, a work it has inside and
/// one it is related to.
const LOOKED_FOR: [&str; 5] = [
    "translationof",
    "translatedas",
    "otheredition",
    "part",
    RELATED,
];

/// The titles of the resources that come before and after the Work, in order, for search:
/// a title it no longer has still finds it.
#[must_use]
pub fn chain_titles(work: &Description) -> Vec<String> {
    related_titles(work, |code| side(code).is_some())
}

/// The titles of the Work's original, translations, other editions and related works, in
/// order, for search (docs/specs/catalog/search.md, item 2): who knows a book by its
/// original title finds the translation.
#[must_use]
pub fn original_titles(work: &Description) -> Vec<String> {
    related_titles(work, |code| LOOKED_FOR.contains(&code))
}

/// The main titles of the resources whose relationship to the Work is one `wanted`.
fn related_titles(work: &Description, wanted: impl Fn(&str) -> bool) -> Vec<String> {
    let says = |relation: &Resource| {
        relation.statements.iter().any(|s| {
            s.property == "relationship"
                && matches!(&s.value, Value::Concept { code, .. } if wanted(code))
        })
    };
    work.statements
        .iter()
        .filter(|statement| statement.property == "relation")
        .filter_map(|statement| match &statement.value {
            Value::Resource(relation) if says(relation) => Some(relation),
            _ => None,
        })
        .flat_map(|relation| resources(relation, "associatedResource"))
        .flat_map(|related| resources(related, "title"))
        .flat_map(|title| {
            title.statements.iter().filter_map(|s| match &s.value {
                Value::Literal { text, .. } if s.property == "mainTitle" => Some(text.clone()),
                _ => None,
            })
        })
        .collect()
}

/// The literal values of `property`, those with some text.
fn literals<'a>(of: &'a Resource, property: &'a str) -> impl Iterator<Item = &'a str> {
    of.statements.iter().filter_map(move |s| match &s.value {
        Value::Literal { text, .. } if s.property == property && !text.trim().is_empty() => {
            Some(text.as_str())
        }
        _ => None,
    })
}

fn resources<'a>(of: &'a Resource, property: &'a str) -> impl Iterator<Item = &'a Resource> {
    of.statements.iter().filter_map(move |s| match &s.value {
        Value::Resource(resource) if s.property == property => Some(resource),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relationship_and_its_inverse_look_at_each_other() {
        for (one, other) in INVERSES {
            assert_eq!(inverse(one), other);
            assert_eq!(inverse(other), one);
            match side(one) {
                Some(Side::Earlier) => assert_eq!(side(other), Some(Side::Later), "{one}"),
                Some(Side::Later) => assert_eq!(side(other), Some(Side::Earlier), "{one}"),
                None => assert_eq!(side(other), None, "{one}"),
            }
        }
        for plain in PLAIN {
            assert_eq!(inverse(plain), RELATED);
        }
        // Every relationship of a changed title has one.
        for code in EARLIER.iter().chain(&LATER) {
            assert!(INVERSES.iter().any(|(one, _)| one == code), "{code}");
        }
    }
}
