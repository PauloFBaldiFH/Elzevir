// SPDX-License-Identifier: GPL-3.0-or-later
//! Linking catalog headings to the independent authority records whose forms they repeat
//! (docs/specs/catalog/authority-merge.md, items 21 and 29 to 34).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::authority_duplicates::folded;
use crate::authority_unlink::LinkedAuthority;

/// Most links one command carries (item 32).
pub const MAX_LINKS: usize = 1_000;

/// The agent or subject an independent authority record names, with its forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordHeading {
    /// The authority the record names.
    pub authority: LinkedAuthority,
    /// Its kind's stable code.
    pub kind: u8,
    /// Its authorized heading.
    pub heading: String,
    /// Its `row_version`.
    pub version: i64,
    /// The variant forms the record carries.
    pub variants: Vec<String>,
}

/// A catalog agent or subject that no record names (item 29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The authority.
    pub authority: LinkedAuthority,
    /// Its kind's stable code.
    pub kind: u8,
    /// Its heading.
    pub heading: String,
    /// Its `row_version`.
    pub version: i64,
    /// How many Works name it.
    pub works: u64,
}

/// What a plan is made from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkInput {
    /// The authorities records name.
    pub records: Vec<RecordHeading>,
    /// The controlled catalog authorities no record names.
    pub candidates: Vec<Candidate>,
}

/// One heading to merge into the authority a record names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadingLink {
    /// The catalog heading, merged away.
    pub from: LinkedAuthority,
    /// Its `row_version` as the plan read it.
    pub from_version: i64,
    /// The authority the record names, kept.
    pub into: LinkedAuthority,
    /// Its `row_version` as the plan read it.
    pub into_version: i64,
}

/// A link as the plan shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedLink {
    /// The link.
    pub link: HeadingLink,
    /// The catalog heading.
    pub from_heading: String,
    /// The record's heading.
    pub into_heading: String,
    /// How many Works move.
    pub works: u64,
}

/// A heading that two or more records match: nothing is written for it (item 30).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmbiguousHeading {
    /// The catalog heading.
    pub authority: LinkedAuthority,
    /// Its text.
    pub heading: String,
    /// The records' authorities and headings it matches, by heading.
    pub records: Vec<(LinkedAuthority, String)>,
}

/// What linking would do (item 33).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkPlan {
    /// How many record authorities were compared.
    pub records: usize,
    /// The links, by record heading, then candidate heading.
    pub links: Vec<PlannedLink>,
    /// The headings left as they are because several records match them.
    pub ambiguous: Vec<AmbiguousHeading>,
    /// How many record authorities no candidate matches.
    pub unmatched: usize,
}

/// `catalog.link_to_authority_records`: headings merged into the authorities records name
/// (item 32).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordLinking {
    /// The links, in the order they run.
    pub links: Vec<HeadingLink>,
}

impl RecordLinking {
    /// A command of 1 to [`MAX_LINKS`] links, each candidate once, or `None`.
    #[must_use]
    pub fn new(links: Vec<HeadingLink>) -> Option<Self> {
        let candidates: BTreeSet<_> = links.iter().map(|link| key(link.from)).collect();
        (!links.is_empty() && links.len() <= MAX_LINKS && candidates.len() == links.len())
            .then_some(Self { links })
    }
}

const fn key(authority: LinkedAuthority) -> (bool, i64) {
    match authority {
        LinkedAuthority::Agent(id) => (true, id.0),
        LinkedAuthority::Subject(id) => (false, id.0),
    }
}

/// Which records each candidate matches (items 29 and 30), and the plan they make.
#[must_use]
pub fn plan(input: &LinkInput) -> LinkPlan {
    // Every form of every record, by class, kind and folded text.
    let mut forms: BTreeMap<(bool, u8, String), BTreeSet<usize>> = BTreeMap::new();
    for (index, record) in input.records.iter().enumerate() {
        let class = key(record.authority).0;
        for form in std::iter::once(&record.heading).chain(&record.variants) {
            forms
                .entry((class, record.kind, folded(form)))
                .or_default()
                .insert(index);
        }
    }
    let mut found = LinkPlan {
        records: input.records.len(),
        ..LinkPlan::default()
    };
    let mut matched = BTreeSet::new();
    for candidate in &input.candidates {
        let class = key(candidate.authority).0;
        let Some(records) = forms.get(&(class, candidate.kind, folded(&candidate.heading))) else {
            continue;
        };
        let chosen: Vec<&RecordHeading> = records
            .iter()
            .filter_map(|index| input.records.get(*index))
            .collect();
        if let [record] = chosen.as_slice() {
            matched.insert(key(record.authority));
            found.links.push(PlannedLink {
                link: HeadingLink {
                    from: candidate.authority,
                    from_version: candidate.version,
                    into: record.authority,
                    into_version: record.version,
                },
                from_heading: candidate.heading.clone(),
                into_heading: record.heading.clone(),
                works: candidate.works,
            });
        } else {
            let mut records: Vec<_> = chosen
                .iter()
                .map(|record| (record.authority, record.heading.clone()))
                .collect();
            records.sort_by_cached_key(|(authority, heading)| (folded(heading), key(*authority)));
            found.ambiguous.push(AmbiguousHeading {
                authority: candidate.authority,
                heading: candidate.heading.clone(),
                records,
            });
        }
    }
    found.links.sort_by_cached_key(|planned| {
        (
            folded(&planned.into_heading),
            key(planned.link.into),
            folded(&planned.from_heading),
            key(planned.link.from),
        )
    });
    found
        .ambiguous
        .sort_by_cached_key(|heading| (folded(&heading.heading), key(heading.authority)));
    found.unmatched = input
        .records
        .iter()
        .filter(|record| !matched.contains(&key(record.authority)))
        .count();
    found
}

impl LinkPlan {
    /// The first [`MAX_LINKS`] links: what one confirmation sends (item 33).
    #[must_use]
    pub fn command(&self) -> Option<RecordLinking> {
        RecordLinking::new(
            self.links
                .iter()
                .take(MAX_LINKS)
                .map(|planned| planned.link.clone())
                .collect(),
        )
    }

    /// A stamp of the links one confirmation sends: the page sends it back, and a
    /// different stamp means the catalog changed since the plan was shown (item 33).
    #[must_use]
    pub fn stamp(&self) -> String {
        let links: Vec<_> = self
            .links
            .iter()
            .take(MAX_LINKS)
            .map(|planned| &planned.link)
            .collect();
        // Serializing a list of plain structs cannot fail; an empty stamp would only make
        // the confirmation look stale.
        let bytes = serde_json::to_vec(&links).unwrap_or_default();
        crate::content_images::hex(&Sha256::digest(bytes))
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{AgentId, SubjectId};

    use super::*;

    fn record(
        authority: LinkedAuthority,
        kind: u8,
        heading: &str,
        variants: &[&str],
    ) -> RecordHeading {
        RecordHeading {
            authority,
            kind,
            heading: heading.to_owned(),
            version: 3,
            variants: variants.iter().map(|v| (*v).to_owned()).collect(),
        }
    }

    fn candidate(authority: LinkedAuthority, kind: u8, heading: &str) -> Candidate {
        Candidate {
            authority,
            kind,
            heading: heading.to_owned(),
            version: 1,
            works: 2,
        }
    }

    const fn agent(id: i64) -> LinkedAuthority {
        LinkedAuthority::Agent(AgentId(id))
    }

    const fn subject(id: i64) -> LinkedAuthority {
        LinkedAuthority::Subject(SubjectId(id))
    }

    #[test]
    fn a_heading_links_to_the_one_record_whose_form_it_repeats() {
        let input = LinkInput {
            records: vec![
                record(agent(1), 1, "Ribeiro, Lia, 1950-", &["Ribeyro, Lia"]),
                record(subject(1), 1, "Horticultura", &["Hortas"]),
                record(agent(2), 1, "Botelho, Ana", &[]),
            ],
            candidates: vec![
                // A variant form, another spelling of the case and accents.
                candidate(agent(10), 1, "RIBEYRO, Lía."),
                // The authorized heading itself.
                candidate(agent(11), 1, "Ribeiro, Lia, 1950-"),
                // Another kind of the same words is another authority.
                candidate(agent(12), 2, "Ribeiro, Lia, 1950-"),
                // An agent never links to a subject record.
                candidate(agent(13), 1, "Hortas"),
                candidate(subject(10), 1, "hortas"),
            ],
        };
        let found = plan(&input);
        let links: Vec<_> = found
            .links
            .iter()
            .map(|planned| (planned.link.from, planned.link.into))
            .collect();
        assert_eq!(
            links,
            vec![
                (subject(10), subject(1)),
                (agent(11), agent(1)),
                (agent(10), agent(1)),
            ]
        );
        assert_eq!(found.links[1].link.into_version, 3);
        assert_eq!(found.links[1].works, 2);
        assert!(found.ambiguous.is_empty());
        assert_eq!((found.records, found.unmatched), (3, 1));
    }

    #[test]
    fn a_heading_two_records_share_is_left_as_it_is() {
        let input = LinkInput {
            records: vec![
                record(agent(1), 1, "Silva, José, 1900-1970", &["Silva, José"]),
                record(agent(2), 1, "Silva, José, 1950-", &["Silva, José"]),
            ],
            candidates: vec![candidate(agent(10), 1, "Silva, José")],
        };
        let found = plan(&input);
        assert!(found.links.is_empty());
        assert_eq!(
            found.ambiguous,
            vec![AmbiguousHeading {
                authority: agent(10),
                heading: "Silva, José".to_owned(),
                records: vec![
                    (agent(1), "Silva, José, 1900-1970".to_owned()),
                    (agent(2), "Silva, José, 1950-".to_owned()),
                ],
            }]
        );
        assert_eq!(found.unmatched, 2);
        assert!(found.command().is_none());
    }

    #[test]
    fn a_command_holds_up_to_a_thousand_links_and_the_stamp_follows_them() {
        let records: Vec<_> = (1..=1_001)
            .map(|id| record(agent(id), 1, &format!("Autora {id}"), &[]))
            .collect();
        let candidates: Vec<_> = (1..=1_001)
            .map(|id| candidate(agent(10_000 + id), 1, &format!("autora {id}")))
            .collect();
        let mut input = LinkInput {
            records,
            candidates,
        };
        let found = plan(&input);
        assert_eq!(found.links.len(), 1_001);
        assert_eq!(found.command().unwrap().links.len(), MAX_LINKS);
        let stamp = found.stamp();
        assert_eq!(stamp.len(), 64);
        assert_eq!(plan(&input).stamp(), stamp);
        if let Some(first) = input.candidates.first_mut() {
            first.version = 2;
        }
        assert_ne!(plan(&input).stamp(), stamp);
        let link = |from| HeadingLink {
            from,
            from_version: 1,
            into: agent(1),
            into_version: 1,
        };
        assert!(RecordLinking::new(vec![link(agent(5)), link(agent(5))]).is_none());
        assert!(RecordLinking::new(vec![link(agent(5)), link(subject(5))]).is_some());
    }
}
