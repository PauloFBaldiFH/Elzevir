// SPDX-License-Identifier: GPL-3.0-or-later
//! What the screens show of an Instance's hosts and of a host's parts
//! (docs/specs/catalog/parts-and-host.md, items 19, 20 and 24).

use std::collections::BTreeMap;

use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_domain::statement::{Resource, Statement, Value};

use crate::catalog::CatalogReadError;
use crate::hosts::{described_host, described_part, keys_of};

/// How many parts a host lists at most, Koha's `MaxComponentRecords` default (item 20).
pub const MAX_SHOWN_PARTS: usize = 300;

/// An Instance of this catalog that a host entry or a named part links to, with what the
/// screens need to name it and to open its family.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedInstance {
    /// The Instance.
    pub instance: InstanceId,
    /// Its title.
    pub title: String,
    /// Its Work.
    pub work: WorkId,
    /// Its Work's title, which places the Work's family in the listing.
    pub work_title: String,
    /// The Hub whose family its Work belongs to, with the Hub's title.
    pub hub: Option<(HubId, String)>,
    /// Hidden from the public catalogue (docs/specs/catalog/opac-visibility.md): the OPAC
    /// names it without a link, or leaves it out of a host's parts (item 24).
    pub opac_hidden: bool,
}

/// A host as its entry describes it, when it links to no Instance of this catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DescribedHost {
    /// Its title (`$t`).
    pub title: Option<String>,
    /// Its main author (`$a`).
    pub author: Option<String>,
    /// Its publication (`$d`).
    pub publication: Option<String>,
    /// Its control numbers (`$w`), as `(AGENCY)NUMBER`, shown when it has no title.
    pub numbers: Vec<String>,
}

/// The host an entry names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShownHost {
    /// An Instance of this catalog.
    Linked(LinkedInstance),
    /// Only the entry's description.
    Described(DescribedHost),
}

/// One "In:" line of an Instance (item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEntry {
    /// The entry's relationship text (`$i`), shown in place of "In:".
    pub relationship: Option<String>,
    /// The host.
    pub host: ShownHost,
    /// The place in the host (`$g`).
    pub place: Option<String>,
}

/// The hosts of one Instance and how many parts it has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstanceHosts {
    /// Its "In:" lines: its own host entries in order, then the hosts that name it as a
    /// part (`774`) and that no entry of its own links to (item 12).
    pub entries: Vec<HostEntry>,
    /// How many Instances are its parts, by either field (item 5).
    pub parts: usize,
}

/// One part a host lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartEntry {
    /// The part.
    pub part: LinkedInstance,
    /// Its place in the host: from the part's entry, else from the host's `774`.
    pub place: Option<String>,
}

/// A host and its parts by title (item 20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostParts {
    /// The host.
    pub host: LinkedInstance,
    /// How many parts it has, listed or not.
    pub total: usize,
    /// How many of them are hidden from the OPAC, listed or not.
    pub hidden: usize,
    /// Up to [`MAX_SHOWN_PARTS`] of them, by title as the listing sorts titles.
    pub parts: Vec<PartEntry>,
}

impl HostParts {
    /// How many parts the OPAC may show, listed or not (item 26).
    #[must_use]
    pub const fn public_total(&self) -> usize {
        self.total.saturating_sub(self.hidden)
    }
}

/// Reads hosts and parts for the screens.
pub trait HostReader: Send + Sync {
    /// The hosts and part counts of `instances`; an Instance with neither is left out.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn hosts_of(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, InstanceHosts>, CatalogReadError>;

    /// The parts of `host`; `None` when there is no such Instance.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn parts_of(&self, host: InstanceId) -> Result<Option<HostParts>, CatalogReadError>;
}

/// The "In:" lines as the OPAC shows them (item 24): a host hidden from the public
/// catalogue is named by its title, as text, so its record is never linked.
#[must_use]
pub fn public_entries(entries: Vec<HostEntry>) -> Vec<HostEntry> {
    entries
        .into_iter()
        .map(|entry| match entry.host {
            ShownHost::Linked(linked) if linked.opac_hidden => HostEntry {
                host: ShownHost::Described(DescribedHost {
                    title: Some(linked.title),
                    ..DescribedHost::default()
                }),
                ..entry
            },
            _ => entry,
        })
        .collect()
}

/// The parts the OPAC lists (item 24): those visible in the public catalogue.
#[must_use]
pub fn public_parts(parts: Vec<PartEntry>) -> Vec<PartEntry> {
    parts
        .into_iter()
        .filter(|part| !part.part.opac_hidden)
        .collect()
}

/// What the index holds of an Instance's hosts (item 25).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexedHosts {
    /// The title of each host that has one: a linked host's Instance title, else the
    /// description's title, each once, in the order of the "In:" lines.
    pub titles: Vec<String>,
    /// The linked hosts, by either field, each once, in the same order.
    pub records: Vec<InstanceId>,
}

/// The titles and numbers of the hosts of `entries`, the "In:" lines of one Instance, for
/// its index document (item 25).
#[must_use]
pub fn indexed_hosts(entries: &[HostEntry]) -> IndexedHosts {
    let mut indexed = IndexedHosts::default();
    for entry in entries {
        let title = match &entry.host {
            ShownHost::Linked(linked) => {
                if !indexed.records.contains(&linked.instance) {
                    indexed.records.push(linked.instance);
                }
                Some(&linked.title)
            }
            ShownHost::Described(described) => described.title.as_ref(),
        };
        if let Some(title) = title.filter(|title| !title.trim().is_empty())
            && !indexed.titles.contains(title)
        {
            indexed.titles.push(title.clone());
        }
    }
    indexed
}

/// The text of one host entry or named part: its relationship text, its place and its
/// description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryText {
    /// The relationship text (`$i`).
    pub relationship: Option<String>,
    /// The place (`$g`), each one joined with "; ".
    pub place: Option<String>,
    /// The other Instance as described.
    pub described: DescribedHost,
}

/// The host entries of an Instance's statements, in order: the index numbers them so.
#[must_use]
pub fn host_entries(statements: &[Statement]) -> Vec<EntryText> {
    statements
        .iter()
        .filter_map(|s| described_host(s).map(|host| entry_text(s, host)))
        .collect()
}

/// The parts a host's statements name (`774`), in order: the index numbers them so.
#[must_use]
pub fn part_entries(statements: &[Statement]) -> Vec<EntryText> {
    statements
        .iter()
        .filter_map(|s| described_part(s).map(|part| entry_text(s, part)))
        .collect()
}

fn entry_text(entry: &Statement, other: &Resource) -> EntryText {
    let relation: &[Statement] = match &entry.value {
        Value::Resource(relation) => &relation.statements,
        _ => &[],
    };
    let places: Vec<&str> = relation
        .iter()
        .filter(|s| s.property == "part")
        .filter_map(literal)
        .collect();
    let relationship = relation.iter().find_map(|s| match &s.value {
        Value::Resource(note) if s.property == "note" => note.label.clone(),
        _ => None,
    });
    EntryText {
        relationship,
        place: (!places.is_empty()).then(|| places.join("; ")),
        described: describe(other),
    }
}

/// What the screens show of a described Instance (item 19).
#[must_use]
pub fn describe(described: &Resource) -> DescribedHost {
    let first = |property: &str| {
        described
            .statements
            .iter()
            .filter(|s| s.property == property)
            .find_map(literal)
            .map(str::to_owned)
    };
    let title = described.statements.iter().find_map(|s| match &s.value {
        Value::Resource(title) if s.property == "title" => title
            .statements
            .iter()
            .filter(|t| t.property == "mainTitle")
            .find_map(literal)
            .map(str::to_owned),
        _ => None,
    });
    DescribedHost {
        title,
        author: first("responsibilityStatement"),
        publication: first("provisionActivityStatement"),
        numbers: keys_of(described)
            .iter()
            .map(crate::hosts::ControlNumber::written)
            .collect(),
    }
}

fn literal(statement: &Statement) -> Option<&str> {
    match &statement.value {
        Value::Literal { text, .. } => Some(text.as_str()).filter(|t| !t.trim().is_empty()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosts::{ControlNumber, HAS_PART, PART_OF, RELATIONSHIP_SCHEME};

    fn literal(property: &str, text: &str) -> Statement {
        Statement {
            property: property.to_owned(),
            value: Value::Literal {
                text: text.to_owned(),
                language: None,
            },
        }
    }

    fn resource(
        property: &str,
        class: &str,
        label: Option<&str>,
        inner: Vec<Statement>,
    ) -> Statement {
        Statement {
            property: property.to_owned(),
            value: Value::Resource(Resource {
                class: class.to_owned(),
                label: label.map(str::to_owned),
                statements: inner,
            }),
        }
    }

    fn entry(relationship: &str, host: Vec<Statement>, extra: Vec<Statement>) -> Statement {
        let mut inner = vec![
            Statement {
                property: "relationship".to_owned(),
                value: Value::Concept {
                    scheme: RELATIONSHIP_SCHEME.to_owned(),
                    code: relationship.to_owned(),
                },
            },
            resource("associatedResource", "Instance", None, host),
        ];
        inner.extend(extra);
        resource("relation", "Relation", None, inner)
    }

    #[test]
    fn an_entry_shows_its_title_author_publication_numbers_and_place() {
        let host = vec![
            resource(
                "title",
                "Title",
                None,
                vec![literal("mainTitle", "Revista")],
            ),
            literal("responsibilityStatement", "Sociedade Inventada"),
            literal("provisionActivityStatement", "Cidade : Editora, 2020"),
            ControlNumber::parse("(XX)900").unwrap().statement(),
        ];
        let statements = [
            entry(
                PART_OF,
                host,
                vec![
                    literal("part", "v. 1"),
                    literal("part", "p. 3-9"),
                    resource("note", "Note", Some("Separata de"), Vec::new()),
                ],
            ),
            entry(HAS_PART, Vec::new(), Vec::new()),
        ];
        let entries = host_entries(&statements);
        assert_eq!(
            entries,
            [EntryText {
                relationship: Some("Separata de".to_owned()),
                place: Some("v. 1; p. 3-9".to_owned()),
                described: DescribedHost {
                    title: Some("Revista".to_owned()),
                    author: Some("Sociedade Inventada".to_owned()),
                    publication: Some("Cidade : Editora, 2020".to_owned()),
                    numbers: vec!["(XX)900".to_owned()],
                },
            }]
        );
        assert_eq!(part_entries(&statements).len(), 1);
    }

    #[test]
    fn the_opac_names_a_hidden_host_without_a_link_and_leaves_out_hidden_parts() {
        let linked = |id: i64, title: &str, opac_hidden: bool| LinkedInstance {
            instance: InstanceId(id),
            title: title.to_owned(),
            work: WorkId(id),
            work_title: title.to_owned(),
            hub: None,
            opac_hidden,
        };
        let entry = |host: ShownHost| HostEntry {
            relationship: None,
            host,
            place: Some("v. 2".to_owned()),
        };
        let entries = public_entries(vec![
            entry(ShownHost::Linked(linked(1, "Revista pública", false))),
            entry(ShownHost::Linked(linked(2, "Coletânea interna", true))),
        ]);
        assert_eq!(
            entries,
            [
                entry(ShownHost::Linked(linked(1, "Revista pública", false))),
                entry(ShownHost::Described(DescribedHost {
                    title: Some("Coletânea interna".to_owned()),
                    ..DescribedHost::default()
                })),
            ]
        );
        let part = |id: i64, hidden: bool| PartEntry {
            part: linked(id, "Capítulo", hidden),
            place: None,
        };
        assert_eq!(
            public_parts(vec![part(3, false), part(4, true), part(5, false)]),
            [part(3, false), part(5, false)]
        );
    }

    #[test]
    fn the_index_holds_each_host_title_once_and_the_linked_hosts_numbers() {
        let linked = |id: i64, title: &str| {
            ShownHost::Linked(LinkedInstance {
                instance: InstanceId(id),
                title: title.to_owned(),
                work: WorkId(id),
                work_title: title.to_owned(),
                hub: None,
                opac_hidden: true,
            })
        };
        let described = |title: Option<&str>| {
            ShownHost::Described(DescribedHost {
                title: title.map(str::to_owned),
                numbers: vec!["(XX-Ficticia)77".to_owned()],
                ..DescribedHost::default()
            })
        };
        let entry = |host: ShownHost| HostEntry {
            relationship: None,
            host,
            place: None,
        };
        let indexed = indexed_hosts(&[
            entry(linked(7, "Revista de Estudos")),
            entry(described(Some("Anais do Congresso"))),
            // No title: only its numbers, which the index leaves to the host link.
            entry(described(None)),
            entry(described(Some("  "))),
            // The same host by its `774` too, and another host with the same title.
            entry(linked(7, "Revista de Estudos")),
            entry(linked(9, "Revista de Estudos")),
        ]);
        assert_eq!(indexed.titles, ["Revista de Estudos", "Anais do Congresso"]);
        // A hidden host is still a host: the staff's `host` field finds its parts.
        assert_eq!(indexed.records, [InstanceId(7), InstanceId(9)]);
        assert_eq!(indexed_hosts(&[]), IndexedHosts::default());
    }
}
