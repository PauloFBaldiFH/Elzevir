// SPDX-License-Identifier: GPL-3.0-or-later
//! Authorities that are likely one (docs/specs/catalog/authority-merge.md, items 17 and
//! 18): the same heading once case, accents, spacing and final punctuation are folded, or
//! the same external identifier, in one class and kind; pairs a cataloger marked as not the
//! same stay apart.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::authority_identity::canonical;
use crate::authority_unlink::LinkedAuthority;

/// Groups shown on one page of the list (item 18).
pub const GROUPS_PER_PAGE: usize = 50;

/// Most authorities a "Not the same" command names.
pub const MAX_DISTINCT: usize = 64;

/// An agent or a subject as the list weighs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityRow {
    /// The authority.
    pub authority: LinkedAuthority,
    /// Its kind's stable code ([`elzevir_domain::catalog::AgentKind::code`] or
    /// [`elzevir_domain::catalog::SubjectKind::code`]).
    pub kind: u8,
    /// Its heading.
    pub heading: String,
    /// What tells it apart from another of the same heading: a subject's vocabulary, or
    /// the first external identifier an agent's links carry.
    pub source: Option<String>,
    /// How many Works name it.
    pub works: u64,
}

/// What the list is computed from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DuplicateInput {
    /// Every agent and subject.
    pub rows: Vec<AuthorityRow>,
    /// External identifiers (`$0`, `$1`, an authority record's own and its key) and the
    /// authorities that carry each.
    pub identifiers: Vec<(String, LinkedAuthority)>,
    /// Variant forms and the authorities that have each.
    pub variants: Vec<(String, LinkedAuthority)>,
    /// Pairs marked "Not the same".
    pub distinct: Vec<(LinkedAuthority, LinkedAuthority)>,
}

/// Why a group is shown.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum GroupReason {
    /// The headings are equal once folded.
    SameHeading,
    /// The heading of one, given here, is a variant form of the other.
    VariantForm(String),
    /// They carry the same external identifier.
    SameIdentifier(String),
}

/// Authorities of one class and kind that are likely one, the most used first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateGroup {
    /// The members, most used first, then by id.
    pub members: Vec<AuthorityRow>,
    /// Why they are grouped.
    pub reasons: Vec<GroupReason>,
}

impl DuplicateGroup {
    /// How many Works name its members.
    #[must_use]
    pub fn works(&self) -> u64 {
        self.members.iter().map(|member| member.works).sum()
    }
}

/// Authorities a cataloger marked as not the same as `one` (item 18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DistinctAuthorities {
    /// The authority marked.
    pub one: LinkedAuthority,
    /// The authorities it is not, of its class.
    pub others: Vec<LinkedAuthority>,
}

/// A heading as two spellings of one name compare: lower case, without accents, with
/// one space between words and no final `.`, `,`, `;`, `:` or `/` (item 17).
#[must_use]
pub fn folded(heading: &str) -> String {
    let plain: String = heading
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect();
    let spaced = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    spaced
        .trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ':' | '/') || c.is_whitespace())
        .to_owned()
}

/// Whether an authority is an agent: agents and subjects never share a group.
const fn agent(authority: LinkedAuthority) -> bool {
    matches!(authority, LinkedAuthority::Agent(_))
}

/// A pair in one order, so `(a, b)` and `(b, a)` are one key.
fn pair(one: LinkedAuthority, other: LinkedAuthority) -> ((bool, i64), (bool, i64)) {
    let (one, other) = (key(one), key(other));
    (one.min(other), one.max(other))
}

fn key(authority: LinkedAuthority) -> (bool, i64) {
    match authority {
        LinkedAuthority::Agent(id) => (true, id.0),
        LinkedAuthority::Subject(id) => (false, id.0),
    }
}

/// Union-find over the rows' positions.
struct Sets(Vec<usize>);

impl Sets {
    fn root(&mut self, mut at: usize) -> usize {
        while let Some(&parent) = self.0.get(at) {
            if parent == at {
                break;
            }
            // Halving keeps the paths short.
            let grand = self.0.get(parent).copied().unwrap_or(parent);
            if let Some(slot) = self.0.get_mut(at) {
                *slot = grand;
            }
            at = grand;
        }
        at
    }

    fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.root(one), self.root(other));
        if one != other
            && let Some(slot) = self.0.get_mut(one.max(other))
        {
            *slot = one.min(other);
        }
    }
}

/// The pairs that are likely one, as they are found.
struct Pairs<'a> {
    input: &'a DuplicateInput,
    distinct: BTreeSet<((bool, i64), (bool, i64))>,
    sets: Sets,
    reasons: BTreeMap<(usize, usize), BTreeSet<GroupReason>>,
}

impl<'a> Pairs<'a> {
    fn new(input: &'a DuplicateInput) -> Self {
        Self {
            input,
            distinct: input.distinct.iter().map(|(a, b)| pair(*a, *b)).collect(),
            sets: Sets((0..input.rows.len()).collect()),
            reasons: BTreeMap::new(),
        }
    }

    fn link(&mut self, one: usize, other: usize, reason: &GroupReason) {
        let (Some(a), Some(b)) = (self.input.rows.get(one), self.input.rows.get(other)) else {
            return;
        };
        if a.kind != b.kind
            || agent(a.authority) != agent(b.authority)
            || self.distinct.contains(&pair(a.authority, b.authority))
        {
            return;
        }
        self.sets.join(one, other);
        self.reasons
            .entry((one.min(other), one.max(other)))
            .or_default()
            .insert(reason.clone());
    }

    /// Links every two of `members`.
    fn link_all(&mut self, members: &[usize], reason: &GroupReason) {
        for (index, one) in members.iter().enumerate() {
            for other in members.iter().skip(index + 1) {
                self.link(*one, *other, reason);
            }
        }
    }

    fn by_heading(&mut self) {
        let mut by_heading: BTreeMap<(bool, u8, String), Vec<usize>> = BTreeMap::new();
        for (at, row) in self.input.rows.iter().enumerate() {
            let bucket = (agent(row.authority), row.kind, folded(&row.heading));
            by_heading.entry(bucket).or_default().push(at);
        }
        for members in by_heading.values() {
            self.link_all(members, &GroupReason::SameHeading);
        }
        self.by_variant(&by_heading);
    }

    /// Links an authority to those whose heading is one of its variant forms: a name the
    /// library changed and that came back beside the new one.
    fn by_variant(&mut self, by_heading: &BTreeMap<(bool, u8, String), Vec<usize>>) {
        let position = self.positions();
        let input = self.input;
        for (variant, authority) in &input.variants {
            let Some(&at) = position.get(&key(*authority)) else {
                continue;
            };
            let Some(row) = input.rows.get(at) else {
                continue;
            };
            let bucket = (agent(*authority), row.kind, folded(variant));
            for other in by_heading.get(&bucket).into_iter().flatten() {
                if *other != at {
                    self.link(at, *other, &GroupReason::VariantForm(variant.clone()));
                }
            }
        }
    }

    /// Where each authority is among the rows.
    fn positions(&self) -> BTreeMap<(bool, i64), usize> {
        self.input
            .rows
            .iter()
            .enumerate()
            .map(|(at, row)| (key(row.authority), at))
            .collect()
    }

    fn by_identifier(&mut self) {
        let position = self.positions();
        for (value, carriers) in shared(&self.input.identifiers) {
            let carriers: Vec<usize> = carriers
                .iter()
                .filter_map(|authority| position.get(&key(*authority)).copied())
                .collect();
            self.link_all(&carriers, &GroupReason::SameIdentifier(value.into_owned()));
        }
    }

    fn groups(mut self) -> Vec<DuplicateGroup> {
        collect(self.input, &mut self.sets, &self.reasons)
    }
}

/// The identifiers more than one authority carries, in their one spelling
/// ([`canonical`]), with the authorities, each once.
#[must_use]
pub fn shared(
    identifiers: &[(String, LinkedAuthority)],
) -> BTreeMap<Cow<'_, str>, Vec<LinkedAuthority>> {
    let mut carriers: BTreeMap<Cow<'_, str>, Vec<LinkedAuthority>> = BTreeMap::new();
    for (value, authority) in identifiers {
        let found = carriers.entry(canonical(value)).or_default();
        if !found.contains(authority) {
            found.push(*authority);
        }
    }
    carriers.retain(|_, found| found.len() > 1);
    carriers
}

/// The groups of likely duplicates, most used first (items 17 and 18).
#[must_use]
pub fn groups(input: &DuplicateInput) -> Vec<DuplicateGroup> {
    let mut pairs = Pairs::new(input);
    pairs.by_heading();
    pairs.by_identifier();
    pairs.groups()
}

/// The groups that carry one identifier, whatever their headings (item 47).
#[must_use]
pub fn identifier_groups(input: &DuplicateInput) -> Vec<DuplicateGroup> {
    let mut pairs = Pairs::new(input);
    pairs.by_identifier();
    pairs.groups()
}

/// The others of the group `authority` is in, most used first; empty when it is in none
/// (item 49).
#[must_use]
pub fn likely(groups: Vec<DuplicateGroup>, authority: LinkedAuthority) -> Vec<AuthorityRow> {
    let group = groups
        .into_iter()
        .find(|group| group.members.iter().any(|row| row.authority == authority));
    let mut others = group.map(|group| group.members).unwrap_or_default();
    others.retain(|row| row.authority != authority);
    others
}

fn collect(
    input: &DuplicateInput,
    sets: &mut Sets,
    reasons: &BTreeMap<(usize, usize), BTreeSet<GroupReason>>,
) -> Vec<DuplicateGroup> {
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for at in 0..input.rows.len() {
        members.entry(sets.root(at)).or_default().push(at);
    }
    let mut why: BTreeMap<usize, BTreeSet<GroupReason>> = BTreeMap::new();
    for ((one, _), found) in reasons {
        let group = why.entry(sets.root(*one)).or_default();
        group.extend(found.iter().cloned());
    }
    let mut groups: Vec<DuplicateGroup> = members
        .into_iter()
        .filter(|(_, positions)| positions.len() > 1)
        .map(|(root, positions)| {
            let why = why.remove(&root).unwrap_or_default();
            let mut rows: Vec<AuthorityRow> = positions
                .iter()
                .filter_map(|at| input.rows.get(*at).cloned())
                .collect();
            rows.sort_by(|a, b| {
                b.works
                    .cmp(&a.works)
                    .then(key(a.authority).cmp(&key(b.authority)))
            });
            DuplicateGroup {
                members: rows,
                reasons: why.into_iter().collect(),
            }
        })
        .collect();
    groups.sort_by(|a, b| {
        b.works().cmp(&a.works()).then_with(|| {
            let first = |group: &DuplicateGroup| group.members.first().map(|m| key(m.authority));
            first(a).cmp(&first(b))
        })
    });
    groups
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{AgentId, SubjectId};

    use super::*;

    fn agent_row(id: i64, kind: u8, heading: &str, works: u64) -> AuthorityRow {
        AuthorityRow {
            authority: LinkedAuthority::Agent(AgentId(id)),
            kind,
            heading: heading.to_owned(),
            source: None,
            works,
        }
    }

    fn ids(group: &DuplicateGroup) -> Vec<LinkedAuthority> {
        group.members.iter().map(|m| m.authority).collect()
    }

    #[test]
    fn folding_ignores_case_accents_spacing_and_final_punctuation() {
        assert_eq!(folded("  Ribeyro,   Lía. "), "ribeyro, lia");
        assert_eq!(folded("HORTAS;"), "hortas");
        assert_eq!(folded("São Paulo (SP) /"), "sao paulo (sp)");
        // Inner punctuation and dates stay: these are other names.
        assert_ne!(folded("Ribeiro, Lia"), folded("Ribeiro, Lia, 1950-"));
    }

    #[test]
    fn spellings_and_shared_identifiers_join_one_group_per_kind() {
        let input = DuplicateInput {
            rows: vec![
                agent_row(1, 0, "Ribeyro, Lia", 1),
                agent_row(2, 0, "ribeyro,  lia.", 4),
                agent_row(3, 0, "Ribeiro, Lia, 1950-", 2),
                // Another kind: an organization of the same words.
                agent_row(4, 1, "Ribeyro, Lia", 9),
                agent_row(5, 0, "Fontes, Caio", 3),
                AuthorityRow {
                    authority: LinkedAuthority::Subject(SubjectId(1)),
                    kind: 0,
                    heading: "Ribeyro, Lia".to_owned(),
                    source: None,
                    works: 1,
                },
            ],
            identifiers: vec![
                (
                    "http://example.org/1".to_owned(),
                    LinkedAuthority::Agent(AgentId(3)),
                ),
                (
                    "http://example.org/1".to_owned(),
                    LinkedAuthority::Agent(AgentId(1)),
                ),
                (
                    "http://example.org/2".to_owned(),
                    LinkedAuthority::Agent(AgentId(5)),
                ),
            ],
            ..DuplicateInput::default()
        };
        let found = groups(&input);
        assert_eq!(found.len(), 1);
        let group = &found[0];
        assert_eq!(
            ids(group),
            [2, 3, 1].map(|id| LinkedAuthority::Agent(AgentId(id)))
        );
        assert_eq!(
            group.reasons,
            [
                GroupReason::SameHeading,
                GroupReason::SameIdentifier("http://example.org/1".to_owned())
            ]
        );
        assert_eq!(group.works(), 7);
    }

    #[test]
    fn a_name_that_is_a_variant_form_of_another_is_in_its_group() {
        let a = |id| LinkedAuthority::Agent(AgentId(id));
        let variant = |text: &str, id| (text.to_owned(), a(id));
        let input = DuplicateInput {
            rows: vec![
                agent_row(1, 0, "Assis, Machado de, 1839-1908", 9),
                agent_row(2, 0, "Assis, M.", 1),
                // Another kind.
                agent_row(3, 1, "Assis, M.", 1),
                agent_row(4, 0, "Souza, Ana", 1),
            ],
            variants: vec![
                variant("assis, m", 1),
                variant("Souza, A.", 4),
                // Of an authority that is no longer there, and a form equal to its own name.
                variant("Assis, M.", 8),
                variant("Souza, Ana.", 4),
            ],
            ..DuplicateInput::default()
        };
        let found = groups(&input);
        assert_eq!(
            found.iter().map(ids).collect::<Vec<_>>(),
            [vec![a(1), a(2)]]
        );
        assert_eq!(
            found[0].reasons,
            [GroupReason::VariantForm("assis, m".to_owned())]
        );
        assert_eq!(identifier_groups(&input), []);
    }

    #[test]
    fn a_pair_marked_distinct_leaves_the_list_and_groups_go_most_used_first() {
        let a = |id| LinkedAuthority::Agent(AgentId(id));
        let mut input = DuplicateInput {
            rows: vec![
                agent_row(1, 0, "Lima, Rui", 1),
                agent_row(2, 0, "Lima, Rui.", 1),
                agent_row(3, 0, "Souza, Ana", 5),
                agent_row(4, 0, "Souza, Ana.", 1),
            ],
            ..DuplicateInput::default()
        };
        let found = groups(&input);
        assert_eq!(
            found.iter().map(ids).collect::<Vec<_>>(),
            [vec![a(3), a(4)], vec![a(1), a(2)]]
        );
        input.distinct.push((a(2), a(1)));
        let found = groups(&input);
        assert_eq!(
            found.iter().map(ids).collect::<Vec<_>>(),
            [vec![a(3), a(4)]]
        );
    }
}
