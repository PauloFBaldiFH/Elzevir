// SPDX-License-Identifier: GPL-3.0-or-later
//! Reports of the catalog the product brings written (docs/specs/operations/reports.md,
//! "Ready reports").

/// A report anyone who may open the Studio can take a copy of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ready {
    /// Items by main class and kind of content, as the fixed report of the collection.
    Collection,
    /// How many Works name each Agent.
    Authors,
    /// The publishers with the most Instances.
    Publishers,
}

impl Ready {
    /// Every one, in the order they are offered.
    pub const ALL: [Self; 3] = [Self::Collection, Self::Authors, Self::Publishers];

    /// Its name in an address and a form.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Collection => "collection",
            Self::Authors => "authors",
            Self::Publishers => "publishers",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn by_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|ready| ready.name() == name)
    }

    /// The key of its title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Collection => "reports-collection",
            Self::Authors => "studio-ready-authors",
            Self::Publishers => "studio-ready-publishers",
        }
    }

    /// Its definition, of version 2.
    #[must_use]
    pub const fn definition(self) -> &'static str {
        match self {
            Self::Collection => {
                r#"{
                    "version": 2, "entity": "item",
                    "show": {"summary": {
                        "groups": [{"field": "main_class"}],
                        "across": "instance.content",
                        "measures": [{"of": {"count": "id"}}],
                        "totals": true
                    }},
                    "filter": {"where": {"field": "withdrawn", "is": "no"}}
                }"#
            }
            Self::Authors => {
                r#"{
                    "version": 2, "entity": "contribution",
                    "show": {"summary": {
                        "groups": [{"field": "agent.heading"}],
                        "measures": [{"of": {"distinct": "work.id"}}]
                    }}
                }"#
            }
            Self::Publishers => {
                r#"{
                    "version": 2, "entity": "instance",
                    "show": {"summary": {
                        "groups": [{"field": "publisher"}],
                        "measures": [{"of": {"count": "id"}}],
                        "order": [{"by": {"measure": {"count": "id"}}, "descending": true}]
                    }},
                    "filter": {"where": {"field": "publisher", "is": "present"}},
                    "limit": 50
                }"#
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reports::definition::open;

    #[test]
    fn each_is_a_report_found_by_its_name() {
        for ready in Ready::ALL {
            let report = open(ready.definition()).unwrap();
            assert_eq!(report.questions().count(), 0, "it opens and runs");
            assert_eq!(Ready::by_name(ready.name()), Some(ready));
        }
        assert_eq!(Ready::by_name("other"), None);
    }
}
