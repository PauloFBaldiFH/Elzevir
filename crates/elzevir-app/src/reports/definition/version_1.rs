// SPDX-License-Identifier: GPL-3.0-or-later
//! Version 1 read as version 2 (docs/specs/operations/reports.md, "Report definition",
//! items 10 to 13). A stored revision is never rewritten: it is converted each time it opens.

use super::{
    By, Checked, Column, Condition, Definition, Filter, MAX_TEXT, Measure, Measurement, Operand,
    Order, Path, Question, ReadError, Related, Rows, Show, Shown, Summary, Test, Version2,
};
use crate::reports::catalog::{
    Aggregation, BlockSource, ColumnAggregate, Field, InventorySource, Membership,
    MembershipOperand,
};
use crate::reports::model::EntityId;
use crate::reports::studio::{self, Predicate};

/// The one number a version 1 report asked for, as the question it becomes.
const VALUE: &str = "value";

/// The budget whose funds a version 1 report was of, as the question it becomes.
const BUDGET: &str = "budget";

/// Why a definition does not open.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// Not of the format it says it is.
    #[error(transparent)]
    Read(#[from] ReadError),
    /// Of version 1, and with no version 2.
    #[error(transparent)]
    Unconverted(#[from] Unconverted),
}

/// Why a version 1 definition has no version 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Unconverted {
    /// Version 1 itself refuses it, so no report was ever run from it.
    #[error("not a valid definition of format version 1")]
    Invalid,
    /// It adds up loans or patrons by branch, which are not in the report model yet, and stays
    /// on its own path.
    #[error("the report model does not have the rows this definition adds up")]
    NotInTheModel,
}

/// Opens a stored, imported, or submitted definition of either format.
///
/// # Errors
/// Returns why the text is no report, or why its version 1 has no version 2.
pub fn open(text: &str) -> Result<Checked, OpenError> {
    // Only version 2 names an entity; in version 1 the number was the source.
    #[derive(serde::Deserialize)]
    struct Format {
        entity: Option<serde::de::IgnoredAny>,
    }

    if text.chars().nth(MAX_TEXT).is_some() {
        return Err(ReadError::TooLong.into());
    }
    let format: Format = serde_json::from_str(text).map_err(ReadError::from)?;
    if format.entity.is_some() {
        return Ok(Definition::read(text)?);
    }
    let old: studio::Definition = serde_json::from_str(text).map_err(ReadError::from)?;
    let new = convert(&old)?;
    Ok(new.check().map_err(ReadError::from)?)
}

/// The version 2 of a version 1 definition: the same rows for the same number asked.
///
/// # Errors
/// Returns why it has none.
pub fn convert(old: &studio::Definition) -> Result<Definition, Unconverted> {
    // Whatever version 1 compiles is valid in it, and nothing else is.
    let source = match InventorySource::for_version(old.version) {
        Some(source) if old.sql().is_some() => source.into(),
        None if old.fund_sql().is_some() => BlockSource::FundOrders,
        None if old.branch_sql().is_some() => return Err(Unconverted::NotInTheModel),
        _ => return Err(Unconverted::Invalid),
    };
    let of_a_budget = source == BlockSource::FundOrders;
    let entity = entity(source)?;
    let column = |&field: &Field| {
        Ok(Column {
            field: path(source, field)?,
            title: None,
        })
    };
    let show = match &old.count {
        None => Show::Rows(Rows {
            columns: (old.columns.iter())
                .map(|field| column(field).map(Shown::Field))
                .collect::<Result<_, _>>()?,
            // The budget page has its funds by code.
            order: (of_a_budget.then(|| Order {
                by: By::Field(Path("code".to_owned())),
                descending: false,
            }))
            .into_iter()
            .collect(),
            totals: Vec::new(),
        }),
        Some(aggregation) => Show::Summary(Summary {
            groups: groups(source, &old.group_by)?,
            across: None,
            measures: measures(source, &old.columns, aggregation)?,
            order: Vec::new(),
            keep: None,
            totals: false,
            chart: None,
        }),
    };
    let mut asks = false;
    let filter = old
        .filter
        .as_ref()
        .map(|filter| part(source, filter, true, &mut asks))
        .transpose()?;
    // The budget was asked beside the report, not in it.
    let budget = of_a_budget.then(|| {
        Filter::Where(Condition {
            field: Path("budget.id".to_owned()),
            is: Test::Equal(Operand::Question(BUDGET.to_owned())),
        })
    });
    let filter = match (budget, filter) {
        (Some(budget), Some(filter)) => Some(Filter::All(vec![budget, filter])),
        (budget, filter) => budget.or(filter),
    };
    let asked = [(of_a_budget, BUDGET), (asks, VALUE)];
    Ok(Definition {
        version: Version2,
        entity,
        questions: (asked.into_iter())
            .filter(|(asks, _)| *asks)
            .map(|(_, name)| Question {
                name: name.to_owned(),
                title: None,
            })
            .collect(),
        show,
        filter,
        limit: None,
    })
}

const fn entity(source: BlockSource) -> Result<EntityId, Unconverted> {
    let source = match source {
        BlockSource::Inventory(source) => source,
        BlockSource::FundOrders => return Ok(EntityId::Fund),
        BlockSource::Assigned(_) => return Err(Unconverted::NotInTheModel),
    };
    Ok(match source {
        InventorySource::Inventory | InventorySource::Bibliographic => EntityId::Item,
        InventorySource::Works | InventorySource::WorkHoldings => EntityId::Work,
        InventorySource::Instances | InventorySource::InstanceHoldings => EntityId::Instance,
        InventorySource::Hubs | InventorySource::HubHoldings => EntityId::Hub,
        InventorySource::Agents => EntityId::Agent,
        InventorySource::Subjects => EntityId::Subject,
        InventorySource::Contributions => EntityId::Contribution,
        InventorySource::WorkSubjects => EntityId::WorkSubject,
        InventorySource::WorkLanguages => EntityId::WorkLanguage,
        InventorySource::WorkRelations => EntityId::WorkRelation,
        InventorySource::InstanceIdentifiers => EntityId::Identifier,
    })
}

/// Where the model has a field of a version 1 source.
fn path(source: BlockSource, field: Field) -> Result<Path, Unconverted> {
    let entity = entity(source)?;
    // The record a row is, or the way to the record it belongs to.
    let to_work = match entity {
        EntityId::Work => "",
        EntityId::Item | EntityId::Identifier => "instance.work.",
        _ => "work.",
    };
    let record = |own: EntityId, way: &str| {
        if entity == own {
            "id".to_owned()
        } else {
            format!("{way}id")
        }
    };
    Ok(Path(match field {
        Field::ItemId => "id".to_owned(),
        Field::InstanceId => record(EntityId::Instance, "instance."),
        Field::WorkId => record(EntityId::Work, to_work),
        Field::HubId => record(EntityId::Hub, &format!("{to_work}hub.")),
        Field::AgentId => record(EntityId::Agent, "agent."),
        Field::SubjectId => record(EntityId::Subject, "subject."),
        Field::RelatedWorkId => "related_work.id".to_owned(),
        Field::HomeBranchId => "home_branch.id".to_owned(),
        Field::HoldingBranchId => "holding_branch.id".to_owned(),
        Field::RelatedHasItems => "related_work.has_items".to_owned(),
        Field::ThesaurusId | Field::IsUncontrolled => {
            let way = if entity == EntityId::Subject {
                ""
            } else {
                "subject."
            };
            let name = if field == Field::ThesaurusId {
                "thesaurus"
            } else {
                "uncontrolled"
            };
            format!("{way}{name}")
        }
        Field::ContributionPosition
        | Field::SubjectPosition
        | Field::LanguagePosition
        | Field::RelationPosition
        | Field::IdentifierPosition => "position".to_owned(),
        Field::AgentKind | Field::SubjectKind | Field::RelationKind | Field::IdentifierKind => {
            "kind".to_owned()
        }
        Field::RoleId => "role".to_owned(),
        Field::LanguageId => "language".to_owned(),
        Field::IdentifierClass => "class".to_owned(),
        Field::RelationProperty => "property".to_owned(),
        Field::IsFirst => "first".to_owned(),
        Field::Withdrawn
        | Field::WorkCount
        | Field::InstanceCount
        | Field::ItemCount
        | Field::WithdrawnCount
        | Field::HasItems
        | Field::HasWorks
        | Field::HasContributions
        | Field::HasAssignments
        | Field::IsPrimary
        | Field::LanguageCode
        | Field::AllocatedAmount
        | Field::SpentAmount
        | Field::AvailableAmount
        | Field::OrderedAmount => field.name().to_owned(),
        Field::FundCode => "code".to_owned(),
        Field::FundName => "name".to_owned(),
        // Fields of the sources that are not in the model.
        Field::Registered
        | Field::Active
        | Field::BranchName
        | Field::Checkouts
        | Field::Returns
        | Field::LocalUses => return Err(Unconverted::NotInTheModel),
    }))
}

/// What a summary groups by. Version 1 showed a branch as its number with the name beside it.
fn groups(source: BlockSource, fields: &[Field]) -> Result<Vec<Column>, Unconverted> {
    let mut groups = Vec::new();
    for &field in fields {
        groups.push(path(source, field)?);
        let name = match field {
            Field::HomeBranchId => "home_branch.name",
            Field::HoldingBranchId => "holding_branch.name",
            _ => continue,
        };
        groups.push(Path(name.to_owned()));
    }
    let column = |field| Column { field, title: None };
    Ok(groups.into_iter().map(column).collect())
}

fn measures(
    source: BlockSource,
    fields: &[Field],
    aggregation: &Aggregation,
) -> Result<Vec<Measure>, Unconverted> {
    let pairs = aggregation.measures(fields).ok_or(Unconverted::Invalid)?;
    pairs
        .into_iter()
        .map(|(field, operation)| {
            let field = path(source, field)?;
            Ok(Measure {
                share: false,
                of: match operation {
                    ColumnAggregate::Present => Measurement::Count(field),
                    ColumnAggregate::Distinct => Measurement::Distinct(field),
                    ColumnAggregate::Sum => Measurement::Sum(field),
                    ColumnAggregate::Avg => Measurement::Average(field),
                    ColumnAggregate::Min => Measurement::Least(field),
                    ColumnAggregate::Max => Measurement::Greatest(field),
                },
                title: None,
            })
        })
        .collect()
}

/// The filter that is true for the rows where `old` is `wanted`.
///
/// In version 1 a comparison with a missing value was neither true nor false, and its denial
/// was not true either. In version 2 it is false, so a denial would let those rows in. The
/// denial is carried down to the comparisons instead, where its opposite leaves them out too.
fn part(
    source: BlockSource,
    old: &Predicate,
    wanted: bool,
    asks: &mut bool,
) -> Result<Filter, Unconverted> {
    let mut compare = |field: Field, yes: fn(Operand) -> Test, no: fn(Operand) -> Test| {
        *asks = true;
        let test = if wanted { yes } else { no };
        condition(source, field, test(Operand::Question(VALUE.to_owned())))
    };
    let fixed =
        |field: Field, yes: Test, no: Test| condition(source, field, if wanted { yes } else { no });
    match old {
        Predicate::Equal(f) => compare(*f, Test::Equal, Test::NotEqual),
        Predicate::NotEqual(f) => compare(*f, Test::NotEqual, Test::Equal),
        Predicate::Greater(f) => compare(*f, Test::More, Test::AtMost),
        Predicate::LessOrEqual(f) => compare(*f, Test::AtMost, Test::More),
        Predicate::Less(f) => compare(*f, Test::Less, Test::AtLeast),
        Predicate::GreaterOrEqual(f) => compare(*f, Test::AtLeast, Test::Less),
        Predicate::IsNull(f) => fixed(*f, Test::Missing, Test::Present),
        Predicate::IsNotNull(f) => fixed(*f, Test::Present, Test::Missing),
        Predicate::IsYes(f) => fixed(*f, Test::Yes, Test::No),
        Predicate::IsNo(f) => fixed(*f, Test::No, Test::Yes),
        Predicate::Not(child) => part(source, child, !wanted, asks),
        Predicate::And(pair) | Predicate::Or(pair) => {
            let [left, right] = pair.as_ref();
            let parts = vec![
                part(source, left, wanted, asks)?,
                part(source, right, wanted, asks)?,
            ];
            // Not both is either not; not either is both not.
            Ok(if matches!(old, Predicate::And(_)) == wanted {
                Filter::All(parts)
            } else {
                Filter::Any(parts)
            })
        }
        Predicate::HasAnySubject(ids) => member(source, Membership::Subject, ids, wanted, asks),
        Predicate::HasAnyAgent(ids) => member(source, Membership::Agent, ids, wanted, asks),
        Predicate::HasAnyPrimaryAgent(ids) => {
            member(source, Membership::PrimaryAgent, ids, wanted, asks)
        }
        Predicate::HasAnyRole(ids) => member(source, Membership::Role, ids, wanted, asks),
        Predicate::HasContribution(pair) => member(
            source,
            Membership::Contribution,
            &pair.join(","),
            wanted,
            asks,
        ),
        Predicate::HasAnyLanguage(ids) => member(source, Membership::Language, ids, wanted, asks),
        Predicate::HasAnyRelatedWork(ids) => {
            member(source, Membership::RelatedWork, ids, wanted, asks)
        }
        Predicate::HasAnyRelationKind(ids) => {
            member(source, Membership::RelationKind, ids, wanted, asks)
        }
        Predicate::HasInstanceWithIdentifierKind(ids) => member(
            source,
            Membership::InstanceWithIdentifierKind,
            ids,
            wanted,
            asks,
        ),
        Predicate::HasAnyIdentifierKind(ids) => {
            member(source, Membership::IdentifierKind, ids, wanted, asks)
        }
        Predicate::HasWorkRelation(pair) => {
            member(source, Membership::WorkLink, &pair.join(","), wanted, asks)
        }
    }
}

fn condition(source: BlockSource, field: Field, is: Test) -> Result<Filter, Unconverted> {
    Ok(Filter::Where(Condition {
        field: path(source, field)?,
        is,
    }))
}

/// A list of the Work or of the Instance with some entry like the ones asked for.
fn member(
    source: BlockSource,
    relation: Membership,
    list: &str,
    wanted: bool,
    asks: &mut bool,
) -> Result<Filter, Unconverted> {
    let wanted_values = MembershipOperand::parse(list).ok_or(Unconverted::Invalid)?;
    *asks |= wanted_values.contains(&MembershipOperand::Parameter);
    let mut values = wanted_values.into_iter().map(|operand| match operand {
        MembershipOperand::Parameter => Operand::Question(VALUE.to_owned()),
        MembershipOperand::Id(id) => Operand::Number(id),
    });
    let (list, fields): (_, &[&str]) = match relation {
        Membership::Subject => ("subjects", &["subject.id"]),
        Membership::Agent | Membership::PrimaryAgent => ("contributions", &["agent.id"]),
        Membership::Role => ("contributions", &["role"]),
        Membership::Contribution => ("contributions", &["agent.id", "role"]),
        Membership::Language => ("languages", &["language"]),
        Membership::RelatedWork => ("relations", &["related_work.id"]),
        Membership::RelationKind => ("relations", &["kind"]),
        Membership::WorkLink => ("relations", &["related_work.id", "kind"]),
        Membership::IdentifierKind | Membership::InstanceWithIdentifierKind => {
            ("identifiers", &["kind"])
        }
    };
    let is = |field: &str, is| {
        Filter::Where(Condition {
            field: Path(field.to_owned()),
            is,
        })
    };
    // One field takes any of the values; two fields take one value each.
    let entry = match fields {
        [field] => is(field, Test::OneOf(values.collect())),
        _ => Filter::All(
            fields
                .iter()
                .zip(values.by_ref())
                .map(|(field, value)| is(field, Test::Equal(value)))
                .collect(),
        ),
    };
    let entry = if relation == Membership::PrimaryAgent {
        Filter::All(vec![entry, is("is_primary", Test::Yes)])
    } else {
        entry
    };
    let some = |of: String, entry| {
        Filter::Some(Related {
            of: Path(of),
            filter: Some(Box::new(entry)),
        })
    };
    let filter = match (relation, entity(source)?) {
        (Membership::InstanceWithIdentifierKind, _) => {
            some("instances".to_owned(), some(list.to_owned(), entry))
        }
        (_, EntityId::Work) | (Membership::IdentifierKind, EntityId::Instance) => {
            some(list.to_owned(), entry)
        }
        (Membership::IdentifierKind, _) => some(format!("instance.{list}"), entry),
        (_, EntityId::Instance) => some(format!("work.{list}"), entry),
        _ => some(format!("instance.work.{list}"), entry),
    };
    // An entry is there or it is not, so this denial leaves no row out.
    Ok(if wanted {
        filter
    } else {
        Filter::Not(Box::new(filter))
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::json;

    use super::super::{Answer, Choice, Reach};
    use super::*;
    use crate::reports::model::BUDGETS;

    fn converted(text: &str) -> Definition {
        convert(&serde_json::from_str(text).unwrap()).unwrap()
    }

    #[test]
    fn every_field_of_every_source_has_its_place_in_the_model() {
        for source in InventorySource::ALL {
            let old = json!({"version": source as u8, "columns": source.fields(), "filter": null});
            let checked = open(&old.to_string()).unwrap();
            let Show::Rows(rows) = &checked.definition().show else {
                panic!("a summary");
            };
            assert_eq!(rows.columns.len(), source.fields().len());
            for (column, &field) in rows.columns.iter().zip(source.fields()) {
                let Shown::Field(column) = column else {
                    panic!("a list");
                };
                assert_eq!(
                    column.field.optional(),
                    source.nullable(field),
                    "{}.{}",
                    source.name(),
                    field.name()
                );
            }
            // The same rows in the same order: version 1 sorted by this key alone.
            assert!(rows.order.is_empty());
            assert_eq!(
                checked.definition().entity.entity().key.len(),
                source.row_key().len()
            );
        }
    }

    #[test]
    fn a_summary_keeps_its_groups_and_its_measures_in_order() {
        // A key written alone, as the first summaries were saved.
        let checked = open(
            r#"{"version":13,"group_by":"hub_id","columns":["work_id","item_count","item_count"],
                "count":["present","sum","max"],"filter":null}"#,
        )
        .unwrap();
        assert_eq!(checked.definition().entity, EntityId::Work);
        let new = converted(
            r#"{"version":13,"group_by":"hub_id","columns":["work_id","item_count","item_count"],
                "count":["present","sum","max"],"filter":null}"#,
        );
        assert_eq!(
            serde_json::to_value(new.show).unwrap(),
            json!({"summary": {
                "groups": [{"field": "hub.id"}],
                "measures": [
                    {"of": {"count": "id"}}, {"of": {"sum": "item_count"}},
                    {"of": {"greatest": "item_count"}}
                ]
            }})
        );
        // One operation for every column.
        let new = converted(
            r#"{"version":1,"columns":["item_id","instance_id"],"count":"distinct","filter":null}"#,
        );
        assert_eq!(
            serde_json::to_value(new.show).unwrap(),
            json!({"summary": {"measures": [
                {"of": {"distinct": "id"}}, {"of": {"distinct": "instance.id"}}
            ]}})
        );
    }

    #[test]
    fn a_membership_becomes_a_test_of_a_list_from_every_source() {
        let filter = |version: u8, filter: serde_json::Value| {
            let column = InventorySource::for_version(version).unwrap().fields()[0];
            let old =
                json!({"version": version, "columns": [column], "filter": filter}).to_string();
            open(&old).unwrap();
            serde_json::to_value(converted(&old).filter).unwrap()
        };
        let roles = json!({"where": {"field": "role", "is": {"one_of": [
            {"question": "value"}, {"number": 9}
        ]}}});
        for (version, of) in [
            (3, "contributions"),
            (13, "contributions"),
            (4, "work.contributions"),
            (14, "work.contributions"),
            (2, "instance.work.contributions"),
        ] {
            assert_eq!(
                filter(version, json!({"has_any_role": ":value, 9"})),
                json!({"some": {"of": of, "where": roles}})
            );
        }
        assert_eq!(
            filter(2, json!({"not": {"has_any_identifier_kind": "1"}})),
            json!({"not": {"some": {"of": "instance.identifiers", "where":
                {"where": {"field": "kind", "is": {"one_of": [{"number": 1}]}}}
            }}})
        );
        assert_eq!(
            filter(3, json!({"has_instance_with_identifier_kind": "1"})),
            json!({"some": {"of": "instances", "where": {"some": {"of": "identifiers", "where":
                {"where": {"field": "kind", "is": {"one_of": [{"number": 1}]}}}
            }}}})
        );
        // Both values on one entry, in the order of the pair.
        assert_eq!(
            filter(3, json!({"has_work_relation": ["40", ":value"]})),
            json!({"some": {"of": "relations", "where": {"all": [
                {"where": {"field": "related_work.id", "is": {"equal": {"number": 40}}}},
                {"where": {"field": "kind", "is": {"equal": {"question": "value"}}}}
            ]}}})
        );
        assert_eq!(
            filter(3, json!({"has_any_primary_agent": "7"})),
            json!({"some": {"of": "contributions", "where": {"all": [
                {"where": {"field": "agent.id", "is": {"one_of": [{"number": 7}]}}},
                {"where": {"field": "is_primary", "is": "yes"}}
            ]}}})
        );
    }

    #[test]
    fn every_membership_of_every_source_converts() {
        for source in InventorySource::ALL {
            for relation in source.memberships() {
                let list = if relation.requires_pair() { "4,5" } else { "4" };
                let old = studio::Definition {
                    version: source as u8,
                    count: None,
                    group_by: Vec::new(),
                    columns: source.fields().to_vec(),
                    filter: relation.predicate(list.to_owned()),
                };
                let new = convert(&old).unwrap().check();
                assert!(
                    new.is_ok(),
                    "{} {}: {new:?}",
                    source.name(),
                    relation.name()
                );
            }
        }
    }

    #[test]
    fn the_largest_filter_of_version_1_still_fits() {
        let agents = (1..=16).map(|id| Predicate::HasAnyPrimaryAgent(id.to_string()));
        let mut level: Vec<_> = agents.collect();
        while level.len() > 1 {
            let mut pairs = level.into_iter();
            level = std::iter::from_fn(|| {
                Some(Predicate::Or(Box::new([pairs.next()?, pairs.next()?])))
            })
            .collect();
        }
        let old = studio::Definition {
            version: 3,
            count: None,
            group_by: Vec::new(),
            columns: vec![Field::WorkId],
            filter: Some(Predicate::Not(Box::new(level.remove(0)))),
        };
        assert!(old.sql().is_some());
        let new = convert(&old).unwrap();
        let text = serde_json::to_string(&new).unwrap();
        assert!(Definition::read(&text).is_ok(), "{} characters", text.len());
    }

    #[test]
    fn the_funds_of_a_budget_ask_which_budget() {
        let old = json!({
            "version": BlockSource::FUND_VERSION,
            "columns": BlockSource::FundOrders.fields(),
            "filter": {"greater": "spent_amount"}
        });
        let checked = open(&old.to_string()).unwrap();
        assert_eq!(
            serde_json::to_value(converted(&old.to_string())).unwrap(),
            json!({
                "version": 2, "entity": "fund",
                "questions": [{"name": "budget"}, {"name": "value"}],
                "show": {"rows": {
                    "columns": [
                        {"field": "code"}, {"field": "name"}, {"field": "allocated_amount"},
                        {"field": "ordered_amount"}, {"field": "spent_amount"},
                        {"field": "available_amount"}
                    ],
                    "order": [{"by": "code"}]
                }},
                "filter": {"all": [
                    {"where": {"field": "budget.id", "is": {"equal": {"question": "budget"}}}},
                    {"where": {"field": "spent_amount", "is": {"more": {"question": "value"}}}}
                ]}
            })
        );
        // Picked by its description, and an amount of money.
        let asked: Vec<_> = (checked.questions())
            .map(|(_, asked)| (asked.answer, asked.choice))
            .collect();
        assert_eq!(
            asked,
            [
                (Answer::Number, Some(Choice::Named(BUDGETS))),
                (Answer::Amount, None)
            ]
        );
        let whole = open(r#"{"version":103,"columns":["fund_code"],"filter":null}"#).unwrap();
        assert_eq!(whole.definition().questions.len(), 1);
    }

    #[test]
    fn what_the_model_does_not_have_stays_where_it_is() {
        for version in [101, 102] {
            let old = json!({"version": version, "columns": ["branch_name"], "filter": null});
            assert!(matches!(
                open(&old.to_string()),
                Err(OpenError::Unconverted(Unconverted::NotInTheModel))
            ));
        }
        for wrong in [
            r#"{"version":16,"columns":["item_id"],"filter":null}"#,
            r#"{"version":1,"columns":["hub_id"],"filter":null}"#,
            r#"{"version":1,"columns":[],"filter":null}"#,
            r#"{"version":101,"columns":["item_id"],"filter":null}"#,
        ] {
            assert!(matches!(
                open(wrong),
                Err(OpenError::Unconverted(Unconverted::Invalid))
            ));
        }
        for unreadable in [
            "",
            "[]",
            "SELECT 1",
            r#"{"columns":[]}"#,
            r#"{"entity":"item"}"#,
        ] {
            assert!(matches!(open(unreadable), Err(OpenError::Read(_))));
        }
        assert!(matches!(
            open(&" ".repeat(MAX_TEXT + 1)),
            Err(OpenError::Read(ReadError::TooLong))
        ));
    }

    #[test]
    fn both_formats_open_and_only_an_entity_tells_them_apart() {
        let old = open(r#"{"version":2,"columns":["hub_id"],"filter":null}"#).unwrap();
        let new = open(
            r#"{"version":2,"entity":"item",
                "show":{"rows":{"columns":[{"field":"instance.work.hub.id"}]}}}"#,
        )
        .unwrap();
        assert_eq!(old, new);
    }

    /// One value for each field of `inventory_v2` a filter can test.
    const FIELDS: [Field; 7] = [
        Field::ItemId,
        Field::InstanceId,
        Field::HomeBranchId,
        Field::HoldingBranchId,
        Field::Withdrawn,
        Field::WorkId,
        Field::HubId,
    ];

    /// SQL's answer to a version 1 filter: true, false, or unknown.
    fn before(filter: &Predicate, row: &[Option<i64>; 7], value: i64) -> Option<bool> {
        let at = |field: &Field| row[FIELDS.iter().position(|f| f == field).unwrap()];
        let test =
            |field: &Field, test: fn(&i64, &i64) -> bool| at(field).map(|v| test(&v, &value));
        match filter {
            Predicate::Equal(f) => test(f, i64::eq),
            Predicate::NotEqual(f) => test(f, i64::ne),
            Predicate::Greater(f) => test(f, i64::gt),
            Predicate::GreaterOrEqual(f) => test(f, i64::ge),
            Predicate::Less(f) => test(f, i64::lt),
            Predicate::LessOrEqual(f) => test(f, i64::le),
            Predicate::IsNull(f) => Some(at(f).is_none()),
            Predicate::IsNotNull(f) => Some(at(f).is_some()),
            Predicate::IsYes(f) => at(f).map(|v| v == 1),
            Predicate::IsNo(f) => at(f).map(|v| v == 0),
            Predicate::Not(part) => before(part, row, value).map(|yes| !yes),
            Predicate::And(pair) => match pair.each_ref().map(|part| before(part, row, value)) {
                [Some(false), _] | [_, Some(false)] => Some(false),
                [Some(true), Some(true)] => Some(true),
                _ => None,
            },
            Predicate::Or(pair) => match pair.each_ref().map(|part| before(part, row, value)) {
                [Some(true), _] | [_, Some(true)] => Some(true),
                [Some(false), Some(false)] => Some(false),
                _ => None,
            },
            other => panic!("not generated: {other:?}"),
        }
    }

    /// What the specification says of a version 2 filter: true or false.
    fn after<M>(filter: &Filter<Reach, M>, row: &[Option<i64>; 7], value: i64) -> bool {
        match filter {
            Filter::All(parts) => parts.iter().all(|part| after(part, row, value)),
            Filter::Any(parts) => parts.iter().any(|part| after(part, row, value)),
            Filter::Not(part) => !after(part, row, value),
            Filter::Some(_) => panic!("not generated"),
            Filter::Where(Condition { field, is }) => {
                let mut name: Vec<_> = field.steps.iter().map(|step| step.name).collect();
                name.push(field.field.name);
                let place = |f: &Field| {
                    let Path(path) = path(InventorySource::Bibliographic.into(), *f).unwrap();
                    path == name.join(".")
                };
                let at = row[FIELDS.iter().position(place).unwrap()];
                match is {
                    Test::Equal(_) => at.is_some_and(|v| v == value),
                    Test::NotEqual(_) => at.is_some_and(|v| v != value),
                    Test::Less(_) => at.is_some_and(|v| v < value),
                    Test::AtMost(_) => at.is_some_and(|v| v <= value),
                    Test::More(_) => at.is_some_and(|v| v > value),
                    Test::AtLeast(_) => at.is_some_and(|v| v >= value),
                    Test::Missing => at.is_none(),
                    Test::Present => at.is_some(),
                    Test::Yes => at.is_some_and(|v| v != 0),
                    Test::No => at.is_some_and(|v| v == 0),
                    Test::OneOf(_)
                    | Test::OneOfAnswers(_)
                    | Test::StartsWith(_)
                    | Test::Contains(_) => panic!("not generated"),
                }
            }
        }
    }

    fn filters() -> impl Strategy<Value = Predicate> {
        let field = || proptest::sample::select(&FIELDS[..]);
        let leaf = prop_oneof![
            field().prop_map(Predicate::Equal),
            field().prop_map(Predicate::NotEqual),
            field().prop_map(Predicate::Greater),
            field().prop_map(Predicate::GreaterOrEqual),
            field().prop_map(Predicate::Less),
            field().prop_map(Predicate::LessOrEqual),
            Just(Predicate::IsNull(Field::HubId)),
            Just(Predicate::IsNotNull(Field::HubId)),
            // Where missing values make a difference.
            Just(Predicate::Equal(Field::HubId)),
            Just(Predicate::IsYes(Field::Withdrawn)),
            Just(Predicate::IsNo(Field::Withdrawn)),
        ];
        leaf.prop_recursive(5, 24, 2, |part| {
            prop_oneof![
                part.clone().prop_map(|p| Predicate::Not(Box::new(p))),
                [part.clone(), part.clone()].prop_map(|p| Predicate::And(Box::new(p))),
                [part.clone(), part].prop_map(|p| Predicate::Or(Box::new(p))),
            ]
        })
    }

    proptest! {
        #[test]
        fn a_converted_filter_lets_the_same_rows_in(
            filter in filters(),
            ids in proptest::array::uniform5(0_i64..3),
            withdrawn in 0_i64..2,
            hub in proptest::option::of(0_i64..3),
            value in 0_i64..3,
        ) {
            let [item, instance, home, holding, work] = ids;
            let row = [
                Some(item), Some(instance), Some(home), Some(holding), Some(withdrawn),
                Some(work), hub,
            ];
            let old = studio::Definition {
                version: 2,
                count: None,
                group_by: Vec::new(),
                columns: vec![Field::ItemId],
                filter: Some(filter),
            };
            prop_assume!(old.sql().is_some());
            let new = convert(&old).unwrap().check().unwrap();
            let kept = before(old.filter.as_ref().unwrap(), &row, value) == Some(true);
            prop_assert_eq!(after(new.definition().filter.as_ref().unwrap(), &row, value), kept);
        }
    }
}
