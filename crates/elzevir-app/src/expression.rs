// SPDX-License-Identifier: GPL-3.0-or-later
//! "+ Work": a new Work beside a stored one, as another expression of the same work in a
//! Hub or as a related Work (docs/specs/catalog/record-creation.md, items 23 to 28).

use elzevir_domain::catalog::{WorkId, WorkRelationKind};
use serde::{Deserialize, Serialize};

use crate::catalog::{NewRecord, NewWorkRelation};
use crate::editing::Edit;

/// A Work and its first Instance added beside the stored Work `of`: as another expression
/// in its Hub, or related to it. A contributor or subject with the heading of one of
/// `of`'s names that same authority (item 25).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewWorkBeside {
    /// The stored Work the new one stands beside.
    pub of: WorkId,
    /// The new Work and its first Instance. The writer sets its Hub: the one of `of` for
    /// an expression, none for a related Work.
    pub record: NewRecord,
}

/// How the new Work stands to the stored one, named by the BIBFRAME property that says
/// it (item 24).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewWorkKind {
    /// Another expression of the same work (`bf:expressionOf` the Hub): a revised text,
    /// another version.
    Expression,
    /// A translation: another expression in the Hub, and `bf:translationOf` the stored
    /// Work.
    Translation,
    /// A different work related to the stored one; no Hub joins them.
    Related(WorkRelationKind),
}

impl NewWorkKind {
    /// Every kind, in the order the form offers them.
    pub const ALL: [Self; 6] = [
        Self::Expression,
        Self::Translation,
        Self::Related(WorkRelationKind::AdaptationOf),
        Self::Related(WorkRelationKind::PartOf),
        Self::Related(WorkRelationKind::SupplementTo),
        Self::Related(WorkRelationKind::ContinuationOf),
    ];

    /// The BIBFRAME property, which the form sends.
    #[must_use]
    pub const fn property(self) -> &'static str {
        match self {
            Self::Expression => "expressionOf",
            Self::Translation | Self::Related(WorkRelationKind::TranslationOf) => "translationOf",
            Self::Related(WorkRelationKind::AdaptationOf) => "derivativeOf",
            Self::Related(WorkRelationKind::PartOf) => "partOf",
            Self::Related(WorkRelationKind::SupplementTo) => "supplementTo",
            Self::Related(WorkRelationKind::ContinuationOf) => "continues",
        }
    }

    /// The kind the form sent; `None` for anything else.
    #[must_use]
    pub fn parse(property: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.property() == property)
    }

    /// Whether the new Work joins the stored Work's Hub.
    #[must_use]
    pub const fn joins_hub(self) -> bool {
        matches!(self, Self::Expression | Self::Translation)
    }

    /// How the new Work relates to the stored one, besides the Hub they may share.
    #[must_use]
    pub const fn relation(self) -> Option<WorkRelationKind> {
        match self {
            Self::Expression => None,
            Self::Translation => Some(WorkRelationKind::TranslationOf),
            Self::Related(kind) => Some(kind),
        }
    }

    /// The edit that adds `record` as this kind of Work beside `of`: in the Hub for an
    /// expression, with a translation also `bf:translationOf` the stored Work; with only
    /// the relation for a related Work.
    #[must_use]
    pub fn edit(self, of: WorkId, mut record: NewRecord) -> Edit {
        record.hub = None;
        if let Some(kind) = self.relation() {
            record.relations.push(NewWorkRelation { kind, work: of });
        }
        let new = Box::new(NewWorkBeside { of, record });
        if self.joins_hub() {
            Edit::NewExpression(new)
        } else {
            Edit::NewRelatedWork(new)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::NewInstance;

    fn record() -> NewRecord {
        NewRecord {
            work_title: "Le jeu".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: Some(crate::catalog::HubLink::Stored(
                elzevir_domain::catalog::HubId(9),
            )),
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            instance: NewInstance::default(),
            items: crate::catalog::RecordItems::default(),
            source: None,
        }
    }

    #[test]
    fn every_kind_is_read_back_from_its_property() {
        for kind in NewWorkKind::ALL {
            assert_eq!(NewWorkKind::parse(kind.property()), Some(kind));
        }
        assert_eq!(NewWorkKind::parse("relatedTo"), None);
        assert_eq!(NewWorkKind::parse(""), None);
    }

    #[test]
    fn an_expression_joins_the_hub_with_no_relation() {
        let Edit::NewExpression(new) = NewWorkKind::Expression.edit(WorkId(4), record()) else {
            panic!("an expression goes to the Hub");
        };
        assert_eq!(new.of, WorkId(4));
        assert!(new.record.relations.is_empty());
        assert_eq!(new.record.hub, None);
    }

    #[test]
    fn a_translation_joins_the_hub_and_names_its_original() {
        let Edit::NewExpression(new) = NewWorkKind::Translation.edit(WorkId(4), record()) else {
            panic!("a translation goes to the Hub");
        };
        assert_eq!(
            new.record.relations,
            vec![NewWorkRelation {
                kind: WorkRelationKind::TranslationOf,
                work: WorkId(4)
            }]
        );
    }

    #[test]
    fn a_related_work_stays_out_of_any_hub() {
        let kind = NewWorkKind::Related(WorkRelationKind::ContinuationOf);
        let Edit::NewRelatedWork(new) = kind.edit(WorkId(4), record()) else {
            panic!("a related Work is a family of its own");
        };
        assert_eq!(new.record.hub, None);
        assert_eq!(
            new.record.relations,
            vec![NewWorkRelation {
                kind: WorkRelationKind::ContinuationOf,
                work: WorkId(4)
            }]
        );
    }
}
