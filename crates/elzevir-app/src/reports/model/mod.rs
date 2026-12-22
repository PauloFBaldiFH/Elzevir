// SPDX-License-Identifier: GPL-3.0-or-later
//! What a report can read: entities, typed fields and relations, declared once
//! (docs/specs/operations/reports.md, "Report model"; ADR 0027, decision 2).
//!
//! The compiler takes every identifier of a query from here and none from the person who
//! wrote the report. The declarations are in [`entities`]; adding a field is adding one line
//! there.

mod entities;

use serde::{Deserialize, Serialize};

use super::projections::Owner;
use crate::staff::Permission;

/// What one row of a report is, written in a definition by the name of its entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityId {
    /// `bf:Item`: one copy.
    Item,
    /// `bf:Instance`: one publication.
    Instance,
    /// `bf:Work`: one work, whatever its publications.
    Work,
    /// `bf:Hub`: what several Works are expressions of.
    Hub,
    /// `bf:Agent`: a name in the authority list, credited or not.
    Agent,
    /// What `bf:subject` leads to: a heading, in use or not.
    Subject,
    /// A branch of the library.
    Branch,
}

impl EntityId {
    /// Every entity, in the order they are offered.
    pub const ALL: [Self; 7] = [
        Self::Item,
        Self::Instance,
        Self::Work,
        Self::Hub,
        Self::Agent,
        Self::Subject,
        Self::Branch,
    ];

    /// The declaration of this entity.
    #[must_use]
    pub const fn entity(self) -> &'static Entity {
        match self {
            Self::Item => &entities::ITEM,
            Self::Instance => &entities::INSTANCE,
            Self::Work => &entities::WORK,
            Self::Hub => &entities::HUB,
            Self::Agent => &entities::AGENT,
            Self::Subject => &entities::SUBJECT,
            Self::Branch => &entities::BRANCH,
        }
    }
}

/// Which rows of an entity an operator may read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Every row of the institution.
    Institution,
    /// Only the rows of the branches granted to the operator for reports, by this column.
    GrantedBranch(&'static str),
}

/// One entity as its owner declares it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entity {
    /// Stable name in a definition.
    pub name: &'static str,
    /// Fluent message with its name.
    pub label: &'static str,
    /// The domain that answers for what it exposes.
    pub owner: Owner,
    /// Which rows an operator may read.
    pub scope: Scope,
    /// Where it is stored, one row per entity.
    pub table: &'static str,
    /// The integer column that identifies a row.
    pub key: &'static str,
    /// What can be shown, filtered and sorted by.
    pub fields: &'static [Field],
    /// Entities reached without multiplying rows.
    pub relations: &'static [Relation],
}

impl Entity {
    /// The field of this name, if the entity declares it.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&'static Field> {
        self.fields.iter().find(|field| field.name == name)
    }

    /// The relation of this name, if the entity declares it.
    #[must_use]
    pub fn relation(&self, name: &str) -> Option<&'static Relation> {
        self.relations.iter().find(|relation| relation.name == name)
    }
}

/// The type of a field, which decides its comparisons and how it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The integer that identifies a row of the entity it belongs to.
    Identifier,
    /// Text as written. Missing and empty text are the same answer.
    Text,
    /// A calendar day, stored as `YYYY-MM-DD`. Imported data may hold another text, which
    /// is no day.
    Date,
    /// An amount in cents of the library's currency.
    Money,
    /// Zero is no; any other number is yes.
    YesNo,
    /// A number the library names in a list of its own.
    Coded(CodeList),
    /// A number of a list the product fixes, whose names are interface text.
    Fixed(FixedList),
}

/// A list of classes the product fixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedList {
    /// `elzevir_domain::catalog::AgentKind`.
    AgentKind,
    /// `elzevir_domain::catalog::SubjectKind`.
    SubjectKind,
}

/// The list that names the values of a coded field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeList {
    /// The table of the list.
    pub table: &'static str,
    /// The column a coded field refers to.
    pub key: &'static str,
    /// The column with the name.
    pub label: &'static str,
    /// The column and value that pick one list out of a table that holds several.
    pub only: Option<(&'static str, &'static str)>,
    /// Whether the number zero says there is no value.
    pub zero_is_missing: bool,
}

/// Who may see a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exposure {
    /// Whoever may open the entity.
    Open,
    /// Only an account with this permission as well.
    Restricted(Permission),
    /// Personal data of a patron (docs/specs/circulation/lgpd.md, item 32), only for an
    /// account with this permission as well.
    Personal(Permission),
}

/// One field of an entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// Stable name in a definition, unique in the entity among fields and relations.
    pub name: &'static str,
    /// Fluent message with its name.
    pub label: &'static str,
    /// The type of its values.
    pub kind: Kind,
    /// The column of the entity's table that holds it.
    pub column: &'static str,
    /// Whether a row can have no value.
    pub optional: bool,
    /// Who may see it.
    pub exposure: Exposure,
}

impl Field {
    /// A required field anyone may see, stored in the column of the same name.
    const fn new(name: &'static str, label: &'static str, kind: Kind) -> Self {
        Self {
            name,
            label,
            kind,
            column: name,
            optional: false,
            exposure: Exposure::Open,
        }
    }

    const fn optional(self) -> Self {
        Self {
            optional: true,
            ..self
        }
    }

    const fn column(self, column: &'static str) -> Self {
        Self { column, ..self }
    }
}

/// A link to at most one row of another entity, which never multiplies rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relation {
    /// Stable name in a definition, unique in the entity among fields and relations.
    pub name: &'static str,
    /// Fluent message with its name.
    pub label: &'static str,
    /// How a row finds the other.
    pub link: Link,
    /// The entity it leads to.
    pub target: EntityId,
    /// Whether a row can lead nowhere.
    pub optional: bool,
}

/// How a row of an entity finds its one row of another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// This column of the entity's table holds the target's key.
    Column(&'static str),
    /// Many rows of another table lead to the target, and only the first counts.
    First(FirstOf),
}

/// The first row, in order, of a table that joins two entities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstOf {
    /// The table that joins them.
    pub table: &'static str,
    /// Its column with the key of the entity the relation starts from.
    pub from: &'static str,
    /// Its column with the key of the target.
    pub to: &'static str,
    /// Its yes or no column a row must have as yes to count.
    pub flag: &'static str,
    /// Its column that says which row comes first, unique for each `from`.
    pub order: &'static str,
}

/// What is wrong with a declaration, for the tests that hold the model together.
#[cfg(test)]
fn flaws(entity: &Entity) -> Vec<String> {
    use super::projections::permission_sees_patrons;
    use elzevir_data::personal_data::PERSONAL_TABLES;

    let personal_column = |table: &str, column: &str| {
        PERSONAL_TABLES
            .iter()
            .any(|declared| declared.table == table && declared.personal.contains(&column))
    };
    let word =
        |name: &str| !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    let mut flaws = Vec::new();
    let names: Vec<_> = (entity.fields.iter().map(|field| field.name))
        .chain(entity.relations.iter().map(|relation| relation.name))
        .collect();
    for (at, name) in names.iter().enumerate() {
        if names.iter().take(at).any(|earlier| earlier == name) {
            flaws.push(format!("{name} is declared twice"));
        }
        // A tag of an exchange format has digits; a name of the model never does.
        if !word(name) {
            flaws.push(format!("{name} is not a plain word"));
        }
    }
    for field in entity.fields {
        let personal = personal_column(entity.table, field.column);
        match field.exposure {
            Exposure::Personal(_) if !personal => {
                flaws.push(format!("{} is not a declared personal column", field.name));
            }
            Exposure::Personal(grant) if !permission_sees_patrons(grant) => {
                flaws.push(format!(
                    "{} needs a permission that sees patrons",
                    field.name
                ));
            }
            Exposure::Open | Exposure::Restricted(_) if personal => {
                flaws.push(format!("{} shows personal data unmarked", field.name));
            }
            _ => {}
        }
        if let Kind::Coded(list) = field.kind
            && personal_column(list.table, list.label)
        {
            flaws.push(format!("{} is named by personal data", field.name));
        }
    }
    flaws
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_declaration_of_the_model_holds() {
        for id in EntityId::ALL {
            let entity = id.entity();
            assert_eq!(flaws(entity), Vec::<String>::new(), "{}", entity.name);
            assert_eq!(serde_json::to_value(id).unwrap(), entity.name);
        }
    }

    #[test]
    fn a_wrong_declaration_is_found() {
        // The test above is only as good as `flaws`: each mistake it guards against is made
        // here on a made-up entity over the patrons table.
        const WRONG: Entity = Entity {
            name: "patron",
            label: "",
            owner: Owner::Patrons,
            scope: Scope::GrantedBranch("branch_id"),
            table: "patrons",
            key: "id",
            fields: &[
                Field::new("surname", "", Kind::Text),
                Field {
                    exposure: Exposure::Personal(Permission::Cataloguing),
                    ..Field::new("email", "", Kind::Text)
                },
                Field {
                    exposure: Exposure::Personal(Permission::SeePatrons),
                    ..Field::new("enrolled", "", Kind::Date)
                },
                Field {
                    exposure: Exposure::Personal(Permission::SeePatrons),
                    ..Field::new("phone", "", Kind::Text)
                },
                Field::new("enrolled", "", Kind::Date),
                Field::new("tag_100", "", Kind::Date).column("expires"),
            ],
            relations: &[],
        };
        assert_eq!(
            flaws(&WRONG),
            [
                "enrolled is declared twice",
                "tag_100 is not a plain word",
                "surname shows personal data unmarked",
                "email needs a permission that sees patrons",
                "enrolled is not a declared personal column",
            ]
        );
    }

    #[test]
    fn catalog_entities_have_a_bibframe_name_and_are_open_to_the_institution() {
        use elzevir_data::bibframe::{classes, properties};

        for id in EntityId::ALL {
            let entity = id.entity();
            assert_eq!(entity.scope, Scope::Institution, "{}", entity.name);
            let class = |name: &str| name.to_lowercase() == entity.name;
            let named = classes().iter().any(|term| class(term.name))
                // A subject may be of any class, so the ontology only has the property.
                || properties().iter().any(|term| class(term.name));
            assert_eq!(named, entity.owner == Owner::Catalog, "{}", entity.name);
        }
    }

    #[test]
    fn an_item_leads_to_its_work_without_multiplying_rows() {
        let instance = EntityId::Item.entity().relation("instance").unwrap();
        let work = instance.target.entity().relation("work").unwrap();
        assert_eq!(work.target, EntityId::Work);
        assert!(work.target.entity().field("title").is_some());
        assert!(EntityId::Item.entity().field("title").is_none());
        assert!(EntityId::Work.entity().relation("instance").is_none());
        let agent = work.target.entity().relation("primary_agent").unwrap();
        assert!(matches!(agent.link, Link::First(_)) && agent.optional);
    }
}
