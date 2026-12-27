// SPDX-License-Identifier: GPL-3.0-or-later
//! Which fields of a stored record an arriving one may change
//! (docs/specs/catalog/record-matching.md, items 18 to 25; evolution roadmap item W3-06).
//!
//! The library names groups of fields of the record, in the words of BIBFRAME. The MARC tags
//! beside each group only read the rules a Koha had, at the switch.

/// The groups of fields a rule names, each with the tags of Koha's rules that speak of it and
/// the properties of the ontology that belong to it beyond the typed fields.
pub const FIELD_GROUPS: [(&str, &[u16], &[&str]); 16] = [
    ("title", &[245], &["title", "variantTitle"]),
    (
        "contribution",
        &[100, 110, 111, 700, 710, 711],
        &["contribution", "responsibilityStatement"],
    ),
    ("language", &[41], &["language"]),
    (
        "subject",
        &[600, 610, 611, 630, 648, 650, 651, 653],
        &["subject", "geographicCoverage", "temporalCoverage"],
    ),
    ("genre_form", &[655], &["genreForm"]),
    ("classification", &[50, 60, 80, 82, 84], &["classification"]),
    ("summary", &[520], &["summary"]),
    ("audience", &[521], &["intendedAudience"]),
    ("edition", &[250], &["editionStatement"]),
    (
        "publication",
        &[260, 264],
        &[
            "provisionActivity",
            "provisionActivityStatement",
            "copyrightDate",
        ],
    ),
    (
        "extent",
        &[300],
        &["extent", "dimensions", "illustrativeContent"],
    ),
    (
        "series",
        &[490, 830],
        &["seriesStatement", "seriesEnumeration"],
    ),
    ("identifiers", &[20, 22, 24], &["identifiedBy"]),
    ("note", &[500, 504, 505], &["note", "tableOfContents"]),
    ("online", &[856], &["electronicLocator"]),
    // Every property that none of the others names, and the classes.
    ("other", &[], &[]),
];

/// The last group: what no other one names.
pub const OTHER: &str = "other";

/// The group that a property of the ontology belongs to.
#[must_use]
pub fn group_of(property: &str) -> &'static str {
    FIELD_GROUPS
        .iter()
        .find(|(_, _, properties)| properties.contains(&property))
        .map_or(OTHER, |(name, _, _)| name)
}

/// What an arriving record does to a group of fields, from the least careful to the most: when
/// two rules name one group, the later one here is followed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Overlay {
    /// The arriving fields take the place of the stored ones, even when none arrives. What
    /// happens to a group nobody names.
    #[default]
    Replace,
    /// The same, but a group is never left empty (Koha: "Protect from deletion").
    KeepMissing,
    /// The stored fields stay, and those that arrive and are not there join them (Koha: "Add
    /// and append"). A field that holds one value alone is only filled.
    Join,
    /// The arriving fields enter only where nothing is stored (Koha: "Add new").
    Fill,
    /// The stored fields stay as they are (Koha: "Protect").
    Protect,
}

impl Overlay {
    /// Koha's rule by its four marks (`add`, `append`, `remove`, `delete`). A combination that
    /// is none of Koha's five answers is read as the nearest one that keeps more.
    ///
    /// Koha: `Koha::MarcOverlayRules::merge_records`
    #[must_use]
    pub const fn from_koha([add, append, remove, delete]: [bool; 4]) -> Self {
        match (add, append, remove, delete) {
            (_, true, true, true) => Self::Replace,
            (_, true, true, false) => Self::KeepMissing,
            (_, true, false, _) => Self::Join,
            (true, false, _, _) => Self::Fill,
            (false, false, _, _) => Self::Protect,
        }
    }

    /// A field that holds one value, and what arrives for it.
    #[must_use]
    pub fn one<T: Clone>(self, stored: Option<&T>, arriving: Option<&T>) -> Option<T> {
        match self {
            Self::Replace => arriving,
            Self::KeepMissing => arriving.or(stored),
            Self::Join | Self::Fill => stored.or(arriving),
            Self::Protect => stored,
        }
        .cloned()
    }

    /// A field that holds a list, and what arrives for it. `same` says when an arriving value
    /// is already there.
    #[must_use]
    pub fn many<T: Clone>(
        self,
        stored: &[T],
        arriving: &[T],
        same: impl Fn(&T, &T) -> bool,
    ) -> Vec<T> {
        match self {
            Self::KeepMissing if arriving.is_empty() => stored.to_vec(),
            Self::Replace | Self::KeepMissing => arriving.to_vec(),
            Self::Fill if stored.is_empty() => arriving.to_vec(),
            Self::Fill | Self::Protect => stored.to_vec(),
            Self::Join => {
                let mut joined = stored.to_vec();
                for value in arriving {
                    if !joined.iter().any(|there| same(there, value)) {
                        joined.push(value.clone());
                    }
                }
                joined
            }
        }
    }
}

/// Some of [`FIELD_GROUPS`]: none at first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FieldGroups(u32);

impl FieldGroups {
    /// The groups that `chosen` takes.
    pub fn pick(chosen: impl Fn(&str) -> bool) -> Self {
        Self(
            (0_u32..)
                .zip(FIELD_GROUPS)
                .filter(|(_, (name, _, _))| chosen(name))
                .filter_map(|(place, _)| 1_u32.checked_shl(place))
                .fold(0, |set, group| set | group),
        )
    }

    /// The names joined by commas, as the institution row keeps them; one that is no group is
    /// left out.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        Self::pick(|name| text.split(',').any(|chosen| chosen == name))
    }

    /// The names of the groups, in the order of [`FIELD_GROUPS`].
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        (0_u32..)
            .zip(FIELD_GROUPS)
            .filter(move |(place, _)| {
                1_u32
                    .checked_shl(*place)
                    .is_some_and(|group| self.0 & group != 0)
            })
            .map(|(_, (name, _, _))| name)
    }

    /// Whether it has this group.
    #[must_use]
    pub fn has(self, name: &str) -> bool {
        self.names().any(|chosen| chosen == name)
    }
}

/// The library's four answers, together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OverlayRules {
    /// `technical.cataloging.import_protected`.
    pub protected: FieldGroups,
    /// `technical.cataloging.import_fills`.
    pub fills: FieldGroups,
    /// `technical.cataloging.import_joins`.
    pub joins: FieldGroups,
    /// `technical.cataloging.import_keeps_missing`.
    pub keeps_missing: FieldGroups,
}

impl OverlayRules {
    /// What happens to the group `name`; the answer that keeps more, when several name it.
    #[must_use]
    pub fn of(self, name: &str) -> Overlay {
        [
            (self.protected, Overlay::Protect),
            (self.fills, Overlay::Fill),
            (self.joins, Overlay::Join),
            (self.keeps_missing, Overlay::KeepMissing),
        ]
        .into_iter()
        .find(|(groups, _)| groups.has(name))
        .map_or(Overlay::Replace, |(_, overlay)| overlay)
    }

    /// Whether every group is replaced, as when nobody chose.
    #[must_use]
    pub fn replaces_all(self) -> bool {
        self == Self::default()
    }

    /// The four answers from what happens to each group.
    #[must_use]
    pub fn from_each(rule: impl Fn(&str, &[u16]) -> Overlay) -> Self {
        let groups = |wanted: Overlay| {
            FieldGroups::pick(|name| {
                FIELD_GROUPS
                    .iter()
                    .any(|(group, tags, _)| *group == name && rule(group, tags) == wanted)
            })
        };
        Self {
            protected: groups(Overlay::Protect),
            fills: groups(Overlay::Fill),
            joins: groups(Overlay::Join),
            keeps_missing: groups(Overlay::KeepMissing),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_of_kohas_five_answers_has_its_own() {
        assert_eq!(
            Overlay::from_koha([false, false, false, false]),
            Overlay::Protect
        );
        assert_eq!(
            Overlay::from_koha([true, true, true, true]),
            Overlay::Replace
        );
        assert_eq!(
            Overlay::from_koha([true, false, false, false]),
            Overlay::Fill
        );
        assert_eq!(
            Overlay::from_koha([true, true, false, false]),
            Overlay::Join
        );
        assert_eq!(
            Overlay::from_koha([true, true, true, false]),
            Overlay::KeepMissing
        );
    }

    #[test]
    fn a_single_value_follows_the_rule() {
        let (ours, theirs) = (Some(&"ours"), Some(&"theirs"));
        for (rule, both, only_ours, only_theirs) in [
            (Overlay::Replace, "theirs", None, Some("theirs")),
            (Overlay::KeepMissing, "theirs", Some("ours"), Some("theirs")),
            (Overlay::Join, "ours", Some("ours"), Some("theirs")),
            (Overlay::Fill, "ours", Some("ours"), Some("theirs")),
            (Overlay::Protect, "ours", Some("ours"), None),
        ] {
            assert_eq!(rule.one(ours, theirs), Some(both), "{rule:?}");
            assert_eq!(rule.one(ours, None), only_ours, "{rule:?}");
            assert_eq!(rule.one(None, theirs), only_theirs, "{rule:?}");
        }
    }

    #[test]
    fn a_list_follows_the_rule() {
        let same = |a: &u8, b: &u8| a == b;
        for (rule, both, only_ours, only_theirs) in [
            (Overlay::Replace, vec![2, 3], vec![], vec![2, 3]),
            (Overlay::KeepMissing, vec![2, 3], vec![1, 2], vec![2, 3]),
            (Overlay::Join, vec![1, 2, 3], vec![1, 2], vec![2, 3]),
            (Overlay::Fill, vec![1, 2], vec![1, 2], vec![2, 3]),
            (Overlay::Protect, vec![1, 2], vec![1, 2], vec![]),
        ] {
            assert_eq!(rule.many(&[1, 2], &[2, 3], same), both, "{rule:?}");
            assert_eq!(rule.many(&[1, 2], &[], same), only_ours, "{rule:?}");
            assert_eq!(rule.many(&[], &[2, 3], same), only_theirs, "{rule:?}");
        }
    }

    #[test]
    fn the_answer_that_keeps_more_is_followed() {
        let rules = OverlayRules {
            protected: FieldGroups::from_text("title"),
            fills: FieldGroups::from_text("title,summary"),
            joins: FieldGroups::from_text("summary,subject,no such group"),
            keeps_missing: FieldGroups::from_text("subject,edition"),
        };
        assert_eq!(rules.of("title"), Overlay::Protect);
        assert_eq!(rules.of("summary"), Overlay::Fill);
        assert_eq!(rules.of("subject"), Overlay::Join);
        assert_eq!(rules.of("edition"), Overlay::KeepMissing);
        assert_eq!(rules.of("note"), Overlay::Replace);
        assert!(OverlayRules::default().replaces_all());
        assert!(!rules.replaces_all());
        // Read back group by group, each is in one answer alone.
        let each = OverlayRules::from_each(|name, _| rules.of(name));
        assert_eq!(each.fills.names().collect::<Vec<_>>(), ["summary"]);
        for (name, _, _) in FIELD_GROUPS {
            assert_eq!(each.of(name), rules.of(name), "{name}");
        }
    }

    #[test]
    fn a_property_belongs_to_one_group() {
        let mut seen = std::collections::BTreeSet::new();
        for (_, _, properties) in FIELD_GROUPS {
            for property in properties {
                assert!(seen.insert(property), "{property}");
            }
        }
        assert_eq!(group_of("genreForm"), "genre_form");
        assert_eq!(group_of("adminMetadata"), OTHER);
    }
}
