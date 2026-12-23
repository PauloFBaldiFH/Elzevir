// SPDX-License-Identifier: GPL-3.0-or-later
//! What a library may expect of a record
//! (docs/specs/catalog/quality-rules.md, items 1 to 6): a property of the ontology that
//! must have at least one value. The rule marks; it never stops a save.

use elzevir_data::bibframe;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};

use crate::statement::EntityKind;

/// What takes no rule (item 4): what a record always has, the structure of the catalogue
/// itself, and the cover, which has a list of its own.
const WITHOUT_RULE: &[(EntityKind, &str)] = &[
    (EntityKind::Work, "title"),
    (EntityKind::Work, "expressionOf"),
    (EntityKind::Work, "hasExpression"),
    (EntityKind::Work, "hasInstance"),
    (EntityKind::Work, "coverArt"),
    (EntityKind::Instance, "title"),
    (EntityKind::Instance, "instanceOf"),
    (EntityKind::Instance, "coverArt"),
    (EntityKind::Item, "itemOf"),
    (EntityKind::Item, "heldBy"),
    (EntityKind::Item, "status"),
    (EntityKind::Item, "usageAndAccessPolicy"),
];

/// The publication, asked for by its parts.
const PUBLICATION: &str = "provisionActivity";
/// Those parts, as rules name them.
pub const PUBLICATION_PARTS: [&str; 3] = [
    "provisionActivity.place",
    "provisionActivity.agent",
    "provisionActivity.date",
];

/// A property every record is expected to have.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct QualityRule {
    entity: EntityKind,
    property: &'static str,
}

/// The names given make no rule (item 4).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("no rule can expect {property} of {entity:?}")]
pub struct NoSuchRule {
    /// The entity given.
    pub entity: EntityKind,
    /// The property given.
    pub property: String,
}

/// Read through [`QualityRule::new`]: a name this build does not know is no rule.
impl<'de> Deserialize<'de> for QualityRule {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Named {
            entity: EntityKind,
            property: String,
        }
        let named = Named::deserialize(deserializer)?;
        Self::new(named.entity, &named.property).map_err(D::Error::custom)
    }
}

impl QualityRule {
    /// The rule that expects `property` of `entity`.
    ///
    /// # Errors
    ///
    /// [`NoSuchRule`] when the ontology does not give the entity that property, or no
    /// rule may name it.
    pub fn new(entity: EntityKind, property: &str) -> Result<Self, NoSuchRule> {
        offered(entity)
            .into_iter()
            .find(|rule| rule.property == property)
            .ok_or_else(|| NoSuchRule {
                entity,
                property: property.to_owned(),
            })
    }

    /// The entity it is about.
    #[must_use]
    pub const fn entity(&self) -> EntityKind {
        self.entity
    }

    /// The property it expects: a local name of the ontology, or one of
    /// [`PUBLICATION_PARTS`].
    #[must_use]
    pub const fn property(&self) -> &'static str {
        self.property
    }

    /// The property of the ontology the rule belongs to, without the part.
    #[must_use]
    pub fn ontology_property(&self) -> &'static str {
        self.property
            .split_once('.')
            .map_or(self.property, |(property, _)| property)
    }
}

/// Every rule a library may write about `entity`, in the order of the ontology. None for
/// a Hub.
#[must_use]
pub fn offered(entity: EntityKind) -> Vec<QualityRule> {
    if entity == EntityKind::Hub {
        return Vec::new();
    }
    let mut rules = Vec::new();
    for property in bibframe::properties_of(entity.bibframe()) {
        if WITHOUT_RULE.contains(&(entity, property.name)) {
            continue;
        }
        if entity == EntityKind::Instance && property.name == PUBLICATION {
            rules.extend(PUBLICATION_PARTS.map(|property| QualityRule { entity, property }));
        } else {
            rules.push(QualityRule {
                entity,
                property: property.name,
            });
        }
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(entity: EntityKind, property: &str) -> Result<QualityRule, NoSuchRule> {
        QualityRule::new(entity, property)
    }

    #[test]
    fn a_rule_names_a_property_of_its_entity() {
        assert!(rule(EntityKind::Work, "subject").is_ok());
        assert!(rule(EntityKind::Instance, "extent").is_ok());
        assert!(rule(EntityKind::Instance, "hasItem").is_ok());
        assert!(rule(EntityKind::Item, "shelfMark").is_ok());
        // An extent is an Instance's, and a name outside the ontology is nobody's.
        assert!(rule(EntityKind::Work, "extent").is_err());
        assert!(rule(EntityKind::Work, "numberOfPages").is_err());
        assert!(rule(EntityKind::Hub, "identifiedBy").is_err());
    }

    #[test]
    fn what_a_record_always_has_takes_no_rule() {
        for (entity, property) in WITHOUT_RULE {
            let named = bibframe::property(property).unwrap();
            assert!(named.applies_to(entity.bibframe()), "{property}");
            assert!(rule(*entity, property).is_err(), "{property}");
        }
    }

    #[test]
    fn the_publication_is_asked_for_by_its_parts() {
        assert!(rule(EntityKind::Instance, PUBLICATION).is_err());
        for part in PUBLICATION_PARTS {
            let rule = rule(EntityKind::Instance, part).unwrap();
            assert_eq!(rule.property(), part);
            assert_eq!(rule.ontology_property(), PUBLICATION);
            let (_, name) = part.split_once('.').unwrap();
            assert!(bibframe::property(name).is_some(), "{name}");
        }
    }

    #[test]
    fn a_rule_written_is_read_back_and_an_unknown_one_refused() {
        for entity in EntityKind::ALL {
            for rule in offered(entity) {
                let written = serde_json::to_string(&rule).unwrap();
                assert_eq!(serde_json::from_str::<QualityRule>(&written).unwrap(), rule);
            }
        }
        let unknown = r#"{"entity":"Work","property":"numberOfPages"}"#;
        assert!(serde_json::from_str::<QualityRule>(unknown).is_err());
    }
}
