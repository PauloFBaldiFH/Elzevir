// SPDX-License-Identifier: GPL-3.0-or-later
//! What a report can read: entities, typed fields and relations, declared once
//! (docs/specs/operations/reports.md, "Report model"; ADR 0027, decision 2).
//!
//! The compiler takes every identifier of a query from here and none from the person who
//! wrote the report. The declarations are in [`entities`]; adding a field is adding one line
//! there.

mod entities;

use jiff::ToSpan;
use jiff::civil::Date;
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
    /// `bf:Contribution`: one Agent credited on one Work, in one place of its list.
    Contribution,
    /// One `bf:subject` of one Work.
    WorkSubject,
    /// One `bf:language` of the content of one Work.
    WorkLanguage,
    /// `bf:Relation`: one link from a Work to another, in the direction it is recorded.
    WorkRelation,
    /// `bf:Identifier`: one identifier of one Instance.
    Identifier,
    /// A branch of the library.
    Branch,
}

impl EntityId {
    /// Every entity, in the order they are offered.
    pub const ALL: [Self; 12] = [
        Self::Item,
        Self::Instance,
        Self::Work,
        Self::Hub,
        Self::Agent,
        Self::Subject,
        Self::Contribution,
        Self::WorkSubject,
        Self::WorkLanguage,
        Self::WorkRelation,
        Self::Identifier,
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
            Self::Contribution => &entities::CONTRIBUTION,
            Self::WorkSubject => &entities::WORK_SUBJECT,
            Self::WorkLanguage => &entities::WORK_LANGUAGE,
            Self::WorkRelation => &entities::WORK_RELATION,
            Self::Identifier => &entities::IDENTIFIER,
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
    /// The integer columns that identify a row, in the order rows follow when nothing else
    /// sorts them: one, or the row it belongs to and its position there.
    pub key: &'static [&'static str],
    /// What can be shown, filtered and sorted by.
    pub fields: &'static [Field],
    /// Entities reached without multiplying rows.
    pub relations: &'static [Relation],
    /// Entities of which one row can have many, never followed by a column.
    pub many: &'static [Many],
}

impl Entity {
    /// The column relations and lists refer to. An entity with a longer key is an entry of a
    /// list, and nothing refers to it.
    #[must_use]
    pub fn identifier(&self) -> &'static str {
        self.key.first().copied().unwrap_or("id")
    }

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

    /// The link to many rows of this name, if the entity declares it.
    #[must_use]
    pub fn many(&self, name: &str) -> Option<&'static Many> {
        self.many.iter().find(|many| many.name == name)
    }
}

/// The type of a field, which decides its comparisons and how it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The integer that identifies a row of the entity it belongs to.
    Identifier,
    /// A whole number: a count, or a position in a list.
    Number,
    /// Text as written. Missing and empty text are the same answer.
    Text,
    /// Text as written that says where an Item stands: it is ordered as the shelf is.
    CallNumber,
    /// A calendar day, stored as `YYYY-MM-DD`. Imported data may hold another text, which
    /// is no day.
    Date,
    /// An amount in cents of the library's currency.
    Money,
    /// Zero is no; any other number is yes.
    YesNo,
    /// A number the library names in a list of its own.
    Coded(CodeList),
    /// A number of a list the product fixes, whose names are interface text or terms of
    /// BIBFRAME.
    Fixed(FixedList),
}

/// A list of classes the product fixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedList {
    /// `elzevir_domain::catalog::AgentKind`.
    AgentKind,
    /// `elzevir_domain::catalog::SubjectKind`.
    SubjectKind,
    /// `elzevir_domain::catalog::IdentifierKind`.
    IdentifierKind,
    /// The BIBFRAME class of each `IdentifierKind`. A number that is none of them has none.
    IdentifierClass,
    /// `elzevir_domain::catalog::WorkRelationKind`.
    WorkRelationKind,
    /// The BIBFRAME property of each `WorkRelationKind`. A number that is none of them has
    /// none.
    WorkRelationProperty,
    /// `crate::material::ContentKind`.
    ContentKind,
    /// `crate::material::CarrierKind`.
    CarrierKind,
    /// The days of the week, from 0 for Sunday, as the calendar of the library numbers them.
    Weekday,
    /// The months of a year, from 1.
    MonthOfYear,
    /// The Dewey main classes, each by its first number: 0, 100, and so on to 900.
    MainClass,
}

/// What a calendar day is part of, or is within it. A field of days has them all, each named
/// after a dot (`acquired_on.month`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayPart {
    /// The year, a number.
    Year,
    /// The month of its year, held as its first day.
    Month,
    /// The week, held as its first day, a Sunday.
    Week,
    /// The month whatever the year.
    MonthOfYear,
    /// The day of the month, a number.
    DayOfMonth,
    /// The day of the week.
    Weekday,
}

impl DayPart {
    /// Every part, the longest first.
    pub const ALL: [Self; 6] = [
        Self::Year,
        Self::Month,
        Self::Week,
        Self::MonthOfYear,
        Self::DayOfMonth,
        Self::Weekday,
    ];

    /// How a definition names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Year => "year",
            Self::Month => "month",
            Self::Week => "week",
            Self::MonthOfYear => "month_of_year",
            Self::DayOfMonth => "day_of_month",
            Self::Weekday => "weekday",
        }
    }

    /// The type of its values.
    #[must_use]
    pub const fn kind(self) -> Kind {
        match self {
            Self::Year | Self::DayOfMonth => Kind::Number,
            Self::Month | Self::Week => Kind::Date,
            Self::MonthOfYear => Kind::Fixed(FixedList::MonthOfYear),
            Self::Weekday => Kind::Fixed(FixedList::Weekday),
        }
    }

    /// The day that stands for the month or the week of this one, which is itself in the
    /// other parts.
    #[must_use]
    pub fn start(self, day: Date) -> Date {
        match self {
            Self::Month => day.first_of_month(),
            Self::Week => {
                let since = i64::from(day.weekday().to_sunday_zero_offset());
                day.saturating_sub(since.days())
            }
            Self::Year | Self::MonthOfYear | Self::DayOfMonth | Self::Weekday => day,
        }
    }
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
    pub only: Option<(&'static str, Pick)>,
    /// Whether the number zero says there is no value.
    pub zero_is_missing: bool,
    /// The `GLOB` pattern a name must fit; one that does not is no value.
    pub like: Option<&'static str>,
}

/// The branches, for an answer picked by the name of the branch.
pub const BRANCHES: CodeList = CodeList {
    table: "branches",
    key: "id",
    label: "name",
    only: None,
    zero_is_missing: false,
    like: None,
};

/// The value that picks one list out of a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// A word.
    Text(&'static str),
    /// A number the product fixes.
    Number(u8),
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
    /// Where its value comes from.
    pub source: Source,
    /// Whether a row can have no value.
    pub optional: bool,
    /// Who may see it.
    pub exposure: Exposure,
}

/// Where the value of a field comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// This column of the entity's table.
    Column(&'static str),
    /// The rows of another entity that belong to this one: how many, for a number, or
    /// whether there is any, for a yes or no.
    Rows(Rows),
    /// Yes for the row with the lowest position among those of the same parent, the first
    /// column of the key.
    First,
    /// The year in this column, which holds a date as the publication writes it.
    Year(&'static str),
    /// The Dewey main class of the call number in this column, when it begins with a class.
    MainClass(&'static str),
    /// The first entry of one list of this row that is of one kind.
    Entry(EntryOf),
    /// What kind of content an Instance has, by its classes and those of its Work.
    Content,
    /// What carries the content of an Instance, by its classes.
    Carrier,
    /// A note of an Item.
    Note(NoteOf),
}

/// The first entry of a list, in its order, with a number the product fixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryOf {
    /// The [`Many`] link that leads to the list.
    pub list: &'static str,
    /// The field of the list that must have the number.
    pub kind: &'static str,
    /// The number.
    pub is: u8,
    /// The field of the list that is read.
    pub value: &'static str,
}

/// Which of the notes of an Item (docs/specs/catalog/item-batches.md, item 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteOf {
    /// The one the OPAC shows.
    Public,
    /// The one only staff see.
    Staff,
}

/// Rows of another entity that belong to a row, each counted once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rows {
    /// The [`Many`] links to follow, by name, each from the entity the one before leads to.
    pub through: &'static [&'static str],
    /// The yes or no field of the last entity that a row must have as yes to count.
    pub only: Option<&'static str>,
}

impl Field {
    /// A required field anyone may see, stored in the column of the same name.
    const fn new(name: &'static str, label: &'static str, kind: Kind) -> Self {
        Self {
            name,
            label,
            kind,
            source: Source::Column(name),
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

    /// Read from somewhere else than a column of the row. It can always be missing.
    const fn from(self, source: Source) -> Self {
        Self {
            source,
            optional: true,
            ..self
        }
    }

    const fn column(self, column: &'static str) -> Self {
        Self {
            source: Source::Column(column),
            ..self
        }
    }

    /// Computed from the rows reached through these links.
    const fn rows(self, through: &'static [&'static str]) -> Self {
        Self {
            source: Source::Rows(Rows {
                through,
                only: None,
            }),
            ..self
        }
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

/// A link to any number of rows of another entity. It enters a report as "has some", as "has
/// none", or as a count, so it never multiplies rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Many {
    /// Stable name in a definition, unique in the entity among fields and relations.
    pub name: &'static str,
    /// Fluent message with its name.
    pub label: &'static str,
    /// The entity it leads to.
    pub target: EntityId,
    /// The column of the target's table that holds the key of this entity.
    pub column: &'static str,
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
        .chain(entity.many.iter().map(|many| many.name))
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
        let personal = match field.source {
            Source::Column(column) | Source::Year(column) | Source::MainClass(column) => {
                personal_column(entity.table, column)
            }
            Source::Rows(rows) => {
                let counts = matches!(field.kind, Kind::Number | Kind::YesNo);
                if !counts || !reaches(entity, rows) {
                    flaws.push(format!("{} counts nothing", field.name));
                }
                false
            }
            Source::First => {
                if field.kind != Kind::YesNo || entity.key.len() != 2 {
                    flaws.push(format!("{} has no position to be first in", field.name));
                }
                false
            }
            Source::Entry(entry) => {
                let list = (entity.many(entry.list)).map(|many| many.target.entity());
                let found = list.is_some_and(|list| {
                    let kept_as = (list.field(entry.value)).map(|field| field.kind);
                    list.field(entry.kind).is_some() && kept_as == Some(field.kind)
                });
                if !found {
                    flaws.push(format!("{} is in no list", field.name));
                }
                false
            }
            Source::Content | Source::Carrier => {
                let list = match field.source {
                    Source::Content => FixedList::ContentKind,
                    _ => FixedList::CarrierKind,
                };
                if entity.table != "instances" || field.kind != Kind::Fixed(list) {
                    flaws.push(format!("{} is not of an Instance", field.name));
                }
                false
            }
            Source::Note(_) => {
                if entity.table != "items" || field.kind != Kind::Text {
                    flaws.push(format!("{} is not a note of an Item", field.name));
                }
                false
            }
        };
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

/// Whether the links of a count exist and end where its condition is a yes or no.
#[cfg(test)]
fn reaches(entity: &Entity, rows: Rows) -> bool {
    let mut names = rows.through.iter();
    let last = names
        .next()
        .and_then(|name| entity.many(name))
        .and_then(|first| names.try_fold(first, |many, name| many.target.entity().many(name)));
    last.is_some_and(|last| {
        rows.only.is_none_or(|only| {
            (last.target.entity().field(only)).is_some_and(|field| field.kind == Kind::YesNo)
        })
    })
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
            key: &["id"],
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
                Field::new("items", "", Kind::Number).rows(&["loans"]),
                Field {
                    source: Source::First,
                    ..Field::new("first", "", Kind::YesNo)
                },
                Field::new("isbn", "", Kind::Text).from(Source::Entry(EntryOf {
                    list: "identifiers",
                    kind: "kind",
                    is: 1,
                    value: "value",
                })),
                Field::new("content", "", Kind::Text).from(Source::Content),
                Field::new("note", "", Kind::Number).from(Source::Note(NoteOf::Staff)),
            ],
            relations: &[],
            many: &[],
        };
        assert_eq!(
            flaws(&WRONG),
            [
                "enrolled is declared twice",
                "tag_100 is not a plain word",
                "surname shows personal data unmarked",
                "email needs a permission that sees patrons",
                "enrolled is not a declared personal column",
                "items counts nothing",
                "first has no position to be first in",
                "isbn is in no list",
                "content is not of an Instance",
                "note is not a note of an Item",
            ]
        );
    }

    #[test]
    fn catalog_entities_have_a_bibframe_name_and_are_open_to_the_institution() {
        use elzevir_data::bibframe::{classes, properties};

        for id in EntityId::ALL {
            let entity = id.entity();
            assert_eq!(entity.scope, Scope::Institution, "{}", entity.name);
            // The rows of a Work's lists say whose list it is.
            let term = entity.name.trim_start_matches("work_");
            let class = |name: &str| name.to_lowercase() == term;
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
        assert!(EntityId::Work.entity().relation("instances").is_none());
        assert!(EntityId::Work.entity().many("instances").is_some());
        let agent = work.target.entity().relation("primary_agent").unwrap();
        assert!(matches!(agent.link, Link::First(_)) && agent.optional);
    }
}
